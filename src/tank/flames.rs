use super::{Session, Tank, TankBody, TankMotion, TankPhase, source, tag_pose};
use crate::{
    damage::{DamageQueue, Impact, ImpactSource},
    enemies::Zombie,
    life::{LifeState, Vitality},
};
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct TankBurn {
    remaining: f32,
    amount: u32,
}
#[derive(Default)]
struct FlameCycle {
    check: f32,
    empty: f32,
    interval: f32,
    active: f32,
    fx: Option<Entity>,
    sound: Option<Entity>,
}

// Keep nozzle order stable when several cycles consume session randomness in one step.
#[derive(Component)]
pub(super) struct Flamethrowers([FlameCycle; 3]);

impl Flamethrowers {
    pub(super) fn new(session: &mut Session) -> Self {
        Self(std::array::from_fn(|i| FlameCycle {
            check: 1. + i as f32 * 0.25,
            interval: next_interval(session),
            ..default()
        }))
    }
}

fn next_interval(session: &mut Session) -> f32 {
    3. + (session.random() % 3001) as f32 / 1000.
}

fn fire_damage(owner: Entity, target: Entity, amount: u32) -> Impact {
    Impact {
        point: None,
        attacker: owner,
        target,
        source: ImpactSource::Vehicle("vehicle.tank".into()),
        category: crate::origins::DamageCategory::Fire,
        region: crate::weapons::HitRegion::Torso,
        amount,
    }
}

impl FlameCycle {
    fn ignite(&mut self, occupied: bool) -> bool {
        self.check = 1.;
        if !occupied && self.empty <= self.interval {
            self.empty += 1.;
            return false;
        }
        self.active = if occupied { 6. } else { 3. };
        true
    }
}

fn in_flame_cone(tag: Vec3, forward: Vec3, target: Vec3) -> bool {
    let offset = target.xz() - tag.xz();
    let direction = forward.xz();
    offset.distance_squared(direction * 2.032) <= 2.032_f32.powi(2)
        && direction.dot(offset.normalize_or_zero()) >= 0.95
}
pub(super) fn update(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    tank: Res<Tank>,
    mut session: ResMut<Session>,
    mut body: Query<(Entity, &Transform, &mut Flamethrowers), With<TankBody>>,
    mut burns: Query<
        (Entity, &Vitality, &mut TankBurn),
        (
            With<Zombie>,
            Without<TankBody>,
            With<crate::combat_effects::Wounds>,
            With<Transform>,
        ),
    >,
    mut zombies: Query<
        (
            Entity,
            &Transform,
            &Vitality,
            &mut crate::combat_effects::Wounds,
            Has<TankBurn>,
        ),
        (Without<TankBody>, With<Zombie>, Without<TankMotion>),
    >,
    mut damage: ResMut<DamageQueue>,
) {
    let Ok((owner, pose, mut nozzles)) = body.single_mut() else {
        return;
    };
    let dt = time.delta_secs();
    let moving = tank.phase == TankPhase::Moving;
    // Defer removal through the nozzle pass so an expiring burn cannot reignite this tick.
    for (target, health, mut burn) in &mut burns {
        burn.remaining -= dt;
        if burn.remaining <= 0. {
            if health.state() == LifeState::ActorAlive {
                damage.0.push(fire_damage(owner, target, burn.amount));
            }
            commands.entity(target).remove::<TankBurn>();
        }
    }
    for (index, cycle) in nozzles.0.iter_mut().enumerate() {
        cycle.check -= dt;
        if cycle.active > 0. {
            cycle.active -= dt;
            if !moving || cycle.active <= 0. {
                if let Some(e) = cycle.fx.take() {
                    commands.entity(e).try_despawn();
                }
                if let Some(e) = cycle.sound.take() {
                    commands.entity(e).try_despawn();
                }
                crate::audio::emit(
                    &mut commands,
                    "zmb_tank_flame_stop",
                    crate::audio::SoundSource::attached(owner),
                );
                cycle.active = 0.;
                cycle.empty = 0.;
                cycle.interval = next_interval(&mut session);
                cycle.check = 1.;
                continue;
            }
        } else if !moving || cycle.check > 0. {
            continue;
        }
        let (tag, forward) = tag_pose(pose, index);
        let mut targets = zombies
            .iter_mut()
            .filter(|(_, p, h, _, _)| {
                h.state() == LifeState::ActorAlive && in_flame_cone(tag, forward, p.translation)
            })
            .peekable();
        if cycle.active <= 0. {
            if !cycle.ignite(targets.peek().is_some()) {
                continue;
            }
            let offset = Transform::from_translation(Vec3::from_array(source::TAGS[index].1))
                .with_rotation(Quat::from_rotation_arc(
                    Vec3::X,
                    Vec3::from_array(source::TAGS[index].2).normalize(),
                ));
            cycle.fx = Some(crate::native_fx::attach(
                &mut commands,
                "maps/zombie_tomb/fx_tomb_mech_wpn_flamethrower",
                owner,
                offset,
            ));
            crate::audio::emit(
                &mut commands,
                "zmb_tank_flame_start",
                crate::audio::SoundSource::attached(owner),
            );
            cycle.sound = Some(crate::audio::emit_loop(
                &mut commands,
                "zmb_tank_flame_loop",
                crate::audio::SoundSource::attached(owner),
            ));
        }
        for (target, _, health, mut wounds, burning) in targets {
            let amount = health.current().unwrap_or(0);
            if index == 0 {
                damage.0.push(fire_damage(owner, target, amount));
            } else if !burning {
                commands.entity(target).insert(TankBurn {
                    remaining: 0.5,
                    amount,
                });
            } else {
                continue;
            }
            wounds.burned = true;
            wounds.burning = 8.5;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_nozzle_waits_past_interval_but_occupied_fires_immediately() {
        let mut cycle = FlameCycle {
            interval: 3.,
            ..default()
        };
        for _ in 0..4 {
            assert!(!cycle.ignite(false));
            assert_eq!(cycle.check, 1.);
        }
        assert!(cycle.ignite(false));
        assert_eq!(cycle.active, 3.);
        let mut occupied = FlameCycle::default();
        assert!(occupied.ignite(true));
        assert_eq!(occupied.active, 6.);
    }

    #[test]
    fn flame_cone_uses_horizontal_range_and_heading() {
        let inside = |p| in_flame_cone(Vec3::ZERO, Vec3::X, p);
        assert!(inside(Vec3::new(4., 8., 0.)));
        assert!(!inside(Vec3::X * 4.1));
        assert!(!inside(Vec3::NEG_X));
        assert!(!inside(Vec3::new(2., 0., 1.)));
    }
}
