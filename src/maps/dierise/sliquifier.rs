use super::*;
use crate::{
    achievements::{Achievements, earn},
    combat_effects::Wounds,
    damage::{DamageQueue, EnemyDeath, Impact, ImpactSource},
    environment::TerrainMotion,
    gameplay::Zombie,
    life::{LifeState, Vitality},
    movement::platforms::MovingPlatform,
    native_fx::sliquifier as fx,
    origins::{DamageCategory, WeaponId},
    projectiles::ProjectileImpact,
    weapons::HitRegion,
};
use avian3d::prelude::{Sensor, SpatialQuery};
use std::collections::HashMap;

mod pools;
pub(crate) use pools::{GooPool, POOL_LIMIT};
use pools::{Pools, Spot};

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Goo>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                (crate::session::reset::<Goo>, fx::bind).in_set(SessionSetup::Prepare),
            )
            .add_systems(
                FixedUpdate,
                (
                    slick
                        .before(crate::player::move_player)
                        .in_set(GameStep::Movement),
                    (impact, propagate)
                        .chain()
                        .after(GameStep::Combat)
                        .before(GameStep::Damage),
                    burst.after(GameStep::Rewards).before(GameStep::Zombies),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[derive(Resource, Default)]
pub(crate) struct Goo {
    spots: Pools,
    bursts: Vec<Burst>,
    marked: Vec<Marked>,
    active_shots: HashMap<u32, u32>,
    kills: u32,
    chained: u32,
    pub(super) best_shot: u32,
}
type Floors<'w, 's> =
    Query<'w, 's, Has<MovingPlatform>, (Without<Player>, Without<Zombie>, Without<Sensor>)>;
#[derive(Clone, Copy)]
struct Chain {
    owner: Entity,
    shot: u32,
    depth: u8,
}
struct Burst {
    chain: Chain,
    point: Vec3,
    delay: f32,
}
struct Marked {
    target: Entity,
    sizzle: Entity,
    chain: Chain,
    time: f32,
}

const GOO: &str = "weapon.slip_goo_zm";

impl Goo {
    pub(crate) fn pools(&self) -> impl ExactSizeIterator<Item = GooPool> + '_ {
        self.spots.active()
    }

    fn record_kill(&mut self, hit: &Impact, point: Vec3) -> Option<u32> {
        let chain = if slip(hit.source.id()) {
            // Each bolt has one direct victim. Even a marked zombie starts
            // a new chain when killed by a different bolt before detonation.
            Chain {
                owner: hit.attacker,
                shot: self.kills,
                depth: 0,
            }
        } else if hit.source.id() == GOO {
            let index = self.marked.iter().position(|m| {
                m.target == hit.target && m.chain.owner == hit.attacker && m.time < 0.
            })?;
            self.chained += 1;
            self.marked.remove(index).chain
        } else {
            return None;
        };
        self.kills += 1;
        let kills = self.active_shots.entry(chain.shot).or_default();
        *kills += 1;
        self.best_shot = self.best_shot.max(*kills);
        self.bursts.push(Burst {
            chain,
            point,
            delay: 0.1,
        });
        Some(*kills)
    }
}

pub(super) fn slip(weapon: &str) -> bool {
    matches!(
        weapon,
        "weapon.slipgun_zm"
            | "weapon.slipgun_upgraded_zm"
            | "weapon.slip_bolt_zm"
            | "weapon.slip_bolt_upgraded_zm"
    )
}

fn impact(
    game: Res<GameDefinition>,
    mut commands: Commands,
    mut goo: ResMut<Goo>,
    mut damage: ResMut<DamageQueue>,
    mut hits: MessageReader<ProjectileImpact>,
    players: Query<(&Transform, &Player)>,
    spatial: SpatialQuery,
    floors: Floors,
) {
    let mut amount = None;
    for hit in &mut damage.0 {
        if slip(hit.source.id()) {
            hit.amount = *amount.get_or_insert_with(|| game.rounds.health(100));
            if let Some(point) = hit.point {
                sound(&mut commands, "wpn_slipgun_zombie_impact", point);
            }
        }
    }
    for hit in hits.read().filter(|hit| slip(&hit.weapon.0)) {
        let Ok((pose, player)) = players.get(hit.owner) else {
            continue;
        };
        // The swept bolt's centre is already just above an upward face.
        // Casting straight down keeps even the initial core on the splash.
        // Back away from walls before tracing to the supporting floor.
        let start = if hit.normal.y >= game.tuning.physics.ground_normal_min
            && hit
                .target
                .is_none_or(|(_, region)| region == HitRegion::None)
        {
            hit.point
        } else {
            hit.point + (player.eye(pose) - hit.point).normalize_or_zero() * 6. * INCH
        };
        let life = if hit.weapon.0.contains("_upgraded") {
            36.
        } else {
            24.
        };
        if let Some(spot) = Spot::on_floor(start, life, &spatial, &floors) {
            goo.spots.push(spot);
        }
    }
}

fn burst(
    mut events: MessageReader<EnemyDeath>,
    mut bodies: Query<(&Transform, Option<&mut Wounds>)>,
    mut commands: Commands,
    mut goo: ResMut<Goo>,
    mut awards: ResMut<Achievements>,
) {
    for event in events.read() {
        let hit = &event.0.impact;
        let Ok((pose, wounds)) = bodies.get_mut(hit.target) else {
            continue;
        };
        let point = pose.translation;
        let Some(kills) = goo.record_kill(hit, point) else {
            continue;
        };
        if kills == 5 {
            earn(
                &mut awards,
                "ZM_DLC1_SLIPPERY_WHEN_UNDEAD",
                "Slippery When Undead",
            );
        }
        if let Some(mut wounds) = wounds {
            wounds.disintegrate();
        }
        sound(&mut commands, "wpn_slipgun_zombie_explode", point);
        fx::burst(&mut commands, point);
    }
}

fn propagate(
    mut commands: Commands,
    mut goo: ResMut<Goo>,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    game: Res<GameDefinition>,
    spatial: SpatialQuery,
    floors: Floors,
    actors: Query<(Entity, &Transform, &Vitality), With<Zombie>>,
    children: Query<&Children>,
    rigs: Query<&crate::enemies::ActorRig>,
    mut damage: ResMut<DamageQueue>,
) {
    if goo.bursts.is_empty() && goo.marked.is_empty() {
        return;
    }
    let dt = time.delta_secs();
    let Goo {
        bursts,
        marked,
        spots,
        active_shots,
        ..
    } = &mut *goo;
    marked.retain_mut(|m| {
        let Ok((_, pose, vitality)) = actors.get(m.target) else {
            crate::native_fx::stop(&mut commands, m.sizzle);
            return false;
        };
        if vitality.state() != LifeState::ActorAlive || m.time < 0. {
            crate::native_fx::stop(&mut commands, m.sizzle);
            return false;
        }
        m.time -= dt;
        if m.time <= 0. {
            crate::native_fx::stop(&mut commands, m.sizzle);
            m.time = -1.;
            damage.0.push(Impact {
                attacker: m.chain.owner,
                target: m.target,
                point: Some(pose.translation),
                category: DamageCategory::Explosive,
                source: ImpactSource::Status(WeaponId(GOO.into())),
                amount: game.rounds.health(100),
                region: HitRegion::None,
            });
            if spots.len() < 8
                && session.one_in(6)
                && let Some(spot) =
                    Spot::on_floor(pose.translation + Vec3::Y, 24., &spatial, &floors)
                && !spots.touches(spot.origin)
            {
                spots.push(spot);
            }
        }
        true
    });
    bursts.retain_mut(|b| {
        b.delay -= dt;
        if b.delay > 0. {
            return true;
        }
        if b.chain.depth >= 16 {
            return false;
        }
        let mut nearest: Vec<_> = actors
            .iter()
            .filter_map(|(e, t, h)| {
                let delta = t.translation - b.point;
                (h.state() == LifeState::ActorAlive
                    && delta.length_squared() < (120. * INCH).powi(2)
                    && !marked.iter().any(|m| m.target == e))
                .then_some((e, delta))
            })
            .collect();
        nearest.sort_by(|a, b| {
            a.1.length_squared()
                .total_cmp(&b.1.length_squared())
                .then(a.0.cmp(&b.0))
        });
        let mut wait = 0.;
        for (entity, d) in nearest {
            if let Ok(dir) = Dir3::new(d)
                && spatial
                    .cast_ray(
                        b.point + Vec3::Y * 50. * INCH,
                        dir,
                        d.length(),
                        false,
                        &crate::environment::solids([b.chain.owner, entity]),
                    )
                    .is_some()
            {
                continue;
            }
            wait += motion::wait(0.75 + 0.75 * session.fraction());
            let joint = children.get(entity).ok().and_then(|children| {
                children.iter().find_map(|child| {
                    let rig = rigs.get(child).ok()?;
                    rig.socket(entity, "j_spinelower")
                        .or_else(|| rig.socket(entity, "j_spineupper"))
                })
            });
            marked.push(Marked {
                target: entity,
                sizzle: fx::sizzle(&mut commands, entity, joint),
                chain: Chain {
                    depth: b.chain.depth + 1,
                    ..b.chain
                },
                time: wait,
            });
        }
        false
    });
    active_shots.retain(|&shot, _| {
        bursts.iter().any(|b| b.chain.shot == shot) || marked.iter().any(|m| m.chain.shot == shot)
    });
}

impl Spot {
    fn on_floor(start: Vec3, life: f32, spatial: &SpatialQuery, floors: &Floors) -> Option<Self> {
        let hit = spatial.cast_ray_predicate(
            start,
            Dir3::NEG_Y,
            120. * INCH,
            true,
            &crate::environment::solids([]),
            &|entity| floors.contains(entity),
        )?;
        // A world-space pool cannot follow a lift or cling underneath it.
        if floors.get(hit.entity).ok()? || hit.normal.y <= 0. {
            return None;
        }
        Some(Self::new(start - Vec3::Y * hit.distance, hit.normal, life))
    }
}

#[derive(Component)]
struct Sliding;

fn slick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut goo: ResMut<Goo>,
    game: Res<GameDefinition>,
    mut players: Query<(&Transform, &Player, &mut TerrainMotion)>,
    mut zombies: Query<
        (Entity, &Transform, &mut Zombie, &Vitality, Has<Sliding>),
        (
            With<crate::hit_regions::SkeletalReady>,
            Without<crate::cheats::physics::LivingRagdoll>,
        ),
    >,
) {
    goo.spots.advance(time.delta_secs());
    for (pose, player, mut terrain) in &mut players {
        let feet = pose.translation - Vec3::Y * player.height * 0.5;
        let on_goo = goo.spots.touches(feet);
        if terrain.goo_contact != on_goo {
            terrain.goo_contact = on_goo;
            if on_goo && player.grounded {
                sound(&mut commands, "fly_zmb_goo_step", feet);
            }
        }
    }
    for (e, pose, mut z, life, sliding) in &mut zombies {
        if life.state() != LifeState::ActorAlive || (!sliding && goo.pools().len() == 0) {
            continue;
        }
        let Some(enemy) = game.content.enemy(&z.definition) else {
            continue;
        };
        let feet = pose.translation - crate::enemies::body_center(enemy, z.crawler());
        let on = goo.spots.touches(feet);
        if sliding {
            if !on && z.stunned <= 0. {
                commands.entity(e).remove::<Sliding>();
            }
        } else if on && z.slip_on_goo(&game, enemy) {
            let cue = if z.crawler() || enemy.family == "leaper" {
                "fly_zmb_goo_slide_crawl"
            } else {
                "fly_zmb_goo_step"
            };
            sound(&mut commands, cue, feet);
            commands.entity(e).insert(Sliding);
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    if let Some(goo) = world.get_resource::<Goo>() {
        result["sliquifier"] = serde_json::json!({"pools":goo.spots.centers().collect::<Vec<_>>(),
            "wet":goo.pools().map(|p|serde_json::json!({
                "origin":p.origin.to_array(),"normal":p.normal.to_array(),
                "radius":p.radius,"age":p.age,"remaining":p.remaining
            })).collect::<Vec<_>>(),
            "kills":goo.kills,"chained":goo.chained,"marked":goo.marked.len(),
            "best_shot":goo.best_shot,"pending_bursts":goo.bursts.len()});
        result["sliquifier"]["flight"] = fx::flight(world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn bolt(attacker: Entity, target: Entity) -> Impact {
        Impact {
            attacker,
            target,
            point: None,
            category: DamageCategory::Explosive,
            source: ImpactSource::Projectile(WeaponId("weapon.slipgun_zm".into())),
            amount: 100,
            region: HitRegion::None,
        }
    }

    #[test]
    fn overlapping_sliquifier_shots_count_only_their_own_victims() {
        use crate::{damage::DamageReceipt, origins::ContentId, rounds::Gait};
        let mut app = App::new();
        app.init_resource::<Goo>()
            .init_resource::<Time<Fixed>>()
            .init_resource::<Session>()
            .init_resource::<DamageQueue>()
            .init_resource::<Achievements>()
            .init_resource::<avian3d::collider_tree::ColliderTrees>()
            .insert_resource(crate::test_support::GAME.clone())
            .add_message::<EnemyDeath>()
            .add_systems(Update, burst);
        let owner = app.world_mut().spawn_empty().id();
        let [first, second] = [0., 12.].map(|x| {
            app.world_mut()
                .spawn((Transform::from_xyz(x, 0., 0.), Wounds::default()))
                .id()
        });
        for x in [1., 1.5, 2., 2.5, 13., 14.] {
            let point = Vec3::X * x;
            app.world_mut().spawn((
                Transform::from_translation(point),
                Visibility::Inherited,
                Zombie::new(point, ContentId("enemy.zombie".into()), Gait::Walk),
                Vitality::ordinary_actor(100, 100).unwrap(),
                Wounds::default(),
            ));
        }
        let kill = |app: &mut App, impact: Impact| {
            let target = impact.target;
            app.world_mut().entity_mut(target).remove::<Vitality>();
            app.world_mut().write_message(EnemyDeath(DamageReceipt {
                base_amount: impact.amount,
                impact,
                lethal: true,
                points: 0,
                aimed_bullet: false,
                insta_kill: false,
            }));
            app.update();
            assert!(app.world().get::<Wounds>(target).unwrap().disintegrated);
        };
        let advance = |app: &mut App, seconds| {
            let world = app.world_mut();
            world
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(seconds));
            world.run_system_once(propagate).unwrap();
        };
        kill(&mut app, bolt(owner, first));
        advance(&mut app, 0.11);
        assert_eq!(app.world().resource::<Goo>().marked.len(), 4);
        kill(&mut app, bolt(owner, second));
        advance(&mut app, 0.11);
        assert_eq!(app.world().resource::<Goo>().marked.len(), 6);
        advance(&mut app, 10.);
        let mut hits = std::mem::take(&mut app.world_mut().resource_mut::<DamageQueue>().0);
        assert_eq!(hits.len(), 6);
        // Finish the smaller chain first, while all four older marks are pending.
        hits.sort_by(|a, b| b.point.unwrap().x.total_cmp(&a.point.unwrap().x));
        for (i, hit) in hits.into_iter().enumerate() {
            assert_eq!(hit.attacker, owner);
            kill(&mut app, hit);
            let earned = &app.world().resource::<Achievements>().earned;
            assert_eq!(earned.contains("ZM_DLC1_SLIPPERY_WHEN_UNDEAD"), i == 5);
        }
        advance(&mut app, 0.11);
        let goo = app.world().resource::<Goo>();
        assert_eq!((goo.kills, goo.chained, goo.best_shot), (8, 6, 5));
        assert!(goo.active_shots.is_empty());
        app.world_mut()
            .run_system_once(crate::session::reset::<Goo>)
            .unwrap();
        assert_eq!(app.world().resource::<Goo>().best_shot, 0);
    }

    #[test]
    fn a_fresh_bolt_does_not_inherit_an_older_mark() {
        let mut world = World::new();
        let [owner, other, first, target] = std::array::from_fn(|_| world.spawn_empty().id());
        let mut goo = Goo::default();
        assert_eq!(goo.record_kill(&bolt(owner, first), Vec3::ZERO), Some(1));
        let first = goo.bursts[0].chain;
        goo.marked.push(Marked {
            target,
            sizzle: Entity::PLACEHOLDER,
            chain: Chain { depth: 1, ..first },
            time: -1.,
        });
        let mut hit = bolt(other, target);
        hit.source = ImpactSource::Status(WeaponId(GOO.into()));
        assert_eq!(goo.record_kill(&hit, Vec3::ZERO), None);
        assert_eq!(goo.record_kill(&bolt(other, target), Vec3::ZERO), Some(1));
        let next = goo.bursts[1].chain;
        assert_eq!(next.owner, other);
        assert_ne!(first.shot, next.shot);
        assert_eq!((next.depth, goo.chained), (0, 0));
    }

    #[test]
    fn goo_pools_require_a_stationary_floor_within_range() {
        use avian3d::prelude::RigidBody;
        let mut app = crate::test_support::fixed_physics_app();
        for x in [0., 3.] {
            let mut floor = app.world_mut().spawn((
                RigidBody::Static,
                Collider::cuboid(2., 1., 2.),
                Transform::from_xyz(x, -0.5, 0.),
            ));
            if x > 0. {
                floor.insert(MovingPlatform);
            }
        }
        // A direct hit must reach the floor through both a trigger and its victim.
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(2., 0.1, 2.),
            Transform::from_xyz(0., 1.7, 0.),
            Sensor,
        ));
        app.world_mut().spawn((
            Zombie::new(
                Vec3::Y,
                crate::origins::ContentId("enemy.zombie".into()),
                crate::rounds::Gait::Run,
            ),
            Collider::cuboid(0.6, 1., 0.6),
            Transform::from_translation(Vec3::Y),
        ));
        app.update();
        app.update();
        app.world_mut()
            .run_system_once(|spatial: SpatialQuery, floors: Floors| {
                let pool = |x, y| Spot::on_floor(Vec3::new(x, y, 0.), 24., &spatial, &floors);
                let spot = pool(0., 2.).unwrap();
                assert!(spot.origin.abs_diff_eq(Vec3::ZERO, 1e-5));
                assert!(spot.normal.abs_diff_eq(Vec3::Y, 1e-5));
                assert!(pool(0., 4.).is_none());
                assert!(pool(3., 1.).is_none());
                assert!(pool(6., 1.).is_none());
            })
            .unwrap();
    }

    #[test]
    fn two_shooters_share_exact_floor_impacts_but_walls_still_back_off() {
        use avian3d::prelude::RigidBody;
        let mut app = crate::test_support::fixed_physics_app();
        app.init_resource::<Goo>()
            .init_resource::<DamageQueue>()
            .insert_resource(crate::test_support::GAME.clone())
            .add_message::<ProjectileImpact>();
        let world = app.world_mut();
        let [left, right] = [-3., 3.].map(|x| {
            world
                .spawn((
                    crate::test_support::standing_player(1.8, 1.6),
                    Transform::from_xyz(x, 0.9, 0.),
                ))
                .id()
        });
        let floor = world
            .spawn((
                RigidBody::Static,
                Collider::cuboid(9., 1., 4.),
                Transform::from_xyz(0., -0.5, 0.),
            ))
            .id();
        // A raised chip just to the side of the point must not steal a hit.
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(0.04, 0.08, 0.2),
            Transform::from_xyz(0.13, 0.04, 0.),
        ));
        let wall = world
            .spawn((
                RigidBody::Static,
                Collider::cuboid(0.2, 2., 1.),
                Transform::from_xyz(2.6, 1., 0.),
            ))
            .id();
        let ramp_normal = Vec3::new(-0.6, 0.8, 0.);
        let ramp = world
            .spawn((
                RigidBody::Static,
                Collider::cuboid(2., 0.5, 2.),
                Transform::from_translation(Vec3::X * 6. - ramp_normal * 0.25)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, ramp_normal)),
            ))
            .id();
        app.update();
        app.update();
        let world = app.world_mut();
        for (owner, weapon, target, point, normal) in [
            (left, "weapon.slipgun_zm", floor, Vec3::Y * INCH, Vec3::Y),
            (
                right,
                "weapon.slipgun_upgraded_zm",
                floor,
                Vec3::Y * INCH,
                Vec3::Y,
            ),
            (
                left,
                "weapon.slip_bolt_zm",
                wall,
                Vec3::new(2.5 - INCH, 1., 0.),
                Vec3::NEG_X,
            ),
            (
                right,
                "weapon.slip_bolt_upgraded_zm",
                ramp,
                Vec3::new(6., 0.04, 0.),
                ramp_normal,
            ),
        ] {
            world.write_message(ProjectileImpact {
                owner,
                weapon: WeaponId(weapon.into()),
                point,
                direction: Dir3::NEG_Y,
                normal,
                target: Some((target, HitRegion::None)),
            });
        }
        world.run_system_once(impact).unwrap();
        let wet = world.resource::<Goo>().pools().collect::<Vec<_>>();
        assert_eq!(wet.len(), 3);
        assert!(wet[0].origin.abs_diff_eq(Vec3::ZERO, 1e-5));
        assert_eq!(wet[0].remaining, 36.);
        assert!((2.31..2.34).contains(&wet[1].origin.x));
        assert_eq!(wet[1].remaining, 24.);
        assert!(wet[2].origin.abs_diff_eq(Vec3::X * 6., 1e-5));
        assert!(wet[2].normal.abs_diff_eq(ramp_normal, 1e-5));
        // Players sample the same advancing edge, independent of who fired.
        world.get_mut::<Transform>(left).unwrap().translation.x = 0.;
        world.get_mut::<Transform>(right).unwrap().translation.x = 0.8;
        let contact = |w: &World, e| w.get::<TerrainMotion>(e).unwrap().goo_contact;
        for (dt, expected) in [
            (0.015625, [true, false]),
            (0.2, [true, true]),
            (36., [false, false]),
        ] {
            world
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(dt));
            world.run_system_once(slick).unwrap();
            assert_eq!([contact(world, left), contact(world, right)], expected);
        }
    }

    #[test]
    fn goo_slide_sweeps_the_hull_recovers_and_rearms_only_after_exit() {
        use crate::origins::{
            AnimationDefinition, AnimationRootMotion, ContentId, EnemyAnimation,
            PresentationDefinition, actors::SceneModel,
        };
        use avian3d::prelude::RigidBody;
        let mut game = crate::test_support::GAME.clone();
        let enemy = &crate::test_support::ACTORS.enemies[0];
        let skeleton = enemy.presentation.clone().unwrap();
        game.content.enemies = vec![enemy.clone()];
        game.content.presentations = vec![PresentationDefinition {
            id: skeleton.clone(),
            scene: Some("actor.glb#Scene0".into()),
            sounds: vec![],
            animations: vec![],
        }];
        let mut model = SceneModel {
            model: "actor".into(),
            clips: default(),
        };
        for (name, seconds, travel) in [
            ("ai_zombie_run_slipslide", 0.25, 1.),
            ("ai_zombie_stand_slipslide_recover", 0.125, 0.),
        ] {
            model.clips.insert(name.into(), Some(name.into()));
            game.content.animations.push(AnimationDefinition {
                id: ContentId(format!("animation.actor.{name}")),
                path: name.into(),
                skeleton: skeleton.clone(),
                seconds,
                looping: true,
                notifications: if travel > 0. {
                    vec![crate::origins::AnimationNotification {
                        seconds: 0.1875,
                        event: "sndnt#fly_zmb_goo_fall".into(),
                    }]
                } else {
                    vec![]
                },
                root_motion: Some(AnimationRootMotion {
                    seconds,
                    translation: vec![[0.; 4], [seconds, travel, 0., 0.]],
                    rotation: vec![],
                }),
            });
        }
        game.scene_models.insert("actor.glb".into(), model);
        let mut app = crate::test_support::fixed_physics_app();
        app.insert_resource(game)
            .init_resource::<Goo>()
            .init_resource::<Session>()
            .init_resource::<crate::gameplay::Navigation>()
            .init_resource::<crate::access::ZoneAccess>()
            .init_resource::<crate::powerups::PowerupEffects>()
            .init_resource::<crate::barriers::Barriers>()
            .init_resource::<DamageQueue>();
        let world = app.world_mut();
        world.spawn((
            crate::test_support::standing_player(1.8, 1.6),
            Transform::from_xyz(5., 0.9, 0.),
            Vitality::human(100, 100, 1, crate::life::PlayerLethalPolicy::SoloSelfRevive).unwrap(),
        ));
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(12., 1., 8.),
            Transform::from_xyz(0., -0.5, 0.),
        ));
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(0.1, 3., 8.),
            Transform::from_xyz(0.85, 1.5, 0.),
        ));
        let start = crate::enemies::body_center(enemy, false) + Vec3::Y * 0.01;
        let mut zombie =
            Zombie::new(start, enemy.id.clone(), crate::rounds::Gait::Run).with_locomotion_seed(0);
        zombie.transition(EnemyAnimation::Attack);
        zombie.velocity = Vec3::X * 3.;
        let actor = world
            .spawn((
                zombie,
                crate::hit_regions::SkeletalReady,
                crate::enemies::body_shape(enemy, false),
                Transform::from_translation(start),
                Vitality::ordinary_actor(100, 100).unwrap(),
            ))
            .id();
        app.update();
        app.update();
        let world = app.world_mut();
        world
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(1. / 64.));
        world
            .resource_mut::<Goo>()
            .spots
            .push(Spot::new(Vec3::ZERO, Vec3::Y, 24.));
        assert!(world.get::<Sliding>(actor).is_none());
        assert_eq!(
            world.get::<Zombie>(actor).unwrap().action,
            EnemyAnimation::Attack
        );
        for tick in 1..=24 {
            world.run_system_once(slick).unwrap();
            world.run_system_once(crate::enemies::lifecycle).unwrap();
            let z = world.get::<Zombie>(actor).unwrap();
            let pose = world.get::<Transform>(actor).unwrap();
            assert!(pose.translation.x <= 0.51 && (pose.translation.y - start.y).abs() < 0.02);
            if tick == 1 {
                assert!((pose.translation.x - 3. / 64.).abs() < 0.001);
            }
            if tick == 16 {
                assert!(pose.translation.x > 0.3);
                assert_eq!(z.action, EnemyAnimation::Stunned);
                assert_eq!(
                    z.animation_clip(enemy, world.resource::<GameDefinition>())
                        .unwrap()
                        .seconds,
                    0.125
                );
            }
        }
        world.run_system_once(slick).unwrap();
        let z = world.get::<Zombie>(actor).unwrap();
        assert_eq!(z.action, EnemyAnimation::Idle);
        assert_eq!(z.stunned, 0.);
        // One entry sound and one timed fall, even with the victim still in the pool.
        assert_eq!(
            world
                .query::<&crate::audio::SoundRequest>()
                .iter(world)
                .count(),
            2
        );
        world.get_mut::<Transform>(actor).unwrap().translation.z = 3.;
        world.run_system_once(slick).unwrap();
        assert!(world.get::<Sliding>(actor).is_none());
        world.get_mut::<Transform>(actor).unwrap().translation = start;
        world.get_mut::<Zombie>(actor).unwrap().velocity = Vec3::X;
        // A bind-only pose is not a playable recovery.
        let set_recovery = |world: &mut World, path| {
            world
                .resource_mut::<GameDefinition>()
                .scene_models
                .get_mut("actor.glb")
                .unwrap()
                .clips
                .insert("ai_zombie_stand_slipslide_recover".into(), path)
        };
        let recovery = set_recovery(world, None).unwrap();
        world.run_system_once(slick).unwrap();
        assert!(world.get::<Sliding>(actor).is_none());
        set_recovery(world, recovery);
        world.run_system_once(slick).unwrap();
        assert_eq!(
            world.get::<Zombie>(actor).unwrap().action,
            EnemyAnimation::Stunned
        );
        // A scripted move can take over without inheriting a stale slide timer.
        let mut z = world.get_mut::<Zombie>(actor).unwrap();
        z.scripted_traverse(
            start,
            Quat::IDENTITY,
            "gap",
            &crate::origins::EnemyTraversalDefinition {
                animation: ContentId("animation.gap".into()),
                seconds: 1.,
                motion: vec![],
            },
        );
        assert!(z.scripted_motion());
        assert_eq!(z.stunned, 0.);
    }

    #[test]
    fn goo_contact_follows_the_floor_plane_instead_of_the_body_center() {
        let mut pool = Pools::default();
        pool.push(Spot::new(Vec3::ZERO, Vec3::new(-0.6, 0.8, 0.), 24.));
        pool.advance(1.);
        assert!(pool.touches(Vec3::new(1., 0.75, 0.)));
        assert!(!pool.touches(Vec3::X));
        assert!(!pool.touches(Vec3::Y));
        assert!(!pool.touches(Vec3::Z * 61. * INCH));
    }
}
