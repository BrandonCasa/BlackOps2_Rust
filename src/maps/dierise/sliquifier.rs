use super::*;
use crate::{
    achievements::{Achievements, earn},
    combat_effects::Wounds,
    damage::{DamageQueue, EnemyDeath, Impact, ImpactSource},
    environment::TerrainMotion,
    gameplay::Zombie,
    life::{LifeState, Vitality},
    movement::platforms::MovingPlatform,
    origins::{DamageCategory, WeaponId},
    projectiles::ProjectileImpact,
    weapons::HitRegion,
};
use avian3d::prelude::SpatialQuery;
use std::collections::HashMap;

pub(super) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Goo>()
            .add_systems(
                OnEnter(GameState::StartingSession),
                crate::session::reset::<Goo>.in_set(SessionSetup::Prepare),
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
pub(super) struct Goo {
    spots: Vec<Spot>,
    bursts: Vec<Burst>,
    marked: Vec<Marked>,
    active_shots: HashMap<u32, u32>,
    kills: u32,
    chained: u32,
    pub(super) best_shot: u32,
}
struct Spot {
    origin: Vec3,
    normal: Vec3,
    delay: f32,
    life: f32,
}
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
    chain: Chain,
    time: f32,
}

const GOO: &str = "weapon.slip_goo_zm";

impl Goo {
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
    platforms: Query<(), With<MovingPlatform>>,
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
        let start = hit.point + (player.eye(pose) - hit.point).normalize_or_zero() * 6. * INCH;
        let life = if hit.weapon.0.contains("_upgraded") {
            36.
        } else {
            24.
        };
        if let Some(spot) = Spot::on_floor(start, hit.owner, life, &spatial, &platforms) {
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
        crate::native_fx::emit(
            &mut commands,
            "weapon/liquifier/fx_liquifier_goo_explo",
            Transform::from_translation(point + Vec3::Y * 34. * INCH),
        );
    }
}

fn propagate(
    mut commands: Commands,
    mut goo: ResMut<Goo>,
    time: Res<Time<Fixed>>,
    mut session: ResMut<Session>,
    game: Res<GameDefinition>,
    spatial: SpatialQuery,
    platforms: Query<(), With<MovingPlatform>>,
    actors: Query<(Entity, &Transform, &Vitality), With<Zombie>>,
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
            return false;
        };
        if vitality.state() != LifeState::ActorAlive || m.time < 0. {
            return false;
        }
        m.time -= dt;
        if m.time <= 0. {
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
                && !spots.iter().any(|s| s.contains(pose.translation))
                && let Some(spot) = Spot::on_floor(
                    pose.translation + Vec3::Y,
                    m.target,
                    24.,
                    &spatial,
                    &platforms,
                )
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
            marked.push(Marked {
                target: entity,
                chain: Chain {
                    depth: b.chain.depth + 1,
                    ..b.chain
                },
                time: wait,
            });
            crate::native_fx::attach(
                &mut commands,
                "weapon/liquifier/fx_liquifier_goo_sizzle",
                entity,
                Transform::from_xyz(0., 61. * INCH, 0.),
            );
        }
        false
    });
    active_shots.retain(|&shot, _| {
        bursts.iter().any(|b| b.chain.shot == shot) || marked.iter().any(|m| m.chain.shot == shot)
    });
}

impl Spot {
    fn on_floor(
        start: Vec3,
        excluded: Entity,
        life: f32,
        spatial: &SpatialQuery,
        platforms: &Query<(), With<MovingPlatform>>,
    ) -> Option<Self> {
        let hit = spatial.cast_ray(
            start,
            Dir3::NEG_Y,
            120. * INCH,
            true,
            &crate::environment::solids([excluded]),
        )?;
        // A world-space pool cannot follow a lift or cling underneath it.
        if platforms.contains(hit.entity) || hit.normal.y <= 0. {
            return None;
        }
        Some(Self {
            origin: start - Vec3::Y * hit.distance,
            normal: hit.normal,
            delay: 0.5,
            life,
        })
    }

    fn contains(&self, p: Vec3) -> bool {
        let d = p - self.origin;
        self.delay <= 0. && d.y.abs() < 48. * INCH && d.xz().length_squared() < (60. * INCH).powi(2)
    }
}

#[derive(Component)]
struct Sliding(f32);

fn slick(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut goo: ResMut<Goo>,
    mut players: Query<(&Transform, &Player, &mut TerrainMotion)>,
    mut zombies: Query<(Entity, &Transform, &mut Zombie, Option<&mut Sliding>)>,
) {
    let dt = time.delta_secs();
    goo.spots.retain_mut(|s| {
        let initial = s.delay > 0.;
        if initial {
            s.delay -= dt;
        }
        if s.delay > 0. {
            return true;
        }
        if initial || s.life > 24. && s.life - dt <= 24. {
            crate::native_fx::emit(
                &mut commands,
                "maps/zombie/fx_zmb_goo_splat",
                Transform::from_translation(s.origin)
                    .with_rotation(Quat::from_rotation_arc(Vec3::X, s.normal)),
            );
        }
        s.life -= dt;
        s.life > 0.
    });
    for (pose, player, mut terrain) in &mut players {
        let feet = pose.translation - Vec3::Y * player.height * 0.5;
        let slick = goo.spots.iter().any(|s| s.contains(feet));
        if terrain.slick != slick {
            terrain.slick = slick;
        }
    }
    for (e, pose, mut z, sliding) in &mut zombies {
        let on = goo.spots.iter().any(|s| s.contains(pose.translation));
        if let Some(mut sliding) = sliding {
            sliding.0 -= dt;
            if !on && sliding.0 <= 0. {
                commands.entity(e).remove::<Sliding>();
            }
        } else if on && !z.scripted_motion() {
            z.knockdown(1.25);
            commands.entity(e).insert(Sliding(1.25));
        }
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &World, result: &mut serde_json::Value) {
    if let Some(goo) = world.get_resource::<Goo>() {
        result["sliquifier"] = serde_json::json!({"pools":goo.spots.iter().map(|s|s.origin.to_array()).collect::<Vec<_>>(),
            "kills":goo.kills,"chained":goo.chained,"marked":goo.marked.len(),
            "best_shot":goo.best_shot,"pending_bursts":goo.bursts.len()});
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
        app.update();
        app.update();
        app.world_mut()
            .run_system_once(
                |spatial: SpatialQuery, platforms: Query<(), With<MovingPlatform>>| {
                    let pool = |x, y| {
                        Spot::on_floor(
                            Vec3::new(x, y, 0.),
                            Entity::PLACEHOLDER,
                            24.,
                            &spatial,
                            &platforms,
                        )
                    };
                    let spot = pool(0., 2.).unwrap();
                    assert!(spot.origin.abs_diff_eq(Vec3::ZERO, 1e-5));
                    assert!(spot.normal.abs_diff_eq(Vec3::Y, 1e-5));
                    assert!(pool(0., 4.).is_none());
                    assert!(pool(3., 1.).is_none());
                    assert!(pool(6., 1.).is_none());
                },
            )
            .unwrap();
    }
}
