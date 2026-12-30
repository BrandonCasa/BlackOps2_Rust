//! Movement belongs to a pawn, independently of the number or readiness of its rigs.
use super::{Cue, Library, Variation, mix};
use crate::{
    assets::{ENGINE_SURFACES, WorldCollider},
    audio::{self, Alias, Channel},
    environment::{Footstep, player_solids},
    life::Vitality,
    movement::{SprintState, physics::SurfaceFlags},
    multiplayer::{
        combat::{Effect, LocalPlayer, MovementCue, Soldier, health},
        rules::{MatchRules, Phase},
    },
    origins::SoundDefinition,
    player::Player,
};
use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;
use serde::{Deserialize, de};
use std::{collections::HashMap, path::Path};

const DEFAULT_STEP: &str = "fly_step_run_plr_default";

#[derive(Deserialize)]
struct Catalog {
    audio: Foley,
    sounds: Vec<SoundDefinition>,
}

#[derive(Deserialize)]
struct Foley {
    #[serde(deserialize_with = "movement_aliases")]
    aliases: HashMap<String, Alias>,
}

// Load movement layers and three attenuation profiles without building unrelated banks.
fn movement_aliases<'de, D: de::Deserializer<'de>>(
    deserializer: D,
) -> Result<HashMap<String, Alias>, D::Error> {
    struct Visitor;
    impl<'de> de::Visitor<'de> for Visitor {
        type Value = HashMap<String, Alias>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a sound alias dictionary")
        }
        fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut aliases = HashMap::new();
            while let Some(name) = map.next_key::<String>()? {
                if is_movement(&name) || mix::PROFILES.contains(&name.as_str()) {
                    aliases.insert(name, map.next_value()?);
                } else {
                    map.next_value::<de::IgnoredAny>()?;
                }
            }
            Ok(aliases)
        }
    }
    deserializer.deserialize_map(Visitor)
}

fn is_movement(name: &str) -> bool {
    matches!(
        name,
        "fly_prone_n_mantle_npc" | "fly_dtp_launch_plr" | "fly_dtp_launch_npc"
    ) || [
        "fly_gear_",
        "fly_weight_",
        "fly_cloth_",
        "fly_step_",
        "fly_dtp_land_",
        "fly_land_",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
        && !name.contains("zombie")
}

pub(in crate::multiplayer::arsenal) fn load(root: &Path, library: &mut Library) {
    let path = root.join("audio.json");
    if library.sounds.contains_key(DEFAULT_STEP) || !path.is_file() || !root.join("sound").is_dir()
    {
        return;
    }
    let mut catalog: Catalog = match crate::origins::try_read(&path) {
        Ok(catalog) => catalog,
        Err(error) => {
            warn!("Skipping optional movement sounds: {error}");
            return;
        }
    };
    mix::bind_profiles(library, &mut catalog.audio.aliases);
    let sounds: HashMap<_, _> = catalog.sounds.iter().map(|s| (&s.id, s)).collect();
    let mut installed = HashMap::new();
    for (name, alias) in catalog.audio.aliases {
        if library.sounds.contains_key(&name) {
            continue;
        }
        let mut rows = Vec::new();
        for layer in alias.native {
            if layer.channel != Channel::Effects {
                continue;
            }
            let secondary = layer.secondary.filter(|key| is_movement(key));
            let source = layer.sound.as_ref().and_then(|id| sounds.get(id).copied());
            if source.is_none() && secondary.is_none() {
                continue;
            }
            if let Some(source) = source
                && (source.looping
                    || !source.path.starts_with("sound/")
                    || !*installed
                        .entry(&source.path)
                        .or_insert_with(|| root.join(&source.path).is_file()))
            {
                continue;
            }
            rows.push(Variation {
                file: source.map(|s| s.path.clone()),
                secondary,
                weight: layer.probability.into(),
                gain: source.map_or(0., |s| (s.volume + layer.volume_max) * 0.5),
                rate: source.map_or(1., |s| (s.pitch[0] + s.pitch[1]) * 0.5),
                distance: source.map_or([0.; 2], |s| [s.distance_min, s.distance]),
                curves: layer.spatial.then(|| std::sync::Arc::new(layer.curves)),
                delay: layer.delay,
                looping: false,
            });
        }
        if !rows.is_empty() {
            library.sounds.insert(name, rows);
        }
    }
}

#[cfg(feature = "dev-tools")]
#[derive(Component, Clone, Copy)]
pub(super) struct Voice(u64);

#[cfg(feature = "dev-tools")]
#[derive(serde::Serialize)]
struct Event {
    seq: u64,
    id: u32,
    kind: MovementCue,
    alias: String,
    local: bool,
    gain: f32,
    started: bool,
}

#[cfg(feature = "dev-tools")]
#[derive(Default, Resource)]
pub(in crate::multiplayer::arsenal) struct Trace(std::collections::VecDeque<Event>);

#[cfg(feature = "dev-tools")]
impl Trace {
    pub(super) fn record(&mut self, cue: &Cue, gain: f32) -> Option<Voice> {
        let (id, kind) = cue.movement?;
        let seq = self.0.back().map_or(1, |last| last.seq + 1);
        if self.0.len() == 64 {
            self.0.pop_front();
        }
        self.0.push_back(Event {
            seq,
            id,
            kind,
            alias: cue.alias.clone(),
            local: cue.local,
            gain,
            started: false,
        });
        Some(Voice(seq))
    }
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer::arsenal) fn install_trace(app: &mut App) {
    super::trace::install(app);
    app.init_resource::<Trace>().add_observer(
        |added: On<Add<AudioSink>>, voices: Query<&Voice>, mut trace: ResMut<Trace>| {
            if let Ok(voice) = voices.get(added.entity)
                && let Some(event) = trace.0.iter_mut().rev().find(|e| e.seq == voice.0)
            {
                event.started = true;
            }
        },
    );
}

#[cfg(feature = "dev-tools")]
pub(in crate::multiplayer::arsenal) fn inspect(world: &World) -> serde_json::Value {
    serde_json::json!({
        "available": world.resource::<Library>().sounds.contains_key(DEFAULT_STEP),
        "recent": world.resource::<Trace>().0,
    })
}

fn alias(kind: MovementCue, local: bool, gait: &str, surface: &str) -> String {
    let who = if local { "plr" } else { "npc" };
    match kind {
        MovementCue::Step | MovementCue::Jump => format!("fly_step_{gait}_{who}_{surface}"),
        MovementCue::Mantle if local => "fly_gear_mantle_plr".into(),
        MovementCue::Mantle => "fly_prone_n_mantle_npc".into(),
        MovementCue::Land => format!("fly_land_{who}_{surface}"),
        MovementCue::DiveLaunch => format!("fly_dtp_launch_{who}"),
        MovementCue::DiveLand => format!("fly_dtp_land_{who}_{surface}"),
    }
}

#[test]
fn movement_uses_player_and_world_foley_without_unrelated_banks() {
    use MovementCue::*;
    for (kind, local, expected) in [
        (Step, true, "fly_step_sprint_plr_grass"),
        (Jump, false, "fly_step_sprint_npc_grass"),
        (Land, true, "fly_land_plr_grass"),
        (Mantle, true, "fly_gear_mantle_plr"),
        (Mantle, false, "fly_prone_n_mantle_npc"),
        (DiveLaunch, false, "fly_dtp_launch_npc"),
        (DiveLand, true, "fly_dtp_land_plr_grass"),
    ] {
        assert_eq!(alias(kind, local, "sprint", "grass"), expected);
        assert!(is_movement(expected));
    }
    let bank: Foley = serde_json::from_str(
        r#"{"aliases":{
        "wpn_fire":null, "fly_land_npc_zombie":null, "fly_step_zombie":null,
        "fly_step_run_plr_default":{"native":[]}
    }}"#,
    )
    .unwrap();
    assert_eq!(bank.aliases.len(), 1);
    assert!(bank.aliases.contains_key(DEFAULT_STEP));
}

#[cfg(all(test, feature = "dev-tools"))]
#[test]
fn only_primary_movement_voices_enter_the_bounded_audio_trace() {
    let mut trace = Trace::default();
    let mut cue = Cue::new(Entity::PLACEHOLDER, DEFAULT_STEP, true);
    assert!(trace.record(&cue, 1.).is_none());
    cue.movement = Some((4, MovementCue::Step));
    for seq in 1..=65 {
        assert_eq!(trace.record(&cue, 0.5).unwrap().0, seq);
    }
    assert_eq!(trace.0.len(), 64);
    assert_eq!(trace.0.front().unwrap().seq, 2);
    assert!(trace.0.iter().all(|event| event.id == 4 && !event.started));
}

pub(in crate::multiplayer::arsenal) fn queue(
    mut steps: MessageReader<Footstep>,
    mut effects: MessageReader<Effect>,
    mut cues: MessageWriter<Cue>,
    rules: Res<MatchRules>,
    library: Res<Library>,
    players: Query<(
        Entity,
        &Soldier,
        &Player,
        &Transform,
        &SprintState,
        &Vitality,
        Has<LocalPlayer>,
    )>,
    ground: SpatialQuery,
    surfaces: Query<&SurfaceFlags, With<WorldCollider>>,
) {
    if steps.is_empty() && effects.is_empty() {
        return;
    }
    let Some((_, listener, _, pose, ..)) = players
        .iter()
        .find(|(.., local)| *local)
        .filter(|_| rules.phase == Phase::Playing && library.sounds.contains_key(DEFAULT_STEP))
    else {
        steps.clear();
        effects.clear();
        return;
    };
    let mut emit = |owner, kind, position: Vec3| {
        let Ok((_, soldier, body, actor, sprint, life, local)) = players.get(owner) else {
            return;
        };
        if !position.is_finite() || health(life) == 0 {
            return;
        }
        if !local && (!rules.mode.team_based() || listener.team != soldier.team) {
            let range = listener.hearing_range(soldier);
            if range == 0. || pose.translation.distance_squared(actor.translation) > range * range {
                return;
            }
        }
        let surface = if matches!(kind, MovementCue::Mantle | MovementCue::DiveLaunch) {
            "default"
        } else {
            ground
                .cast_ray_predicate(
                    position + Vec3::Y * 0.25,
                    Dir3::NEG_Y,
                    2.,
                    true,
                    &player_solids([]),
                    &|e| surfaces.contains(e),
                )
                .and_then(|hit| surfaces.get(hit.entity).ok())
                .map(|flags| ((flags.0 >> 20) & 63) as usize)
                // Only the first 29 native material IDs match the exported table.
                .filter(|&material| material <= 28)
                .map_or("default", |material| ENGINE_SURFACES[material])
        };
        let gait = audio::step_gait(body, sprint.sprinting);
        let mut key = alias(kind, local, gait, surface);
        if surface != "default" && !library.sounds.contains_key(&key) {
            key = alias(kind, local, gait, "default");
        }
        cues.write(Cue {
            owner,
            alias: key,
            local,
            driver: None,
            movement: Some((soldier.id, kind)),
        });
    };
    for step in steps.read() {
        emit(step.owner, MovementCue::Step, step.position);
    }
    for effect in effects.read() {
        if let Effect::Movement {
            owner,
            kind,
            position,
        } = *effect
            && let Some((entity, ..)) = players.iter().find(|(_, soldier, ..)| soldier.id == owner)
        {
            emit(entity, kind, position);
        }
    }
}

#[test]
fn movement_routes_one_cue_per_event_and_respects_enemy_hearing_perks() {
    let (mut app, [me, enemy]) = crate::multiplayer::combat::tests::fixture();
    let world = app.world_mut();
    let mut library: Library = serde_json::from_value(serde_json::json!({
        "camos": {"bindings": {}, "finishes": []},
        "roots": {}, "weapons": {}, "clips": {}, "sounds": {}
    }))
    .unwrap();
    // An MP-only install needs no shared catalog.
    load(Path::new("gameplay/multiplayer"), &mut library);
    assert!(library.sounds.is_empty());
    library.sounds.insert(DEFAULT_STEP.to_owned(), vec![]);
    world.insert_resource(library);
    world.init_resource::<Messages<Cue>>();
    world.entity_mut(me).insert(LocalPlayer);
    world.get_mut::<SprintState>(me).unwrap().sprinting = true;
    world.get_mut::<Transform>(enemy).unwrap().translation.z = -10.;
    let dispatch = |world: &mut World| {
        world.run_system_cached(queue).unwrap();
        world
            .resource_mut::<Messages<Cue>>()
            .drain()
            .map(|cue| cue.alias)
            .collect::<Vec<_>>()
    };
    let step = |world: &mut World, owner| {
        world.write_message(Footstep {
            owner,
            position: Vec3::ZERO,
        });
    };
    step(world, me);
    step(world, enemy);
    world.write_message(Effect::Movement {
        owner: 0,
        kind: MovementCue::DiveLand,
        position: Vec3::ZERO,
    });
    assert_eq!(
        dispatch(world),
        ["fly_step_sprint_plr_default", "fly_dtp_land_plr_default"]
    );
    assert!(dispatch(world).is_empty());
    world.get_mut::<Soldier>(me).unwrap().loadout.perks[2] = vec!["awareness".into()];
    step(world, enemy);
    assert_eq!(dispatch(world), ["fly_step_walk_npc_default"]);
    world.get_mut::<Soldier>(enemy).unwrap().loadout.perks[2] = vec!["dead_silence".into()];
    step(world, enemy);
    assert!(dispatch(world).is_empty());
}
