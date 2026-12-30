//! Pirate-radio weapons use the normal hitscan path for sights, animation,
//! ammo and contact. Only their secondary effects are specific to Dead Air.
mod models;
pub(crate) use models::decorate;

use crate::{
    GameState,
    damage::{DamageQueue, Impact, ImpactSource},
    equipment::blast_blocked,
    gameplay::{GameStep, SessionEntity, Zombie},
    life::{LifeState, Vitality},
    native_fx::shooting::Shot,
    origins::{DamageCategory, FirePattern, GameDefinition, WeaponId},
    weapons::HitRegion,
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;

pub(crate) const RELAY: &str = "weapon.relay_zm";
pub(crate) const SIREN: &str = "weapon.siren_zm";
const NINE_LIVES: &str = "weapon.relay_upgraded_zm";
const LAST_BROADCAST: &str = "weapon.siren_upgraded_zm";

pub(crate) fn install(game: &mut GameDefinition) {
    for (id, name, upgrade, magazine, damage) in [
        (RELAY, "Relay-9", Some(NINE_LIVES), 9, 1200),
        (NINE_LIVES, "Nine Lives", None, 18, 2400),
        (SIREN, "Siren", Some(LAST_BROADCAST), 2, 180),
        (LAST_BROADCAST, "Last Broadcast", None, 4, 420),
    ] {
        let relay = matches!(id, RELAY | NINE_LIVES);
        let (receiver, discharge) = if relay {
            ("weapon.mp40_zm", "weapon.staff_lightning_zm")
        } else {
            ("weapon.m14_zm", "weapon.staff_air_zm")
        };
        let mut weapon = game
            .content
            .weapon_named(receiver)
            .expect("Origins receiver")
            .clone();
        weapon.id = WeaponId(id.into());
        weapon.name = name.into();
        weapon.localization_key = None;
        weapon.upgraded = upgrade.map(|next| WeaponId(next.into()));
        weapon.ammo_group = None;
        weapon.magazine = magazine;
        weapon.reserve = magazine * 6;
        weapon.mechanics.starting_reserve = weapon.reserve;
        weapon.damage = damage;
        weapon.mechanics.minimum_damage = damage;
        weapon.mechanics.penetration = None;
        weapon.mechanics.fire = FirePattern::Semi;
        // The rounds themselves stay bullets for headshots, Double Tap and
        // Pack-a-Punch. Their secondary discharges carry elemental damage.
        weapon.fire_interval = if relay { 0.37 } else { 1. };
        weapon.mechanics.last_fire_seconds = 0.;
        weapon.effects.flash = game
            .content
            .weapon_named(discharge)
            .expect("Origins discharge")
            .effects
            .flash
            .clone();
        weapon.effects.flash_offset = [3., 0., 0.];
        weapon.effects.tracer = Some(if relay { RELAY } else { SIREN }.into());
        weapon.effects.shell = None;
        weapon.effects.last_shell = None;
        game.content.weapons.push(weapon);

        for event in [
            "shot",
            "last_shot",
            "explode",
            "dry_fire",
            "equip",
            "first_equip",
            "unequip",
            "purchase",
            "ammo",
            "reload",
            "reload_empty",
        ] {
            let (source, cue) = match event {
                "last_shot" | "shot" => (discharge, "shot"),
                "explode" => (discharge, event),
                _ => (receiver, event),
            };
            if let Some(alias) = game.audio.bindings.get(&format!("{source}.{cue}")).cloned() {
                game.audio.bindings.insert(format!("{id}.{event}"), alias);
            }
        }
    }
}

pub(crate) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        models::install(app);
        app.add_systems(
            FixedUpdate,
            (discharge, collapse)
                .chain()
                .after(crate::gameplay::combat)
                .in_set(GameStep::Combat)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

const DELAY: f32 = 2.5;

#[derive(Component)]
struct Beacon {
    owner: Entity,
    weapon: WeaponId,
    remaining: f32,
    overloaded: bool,
}

type Targets<'w, 's> = Query<'w, 's, (Entity, &'static Transform, &'static Vitality), With<Zombie>>;

fn discharge(
    mut commands: Commands,
    mut shots: MessageReader<Shot>,
    mut beacons: Query<(&Transform, &mut Beacon)>,
    targets: Targets,
    query: SpatialQuery,
    mut damage: ResMut<DamageQueue>,
) {
    for shot in shots.read() {
        // Double Tap copies a pellet with muzzle=false. Place only one signal.
        let Some((point, _)) = shot.end.filter(|_| shot.muzzle) else {
            continue;
        };
        let id = shot.weapon.0.as_str();
        if !matches!(id, SIREN | LAST_BROADCAST | RELAY | NINE_LIVES) {
            continue;
        }
        // Set off the surface so the impact wall won't occlude the entire effect.
        let mut from = point.move_towards(shot.origin, 0.08);
        if matches!(id, SIREN | LAST_BROADCAST) {
            let beacon = commands
                .spawn((
                    SessionEntity,
                    Beacon {
                        owner: shot.owner,
                        weapon: shot.weapon.clone(),
                        remaining: DELAY,
                        overloaded: false,
                    },
                    crate::lures::Signal {
                        range: if id == LAST_BROADCAST { 13. } else { 10. },
                    },
                    Transform::from_translation(from),
                    Visibility::Inherited,
                ))
                .id();
            let pulse = crate::audio::emit(
                &mut commands,
                "evt_beacon_beep",
                crate::audio::SoundSource::attached(beacon),
            );
            commands.entity(pulse).insert(crate::audio::SoundControl {
                volume: 0.67,
                pitch: 0.67,
            });
            continue;
        }

        let blocked = |center, delta, target| {
            blast_blocked(&query, center, delta, shot.owner, target, |e| {
                targets.contains(e)
            })
        };
        for (pose, mut beacon) in &mut beacons {
            let delta = pose.translation - from;
            if delta.length_squared() <= 1.5_f32.powi(2) && !blocked(from, delta, beacon.owner) {
                beacon.overloaded = true;
            }
        }

        let (jumps, radius, amount) = if id == NINE_LIVES {
            (9, 4.5_f32, 1750)
        } else {
            (4, 3.35_f32, 750)
        };
        // The direct hit and each hop may only strike a given actor once.
        for _ in 0..jumps {
            let mut nearest = None;
            let mut limit = radius * radius;
            for (entity, pose, life) in &targets {
                let delta = pose.translation - from;
                let distance = delta.length_squared();
                if distance > limit
                    || life.state() != LifeState::ActorAlive
                    || damage.0.iter().any(|hit| {
                        hit.attacker == shot.owner && hit.target == entity && hit.source.id() == id
                    })
                    || blocked(from, delta, entity)
                {
                    continue;
                }
                limit = distance;
                nearest = Some((entity, pose.translation));
            }
            let Some((target, to)) = nearest else { break };
            crate::combat_effects::lightning_arc(&mut commands, target, from, to);
            damage.0.push(Impact {
                attacker: shot.owner,
                target,
                source: ImpactSource::Weapon(shot.weapon.clone()),
                category: DamageCategory::Lightning,
                point: Some(from),
                region: HitRegion::None,
                amount,
            });
            from = to;
        }
    }
}

fn collapse(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut beacons: Query<(Entity, &Transform, &mut Beacon)>,
    targets: Targets,
    query: SpatialQuery,
    mut damage: ResMut<DamageQueue>,
) {
    for (entity, pose, mut beacon) in &mut beacons {
        beacon.remaining -= time.delta_secs();
        if !beacon.overloaded && beacon.remaining > 0. {
            continue;
        }
        let center = pose.translation;
        let (radius, amount) = if beacon.weapon.0 == LAST_BROADCAST {
            (7., 9000)
        } else {
            (5., 3000)
        };
        for (target, actor, health) in &targets {
            let delta = actor.translation - center;
            if health.state() != LifeState::ActorAlive
                || delta.length_squared() > radius * radius
                || blast_blocked(&query, center, delta, beacon.owner, target, |e| {
                    targets.contains(e)
                })
            {
                continue;
            }
            if beacon.overloaded {
                crate::combat_effects::lightning_arc(
                    &mut commands,
                    target,
                    center,
                    actor.translation,
                );
            }
            damage.0.push(Impact {
                attacker: beacon.owner,
                target,
                source: ImpactSource::Projectile(beacon.weapon.clone()),
                category: if beacon.overloaded {
                    DamageCategory::Lightning
                } else {
                    DamageCategory::Wind
                },
                point: Some(center),
                region: HitRegion::None,
                amount: if beacon.overloaded {
                    amount * 2
                } else {
                    amount
                },
            });
        }
        crate::actions::Rumble::explosion(&mut commands, center, [0.6, 0.35, 15.]);
        crate::audio::binding(
            &mut commands,
            &game,
            &format!("{}.explode", beacon.weapon.0),
            crate::audio::SoundSource::World(center),
        );
        if let Some(effect) = game
            .content
            .weapon_named("weapon.staff_air_zm")
            .and_then(|gun| gun.mechanics.projectile_effect.as_deref())
        {
            crate::native_fx::emit(&mut commands, effect, Transform::from_translation(center));
        }
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        origins::ContentId,
        rounds::Gait,
        test_support,
        weapons::{WeaponEmission, WeaponIntent, WeaponInventory},
    };

    #[test]
    fn receivers_keep_their_animation_and_upgrade_with_independent_ammo() {
        let mut game = test_support::armed_game();
        game.audio
            .bindings
            .clone_from(&test_support::AUDIO.audio.bindings);
        install(&mut game);
        for (base, packed) in [(RELAY, NINE_LIVES), (SIREN, LAST_BROADCAST)] {
            let gun = game.content.weapon_named(base).unwrap();
            assert_eq!(gun.upgraded.as_ref().unwrap().0, packed);
            let upgrade = game.content.weapon_named(packed).unwrap();
            assert!(upgrade.upgraded.is_none());
            assert!(upgrade.reserve > gun.reserve);
            for weapon in [gun, upgrade] {
                assert!(weapon.presentation.is_some() && weapon.pickup.is_some());
                assert!(weapon.staff_tier().is_none());
                assert_eq!(weapon.category, DamageCategory::Bullet);
                assert!(weapon.ammo_group.is_none());
                assert!(
                    game.audio
                        .bindings
                        .contains_key(&format!("{}.last_shot", weapon.id.0))
                );
                let mut inventory = WeaponInventory::default();
                inventory.grant(weapon).unwrap();
                let shot = inventory.tick(
                    0.,
                    WeaponIntent {
                        pressed: true,
                        ..default()
                    },
                    &game.content.weapons,
                );
                assert!(matches!(shot.as_slice(), [WeaponEmission::Shot(id)] if *id == weapon.id));
                assert_eq!(inventory.active().unwrap().magazine, weapon.magazine - 1);
            }
        }
    }

    fn range() -> App {
        let mut app = test_support::fixed_physics_app();
        app.insert_resource(test_support::armed_game())
            .init_resource::<DamageQueue>()
            .add_message::<Shot>()
            .add_message::<crate::actions::Rumble>()
            .add_systems(FixedUpdate, (discharge, collapse).chain());
        app.update();
        app
    }

    fn zombie(app: &mut App, x: f32) -> Entity {
        let center = Vec3::X * x;
        app.world_mut()
            .spawn((
                Zombie::new(center, ContentId("test".into()), Gait::Walk),
                Transform::from_translation(center),
                Vitality::ordinary_actor(1000, 1000).unwrap(),
            ))
            .id()
    }

    fn fire(app: &mut App, id: &str) {
        app.world_mut().write_message(Shot::pulse(
            Entity::PLACEHOLDER,
            &WeaponId(id.into()),
            Vec3::Z,
            Vec3::ZERO,
        ));
        app.update();
    }

    #[test]
    fn relay_chains_out_of_initial_range_without_repeats_or_wall_penetration() {
        use avian3d::prelude::{Collider, RigidBody};
        let mut app = range();
        let targets: Vec<_> = (0..6)
            .map(|i| zombie(&mut app, 1. + i as f32 * 2.))
            .collect();
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(0.2, 3., 3.),
            Transform::from_xyz(10., 0., 0.),
        ));
        app.update();
        for (gun, count) in [(RELAY, 4), (NINE_LIVES, 5)] {
            fire(&mut app, gun);
            let mut damage = app.world_mut().resource_mut::<DamageQueue>();
            assert_eq!(damage.0.len(), count);
            for (hit, target) in damage.0.drain(..).zip(&targets) {
                assert_eq!(hit.category, DamageCategory::Lightning);
                assert_eq!(hit.target, *target);
            }
        }
    }

    #[test]
    fn relay_overloads_a_live_lure_once_while_unprimed_siren_waits() {
        let mut app = range();
        let target = zombie(&mut app, 4.);
        // Double Tap's extra pellet must share the first beacon.
        let mut copy = Shot::pulse(
            Entity::PLACEHOLDER,
            &WeaponId(SIREN.into()),
            Vec3::Z,
            Vec3::ZERO,
        );
        copy.muzzle = false;
        app.world_mut().write_message(copy);
        fire(&mut app, SIREN);
        let mut beacons = app
            .world_mut()
            .query_filtered::<&mut Beacon, With<crate::lures::Signal>>();
        assert!(beacons.single(app.world()).unwrap().remaining > 2.);
        assert!(app.world().resource::<DamageQueue>().0.is_empty());
        fire(&mut app, RELAY);
        assert_eq!(beacons.iter(app.world()).count(), 0);
        let hit = app
            .world_mut()
            .resource_mut::<DamageQueue>()
            .0
            .pop()
            .unwrap();
        assert_eq!(hit.amount, 6000);
        assert_eq!(hit.target, target);
        assert_eq!(hit.category, DamageCategory::Lightning);

        fire(&mut app, SIREN);
        beacons.single_mut(app.world_mut()).unwrap().remaining = 0.;
        app.update();
        let damage = app.world().resource::<DamageQueue>();
        assert_eq!(damage.0.len(), 1);
        assert_eq!(damage.0[0].amount, 3000);
        assert_eq!(damage.0[0].category, DamageCategory::Wind);
    }
}
