use super::{StaffPuzzles, native_rotation, puzzle_good, source, stage_feedback};
use crate::{
    gameplay::SessionEntity,
    input::GameInput,
    interactions::InteractionFocus,
    life::{LifeState, Vitality},
    player::Player,
    weapons::{WeaponAction, WeaponInventory},
};
use bevy::prelude::*;

#[derive(Component)]
#[require(Visibility)]
pub(super) struct PianoKey {
    note: &'static str,
    playing: Option<Playing>,
}

struct Playing {
    sound: Entity,
    fx: Entity,
}

impl PianoKey {
    fn stop(&mut self, commands: &mut Commands) {
        if let Some(playing) = self.playing.take() {
            commands.entity(playing.sound).try_despawn();
            commands.entity(playing.fx).try_despawn();
        }
    }
}

#[derive(Component)]
pub(crate) struct Relay(pub(crate) String);
#[derive(Component)]
pub(crate) struct RelayState {
    base: Quat,
    from: Quat,
    to: Quat,
    pub(super) remaining: f32,
    chain_index: Option<usize>,
    power: Power,
    sound: Option<Entity>,
    fx: Option<Entity>,
}

pub(super) fn spawn(
    commands: &mut Commands,
    puzzles: &mut StaffPuzzles,
    game: &crate::assets::GameDefinition,
    server: &AssetServer,
) {
    for (name, value) in [
        ("bunker", 2),
        ("tank_platform", 1),
        ("start", 3),
        ("elec", 1),
        ("ruins", 3),
        ("air", 0),
        ("ice", 1),
        ("village", 1),
    ] {
        puzzles.relays.insert(name.into(), value);
    }
    for (note, point) in source::KEYS {
        commands.spawn((
            SessionEntity,
            PianoKey {
                note,
                playing: None,
            },
            Transform::from_translation(Vec3::from_array(*point)),
        ));
    }
    for ((name, point), yaw) in source::RELAYS
        .iter()
        .zip([0_f32, 0., 282.6, 90., 270., 0., 14.5, 180.])
    {
        let base = native_rotation(0., yaw, 0.);
        let rotation = base
            * Quat::from_rotation_z(-(puzzles.relays[*name] as f32) * std::f32::consts::FRAC_PI_2);
        let mut entity = commands.spawn((
            SessionEntity,
            Relay((*name).into()),
            RelayState {
                base,
                from: rotation,
                to: rotation,
                remaining: 0.,
                chain_index: RELAY_CHAIN.iter().position(|(id, _)| id == name),
                power: Power::Off,
                sound: None,
                fx: None,
            },
            Transform::from_translation(Vec3::from_array(*point)).with_rotation(rotation),
        ));
        if let Some(scene) = crate::assets::native_scene(game, "p6_zm_tm_rotary_switch") {
            entity.insert(WorldAssetRoot(server.load(scene.clone())));
        }
    }
}

const RELAY_CHAIN: [(&str, u8); 7] = [
    ("elec", 0),
    ("ice", 3),
    ("village", 2),
    ("air", 2),
    ("start", 1),
    ("tank_platform", 0),
    ("ruins", 2),
];

#[cfg(feature = "dev-tools")]
pub(super) fn solve_relays(world: &mut World) {
    world
        .resource_mut::<StaffPuzzles>()
        .relays
        .extend(RELAY_CHAIN.map(|(name, n)| (name.to_owned(), n)));
    for (state, mut pose) in world
        .query::<(&RelayState, &mut Transform)>()
        .iter_mut(world)
    {
        if let Some(index) = state.chain_index {
            let (_, n) = RELAY_CHAIN[index];
            pose.rotation =
                state.base * Quat::from_rotation_z(-(n as f32) * std::f32::consts::FRAC_PI_2);
        }
    }
}

const CHORDS: [[&str; 3]; 3] = [["a", "c", "e"], ["e", "g", "b"], ["d", "f", "a"]];

pub(super) fn piano(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut puzzles: ResMut<StaffPuzzles>,
    mut impacts: MessageReader<crate::projectiles::ProjectileImpact>,
    mut keys: Query<(Entity, &mut PianoKey, &Transform)>,
    players: Query<(Entity, &Transform, &WeaponInventory), With<Player>>,
) {
    let previous = puzzles.ringing;
    puzzles.ringing = (previous - time.delta_secs()).max(0.);
    if previous > 0. && puzzles.ringing == 0. {
        for (_, mut key, _) in &mut keys {
            key.stop(&mut commands);
        }
        if puzzles.chords == CHORDS.len() {
            puzzles.first[3] = true;
            stage_feedback(&mut commands, 3, 0, Vec3::ZERO);
        }
    }
    let occupied = players.iter().any(|(_, p, _)| {
        (p.translation - Vec3::new(262.636, -7.9756, 200.8124))
            .xz()
            .length_squared()
            < 45.72_f32.powi(2)
    });
    for hit in impacts.read() {
        if !occupied
            || puzzles.first[3]
            || puzzles.ringing > 0.
            || hit.weapon.0 != "weapon.staff_lightning_zm"
        {
            continue;
        }
        let Some((entity, key, _)) = keys
            .iter()
            .filter(|(_, _, p)| p.translation.distance_squared(hit.point) <= 0.508_f32.powi(2))
            .min_by(|a, b| {
                a.2.translation
                    .distance_squared(hit.point)
                    .total_cmp(&b.2.translation.distance_squared(hit.point))
            })
        else {
            continue;
        };
        if key.playing.is_some() {
            continue;
        }
        // Mutate keys immediately so later impacts in this step see earlier notes.
        let count = keys
            .iter()
            .filter(|(_, key, _)| key.playing.is_some())
            .count();
        if count == 3 {
            for (_, mut key, _) in &mut keys {
                key.stop(&mut commands);
            }
        }
        let (_, mut key, _) = keys.get_mut(entity).expect("key selected from this query");
        let sound = crate::audio::emit_loop(
            &mut commands,
            format!("zmb_kbd_{}", key.note),
            crate::audio::SoundSource::attached(entity),
        );
        let fx = crate::native_fx::attach(
            &mut commands,
            "maps/zombie_tomb/fx_tomb_puzzle_elec_sparks",
            entity,
            Transform::IDENTITY,
        );
        key.playing = Some(Playing { sound, fx });
        if count != 2 {
            continue;
        }
        if keys
            .iter()
            .filter(|(_, key, _)| key.playing.is_some())
            .all(|(_, key, _)| CHORDS[puzzles.chords].contains(&key.note))
        {
            puzzles.chords += 1;
            puzzles.ringing = 4.;
            for (player, _, inventory) in &players {
                if inventory
                    .owned()
                    .any(|(_, weapon)| weapon.definition.0 == "weapon.staff_lightning_zm")
                {
                    puzzle_good(&mut commands, player);
                }
            }
        } else {
            puzzles.rejected += 1;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Power {
    Off,
    Spark,
    Sending,
}

fn relay_power(puzzles: &StaffPuzzles) -> [Power; RELAY_CHAIN.len()] {
    let mut power = [Power::Off; RELAY_CHAIN.len()];
    if puzzles.first[3] && !puzzles.second[3] {
        for (output, (name, value)) in power.iter_mut().zip(RELAY_CHAIN) {
            if puzzles.relays.get(name) != Some(&value) {
                *output = Power::Spark;
                break;
            }
            *output = Power::Sending;
        }
    }
    power
}

pub(super) fn power_relays(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut puzzles: ResMut<StaffPuzzles>,
    mut relays: Query<(Entity, &mut RelayState, &mut Transform), (With<Relay>, Without<Player>)>,
) {
    let powered = relay_power(&puzzles);
    if powered.last() == Some(&Power::Sending) {
        puzzles.second[3] = true;
        stage_feedback(&mut commands, 3, 1, Vec3::ZERO);
    }
    for (entity, mut state, mut pose) in &mut relays {
        if state.remaining > 0. {
            state.remaining = (state.remaining - time.delta_secs()).max(0.);
            pose.rotation = state.from.slerp(state.to, 1. - state.remaining / 0.1);
        }
        let power = state.chain_index.map_or(Power::Off, |i| powered[i]);
        if power != state.power {
            if let Some(sound) = state.sound.take() {
                commands.entity(sound).try_despawn();
            }
            if let Some(fx) = state.fx.take() {
                commands.entity(fx).try_despawn();
            }
            if power == Power::Spark {
                state.fx = Some(crate::native_fx::attach(
                    &mut commands,
                    "maps/zombie_tomb/fx_tomb_sparks",
                    entity,
                    Transform::from_xyz(0., 0., -0.0254)
                        .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                ));
            }
            if power != Power::Off {
                state.sound = Some(crate::audio::emit_loop(
                    &mut commands,
                    if power == Power::Sending {
                        "zmb_squest_elec_switch_hum"
                    } else {
                        "zmb_squest_elec_switch_spark"
                    },
                    crate::audio::SoundSource::attached(entity),
                ));
            }
            state.power = power;
        }
    }
}
pub(crate) fn relay(
    mut commands: Commands,
    input: Res<GameInput>,
    settings: Res<crate::input::ControlSettings>,
    mut puzzles: ResMut<StaffPuzzles>,
    mut focus: ResMut<InteractionFocus>,
    mut targets: Query<(Entity, &Relay, &Transform, &mut RelayState), Without<Player>>,
    players: Query<(
        Entity,
        &Player,
        &Transform,
        &Vitality,
        &WeaponInventory,
        Has<crate::perks::PerkDrinking>,
        Option<&crate::actions::HandReservation>,
    )>,
) {
    if !input.continuing_use() {
        puzzles.latched = false;
    }
    let Ok((owner, _, _, health, inventory, drinking, reservation)) = players.single() else {
        return;
    };
    if health.state() != LifeState::Standing || puzzles.second[3] {
        return;
    }
    let Some((entity, relay, _, _)) = focus.target.and_then(|e| targets.get(e).ok()) else {
        return;
    };
    let relay = relay.0.as_str();
    focus.prompt = format!(
        "Press {} to rotate electrical panel ({})",
        settings.label(crate::input::Action::Interact),
        puzzles.relays[relay]
    );
    if !input.use_held
        || puzzles.latched
        || drinking
        || reservation.is_some()
        || inventory.action != WeaponAction::Ready
    {
        return;
    }
    puzzles.latched = true;
    let position = puzzles.relays.get_mut(relay).expect("registered panel");
    *position = (*position + 1) % 4;
    let orientation = *position;
    if (relay == "tank_platform" && orientation == 0) || (relay == "ice" && orientation == 3) {
        puzzle_good(&mut commands, owner);
    }
    if let Ok((_, _, pose, mut state)) = targets.get_mut(entity) {
        state.from = pose.rotation;
        state.to =
            state.base * Quat::from_rotation_z(-(orientation as f32) * std::f32::consts::FRAC_PI_2);
        state.remaining = 0.1;
    }
    crate::audio::emit(
        &mut commands,
        "zmb_squest_elec_switch",
        crate::audio::SoundSource::attached(entity),
    );
    focus.accepted += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_power_stops_at_first_incorrect_switch() {
        use Power::*;
        let mut puzzles = StaffPuzzles::default();
        puzzles
            .relays
            .extend(RELAY_CHAIN.map(|(name, n)| (name.to_string(), n)));
        assert_eq!(relay_power(&puzzles), [Off; 7]);
        puzzles.first[3] = true;
        assert_eq!(relay_power(&puzzles), [Sending; 7]);
        puzzles.relays.insert("village".into(), 0);
        assert_eq!(
            relay_power(&puzzles),
            [Sending, Sending, Spark, Off, Off, Off, Off]
        );
        puzzles.second[3] = true;
        assert_eq!(relay_power(&puzzles), [Off; 7]);
    }

    #[test]
    fn ringing_expiry_releases_key_sound_and_sparks() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let mut clock = Time::<Fixed>::from_hz(60.);
        clock.advance_by(std::time::Duration::from_millis(50));
        world.insert_resource(clock);
        world.init_resource::<Messages<crate::projectiles::ProjectileImpact>>();
        world.insert_resource(StaffPuzzles {
            ringing: 0.1,
            chords: 1,
            ..default()
        });
        let sound = world.spawn_empty().id();
        let fx = world.spawn_empty().id();
        let entity = world
            .spawn((
                PianoKey {
                    note: "a",
                    playing: Some(Playing { sound, fx }),
                },
                Transform::IDENTITY,
            ))
            .id();
        world
            .entity_mut(fx)
            .insert((ChildOf(entity), Visibility::Inherited));
        assert!(world.entity(entity).contains::<InheritedVisibility>());
        world.run_system_once(piano).unwrap();
        assert!(world.get::<PianoKey>(entity).unwrap().playing.is_some());
        world.run_system_once(piano).unwrap();
        assert!(world.get::<PianoKey>(entity).unwrap().playing.is_none());
        assert!(world.get_entity(sound).is_err());
        assert!(world.get_entity(fx).is_err());
    }

    #[test]
    fn piano_keys_have_unique_notes_and_cover_all_chords() {
        let mut notes = std::collections::BTreeSet::new();
        for (note, _) in source::KEYS {
            assert!(notes.insert(*note));
        }
        assert!(CHORDS.into_iter().flatten().all(|n| notes.contains(n)));
    }
}
