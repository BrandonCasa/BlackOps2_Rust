use super::*;
use crate::{
    damage::{DamageQueue, EnemyDeath, Impact, ImpactSource},
    environment::TerrainMotion,
    gameplay::Zombie,
    life::{LifeState, Vitality},
    origins::{DamageCategory, WeaponId},
    projectiles::ProjectileImpact,
    weapons::HitRegion,
};
use avian3d::prelude::SpatialQuery;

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
struct Goo {
    spots: Vec<Spot>,
    bursts: Vec<Burst>,
    marked: Vec<Marked>,
    kills: u32,
    chained: u32,
}
struct Spot {
    origin: Vec3,
    normal: Vec3,
    delay: f32,
    life: f32,
    splatter: Vec3,
}
struct Burst {
    owner: Entity,
    point: Vec3,
    depth: u8,
    delay: f32,
}
struct Marked {
    target: Entity,
    owner: Entity,
    depth: u8,
    time: f32,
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
    platforms: Query<(), With<crate::movement::platforms::MovingPlatform>>,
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
        let Some(floor) = spatial.cast_ray(
            start,
            Dir3::NEG_Y,
            120. * INCH,
            true,
            &crate::environment::solids([hit.owner]),
        ) else {
            continue;
        };
        if platforms.contains(floor.entity) {
            continue;
        }
        goo.spots.push(Spot {
            origin: start - Vec3::Y * floor.distance,
            normal: floor.normal,
            delay: 0.5,
            life: if hit.weapon.0.contains("_upgraded") {
                36.
            } else {
                24.
            },
            splatter: start,
        });
    }
}

fn burst(
    mut events: MessageReader<EnemyDeath>,
    positions: Query<&Transform>,
    mut commands: Commands,
    mut goo: ResMut<Goo>,
) {
    for event in events.read() {
        let hit = &event.0.impact;
        if !slip(hit.source.id()) && hit.source.id() != "weapon.slip_goo_zm" {
            continue;
        }
        let Ok(pose) = positions.get(hit.target) else {
            continue;
        };
        let point = pose.translation;
        let depth = goo
            .marked
            .iter()
            .find(|m| m.target == hit.target)
            .map_or(0, |m| m.depth);
        goo.kills += 1;
        goo.chained += u32::from(depth > 0);
        goo.bursts.push(Burst {
            owner: hit.attacker,
            point,
            depth,
            delay: 0.1,
        });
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
                attacker: m.owner,
                target: m.target,
                point: Some(pose.translation),
                category: DamageCategory::Explosive,
                source: ImpactSource::Status(WeaponId("weapon.slip_goo_zm".into())),
                amount: game.rounds.health(100),
                region: HitRegion::None,
            });
            if spots.len() < 8
                && session.random() % 6 == 0
                && !spots.iter().any(|s| s.contains(pose.translation))
            {
                let p = pose.translation + Vec3::Y;
                if let Some(hit) = spatial.cast_ray(
                    p,
                    Dir3::NEG_Y,
                    120. * INCH,
                    true,
                    &crate::environment::solids([m.target]),
                ) {
                    let origin = p - Vec3::Y * hit.distance;
                    spots.push(Spot {
                        origin,
                        normal: hit.normal,
                        life: 24.,
                        delay: 0.5,
                        splatter: origin,
                    });
                }
            }
        }
        true
    });
    bursts.retain_mut(|b| {
        b.delay -= dt;
        if b.delay > 0. {
            return true;
        }
        if b.depth >= 16 {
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
                        &crate::environment::solids([b.owner, entity]),
                    )
                    .is_some()
            {
                continue;
            }
            wait += motion::wait(0.75 + 0.75 * (session.random() as f32 / u32::MAX as f32));
            marked.push(Marked {
                target: entity,
                owner: b.owner,
                depth: b.depth + 1,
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
}

impl Spot {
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
                Transform::from_translation(s.splatter)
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
            "kills":goo.kills,"chained":goo.chained,"marked":goo.marked.len()});
    }
}
