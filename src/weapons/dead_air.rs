//! Pirate-radio weapons use the normal hitscan path for sights, animation,
//! ammo and contact. The elemental guns discharge once per spent round.
mod models;
#[cfg(feature = "dev-tools")]
pub(crate) use models::inspect;
pub(crate) use models::{
    Assembly, Carried, Foley, Group, Mechanism, accent, available, bend_arm, carry, decorate, foley,
    install as install_models, is_custom, remote, sight_pose,
};

use crate::{
    GameState,
    damage::{DamageQueue, Impact, ImpactSource},
    equipment::blast_blocked,
    gameplay::{GameStep, SessionEntity, Zombie},
    life::{LifeState, Vitality},
    native_fx::{dead_air as effects, shooting::Shot},
    origins::{DamageCategory, FirePattern, GameDefinition, WeaponId},
    weapons::HitRegion,
};
use avian3d::prelude::{
    Collider, MoveAndSlide, MoveAndSlideConfig, MoveAndSlideHitResponse, SpatialQuery,
};
use bevy::prelude::*;

pub(crate) const RELAY: &str = "weapon.relay_zm";
pub(crate) const SIREN: &str = "weapon.siren_zm";
pub(crate) const UNDERTOW: &str = "weapon.undertow_zm";
const MAELSTROM: &str = "weapon.undertow_upgraded_zm";
const NINE_LIVES: &str = "weapon.relay_upgraded_zm";
const LAST_BROADCAST: &str = "weapon.siren_upgraded_zm";
pub(crate) const RIPTIDE: &str = "weapon.riptide_zm";
pub(crate) const WHITEWATER: &str = "weapon.riptide_upgraded_zm";
pub(crate) const CUTLASS: &str = "weapon.cutlass_zm";
pub(crate) const BROADSIDE: &str = "weapon.cutlass_upgraded_zm";
pub(crate) const MORSE: &str = "weapon.morse_zm";
pub(crate) const MAYDAY: &str = "weapon.morse_upgraded_zm";
pub(crate) const HARPOON: &str = "weapon.harpoon_zm";
pub(crate) const LEVIATHAN: &str = "weapon.harpoon_upgraded_zm";
pub(crate) const CORONA: &str = "weapon.corona_zm";
pub(crate) const SOLAR_FLARE: &str = "weapon.corona_upgraded_zm";

pub(crate) fn install(game: &mut GameDefinition) {
    install_profiles(game, available);
}

// Mechanics tests exercise the full design table independently of which
// Blender assemblies are included in a given build. Never grant these test
// profiles to an actual player or publish them to the multiplayer roster.
#[cfg(test)]
pub(crate) fn install_test_profiles(game: &mut GameDefinition) {
    install_profiles(game, |_| true);
}

fn install_profiles(game: &mut GameDefinition, include: fn(&str) -> bool) {
    for (id, name, upgrade, magazine, damage) in [
        (RELAY, "Relay-9", Some(NINE_LIVES), 9, 1200),
        (NINE_LIVES, "Nine Lives", None, 18, 2400),
        (SIREN, "Siren", Some(LAST_BROADCAST), 2, 180),
        (LAST_BROADCAST, "Last Broadcast", None, 4, 420),
        (UNDERTOW, "Undertow", Some(MAELSTROM), 3, 650),
        (MAELSTROM, "Maelstrom", None, 6, 1300),
        (RIPTIDE, "Riptide-36", Some(WHITEWATER), 36, 135),
        (WHITEWATER, "Whitewater", None, 54, 225),
        (CUTLASS, "Cutlass", Some(BROADSIDE), 7, 210),
        (BROADSIDE, "Broadside", None, 10, 310),
        (MORSE, "Morse M4", Some(MAYDAY), 28, 240),
        (MAYDAY, "Mayday", None, 40, 425),
        (HARPOON, "Harpoon", Some(LEVIATHAN), 5, 660),
        (LEVIATHAN, "Leviathan", None, 9, 1380),
        (CORONA, "Corona", Some(SOLAR_FLARE), 6, 490),
        (SOLAR_FLARE, "Solar Flare", None, 12, 850),
    ] {
        if !include(id) {
            continue;
        }
        let (profile, element, tracer, interval, muzzle) = match id {
            RELAY | NINE_LIVES => (
                "weapon.mp40_zm",
                Some("weapon.staff_lightning_zm"),
                RELAY,
                0.37,
                3.,
            ),
            UNDERTOW | MAELSTROM => (
                "weapon.ksg_zm",
                Some("weapon.staff_water_zm"),
                UNDERTOW,
                1.2,
                6.,
            ),
            SIREN | LAST_BROADCAST => ("weapon.m14_zm", Some("weapon.staff_air_zm"), SIREN, 1., 3.),
            CORONA | SOLAR_FLARE => (
                "weapon.python_zm",
                Some("weapon.staff_fire_zm"),
                id,
                0.44,
                3.5,
            ),
            RIPTIDE | WHITEWATER => ("weapon.pdw57_zm", None, id, 0.065, 2.5),
            CUTLASS | BROADSIDE => ("weapon.870mcs_zm", None, id, 0.19, 2.),
            MORSE | MAYDAY => ("weapon.scar_zm", None, id, 0.063, 3.),
            HARPOON | LEVIATHAN => ("weapon.ballista_zm", None, id, 0.22, 4.),
            _ => unreachable!("unassigned Dead Air weapon"),
        };
        let base = game
            .content
            .weapon_named(profile)
            .expect("Origins handling profile");
        // Use the existing ammunition, timing, audio and hand-grip metadata.
        // Original Blender assemblies drive their own mechanical motion.
        let source = if element.is_none() && upgrade.is_none() {
            game.content
                .weapon(base.upgraded.as_ref().expect("upgrade profile"))
                .expect("upgraded handling profile")
        } else {
            base
        };
        let mut weapon = source.clone();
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
        weapon.fire_interval = interval;
        weapon.mechanics.last_fire_seconds = 0.;
        if let Some(discharge) = element {
            // Stop on the first contact. The round is still a bullet for
            // headshots and Double Tap; the secondary effect is elemental.
            weapon.mechanics.penetration = None;
            weapon.mechanics.fire = FirePattern::Semi;
            weapon.effects.flash = game
                .content
                .weapon_named(discharge)
                .expect("Origins discharge")
                .effects
                .flash
                .clone();
            weapon.effects.shell = None;
            weapon.effects.last_shell = None;
            match id {
                CORONA => {
                    weapon.mechanics.explosion_radius = 2.4;
                    weapon.mechanics.explosion_damage = [700, 140];
                }
                SOLAR_FLARE => {
                    weapon.mechanics.explosion_radius = 3.2;
                    weapon.mechanics.explosion_damage = [1400, 280];
                }
                _ => {}
            }
        } else {
            let mechanics = &mut weapon.mechanics;
            match id {
                RIPTIDE | WHITEWATER => {
                    mechanics.damage_range = [9., 25.];
                    mechanics.minimum_damage = damage / 2;
                    mechanics.spread = [1.5, 1.25, 1., 0.18];
                }
                CUTLASS | BROADSIDE => {
                    mechanics.pellets = if id == BROADSIDE { 10 } else { 7 };
                    mechanics.damage_range = [7., 18.];
                    mechanics.minimum_damage = damage / 8;
                    mechanics.spread = [8., 6., 5., 3.5];
                }
                MORSE | MAYDAY => {
                    mechanics.fire = FirePattern::Burst { shots: 4 };
                    mechanics.burst_delay = if id == MAYDAY { 0.12 } else { 0.19 };
                    mechanics.damage_range = [24., 54.];
                    mechanics.minimum_damage = damage * 2 / 3;
                }
                // Full-power bolt rounds keep receiver penetration, but
                // reward a lined-up headshot more than a torso hit.
                HARPOON | LEVIATHAN => {
                    mechanics.hit_multipliers[HitRegion::Head.native_index()] = 5.;
                }
                _ => unreachable!(),
            }
        }
        weapon.effects.flash_offset = [muzzle, 0., 0.];
        weapon.effects.tracer = Some(tracer.into());

        if tracer == UNDERTOW {
            game.audio
                .bindings
                .insert(format!("{id}.explode"), "wpn_waterstaff_storm_imp".into());
        }
        for event in [
            "shot",
            "last_shot",
            "explode",
            "zoom",
            "ads_enter",
            "ads_leave",
            "melee",
            "hit",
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
                "last_shot" | "shot" => (element.unwrap_or(&source.id.0), "shot"),
                "explode" => (element.unwrap_or(&source.id.0), event),
                _ => (source.id.0.as_str(), event),
            };
            if let Some(alias) = game.audio.bindings.get(&format!("{source}.{cue}")).cloned() {
                game.audio.bindings.insert(format!("{id}.{event}"), alias);
            }
        }
        if models::is_custom(&weapon.id) {
            models::configure(game, &mut weapon);
        } else {
            // Keep the three original PR firing modes usable on their
            // explicitly identified receivers until their own GLBs ship.
            let receiver = profile
                .trim_start_matches("weapon.")
                .trim_end_matches("_zm");
            weapon.name = format!("{name} ({} kit)", receiver.to_ascii_uppercase());
        }
        game.content.weapons.push(weapon);
    }
}

pub(crate) struct Plugin;
impl bevy::app::Plugin for Plugin {
    fn build(&self, app: &mut App) {
        models::install(app);
        app.add_systems(
            FixedUpdate,
            (discharge, undertow, collapse)
                .chain()
                .after(crate::gameplay::combat)
                .in_set(GameStep::Combat)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

const DELAY: f32 = 2.5;
const TIDE_DURATION: f32 = 1.85;

#[derive(Component)]
struct Beacon {
    owner: Entity,
    weapon: WeaponId,
    remaining: f32,
    overloaded: bool,
}

impl Beacon {
    fn current_radius(&self) -> Option<f32> {
        match self.weapon.0.as_str() {
            UNDERTOW => Some(7.),
            MAELSTROM => Some(10.),
            _ => None,
        }
    }
}

type Targets<'w, 's> = Query<'w, 's, (Entity, &'static Transform, &'static Vitality), With<Zombie>>;

pub(crate) fn relay_chain(id: &str) -> Option<(usize, f32, u32)> {
    match id {
        RELAY => Some((4, 3.35, 750)),
        NINE_LIVES => Some((9, 4.5, 1750)),
        _ => None,
    }
}

fn discharge(
    mut commands: Commands,
    game: Res<GameDefinition>,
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
        if !matches!(
            id,
            SIREN
                | LAST_BROADCAST
                | RELAY
                | NINE_LIVES
                | UNDERTOW
                | MAELSTROM
                | CORONA
                | SOLAR_FLARE
        ) {
            continue;
        }
        // Set off the surface so the impact wall won't occlude the entire effect.
        let mut from = point.move_towards(shot.origin, 0.08);
        let blocked = |center, delta, target| {
            blast_blocked(&query, center, delta, shot.owner, target, |e| {
                targets.contains(e)
            })
        };
        if matches!(id, CORONA | SOLAR_FLARE) {
            // An unobstructed hitscan ends at full range, not on a surface.
            let gun = game.content.weapon(&shot.weapon).expect("Dead Air sidearm");
            if point.distance(shot.origin) >= gun.mechanics.range - 0.001 {
                continue;
            }
            // A compact flash of heat complements the bullet. No lure,
            // vortex or overload: only nearby exposed targets take splash.
            let upgraded = id == SOLAR_FLARE;
            let radius = gun.mechanics.explosion_radius;
            let [inner, outer] = gun.mechanics.explosion_damage.map(|damage| damage as f32);
            for (target, pose, life) in &targets {
                let delta = pose.translation - from;
                let fraction = delta.length() / radius;
                if fraction >= 1.
                    || life.state() != LifeState::ActorAlive
                    || blocked(from, delta, target)
                {
                    continue;
                }
                damage.0.push(Impact {
                    attacker: shot.owner,
                    target,
                    source: ImpactSource::Projectile(shot.weapon.clone()),
                    category: DamageCategory::Fire,
                    point: Some(from),
                    region: HitRegion::None,
                    amount: (inner + (outer - inner) * fraction).round() as u32,
                });
            }
            effects::corona(
                &mut commands,
                from,
                (shot.origin - point).normalize_or_zero(),
                upgraded,
                radius,
            );
            crate::audio::binding(
                &mut commands,
                &game,
                &format!("{id}.explode"),
                crate::audio::SoundSource::World(from),
            );
            continue;
        }
        let Some((jumps, radius, amount)) = relay_chain(id) else {
            let tide = matches!(id, UNDERTOW | MAELSTROM);
            let beacon = commands
                .spawn((
                    SessionEntity,
                    Beacon {
                        owner: shot.owner,
                        weapon: shot.weapon.clone(),
                        remaining: if tide { TIDE_DURATION } else { DELAY },
                        overloaded: false,
                    },
                    Transform::from_translation(from),
                    Visibility::Inherited,
                ))
                .id();
            if tide {
                crate::audio::emit_loop(
                    &mut commands,
                    "wpn_waterstaff_storm",
                    crate::audio::SoundSource::attached(beacon),
                );
                continue;
            }
            commands.entity(beacon).insert(crate::lures::Signal {
                range: if id == LAST_BROADCAST { 13. } else { 10. },
            });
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
        };

        for (pose, mut beacon) in &mut beacons {
            let delta = pose.translation - from;
            if delta.length_squared() <= beacon.current_radius().unwrap_or(1.5).powi(2)
                && !blocked(from, delta, beacon.owner)
            {
                beacon.overloaded = true;
            }
        }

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

// Keep the hull on the deck. The tide steers along a tightening spiral,
// with collisions against walls and the player handled by the character solver.
fn undertow(
    time: Res<Time<Fixed>>,
    fields: Query<(&Transform, &Beacon), Without<Zombie>>,
    mut actors: Query<(
        Entity,
        &mut Transform,
        &mut Zombie,
        &Vitality,
        &Collider,
        &crate::rounds::PopulationKind,
    )>,
    zombies: Query<Entity, With<Zombie>>,
    query: SpatialQuery,
    slide: MoveAndSlide,
) {
    for (pose, field) in &fields {
        let Some(radius) = field.current_radius() else {
            continue;
        };
        let center = pose.translation;
        let filter = crate::environment::actor_solids(zombies.iter());
        for (entity, mut actor, mut zombie, health, body, kind) in &mut actors {
            let delta = actor.translation - center;
            if delta.length_squared() > radius * radius
                || health.state() != LifeState::ActorAlive
                || *kind != crate::rounds::PopulationKind::Ordinary
                || !zombie.completed_emerging()
                || blast_blocked(&query, center, delta, field.owner, entity, |e| {
                    zombies.contains(e)
                })
            {
                continue;
            }
            let radial = delta.with_y(0.).normalize_or_zero();
            let speed = ((delta.xz().length() - 0.8) * 6.).clamp(-2., 6.5);
            let flow = Vec3::Y.cross(radial) * 3. - radial * speed;
            zombie.knockdown(0.2);
            actor.translation = slide
                .move_and_slide(
                    body,
                    actor.translation,
                    actor.rotation,
                    flow,
                    time.delta(),
                    &MoveAndSlideConfig::default(),
                    &filter,
                    |_| MoveAndSlideHitResponse::Accept,
                )
                .position;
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
        // An electrified tide keeps pulling until the pressure wave is ready.
        let tide = beacon.current_radius();
        if beacon.remaining > 0. && (!beacon.overloaded || tide.is_some()) {
            continue;
        }
        let center = pose.translation;
        let (mut radius, amount) = match beacon.weapon.0.as_str() {
            UNDERTOW => (3.75, 4200),
            MAELSTROM => (5.5, 12000),
            LAST_BROADCAST => (7., 9000),
            _ => (5., 3000),
        };
        if beacon.overloaded {
            radius = tide.unwrap_or(radius);
        }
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
            .weapon_named(if tide.is_some() {
                "weapon.staff_water_zm"
            } else {
                "weapon.staff_air_zm"
            })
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
    fn unshipped_receivers_are_excluded_from_the_live_inventory() {
        let mut game = test_support::armed_game();
        install(&mut game);
        for id in [RIPTIDE, CUTLASS, MORSE, HARPOON, CORONA] {
            let has_model = models::is_custom(&WeaponId(id.into()));
            assert_eq!(game.content.weapon_named(id).is_some(), has_model);
        }
        for id in [RELAY, SIREN, UNDERTOW] {
            let weapon = game.content.weapon_named(id).unwrap();
            if !models::is_custom(&weapon.id) {
                assert!(weapon.name.ends_with(" kit)"));
                assert!(weapon.presentation.is_some());
            }
        }
    }

    #[test]
    fn custom_assemblies_upgrade_with_independent_ammo() {
        let mut game = test_support::armed_game();
        game.audio
            .bindings
            .clone_from(&test_support::AUDIO.audio.bindings);
        install_test_profiles(&mut game);
        for (base, packed) in [
            (RELAY, NINE_LIVES),
            (SIREN, LAST_BROADCAST),
            (UNDERTOW, MAELSTROM),
            (RIPTIDE, WHITEWATER),
            (CUTLASS, BROADSIDE),
            (MORSE, MAYDAY),
            (HARPOON, LEVIATHAN),
            (CORONA, SOLAR_FLARE),
        ] {
            let gun = game.content.weapon_named(base).unwrap();
            assert_eq!(gun.upgraded.as_ref().unwrap().0, packed);
            let upgrade = game.content.weapon_named(packed).unwrap();
            assert!(upgrade.upgraded.is_none());
            assert!(upgrade.reserve > gun.reserve);
            for weapon in [gun, upgrade] {
                if models::is_custom(&weapon.id) {
                    let presentation = game
                        .content
                        .presentation(weapon.presentation.as_ref().unwrap())
                        .unwrap();
                    assert_eq!(weapon.presentation, weapon.pickup);
                    assert!(
                        presentation
                            .scene
                            .as_deref()
                            .unwrap()
                            .ends_with("/models/socket.gltf#Scene0")
                    );
                    assert!(weapon.model_parts.is_empty() && weapon.pickup_parts.is_empty());
                } else {
                    assert!(weapon.name.ends_with(" kit)"));
                }
                assert!(weapon.staff_tier().is_none());
                assert_eq!(weapon.category, DamageCategory::Bullet);
                assert!(weapon.ammo_group.is_none());
                assert!(weapon.effects.tracer.is_some());
                assert!(weapon.effects.flash_offset[0] > 0.);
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

    #[test]
    fn morse_completes_one_burst_per_press_while_riptide_keeps_firing() {
        let mut game = test_support::armed_game();
        install_test_profiles(&mut game);
        for id in [MORSE, MAYDAY, RIPTIDE, WHITEWATER] {
            let gun = game.content.weapon_named(id).unwrap();
            let mut inventory = WeaponInventory::default();
            inventory.grant(gun).unwrap();
            for frame in 0..64 {
                inventory.tick(
                    1. / 64.,
                    WeaponIntent {
                        pressed: frame == 0,
                        held: true,
                        ..default()
                    },
                    &game.content.weapons,
                );
            }
            let spent = gun.magazine - inventory.active().unwrap().magazine;
            if matches!(id, MORSE | MAYDAY) {
                assert_eq!(spent, 4);
            } else {
                assert!(spent >= 15);
            }
        }
    }

    #[test]
    fn cutlass_trades_range_for_pellets_and_harpoon_keeps_precision_at_distance() {
        use crate::weapons::damage_at;
        let mut game = test_support::armed_game();
        install_test_profiles(&mut game);
        for (shotgun, rifle) in [(CUTLASS, HARPOON), (BROADSIDE, LEVIATHAN)] {
            let close = game.content.weapon_named(shotgun).unwrap();
            let long = game.content.weapon_named(rifle).unwrap();
            assert!(close.mechanics.shell_reload && close.mechanics.pellets >= 7);
            assert!(damage_at(close, 18., HitRegion::Torso) * 7 < close.damage);
            assert!(long.mechanics.penetration.is_some());
            assert_eq!(damage_at(long, 60., HitRegion::Head), long.damage * 5);
        }
    }

    fn range() -> App {
        let mut app = test_support::fixed_physics_app();
        let mut game = test_support::armed_game();
        install_test_profiles(&mut game);
        app.insert_resource(game)
            .init_resource::<DamageQueue>()
            .add_message::<Shot>()
            .add_message::<crate::actions::Rumble>()
            .add_systems(FixedUpdate, (discharge, undertow, collapse).chain());
        app.update();
        app
    }

    #[test]
    fn corona_heat_falls_off_stops_at_walls_and_is_not_duplicated_by_double_tap() {
        use avian3d::prelude::RigidBody;
        let mut app = range();
        let near = zombie(&mut app, 0.5);
        let far = zombie(&mut app, 2.);
        let edge = zombie(&mut app, 2.8);
        zombie(&mut app, -1.5);
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(0.1, 3., 3.),
            Transform::from_xyz(-1., 0., 0.),
        ));
        app.update();
        for (id, count) in [(CORONA, 2), (SOLAR_FLARE, 3)] {
            let mut copy = Shot::pulse(
                Entity::PLACEHOLDER,
                &WeaponId(id.into()),
                Vec3::Z,
                Vec3::ZERO,
            );
            copy.muzzle = false;
            app.world_mut().write_message(copy);
            fire(&mut app, id);
            let mut damage = app.world_mut().resource_mut::<DamageQueue>();
            assert_eq!(damage.0.len(), count);
            damage
                .0
                .sort_by_key(|impact| std::cmp::Reverse(impact.amount));
            for (hit, expected) in damage.0.drain(..).zip([near, far, edge]) {
                assert_eq!(hit.target, expected);
                assert_eq!(hit.category, DamageCategory::Fire);
                assert_eq!(hit.source.id(), id);
            }
        }
        assert_eq!(
            app.world_mut().query::<&Beacon>().iter(app.world()).count(),
            0
        );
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

    #[test]
    fn tide_spirals_ordinary_zombies_only_and_cannot_pull_through_walls() {
        use crate::rounds::PopulationKind;
        use avian3d::prelude::RigidBody;
        let mut app = range();
        let near = zombie(&mut app, 4.);
        let blocked = zombie(&mut app, 6.);
        let heavy = zombie(&mut app, -3.);
        for (entity, kind) in [
            (near, PopulationKind::Ordinary),
            (blocked, PopulationKind::Ordinary),
            (heavy, PopulationKind::Special),
        ] {
            app.world_mut()
                .entity_mut(entity)
                .insert((kind, Collider::sphere(0.25)));
        }
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(0.2, 3., 3.),
            Transform::from_xyz(5., 0., 0.),
        ));
        app.update();
        fire(&mut app, UNDERTOW);
        let pos = |id| app.world().get::<Transform>(id).unwrap().translation;
        assert!(pos(near).x < 4. && pos(near).z < 0.);
        assert_eq!(pos(blocked), Vec3::X * 6.);
        assert_eq!(pos(heavy), Vec3::X * -3.);
        assert!(app.world().resource::<DamageQueue>().0.is_empty());
    }

    #[test]
    fn relay_conducts_through_the_whole_tide_without_cutting_the_pull_short() {
        for (gun, amount) in [(UNDERTOW, 8400), (MAELSTROM, 24000)] {
            let mut app = range();
            let target = zombie(&mut app, 6.);
            fire(&mut app, gun);
            fire(&mut app, RELAY);
            assert!(app.world().resource::<DamageQueue>().0.is_empty());
            let mut fields = app.world_mut().query::<&mut Beacon>();
            let mut field = fields.single_mut(app.world_mut()).unwrap();
            assert!(field.overloaded);
            field.remaining = 0.;
            app.update();
            let damage = app.world().resource::<DamageQueue>();
            assert_eq!(damage.0.len(), 1);
            assert_eq!(damage.0[0].target, target);
            assert_eq!(damage.0[0].amount, amount);
            assert_eq!(damage.0[0].category, DamageCategory::Lightning);
        }
    }
}
