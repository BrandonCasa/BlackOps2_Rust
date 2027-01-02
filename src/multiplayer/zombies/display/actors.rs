use super::*;
use crate::assets::ModelLoad::RenderOnly;
use crate::{
    animation::{AnimationPoseModifiers, SceneClips},
    assets::native_scene,
    maps::{MapId, dead_air::crew::Watch},
    origins::content::{ContentId, EnemyDefinition},
    weapons::WeaponSignal,
};
use std::f32::consts::FRAC_PI_2;

mod clips;
mod grip;
mod parts;

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer::zombies) use grip::inspect_grips;

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, clips::prepare)
        .add_systems(
            Update,
            (
                spawn,
                (move_models, parts::held_weapons),
                (clips::animate, parts::bind),
            )
                .chain(),
        )
        .add_systems(
            PostUpdate,
            (
                parts::align_roots,
                crew_motion,
                parts::animate_mechanisms,
                parts::follow,
                grip::reach,
            )
                .chain()
                .in_set(AnimationPoseModifiers),
        );
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Pose {
    #[default]
    Idle,
    Pistol,
    PistolAim,
    Walk,
    Run,
    Attack,
    Crouch,
    CrouchRun,
    Prone,
    Crawl,
    Down,
    SlideWalk,
    SlideRun,
    SlideSprint,
    Recover,
    Dead,
}

#[derive(Component)]
struct Actor {
    owner: Entity,
    pose: Pose,
    elapsed: f32,
    last: Vec3,
    position: Vec3,
    rotation: Quat,
    age: f32,
    speed: f32,
}

impl Actor {
    fn new(owner: Entity, transform: &Transform, seed: u32) -> Self {
        Self {
            owner,
            pose: Pose::Idle,
            elapsed: phase(seed),
            last: transform.translation,
            position: transform.translation,
            rotation: transform.rotation,
            age: 0.,
            speed: 0.,
        }
    }

    // Position samples can be several render frames apart on remote clients.
    fn advance(&mut self, target: &Transform, rotation: Quat, dt: f32) {
        self.age += dt;
        let distance = self.last.xz().distance(target.translation.xz());
        if distance > 0.0001 {
            self.speed = distance / self.age.max(0.001);
            self.age = 0.;
            self.last = target.translation;
        } else if self.age > 0.12 {
            self.speed = 0.;
        }
        let blend = if self.position.distance_squared(target.translation) > 4. {
            1.
        } else {
            1. - (-32. * dt).exp()
        };
        self.position = self.position.lerp(target.translation, blend);
        self.rotation = self.rotation.slerp(rotation, blend);
    }

    fn set_pose(&mut self, pose: Pose, dt: f32, offset: f32) {
        if self.pose != pose {
            self.pose = pose;
            self.elapsed = offset;
        } else {
            self.elapsed += dt;
        }
    }
}

fn phase(seed: u32) -> f32 {
    (seed.wrapping_mul(47) % 97) as f32 / 97.
}

fn model(map: MapId, id: u8) -> String {
    let character = map.characters()[id as usize];
    match map {
        MapId::Origins | MapId::DeadAir => format!("c_zom_tomb_{character}_fb"),
        MapId::DieRise => format!("c_zom_player_{character}_dlc1_fb"),
        MapId::Buried if character == "reporter" => "c_zom_player_reporter_dam_fb".to_owned(),
        _ => format!("c_zom_player_{character}_fb"),
    }
}

fn scene<'a>(game: &'a GameDefinition, id: &ContentId) -> Option<&'a str> {
    game.content
        .presentation(id)?
        .scene
        .as_deref()
        .filter(|path| !path.is_empty())
}

fn spawn(
    mut commands: Commands,
    server: Res<AssetServer>,
    client: Option<Res<Client>>,
    game: Res<GameDefinition>,
    cast: Res<clips::Cast>,
    humans: Query<(Entity, &Survivor, &Transform), Added<Survivor>>,
    horde: Query<(Entity, &Walker, &Transform), Added<Walker>>,
) {
    let local = local_slot(client.as_deref());
    for (entity, s, transform) in &humans {
        if Some(s.id) == local {
            continue;
        }
        commands.entity(entity).insert(Visibility::Inherited);
        let name = model(game.map, s.id);
        let path = native_scene(&game, &name)
            .cloned()
            .unwrap_or_else(|| format!("model_export/{name}_lod0.glb#Scene0"));
        let mut actor = Actor::new(entity, transform, u32::from(s.id));
        actor.rotation = Quat::from_rotation_y(s.player.yaw);
        let anchor = commands
            .spawn((
                ChildOf(entity),
                actor,
                Visibility::Inherited,
                Transform::IDENTITY,
            ))
            .id();
        let body = commands
            .spawn((
                ChildOf(anchor),
                RenderOnly.root(&server, &path),
                clips::Rig::human(&game, &cast, &path),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        if game.map == MapId::DeadAir {
            commands
                .entity(body)
                .insert(crate::maps::dead_air::cast::Outfit(s.id));
        }
        commands.entity(anchor).insert(parts::Hands::new(body));
    }

    for (entity, walker, transform) in &horde {
        let Some(&index) = cast
            .walkers
            .get(walker.id as usize % cast.walkers.len().max(1))
        else {
            continue;
        };
        let enemy = &game.content.enemies[index];
        let Some(path) = enemy.presentation.as_ref().and_then(|id| scene(&game, id)) else {
            continue;
        };
        commands.entity(entity).insert(Visibility::Inherited);
        let anchor = commands
            .spawn((
                ChildOf(entity),
                Actor::new(entity, transform, walker.id),
                Visibility::Inherited,
                Transform::IDENTITY,
            ))
            .id();
        let body = commands
            .spawn((
                ChildOf(anchor),
                RenderOnly.root(&server, path),
                clips::Rig::walker(&game, enemy, path),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        if game.map == MapId::DeadAir {
            commands.entity(anchor).insert(CrewClips::new(&game, index));
            commands.entity(body).insert(Watch::new(walker.id, true));
        }
        for part in &enemy.parts {
            let Some(path) = scene(&game, &part.presentation) else {
                continue;
            };
            let mut attachment = commands.spawn((
                ChildOf(anchor),
                RenderOnly.root(&server, path),
                clips::Rig::walker(&game, enemy, path),
                parts::Mount {
                    body,
                    socket: part.socket.clone(),
                    root: part.root_joint.clone(),
                },
                Transform::IDENTITY,
                Visibility::Hidden,
            ));
            if game.map == MapId::DeadAir && part.socket == "j_spine4" {
                attachment.insert(Watch::new(walker.id, false));
            }
        }
    }
}

// Resolve the exact clips used by Rig::walker once per replicated actor.
// Both the face and body share the anchor's pose clock and footfall markers.
#[derive(Component)]
struct CrewClips {
    enemy: usize,
    walk: Option<usize>,
    run: Option<usize>,
}

impl CrewClips {
    fn new(game: &GameDefinition, enemy: usize) -> Self {
        use crate::origins::content::EnemyAnimation;
        let find = |action| {
            let id = game.content.enemies[enemy].animation_actions.get(&action)?;
            game.content.animations.iter().position(|a| &a.id == id)
        };
        Self {
            enemy,
            walk: find(EnemyAnimation::Walk),
            run: find(EnemyAnimation::Run),
        }
    }
}

fn crew_motion(
    game: Res<GameDefinition>,
    actors: Query<(&Actor, &CrewClips)>,
    rigs: Query<(&Watch, &ChildOf, &SceneClips)>,
    mut joints: Query<&mut Transform, With<crate::animation::RestPose>>,
) {
    for (rig, parent, scene) in &rigs {
        if !scene.ready || rig.sockets.is_empty() {
            continue;
        }
        let Ok((actor, clips)) = actors.get(parent.parent()) else {
            continue;
        };
        let (stride, hits) = match actor.pose {
            Pose::Walk => (clips.walk, None),
            Pose::Run => (clips.run, None),
            Pose::Idle => (None, None),
            Pose::Attack => (
                None,
                Some(game.content.enemies[clips.enemy].attack_hits.as_slice()),
            ),
            _ => continue,
        };
        crate::enemies::dead_air_motion::perform(
            rig.crew,
            actor.elapsed,
            stride.map(|i| &game.content.animations[i]),
            hits,
            rig.primary,
            &rig.sockets,
            &mut joints,
        );
    }
}

fn alert_pose(class: Option<&str>, ads: f32) -> Pose {
    match class {
        Some("pistol") if ads > 0.2 => Pose::PistolAim,
        Some("pistol") => Pose::Pistol,
        _ => Pose::Idle,
    }
}

fn human_pose(s: &Survivor, life: &Vitality, game: &GameDefinition) -> Pose {
    let moving = s.player.velocity.xz().length_squared() > 0.04;
    match life.state() {
        LifeState::Standing if s.player.prone => {
            if moving {
                Pose::Crawl
            } else {
                Pose::Prone
            }
        }
        LifeState::Standing if s.player.crouched => {
            if moving {
                Pose::CrouchRun
            } else {
                Pose::Crouch
            }
        }
        LifeState::Standing if s.inventory.signal == WeaponSignal::Melee => Pose::Attack,
        LifeState::Standing if moving => Pose::Run,
        LifeState::Standing => alert_pose(
            s.inventory
                .definition(&game.content.weapons)
                .and_then(|weapon| weapon.mechanics.weapon_class.as_deref()),
            s.inventory.ads,
        ),
        LifeState::Downed => Pose::Down,
        _ => Pose::Dead,
    }
}

fn move_models(
    time: Res<Time>,
    game: Res<GameDefinition>,
    sources: Query<(&Transform, &Vitality, Option<&Survivor>, Option<&Walker>), Without<Actor>>,
    mut actors: Query<(&mut Actor, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (mut actor, mut pose) in &mut actors {
        let Ok((target, life, player, walker)) = sources.get(actor.owner) else {
            continue;
        };
        let rotation = player.map_or(target.rotation, |s| Quat::from_rotation_y(s.player.yaw));
        actor.advance(target, rotation, dt);
        let mut feet = actor.position;
        if let Some(s) = player {
            feet.y -= s.player.height * 0.5;
            actor.set_pose(human_pose(s, life, &game), dt, 0.);
        } else if let Some(walker) = walker {
            use crate::multiplayer::zombies::ordnance::SlidePose;
            let slip = walker.slide.and_then(|s| s.phase());
            let next = if let Some(phase) = slip {
                match phase {
                    SlidePose::Walk => Pose::SlideWalk,
                    SlidePose::Run => Pose::SlideRun,
                    SlidePose::Sprint => Pose::SlideSprint,
                    SlidePose::Recover => Pose::Recover,
                }
            } else if walker.attack > 0.35 {
                Pose::Attack
            } else if actor.speed > 1.6 {
                Pose::Run
            } else if actor.speed > 0.05 {
                Pose::Walk
            } else {
                Pose::Idle
            };
            let offset = if next == Pose::Attack || slip.is_some() {
                0.
            } else {
                phase(walker.id)
            };
            actor.set_pose(next, dt, offset);
        }
        // Game transforms face -Z. Exported character rigs face +X.
        let inverse = target.rotation.inverse();
        pose.translation = inverse * (feet - target.translation);
        pose.rotation = inverse * actor.rotation * Quat::from_rotation_y(FRAC_PI_2);
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn ready(world: &mut World) -> std::collections::HashSet<Entity> {
    use crate::rendering::animated_models::NativeSkinPalette;
    let mut actors = world.query::<(&Actor, &Children)>();
    actors
        .iter(world)
        .filter_map(|(actor, children)| {
            let mut found = false;
            for child in children.iter() {
                if let Some(clips) = world.get::<SceneClips>(child) {
                    if !clips.ready
                        || world.get::<NativeSkinPalette>(child).is_none()
                        || world.get::<Visibility>(child) == Some(&Visibility::Hidden)
                    {
                        return None;
                    }
                    found = true;
                }
            }
            found.then_some(actor.owner)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replicated_walk_and_attack_keep_the_separate_face_in_sync() {
        use crate::{
            animation::RestPose,
            test_support::{ACTORS, GAME},
        };

        let mut game = GAME.clone();
        game.map = MapId::DeadAir;
        game.content.enemies = ACTORS.enemies.clone();
        game.content.animations = ACTORS.animations.clone();
        let index = game
            .content
            .enemies
            .iter()
            .position(|e| e.id.0 == "enemy.zombie")
            .unwrap();
        let clips = CrewClips::new(&game, index);
        assert!(clips.walk.is_some() && clips.run.is_some());
        let hit = game.content.enemies[index].attack_hits[0];
        let mut app = App::new();
        app.insert_resource(game).add_systems(Update, crew_motion);
        let world = app.world_mut();
        let actor = world
            .spawn((
                Actor::new(Entity::PLACEHOLDER, &Transform::IDENTITY, 2),
                clips,
            ))
            .id();
        let [body, face] = [true, false].map(|primary| {
            let head = world
                .spawn((Transform::IDENTITY, RestPose(Transform::IDENTITY)))
                .id();
            let mut rig = Watch::new(2, primary);
            rig.sockets.insert("j_head".into(), head);
            let mut scene = SceneClips::default();
            scene.ready = true;
            world.spawn((ChildOf(actor), rig, scene));
            head
        });
        for (action, t) in [(Pose::Walk, 1.1), (Pose::Attack, hit)] {
            let world = app.world_mut();
            world
                .get_mut::<Actor>(actor)
                .unwrap()
                .set_pose(action, 0., t);
            for id in [body, face] {
                *world.get_mut::<Transform>(id).unwrap() = Transform::IDENTITY;
            }
            app.update();
            let world = app.world();
            let rotation = world.get::<Transform>(body).unwrap().rotation;
            assert!(rotation.angle_between(Quat::IDENTITY) > 0.01);
            assert_eq!(rotation, world.get::<Transform>(face).unwrap().rotation);
        }
    }

    #[test]
    fn remote_sidearms_switch_from_ready_to_aiming_with_the_weapon() {
        assert_eq!(alert_pose(Some("pistol"), 0.), Pose::Pistol);
        assert_eq!(alert_pose(Some("pistol"), 1.), Pose::PistolAim);
        assert_eq!(alert_pose(Some("rifle"), 1.), Pose::Idle);
    }

    #[test]
    fn remote_idle_frames_do_not_interrupt_a_twenty_hertz_walk() {
        let mut target = Transform::IDENTITY;
        let mut actor = Actor::new(Entity::PLACEHOLDER, &target, 7);
        for step in 1..=18 {
            if step % 3 == 0 {
                target.translation.z -= 0.05;
            }
            actor.advance(&target, Quat::IDENTITY, 1. / 60.);
            if step >= 3 {
                assert!((actor.speed - 1.).abs() < 0.001);
            }
        }
        actor.advance(&target, Quat::IDENTITY, 0.15);
        assert_eq!(actor.speed, 0.);
        target.translation.x = 50.;
        actor.advance(&target, Quat::IDENTITY, 1. / 60.);
        assert_eq!(actor.position, target.translation);
    }

    #[test]
    fn each_map_assigns_four_distinct_survivor_models() {
        for map in MapId::EXPORTED.into_iter().chain([MapId::DeadAir]) {
            let models = (0..4)
                .map(|slot| model(map, slot))
                .collect::<std::collections::HashSet<_>>();
            assert_eq!(models.len(), 4);
        }
        assert_eq!(model(MapId::Buried, 1), "c_zom_player_reporter_dam_fb");
    }
}
