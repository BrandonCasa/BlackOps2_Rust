use super::*;
use crate::origins::AnimationDefinition;
use crate::{
    actions::Rumble,
    input::GameInput,
    life::{LifeState, Vitality},
    navigation::Navigation,
    powerups::PowerupEffects,
    weapons::WeaponInventory,
};
use avian3d::prelude::SpatialQuery;
use std::collections::BTreeMap;

mod view;

pub(super) fn install(app: &mut App) {
    app.init_resource::<LampMode>()
        .add_observer(detach)
        .add_systems(
            OnEnter(GameState::StartingSession),
            (
                crate::session::reset::<LampMode>.in_set(SessionSetup::Prepare),
                setup.in_set(SessionSetup::World),
            ),
        )
        .add_systems(
            FixedUpdate,
            (
                restrict
                    .in_set(GameStep::Movement)
                    .before(crate::player::move_player),
                (lights, portals, spawn, denizens)
                    .chain()
                    .after(GameStep::Interactions)
                    .before(GameStep::EnemyIntent),
                score.after(GameStep::Combat).before(GameStep::Damage),
            )
                .run_if(in_state(GameState::Playing)),
        );
    view::install(app);
}

pub(super) const AREAS: [&str; 8] = [
    "busdepot",
    "diner",
    "forest",
    "cornfield",
    "powerstation",
    "huntershack",
    "townbridge",
    "bridgedepot",
];

#[derive(Resource, Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum LampMode {
    #[default]
    Normal,
    Maxis,
    Richtofen,
}

#[derive(Component)]
pub(super) struct Lamp {
    pub index: usize,
    pub origin: Vec3,
    pub radius: f32,
    pub powered: bool,
    pub lost_power: bool,
    effect: Option<u32>,
    sound: Option<Entity>,
    portal: Option<Portal>,
}
impl Lamp {
    pub fn near(&self, point: Vec3) -> bool {
        point.distance_squared(self.origin) < self.radius * self.radius
    }
    #[cfg(feature = "dev-tools")]
    pub fn name(&self) -> &'static str {
        AREAS[self.index]
    }
}
struct Portal {
    digger: Entity,
    hole: Entity,
    smoke: Entity,
    age: f32,
    active: bool,
    sound: Option<Entity>,
    floor: Vec3,
}

#[derive(Component)]
pub(super) struct Fog {
    safe: Vec<Volume>,
    immediate: Volume,
    spawns: Vec<Vec3>,
    last: [usize; 2],
    pub outside: bool,
    delay: f32,
    next: f32,
    airborne: bool,
    arrival: f32,
    destination: Option<(Vec3, f32)>,
    clips: BTreeMap<String, usize>,
    pub portals: u32,
    created: u32,
    pub kills: u32,
    pub escaped: u32,
    losses: u32,
    latched: u32,
    near_miss: bool,
    hint: f32,
    last_voice: f32,
}

fn setup(mut commands: Commands, game: Res<GameDefinition>) {
    for source in game.sites.iter().filter(|s| s.named("screecher_escape")) {
        let index = AREAS
            .iter()
            .position(|&s| s == source.get("script_noteworthy"))
            .expect("safety light identifier");
        commands.spawn((
            SessionEntity,
            source.pose,
            Lamp {
                index,
                origin: source.pose.translation,
                radius: source.get("radius").parse().unwrap_or(256.) * INCH,
                powered: false,
                lost_power: false,
                effect: None,
                sound: None,
                portal: None,
            },
        ));
    }
    commands.spawn((
        SessionEntity,
        Fog {
            safe: volumes(&game, "screecher_volume"),
            immediate: Volume::new(game.site("screecher_spawn_now")),
            spawns: game
                .sites
                .iter()
                .filter(|s| {
                    s.class() == "script_struct"
                        && s.get("script_noteworthy")
                            .split_whitespace()
                            .any(|n| n == "screecher_location")
                })
                .map(|s| s.pose.translation)
                .collect(),
            outside: false,
            delay: 5.,
            next: 0.,
            last: [usize::MAX; 2],
            airborne: false,
            arrival: 0.,
            destination: None,
            clips: game
                .content
                .animations
                .iter()
                .enumerate()
                .filter_map(|(index, a)| {
                    a.id.0
                        .strip_prefix("animation.c_zom_screecher_fb.ai_zombie_screecher_")
                        .map(|name| (name.to_string(), index))
                })
                .collect(),
            portals: 0,
            created: 0,
            kills: 0,
            escaped: 0,
            losses: 0,
            latched: 0,
            near_miss: false,
            hint: 0.,
            last_voice: 0.,
        },
    ));
}

fn lights(
    mut commands: Commands,
    power: Res<Power>,
    mut lamps: Query<&mut Lamp>,
    mode: Res<LampMode>,
    mut fx: ResMut<Exploders>,
) {
    for mut lamp in &mut lamps {
        let on = power.local(lamp.origin);
        lamp.lost_power = lamp.powered && !on && power.disabled(lamp.origin);
        lamp.powered = on;
        let effect = match (*mode, on) {
            (LampMode::Richtofen, true) => 401,
            (LampMode::Maxis, false) => 400,
            (_, true) => 100,
            (_, false) => 101,
        } + 2 * lamp.index as u32;
        if lamp.effect == Some(effect) {
            continue;
        }
        if let Some(last) = lamp.effect.replace(effect) {
            fx.set(last, false)
        }
        fx.set(effect, true);
        if let Some(sound) = lamp.sound.take() {
            audio::fade_out(&mut commands, sound, 0.25)
        }
        if on {
            let alias = if *mode == LampMode::Richtofen {
                "zmb_safety_light_sidequest"
            } else {
                "zmb_safety_light"
            };
            lamp.sound = Some(audio::emit_loop(
                &mut commands,
                alias,
                SoundSource::World(lamp.origin),
            ));
        }
    }
}

fn start_portal(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    lamp: &mut Lamp,
    floor: Vec3,
    digger: Entity,
) {
    if lamp.portal.is_some() || !lamp.powered {
        return;
    }
    let pose = Transform::from_translation(floor - Vec3::Y * 20. * INCH);
    let hole = prop(commands, game, server, "p6_zm_screecher_hole", pose);
    sound(commands, "zmb_screecher_portal_spawn", floor);
    let smoke = native_fx::emit(
        commands,
        "maps/zombie/fx_zmb_screecher_hole",
        Transform::from_translation(floor),
    );
    lamp.portal = Some(Portal {
        digger,
        hole,
        smoke,
        age: 0.,
        active: false,
        sound: None,
        floor,
    });
}

fn portals(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut fog: Query<&mut Fog>,
    mut lamps: Query<&mut Lamp>,
    mut holes: Query<&mut Transform, Without<Player>>,
    mut players: Query<(
        Entity,
        &mut Player,
        &mut Transform,
        &mut crate::movement::Mobility,
    )>,
    mut session: ResMut<Session>,
    spatial: SpatialQuery,
) {
    let (Ok(mut fog), Ok((owner, mut player, mut pose, mut mobility))) =
        (fog.single_mut(), players.single_mut())
    else {
        return;
    };
    let dt = time.delta_secs();
    fog.last_voice = (fog.last_voice - dt).max(0.);
    if fog.hint > 0. {
        fog.hint = (fog.hint - dt).max(0.);
        if fog.hint > 0. {
            commands.entity(owner).insert(DenizenHint(fog.hint / 3.));
        } else {
            commands.entity(owner).remove::<DenizenHint>();
        }
    }
    if let Some((floor, delay)) = fog.destination {
        if delay > dt + f32::EPSILON {
            fog.destination = Some((floor, delay - dt));
        } else {
            commands.entity(owner).remove::<Blackout>();
            fog.destination = None;
            crate::portals::relocate(
                &mut commands,
                owner,
                &mut player,
                &mut pose,
                &mut mobility,
                floor + Vec3::Y * INCH,
            );
            fog.portals += 1;
            fog.vox(&mut commands, &mut session, owner, "teleport");
        }
    }
    fog.arrival = (fog.arrival - dt).max(0.);
    let landing = fog.airborne && player.grounded && fog.arrival <= 0.;
    fog.airborne = !player.grounded;
    let mut consumed = None;
    for mut lamp in &mut lamps {
        let here = lamp.origin;
        let Some(portal) = lamp.portal.as_mut() else {
            continue;
        };
        portal.age += dt;
        if !portal.active {
            if let Ok(mut hole) = holes.get_mut(portal.hole) {
                let progress = (portal.age - 0.1).clamp(0., 1.);
                hole.translation = portal.floor - Vec3::Y * (20. * INCH * (1. - progress));
            }
            if portal.age >= 2.4 {
                portal.active = true;
                native_fx::stop(&mut commands, portal.smoke);
                native_fx::attach(
                    &mut commands,
                    "maps/zombie/fx_zmb_screecher_vortex",
                    portal.hole,
                    Transform::IDENTITY,
                );
                portal.sound = Some(audio::emit_loop(
                    &mut commands,
                    "zmb_screecher_portal_loop",
                    SoundSource::attached(portal.hole),
                ));
                fog.created += 1;
            }
        } else if landing
            && here.xz().distance_squared(pose.translation.xz()) < (64. * INCH).powi(2)
        {
            if let Some(sound) = portal.sound.take() {
                audio::fade_out(&mut commands, sound, 0.2);
            }
            sound(&mut commands, "zmb_screecher_portal_end", portal.floor);
            commands.entity(portal.hole).despawn();
            lamp.portal = None;
            consumed = Some(lamp.index);
            break;
        }
    }
    if let Some(source) = consumed {
        let count = AREAS.len() - 1;
        let index = (source + 1 + (session.random() as usize % count)) % AREAS.len();
        if let Some(destination) = lamps.iter().find(|l| l.index == index) {
            let floor = ground(&spatial, destination.origin, owner);
            audio::emit(
                &mut commands,
                "zmb_screecher_portal_warp_2d",
                SoundSource::attached(owner),
            );
            sound(&mut commands, "zmb_screecher_portal_arrive", floor);
            Rumble::explosion(&mut commands, floor, [0.25, 0.5, 250. * INCH]);
            fog.arrival = 0.5;
            fog.destination = Some((floor, 0.05));
            commands.entity(owner).insert(Blackout(1.));
        }
    }
}

impl Fog {
    fn vox(&mut self, commands: &mut Commands, session: &mut Session, player: Entity, event: &str) {
        if self.last_voice > 0. {
            return;
        }
        let chance = match event {
            "attack" => 5,
            "cut" => 15,
            "kill" => 20,
            "flee" | "off" => 50,
            "teleport" => 75,
            _ => return,
        };
        if session.random() % 100 >= chance {
            return;
        }
        audio::voice(commands, &format!("screecher_{event}"), player);
        self.last_voice = 5.;
    }

    fn track<'a>(&self, game: &'a GameDefinition, name: &str) -> &'a AnimationDefinition {
        &game.content.animations[self.clips[name]]
    }
}

fn sample(anchor: Transform, track: &AnimationDefinition, age: f32) -> Transform {
    let root = track.root_motion.as_ref().unwrap();
    anchor.mul_transform(
        Transform::from_translation(Vec3::from_array(root.translation_at(age)))
            .with_rotation(Quat::from_array(root.rotation_at(age))),
    )
}

fn landing(front: bool) -> &'static str {
    if front {
        "jump_land_success_fromfront"
    } else {
        "jump_land_success_fromback"
    }
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    Rise,
    Run,
    Leap {
        from: Transform,
    },
    Fly {
        step: f32,
    },
    Catch {
        front: bool,
    },
    Attack,
    JumpOff {
        light: Option<usize>,
        from: Transform,
    },
    Escape {
        light: Option<usize>,
    },
    Dig {
        light: Option<usize>,
    },
    Death,
}
#[derive(Component)]
pub(super) struct Denizen {
    phase: Phase,
    age: f32,
    health: u32,
    home: Vec3,
    sound: Option<Entity>,
    wait: f32,
    goal: Vec3,
    scratch: f32,
    loss: u8,
}
impl Denizen {
    fn change(&mut self, phase: Phase) {
        self.phase = phase;
        self.age = 0.;
        self.wait = 0.;
    }
    fn attacking(&self) -> bool {
        matches!(
            self.phase,
            Phase::Leap { .. } | Phase::Fly { .. } | Phase::Catch { .. } | Phase::Attack
        )
    }
    fn silence(&mut self, commands: &mut Commands) {
        if let Some(sound) = self.sound.take() {
            audio::fade_out(commands, sound, 0.1);
        }
    }
    fn kill(
        &mut self,
        commands: &mut Commands,
        body: &Transform,
        entity: Entity,
        owner: Entity,
        fog: &mut Fog,
    ) {
        if matches!(self.phase, Phase::Death) {
            return;
        }
        self.silence(commands);
        if matches!(self.phase, Phase::Attack) {
            commands.entity(owner).remove::<DenizenAttack>();
        }
        if let Phase::Dig { light: Some(index) } = self.phase {
            commands.queue(move |world: &mut World| cancel_portal(world, index, entity));
        }
        self.change(Phase::Death);
        commands
            .entity(entity)
            .insert((ColliderDisabled, Visibility::Inherited));
        sound(commands, "zmb_vocals_screecher_death", body.translation);
        fog.kills += 1;
    }
}
fn cancel_portal(world: &mut World, index: usize, digger: Entity) {
    let mut q = world.query::<&mut Lamp>();
    let Some(mut lamp) = q.iter_mut(world).find(|lamp| lamp.index == index) else {
        return;
    };
    let Some(portal) = lamp.portal.take_if(|p| !p.active && p.digger == digger) else {
        return;
    };
    world.commands().entity(portal.hole).try_despawn();
    native_fx::stop(&mut world.commands(), portal.smoke);
}

pub(super) fn ground(spatial: &SpatialQuery, point: Vec3, owner: Entity) -> Vec3 {
    let from = point + Vec3::Y * 36. * INCH;
    spatial
        .cast_ray(
            from,
            Dir3::NEG_Y,
            120. * INCH,
            true,
            &crate::environment::solids([owner]),
        )
        .map_or(point, |hit| from - Vec3::Y * hit.distance)
}
pub(super) fn clear(spatial: &SpatialQuery, from: Vec3, to: Vec3, owner: Entity) -> bool {
    let delta = to - from;
    let Ok(direction) = Dir3::new(delta) else {
        return true;
    };
    spatial
        .cast_ray(
            from,
            direction,
            delta.length(),
            true,
            &crate::environment::actor_solids([owner]),
        )
        .is_none()
}

fn spawn(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut fog: Query<&mut Fog>,
    access: Res<ZoneAccess>,
    players: Query<(&Player, &Transform, &Vitality)>,
    lamps: Query<&Lamp>,
    on: Res<OnBus>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    session: Res<Session>,
    denizens: Query<&Denizen>,
) {
    let (Ok(mut fog), Ok((player, pose, life))) = (fog.single_mut(), players.single()) else {
        return;
    };
    let point = pose.translation - Vec3::Y * player.height * 0.5;
    let dt = time.delta_secs();
    let outside = !on.0
        && (access.occupied.is_empty()
            || access
                .occupied
                .iter()
                .any(|z| z.0.starts_with("zone.trans_") || z.0.starts_with("zone.amb_")))
        && !in_any(&fog.safe, pose.translation)
        && !lamps.iter().any(|l| l.powered && l.near(point));
    if !outside || life.state() != LifeState::Standing {
        fog.outside = false;
        fog.delay = 5.;
        return;
    }
    if !fog.outside {
        let mut points: Vec<_> = fog.spawns.iter().copied().collect();
        points.sort_unstable_by(|a, b| {
            a.distance_squared(point)
                .total_cmp(&b.distance_squared(point))
        });
        if let Some(&p) = points.get(2).or_else(|| points.last()) {
            sound(&mut commands, "zmb_vocals_screecher_spawn", p);
        }
        fog.outside = true;
    }
    fog.delay -= dt;
    fog.next -= dt;
    if fog.delay > 0. && !fog.immediate.contains(pose.translation) {
        return;
    }
    if fog.next > 0. || denizens.iter().len() >= 2 || denizens.iter().any(Denizen::attacking) {
        return;
    }
    let Some((index, &near)) = fog
        .spawns
        .iter()
        .enumerate()
        .filter(|(i, _)| !fog.last.contains(i))
        .min_by(|(_, a), (_, b)| {
            a.distance_squared(point)
                .total_cmp(&b.distance_squared(point))
        })
    else {
        return;
    };
    if near.distance_squared(point) > (2000. * INCH).powi(2) {
        fog.next = 0.5;
        return;
    }
    fog.delay = 0.;
    fog.next = game.rounds.spawn_delay(session.round) + 0.1;
    fog.last = [index, fog.last[0]];
    let facing = point - near;
    let start = Transform::from_translation(near)
        .with_rotation(Quat::from_rotation_y((-facing.z).atan2(facing.x)));
    spawn_denizen(
        &mut commands,
        &game,
        &server,
        start,
        game.rounds.health(session.round),
        point,
    );
}

pub(crate) fn spawn_denizen(
    commands: &mut Commands,
    game: &GameDefinition,
    server: &AssetServer,
    start: Transform,
    health: u32,
    goal: Vec3,
) -> Entity {
    let near = start.translation;
    let id = prop(commands, game, server, "c_zom_screecher_fb", start);
    let shape = Collider::compound(vec![(
        Vec3::Y * 12. * INCH,
        Quat::IDENTITY,
        Collider::capsule(12. * INCH, 6. * INCH),
    )]);
    commands.entity(id).insert((
        ScriptAnimation::default(),
        shootable(shape, EnvironmentOwner::Enemy),
        blast_target(),
        Denizen {
            phase: Phase::Rise,
            age: 0.,
            home: near,
            health,
            sound: None,
            scratch: 0.5,
            loss: 0,
            wait: 0.,
            goal,
        },
    ));
    for effect in [
        "maps/zombie/fx_zmb_screech_hand_dirt_burst",
        "maps/zombie/fx_zmb_screech_body_dirt_billowing",
    ] {
        native_fx::emit(commands, effect, start);
    }
    sound(commands, "zmb_screecher_emerge", near);
    sound(commands, "zmb_vocals_screecher_spawn", near);
    id
}

fn detach(
    event: On<Despawn<Denizen>>,
    mut commands: Commands,
    actors: Query<&Denizen>,
    players: Query<Entity, With<DenizenAttack>>,
) {
    if let Ok(actor) = actors.get(event.entity) {
        if let Phase::Dig { light: Some(index) } = actor.phase {
            let digger = event.entity;
            commands.queue(move |world: &mut World| cancel_portal(world, index, digger));
        }
        if let Some(sound) = actor.sound {
            commands.entity(sound).try_despawn();
        }
        if matches!(actor.phase, Phase::Attack)
            && let Ok(owner) = players.single()
        {
            commands.entity(owner).try_remove::<DenizenAttack>();
        }
    }
}

#[test]
fn removing_a_denizen_cancels_only_its_unfinished_lamp_portal() {
    for active in [false, true] {
        let mut world = World::new();
        world.add_observer(detach);
        let [digger, other]: [Entity; 2] = std::array::from_fn(|_| {
            world
                .spawn(Denizen {
                    phase: Phase::Dig { light: Some(0) },
                    age: 0.,
                    health: 1,
                    home: Vec3::ZERO,
                    sound: None,
                    wait: 0.,
                    goal: Vec3::ZERO,
                    scratch: 0.,
                    loss: 0,
                })
                .id()
        });
        let hole = world.spawn_empty().id();
        let lamp = world
            .spawn(Lamp {
                index: 0,
                origin: Vec3::ZERO,
                radius: 1.,
                powered: true,
                lost_power: false,
                effect: None,
                sound: None,
                portal: Some(Portal {
                    digger,
                    hole,
                    smoke: Entity::PLACEHOLDER,
                    age: 0.,
                    active,
                    sound: None,
                    floor: Vec3::ZERO,
                }),
            })
            .id();

        world.despawn(other);
        world.flush();
        assert!(world.get::<Lamp>(lamp).unwrap().portal.is_some());
        world.despawn(digger);
        world.flush();
        assert_eq!(world.get::<Lamp>(lamp).unwrap().portal.is_some(), active);
        assert_eq!(world.get_entity(hole).is_ok(), active);
    }
}

fn restrict(mut input: ResMut<GameInput>, players: Query<(), (With<Player>, With<DenizenAttack>)>) {
    if players.is_empty() {
        return;
    }
    input.prone = false;
    input.use_held = false;
    input.grenade_held = false;
    input.tactical_held = false;
    input.buildable = false;
    input.mine_held = false;
    input.ads = false;
    input.fire = false;
    input.fire_held = false;
    input.reload = false;
    input.cycle_weapon = false;
    input.weapon_slot = None;
}

fn denizens(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut fog: Query<&mut Fog>,
    mut lamps: Query<&mut Lamp>,
    players: Query<(Entity, &Player, &Transform, &Vitality), Without<Denizen>>,
    mut actors: Query<(
        Entity,
        &mut Denizen,
        &mut Transform,
        &mut ScriptAnimation,
        &mut Visibility,
        Has<crate::cheats::SandboxSpawn>,
    )>,
    buses: Query<&Transform, (With<bus::Bus>, Without<Denizen>)>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    access: Res<ZoneAccess>,
    mut navigation: ResMut<Navigation>,
    spatial: SpatialQuery,
    mut session: ResMut<Session>,
    mut queue: ResMut<DamageQueue>,
    mut claw: Query<&mut DenizenAttack>,
    on: Res<OnBus>,
) {
    let (Ok(mut fog), Ok((owner, player, body, health))) = (fog.single_mut(), players.single())
    else {
        return;
    };
    let dt = time.delta_secs();
    let foot = body.translation - Vec3::Y * player.height * 0.5;
    let eye = player.eye(body);
    let light = lamps
        .iter()
        .find(|l| l.powered && l.near(foot))
        .map(|l| l.index);
    let protected = on.0
        || light.is_some()
        || health.state() != LifeState::Standing
        || buses
            .single()
            .is_ok_and(|b| b.translation.distance_squared(foot) < (250. * INCH).powi(2));
    let facing = Quat::from_rotation_y(player.yaw);
    let forward = facing * Quat::from_rotation_x(player.pitch) * Vec3::NEG_Z;
    let anchor = Transform::from_translation(foot)
        .with_rotation(facing * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
    let sheltered = in_any(&fog.safe, body.translation);
    let mut occupied = actors.iter().any(|(_, d, ..)| d.attacking());
    for (id, mut actor, mut pose, mut anim, mut visible, sandbox) in &mut actors {
        let safe = protected || !sandbox && sheltered;
        actor.age += dt;
        let point = pose.translation;
        let age = actor.age;
        let distance = point.xz().distance(foot.xz());
        let separation = point.distance_squared(foot);
        if !actor.attacking()
            && (separation >= (2000. * INCH).powi(2)
                || (separation >= (1000. * INCH).powi(2)
                    && forward.dot((point - eye).normalize_or_zero()) < 0.9))
        {
            actor.silence(&mut commands);
            commands.entity(id).despawn();
            continue;
        }
        match actor.phase {
            Phase::Rise => {
                anim.play("ai_zombie_screecher_traverse_ground_v1", false);
                if age >= fog.track(&game, "traverse_ground_v1").seconds {
                    native_fx::emit(
                        &mut commands,
                        "maps/zombie/fx_zmb_screech_body_dirt_falling",
                        *pose,
                    );
                    actor.change(Phase::Run);
                }
            }
            Phase::Run | Phase::Escape { .. } => {
                let escaping = if let Phase::Escape { light } = actor.phase {
                    Some(light)
                } else {
                    None
                };
                let goal = if let Some(target) = escaping {
                    lamps
                        .iter()
                        .find(|l| Some(l.index) == target)
                        .map_or(actor.home, |l| l.origin)
                } else {
                    foot
                };
                if escaping.is_none() {
                    if age >= 0.5 && actor.sound.is_none() {
                        actor.sound = Some(audio::emit_loop(
                            &mut commands,
                            "zmb_vocals_screecher_breath",
                            SoundSource::attached(id),
                        ));
                    }
                    if safe || !sandbox && !fog.outside || occupied {
                        if safe && !occupied {
                            fog.vox(&mut commands, &mut session, owner, "flee");
                        }
                        actor.change(Phase::Escape { light: None });
                        continue;
                    }
                    if distance < 240. * INCH
                        && clear(&spatial, point + Vec3::Y * 18. * INCH, eye, owner)
                    {
                        let delta = foot - point;
                        pose.rotation = Quat::from_rotation_y((-delta.z).atan2(delta.x));
                        actor.silence(&mut commands);
                        actor.change(Phase::Leap { from: *pose });
                        occupied = true;
                        sound(&mut commands, "zmb_vocals_screecher_jump", point);
                        continue;
                    }
                } else if goal.xz().distance(point.xz()) < 12. * INCH || age > 6. {
                    let target = escaping
                        .flatten()
                        .filter(|_| point.xz().distance(goal.xz()) < 20. * INCH);
                    actor.silence(&mut commands);
                    actor.change(Phase::Dig { light: target });
                    sound(&mut commands, "zmb_screecher_bury", point);
                    if target.is_none() {
                        native_fx::emit(
                            &mut commands,
                            "maps/zombie/fx_zmb_screech_body_dirt_billowing",
                            *pose,
                        );
                    }
                    if let Some(mut lamp) = lamps.iter_mut().find(|l| Some(l.index) == target) {
                        let floor = ground(&spatial, lamp.origin, owner);
                        pose.translation = floor;
                        start_portal(&mut commands, &game, &server, &mut lamp, floor, id);
                    }
                    continue;
                }
                actor.wait -= dt;
                if actor.wait <= 0. {
                    actor.wait = 0.1;
                    let up = Vec3::Y * 15. * INCH;
                    actor.goal = if clear(&spatial, point + up, goal + up, owner) {
                        goal
                    } else {
                        navigation.walk_destination(point, goal, Some(actor.goal), &access)
                    };
                }
                let delta = (actor.goal - point).with_y(0.);
                let dir = delta.normalize_or_zero();
                let run = fog.track(&game, "run").root_motion.as_ref().unwrap();
                let speed = run.loop_displacement(age - dt, age)[0].max(0.);
                let next = point + dir * delta.length().min(speed);
                pose.translation = ground(&spatial, next, owner);
                if dir != Vec3::ZERO {
                    pose.rotation = Quat::from_rotation_y((-dir.z).atan2(dir.x));
                }
                anim.play(
                    match id.to_bits() % 4 {
                        0 => "ai_zombie_screecher_run_bounce",
                        1 => "ai_zombie_screecher_run_hop",
                        2 => "ai_zombie_screecher_run_zigzag",
                        _ => "ai_zombie_screecher_run",
                    },
                    true,
                );
            }
            Phase::Leap { from } => {
                anim.play("ai_zombie_screecher_jump_up", false);
                let jump = fog.track(&game, "jump_up");
                *pose = sample(from, jump, age.min(jump.seconds));
                if age >= jump.seconds {
                    actor.change(Phase::Fly { step: 0. });
                }
            }
            Phase::Fly { step } => {
                // The script commits to one tenth of a second of motion, then
                // re-evaluates which end of the player is closer.
                if actor.wait <= f32::EPSILON {
                    let land = |front| sample(anchor, fog.track(&game, landing(front)), 0.);
                    let back = land(false);
                    let ahead = land(true);
                    let front = point.distance_squared(ahead.translation)
                        < point.distance_squared(back.translation);
                    let landing = if front { ahead } else { back };
                    let delta = landing.translation - point;
                    let distance = delta.length();
                    let step = if step > 0. {
                        step
                    } else {
                        distance / 0.5 * 0.1
                    };
                    if age >= 2.5 || distance < step || distance <= f32::EPSILON {
                        *pose = landing;
                        *visible = Visibility::Hidden;
                        actor.change(Phase::Catch { front });
                        continue;
                    }
                    actor.phase = Phase::Fly { step };
                    actor.wait = 0.1;
                    actor.goal = point + delta * (step / distance);
                    pose.rotation = Quat::from_rotation_arc(Vec3::X, delta / distance);
                }
                pose.translation = point.lerp(actor.goal, (dt / actor.wait).min(1.));
                actor.wait -= dt;
            }
            Phase::Catch { front } => {
                let track = fog.track(&game, landing(front));
                let duration = track.seconds;
                anim.play(track.id.0.rsplit('.').next().unwrap(), false);
                *pose = sample(anchor, track, age.min(duration));
                if age >= duration {
                    actor.change(Phase::Attack);
                    commands.entity(id).insert(ColliderDisabled);
                    commands.entity(owner).insert(DenizenAttack {
                        struck: false,
                        scratch: 0,
                        flash: 0.,
                        progress: 0,
                    });
                    if fog.latched == 0 {
                        fog.hint = 3.;
                        commands.entity(owner).insert(DenizenHint(1.));
                    }
                    fog.latched += 1;
                    audio::emit(
                        &mut commands,
                        "zmb_screecher_impact",
                        SoundSource::attached(owner),
                    );
                    actor.sound = Some(audio::emit_loop(
                        &mut commands,
                        "zmb_screecher_arm_loop",
                        SoundSource::attached(owner),
                    ));
                }
            }
            Phase::Attack => {
                pose.translation = eye;
                anim.play("ai_zombie_screecher_headpull", true);
                actor.scratch -= dt;
                // Solo's first scratch grants a single near miss.
                let near_miss = !fog.near_miss && actor.loss > 0 && age >= 0.6;
                if !safe
                    && !near_miss
                    && let Ok(mut mark) = claw.get_mut(owner)
                {
                    mark.flash = (mark.flash - dt).max(0.);
                    if actor.scratch <= 0. {
                        actor.loss += 5;
                        fog.vox(&mut commands, &mut session, owner, "attack");
                        actor.scratch = motion::wait(1. + (session.random() % 500) as f32 / 1000.);
                        mark.scratch = (session.random() % 3) as u8;
                        mark.flash = 0.25;
                        Rumble::explosion(
                            &mut commands,
                            body.translation,
                            [
                                0.4 + 0.1 * session.random() as f32 / u32::MAX as f32,
                                0.25,
                                250. * INCH,
                            ],
                        );
                        audio::emit(
                            &mut commands,
                            "zmb_vocals_screecher_attack",
                            SoundSource::attached(owner),
                        );
                        audio::emit(
                            &mut commands,
                            "zmb_screecher_scratch",
                            SoundSource::attached(owner),
                        );
                        if actor.loss >= 15 {
                            impact(
                                &mut queue,
                                owner,
                                owner,
                                eye,
                                ImpactSource::Environment("denizen".into()),
                                DamageCategory::Melee,
                                health.current().unwrap_or(100),
                            );
                            fog.losses += 1;
                        }
                    }
                }
                if safe || near_miss || actor.loss >= 15 {
                    fog.near_miss |= near_miss;
                    fog.vox(&mut commands, &mut session, owner, "off");
                    commands.entity(owner).remove::<DenizenAttack>();
                    commands.entity(id).remove::<ColliderDisabled>();
                    actor.silence(&mut commands);
                    actor.change(Phase::JumpOff {
                        light,
                        from: Transform::from_translation(eye).with_rotation(anchor.rotation),
                    });
                }
            }
            Phase::JumpOff { light, from } => {
                anim.play("ai_zombie_screecher_headpull_success", false);
                let t = (age / 0.6).min(1.);
                let clip = fog.track(&game, "headpull_success");
                *pose = sample(from, clip, age.min(0.6));
                let end = sample(from, clip, 0.6).translation;
                let floor = ground(&spatial, end, owner);
                pose.translation.y += (floor.y - end.y) * t * t;
                if t >= 0.35 {
                    *visible = Visibility::Inherited
                }
                if t >= 1. {
                    actor.change(Phase::Escape { light });
                }
            }
            Phase::Dig { .. } => {
                anim.play("ai_zombie_screecher_burrow_into_ground", false);
                if age >= fog.track(&game, "burrow_into_ground").seconds {
                    commands.entity(id).despawn();
                }
            }
            Phase::Death => {
                anim.play("ai_zombie_screecher_death_v1", false);
                if age >= fog.track(&game, "death_v1").seconds {
                    native_fx::emit(&mut commands, "maps/zombie/fx_zmb_screech_death_ash", *pose);
                    commands.entity(id).despawn();
                }
            }
        }
    }
}

fn score(
    mut commands: Commands,
    mut hits: MessageReader<EnvironmentalHit>,
    mut actors: Query<(Entity, &mut Denizen, &Transform)>,
    mut fog: Query<&mut Fog>,
    mut players: Query<(Entity, &WeaponInventory, Option<&mut DenizenAttack>), With<Player>>,
    effects: Res<PowerupEffects>,
    game: Res<GameDefinition>,
    mut emp: MessageReader<EmpPulse>,
    mut session: ResMut<Session>,
) {
    let (Ok(mut fog), Ok((owner, inventory, mut claw))) = (fog.single_mut(), players.single_mut())
    else {
        return;
    };
    for event in hits.read() {
        let Ok((id, mut d, pose)) = actors.get_mut(event.target) else {
            continue;
        };
        if matches!(d.phase, Phase::Attack | Phase::Death) {
            continue;
        }
        d.health = d.health.saturating_sub(event.amount);
        if d.health == 0 || effects.insta_kill > 0. {
            d.kill(&mut commands, pose, id, owner, &mut fog);
        } else {
            sound(&mut commands, "zmb_vocals_screecher_pain", pose.translation);
        }
    }
    for pulse in emp.read() {
        for (id, mut d, pose) in &mut actors {
            if pose.translation.distance_squared(pulse.center) < (600. * INCH).powi(2) {
                d.kill(&mut commands, pose, id, owner, &mut fog);
            }
        }
    }
    let Some(ref mut mark) = claw else { return };
    if !std::mem::take(&mut mark.struck) {
        return;
    }
    for (id, mut d, pose) in &mut actors {
        if !matches!(d.phase, Phase::Attack) {
            continue;
        }
        let points = match inventory
            .melee_definition(&game.content.weapons)
            .map(|w| w.id.0.as_str())
        {
            Some("weapon.tazer_knuckles_zm") => 15,
            Some("weapon.bowie_knife_zm") => 10,
            _ => 6,
        };
        let previous = d.loss;
        d.loss = previous.saturating_sub(points);
        if d.loss == 0 {
            mark.progress += points + if previous > 0 { points - previous } else { 0 };
        }
        sound(&mut commands, "zmb_vocals_screecher_pain", pose.translation);
        if mark.progress >= 30 || effects.insta_kill > 0. {
            fog.escaped += 1;
            fog.vox(&mut commands, &mut session, owner, "kill");
            d.kill(&mut commands, pose, id, owner, &mut fog);
        } else {
            fog.vox(&mut commands, &mut session, owner, "cut");
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    use serde_json::json;
    if let Ok(fog) = world.query::<&Fog>().single(world) {
        result["fog"] = json!({"in_fog":fog.outside,"kills":fog.kills,"latched":fog.latched,
            "escaped":fog.escaped,"losses":fog.losses,"portals_created":fog.created,"teleports":fog.portals,
            "near_miss":fog.near_miss,"hint":fog.hint,"spawn_count":fog.spawns.len()});
    }
    if let Ok(mark) = world.query::<&DenizenAttack>().single(world) {
        result["fog"]["attachment"] =
            json!({"player_score":mark.progress,"scratch":mark.scratch,"flash":mark.flash});
    }
    result["lamps"]=json!(world.query::<&Lamp>().iter(world).map(|l|json!({
        "name":l.name(),"point":l.origin.to_array(),"radius":l.radius,"powered":l.powered,"exploder":l.effect,
        "portal":l.portal.as_ref().is_some_and(|p|p.active),
    })).collect::<Vec<_>>());
    result["denizens"]=json!(world.query::<(&Denizen,&Transform)>().iter(world).map(|(d,t)|json!({
        "phase":format!("{:?}",d.phase),"position":t.translation.to_array(),"health":d.health,"score":d.loss
    })).collect::<Vec<_>>());
}
