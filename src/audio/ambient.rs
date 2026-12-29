use super::*;
use crate::{
    environment::{
        triggers::{ListenerContacts, SoundSensor, scan_listener},
        weather::Weather,
    },
    player::Player,
    session::SessionSetup,
};
use bevy::ecs::schedule::common_conditions::not;

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Package {
    tone: Option<String>,
    fades: [f32; 2],
    elements: Vec<Element>,
    snapshot: Option<u32>,
}

#[derive(Clone, Deserialize)]
struct Element {
    alias: String,
    delay: [f32; 2],
    distance: [f32; 2],
}

#[derive(Resource, Default)]
pub(super) struct Listener {
    tone: Option<Entity>,
    snapshot: Option<(u32, Entity)>,
    afterlife: Option<(u32, Entity)>,
    delays: Vec<f32>,
}

impl Listener {
    pub(super) fn snapshot(&self, listener: Vec3, paused: bool) -> Option<DuckVoice> {
        let (profile, entity) = self.afterlife.or(self.snapshot)?;
        Some(DuckVoice {
            entity,
            profile,
            position: listener,
            seconds: 0.,
            looping: true,
            playing: true,
            audible: true,
            paused,
        })
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Listener>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            reset
                .in_set(SessionSetup::Prepare)
                .run_if(not(crate::maps::origins_only)),
        )
        .add_systems(
            FixedUpdate,
            listen
                .after(scan_listener)
                .run_if(in_state(GameState::Playing))
                .run_if(not(crate::maps::origins_only)),
        );
}

fn reset(mut weather: ResMut<Weather>, mut listener: ResMut<Listener>) {
    weather.ambient_room.clear();
    *listener = Listener::default();
}

fn delay(element: &Element, mixer: &mut Mixer) -> f32 {
    let [min, max] = element.delay;
    min + (max - min) * mixer.random() as f32 / 32768.
}

fn listen(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    whos_who: Option<Res<crate::maps::WhosWhoVision>>,
    mut weather: ResMut<Weather>,
    mut listener: ResMut<Listener>,
    mut mixer: ResMut<Mixer>,
    players: Query<(Entity, &Player, &Transform)>,
    contacts: Res<ListenerContacts>,
    sensors: Query<&SoundSensor>,
    exists: Query<()>,
) {
    let Ok((entity, player, pose)) = players.single() else {
        return;
    };
    let audio = &game.audio;
    if whos_who.is_some_and(|state| state.active) {
        if listener.afterlife.is_none() {
            let profile = audio
                .ducks
                .iter()
                .find_map(|(&id, profile)| (profile.name == "zmb_duck_ww").then_some(id))
                .expect("Die Rise missing Who's Who duck profile");
            emit(
                &mut commands,
                "evt_ww_activate",
                SoundSource::World(Vec3::ZERO),
            );
            let looper = emit_loop(
                &mut commands,
                "evt_ww_looper",
                SoundSource::World(Vec3::ZERO),
            );
            listener.afterlife = Some((profile, looper));
        }
    } else if let Some((_, looper)) = listener.afterlife.take() {
        commands.entity(looper).try_despawn();
        emit(
            &mut commands,
            "evt_ww_deactivate",
            SoundSource::World(Vec3::ZERO),
        );
    }
    if audio.ambient.is_empty() {
        return;
    }
    let room = contacts
        .rooms(&sensors)
        .filter_map(|room| {
            let name = room.name.as_deref()?;
            audio
                .ambient
                .contains_key(name)
                .then_some((room.priority, name))
        })
        .min()
        .map_or(audio.default_room.as_str(), |(_, name)| name);
    let Some((room, package)) = audio.ambient.get_key_value(room) else {
        return;
    };
    if room != &weather.ambient_room {
        let previous = audio.ambient.get(&weather.ambient_room);
        if previous.and_then(|old| old.tone.as_ref()) != package.tone.as_ref() {
            if let (Some(old), Some(sound)) = (previous, listener.tone.take()) {
                fade_out(&mut commands, sound, old.fades[1]);
            }
        }
        if listener.snapshot.map(|(id, _)| id) != package.snapshot {
            if let Some((_, old)) = listener.snapshot.take() {
                commands.entity(old).try_despawn();
            }
            if let Some(id) = package.snapshot {
                listener.snapshot = Some((id, commands.spawn(SessionEntity).id()));
            }
        }
        listener.delays.clear();
        listener
            .delays
            .extend(package.elements.iter().map(|e| delay(e, &mut mixer)));
        weather.ambient_room.clone_from(room);
    }
    if let Some(alias) = &package.tone
        && audio.aliases.contains_key(alias)
        && listener.tone.is_none_or(|id| !exists.contains(id))
    {
        let sound = emit_loop(&mut commands, alias.clone(), SoundSource::attached(entity));
        if package.fades[0] > 0. {
            commands.entity(sound).insert(SoundFade {
                duration: package.fades[0],
                remaining: package.fades[0],
                out: false,
            });
        }
        listener.tone = Some(sound);
    }
    for (timer, element) in listener.delays.iter_mut().zip(&package.elements) {
        *timer -= time.delta_secs();
        if *timer > 0. {
            continue;
        }
        let [min, max] = element.distance;
        let range = ((max - min) / crate::assets::SOURCE_UNIT_METERS).round() as u32;
        let distance =
            min + (mixer.random() % range.max(1)) as f32 * crate::assets::SOURCE_UNIT_METERS;
        let angle = (mixer.random() % 359) as f32;
        let forward = pose.rotation * Vec3::NEG_Z;
        let offset = Quat::from_rotation_y(angle.to_radians()) * forward * distance;
        emit(
            &mut commands,
            element.alias.clone(),
            SoundSource::World(player.eye(pose) + offset),
        );
        *timer = delay(element, &mut mixer);
    }
}

#[test]
fn overlapping_rooms_respect_map_priority_and_leave_no_stale_contacts() {
    use crate::{
        environment::{
            triggers::{AmbientRoom, TRIGGER_LAYER},
            weather,
        },
        test_support,
    };
    use avian3d::prelude::{Collider, CollisionLayers, LayerMask, Sensor};
    use bevy::ecs::system::RunSystemOnce;
    let mut app = test_support::fixed_physics_app();
    let mut game = test_support::GAME.clone();
    game.audio.ambient = ["open", "tunnel", "cave"]
        .map(|name| (name.into(), Package::default()))
        .into();
    game.audio.default_room = "open".into();
    app.insert_resource(game)
        .init_resource::<Weather>()
        .init_resource::<ListenerContacts>()
        .init_resource::<Mixer>()
        .init_resource::<Listener>();
    let player = app
        .world_mut()
        .spawn((
            test_support::standing_player(1.8, 1.65),
            Transform::IDENTITY,
            Collider::sphere(0.25),
        ))
        .id();
    for (priority, name) in [(1, "tomb_overhang"), (2, "tunnel"), (2, "cave")] {
        app.world_mut().spawn((
            Transform::IDENTITY,
            Collider::cuboid(2., 2., 2.),
            CollisionLayers::new(TRIGGER_LAYER, LayerMask::NONE),
            Sensor,
            SoundSensor::Room(AmbientRoom {
                name: Some(name.into()),
                priority,
                indoor: false,
            }),
        ));
    }
    app.update();
    app.update();
    let world = app.world_mut();
    world.run_system_once(scan_listener).unwrap();
    assert_eq!(world.resource::<ListenerContacts>().0.len(), 3);
    // Origins uses the highest-priority sensor, even without a room tone.
    world.run_system_once(weather::tick).unwrap();
    assert_eq!(world.resource::<Weather>().ambient_room, "tomb_overhang");
    // Other maps ignore unlisted rooms, breaking priority ties by name.
    world.run_system_once(listen).unwrap();
    assert_eq!(world.resource::<Weather>().ambient_room, "cave");
    world.get_mut::<Transform>(player).unwrap().translation.x = 4.;
    world.run_system_once(scan_listener).unwrap();
    assert!(world.resource::<ListenerContacts>().0.is_empty());
    world.run_system_once(listen).unwrap();
    assert_eq!(world.resource::<Weather>().ambient_room, "open");
}
