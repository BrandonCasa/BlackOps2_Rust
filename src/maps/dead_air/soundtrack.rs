//! Station 09 audio. The custom recordings are embedded, but use the same
//! decoder, pause clock, speaker layout and mix buses as the rest of the game.
use super::{RELAYS, broadcast::Signal, carrier::Carrier};
use crate::{
    GameState,
    audio::{self, Alias, Channel, MusicOverride, PlayingSound, SoundControl, SoundSource},
    gameplay::GameStep,
    life::{LifeState, Vitality},
    origins::{ContentId, GameDefinition, SoundDefinition},
    powerups::PowerupEffects,
    rounds::PopulationKind,
    session::SessionSetup,
};
use bevy::prelude::*;

const OPEN: &str = "mus_zombie_station_ident";
const TENSION: &str = "mus_station_interference";
const DIAL: &str = "station_dial";
const RATCHET: &str = "station_ratchet";
const LOCK: &str = "station_lock";

pub(super) fn install(app: &mut App) {
    bevy::asset::embedded_asset!(app, "soundtrack/ident.ogg");
    bevy::asset::embedded_asset!(app, "soundtrack/incoming.ogg");
    bevy::asset::embedded_asset!(app, "soundtrack/outgoing.ogg");
    bevy::asset::embedded_asset!(app, "soundtrack/interference.ogg");
    bevy::asset::embedded_asset!(app, "soundtrack/dial.ogg");
    bevy::asset::embedded_asset!(app, "soundtrack/ratchet.ogg");
    bevy::asset::embedded_asset!(app, "soundtrack/lock.ogg");
    app.init_resource::<Score>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            crate::session::reset::<Score>.in_set(SessionSetup::Prepare),
        )
        .add_systems(
            FixedUpdate,
            update
                .after(GameStep::Rounds)
                .run_if(in_state(GameState::Playing))
                .run_if(resource_exists::<MusicOverride>),
        );
    #[cfg(feature = "dev-tools")]
    app.add_systems(Update, meter.run_if(in_state(GameState::Playing)));
}

// Take mixer settings only. No sample or secondary layer from a reference
// alias is played. In particular, retain the per-bus priority and duck groups.
pub(super) fn clip(
    game: &mut GameDefinition,
    alias: &str,
    file: &str,
    reference: &str,
    seconds: f32,
    gain: f32,
    subtitle: &str,
) {
    // Data-only fixtures and headless simulations may omit the audio catalog.
    let Some(mut layer) = game
        .audio
        .aliases
        .get(reference)
        .and_then(|source| source.native.first())
        .cloned()
    else {
        return;
    };
    let index = game.content.sounds.len();
    let id = ContentId(format!("sound.station.{alias}"));
    layer.id = 0xda09_0000 + index as u32;
    layer.sound = Some(id.clone());
    layer.sound_index = Some(index);
    layer.volume_max = gain;
    layer.seconds = Some(seconds);
    layer.subtitle = subtitle.into();
    layer.context = [0, 0];
    layer.secondary = None;
    layer.delay = 0.;
    layer.probability = 255;
    if layer.spatial {
        layer.reverb_send = 0.16;
    }
    if layer.channel == Channel::Music {
        layer.fades[1] = 0.24;
    }
    game.content.sounds.push(SoundDefinition {
        id,
        path: format!(
            "embedded://{}/maps/dead_air/{file}.ogg",
            env!("CARGO_PKG_NAME")
        ),
        volume: gain,
        pitch: if alias == RATCHET {
            [0.97, 1.04]
        } else {
            [1., 1.]
        },
        distance_min: 10.,
        distance: 80.,
        looping: false,
    });
    game.audio.aliases.insert(
        alias.into(),
        Alias {
            native: vec![layer],
        },
    );
}

pub(super) fn voice(game: &mut GameDefinition, alias: &str, seconds: f32, subtitle: &str) {
    clip(
        game,
        alias,
        &format!("voice/{alias}"),
        "vox_sam_hear_samantha_3_0",
        seconds,
        0.115,
        subtitle,
    );
}

pub(super) fn configure(game: &mut GameDefinition) {
    // The first transmission is allowed to breathe. Later rounds get short
    // edits. Their mus_zombie_ prefix gives them normal round-cue replacement.
    let music = "mus_underscore_chamber";
    clip(game, OPEN, "soundtrack/ident", music, 22.64, 0.072, "");
    clip(
        game,
        "mus_zombie_round_start",
        "soundtrack/incoming",
        music,
        5.46,
        0.084,
        "",
    );
    clip(
        game,
        "mus_zombie_round_over",
        "soundtrack/outgoing",
        music,
        3.68,
        0.084,
        "",
    );
    clip(
        game,
        TENSION,
        "soundtrack/interference",
        music,
        22.84,
        0.041,
        "",
    );
    if game.audio.aliases.contains_key(OPEN) {
        game.audio
            .bindings
            .insert("round.opening".into(), OPEN.into());
    }
    let radio = "zmb_dig_up_radio";
    clip(game, DIAL, "soundtrack/dial", radio, 0.42, 0.22, "");
    clip(game, RATCHET, "soundtrack/ratchet", radio, 0.65, 0.26, "");
    clip(game, LOCK, "soundtrack/lock", radio, 2.25, 0.23, "");
    workshop(game);
    super::foley::configure(game);
}

// Tune the receiver's report separately from the native room tails, brass
// and action sounds. The handles still resolve to the same decoded assets.
fn workshop(game: &mut GameDefinition) {
    use crate::weapons::dead_air::{
        BROADSIDE, CORONA, CUTLASS, HARPOON, LEVIATHAN, MAYDAY, MORSE, RIPTIDE, SOLAR_FLARE,
        WHITEWATER,
    };
    for (weapon, pitch) in [
        (RIPTIDE, 1.07),
        (WHITEWATER, 1.12),
        (CUTLASS, 0.89),
        (BROADSIDE, 0.84),
        (MORSE, 1.04),
        (MAYDAY, 1.08),
        (HARPOON, 0.93),
        (LEVIATHAN, 0.87),
        (CORONA, 1.13),
        (SOLAR_FLARE, 0.88),
    ] {
        let Some(mut report) = game
            .audio
            .bindings
            .get(&format!("{weapon}.shot"))
            .and_then(|name| game.audio.aliases.get(name))
            .cloned()
        else {
            continue;
        };
        let alias = format!("wpn_station_{}", weapon.trim_start_matches("weapon."));
        for layer in &mut report.native {
            let Some(index) = layer.sound_index else {
                continue;
            };
            let mut sample = game.content.sounds[index].clone();
            let slot = game.content.sounds.len();
            sample.id = ContentId(format!("sound.{alias}.{slot}"));
            sample.pitch = sample.pitch.map(|p| p * pitch);
            layer.id = 0xda09_0000 + slot as u32;
            layer.sound = Some(sample.id.clone());
            layer.sound_index = Some(slot);
            game.content.sounds.push(sample);
        }
        for event in ["shot", "last_shot"] {
            game.audio
                .bindings
                .insert(format!("{weapon}.{event}"), alias.clone());
        }
        game.audio.aliases.insert(alias, report);
    }
    if game
        .audio
        .aliases
        .contains_key("wpn_firestaff_proj_impact_upgraded")
    {
        game.audio.bindings.insert(
            format!("{SOLAR_FLARE}.explode"),
            "wpn_firestaff_proj_impact_upgraded".into(),
        );
    }
}

#[derive(Resource, Default)]
struct Score {
    dial: Option<(usize, u8)>,
    bed: Option<Entity>,
    retry: f32,
    #[cfg(feature = "dev-tools")]
    peaks: std::collections::BTreeMap<String, f32>,
}

impl Score {
    fn contact(&mut self, locked: usize, turns: u8) -> Option<(&'static str, Vec3)> {
        let current = (locked, turns);
        let (cue, station) = match self.dial.replace(current) {
            None => (DIAL, locked),
            Some((prev, _)) if prev < locked => (LOCK, prev),
            Some((prev, count)) if prev == locked && turns < count => (RATCHET, prev),
            _ => return None,
        };
        Some((cue, *RELAYS.get(station)? + Vec3::Y * 1.32))
    }
}

fn update(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut score: ResMut<Score>,
    carrier: Res<Carrier>,
    signal: Res<Signal>,
    music: Res<MusicOverride>,
    effects: Res<PowerupEffects>,
    enemies: Query<(&PopulationKind, &Vitality)>,
    voices: Query<&PlayingSound>,
    mut controls: Query<&mut SoundControl>,
) {
    if let Some((cue, point)) = score.contact(carrier.locked, carrier.turns) {
        audio::emit(&mut commands, cue, SoundSource::World(point));
    }
    let fight = matches!(*signal, Signal::Live(_))
        || enemies.iter().any(|(kind, life)| {
            *kind == PopulationKind::Special && life.state() == LifeState::ActorAlive
        });
    let dt = time.delta_secs();
    score.retry = (score.retry - dt).max(0.);
    if !fight || music.0.is_some() || effects.fire_sale > 0. {
        if let Some(entity) = score.bed.take() {
            audio::fade_out(&mut commands, entity, 1.25);
            score.retry = 1.3;
        }
        return;
    }

    // Let the radio voice and round stingers take the foreground without
    // restarting the combat loop. Recover smoothly after a line finishes.
    let duck = voices.iter().any(|sound| {
        sound.channel == Channel::Dialogue
            || sound.channel == Channel::Music && sound.alias != TENSION
    });
    let target = if duck { 0.21 } else { 1. };
    if let Some(entity) = score.bed {
        if let Ok(mut control) = controls.get_mut(entity) {
            let speed = if duck { 12. } else { 1.6 };
            let difference = target - control.volume;
            control.volume += difference * (1. - (-speed * dt).exp());
            return;
        }
        score.bed = None;
    }
    if score.retry == 0. {
        let entity =
            audio::fade_in_loop(&mut commands, TENSION, SoundSource::World(Vec3::ZERO), 0.9);
        commands.entity(entity).insert(SoundControl {
            volume: target,
            pitch: 1.,
        });
        score.bed = Some(entity);
        score.retry = 2.;
    }
}

// Keep the peak of short relay clicks after they leave the mixer. Report
// decoder acceptance separately from audible samples on the output bus.
#[cfg(feature = "dev-tools")]
fn meter(
    game: Res<GameDefinition>,
    mut score: ResMut<Score>,
    voices: Query<(&PlayingSound, &audio::SemanticPlayback)>,
) {
    for (sound, playback) in &voices {
        if playback.accepted && embedded(&game, sound) {
            let peak = score.peaks.entry(sound.alias.clone()).or_default();
            *peak = peak.max(playback.rendered_peak());
        }
    }
}

#[cfg(feature = "dev-tools")]
fn embedded(game: &GameDefinition, sound: &PlayingSound) -> bool {
    game.audio
        .aliases
        .get(&sound.alias)
        .and_then(|alias| alias.native.first()?.sound.as_ref())
        .is_some_and(|id| id.0.starts_with("sound.station."))
}

#[cfg(feature = "dev-tools")]
pub(crate) fn inspect(world: &mut World) -> serde_json::Value {
    use serde_json::json;
    let mut voices = world.query::<(&PlayingSound, &audio::SemanticPlayback)>();
    let game = world.resource::<GameDefinition>();
    let active = voices
        .iter(world)
        .filter(|(sound, _)| embedded(game, sound))
        .map(|(sound, playback)| {
            json!({"alias":sound.alias,"channel":format!("{:?}",sound.channel),
            "accepted":playback.accepted,"peak":playback.rendered_peak()})
        })
        .collect::<Vec<_>>();
    json!({"active":active,"peaks":world.resource::<Score>().peaks})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_detent_and_lock_plays_once_at_the_correct_relay() {
        let mut score = Score::default();
        assert_eq!(score.contact(0, 2).unwrap().0, DIAL);
        assert!(score.contact(0, 2).is_none());
        assert_eq!(score.contact(0, 1).unwrap().0, RATCHET);
        for (i, relay) in RELAYS.iter().enumerate() {
            let turns = u8::from(i < 2);
            assert_eq!(
                score.contact(i + 1, turns),
                Some((LOCK, *relay + Vec3::Y * 1.32))
            );
            assert!(score.contact(i + 1, turns).is_none());
        }
    }

    #[test]
    fn station_clips_use_embedded_samples_and_native_mix_buses() {
        let mut game = crate::test_support::AUDIO.clone();
        game.content.weapons = crate::test_support::weapons().to_vec();
        crate::weapons::dead_air::install_test_profiles(&mut game);
        configure(&mut game);
        voice(&mut game, "test_line", 2., "Stand by");
        for (alias, channel, spatial) in [
            (OPEN, Channel::Music, false),
            ("mus_zombie_round_over", Channel::Music, false),
            ("mus_zombie_round_start", Channel::Music, false),
            (TENSION, Channel::Music, false),
            (DIAL, Channel::Effects, true),
            (RATCHET, Channel::Effects, true),
            (LOCK, Channel::Effects, true),
            ("test_line", Channel::Dialogue, false),
        ] {
            let layer = &game.audio.aliases[alias].native[0];
            assert_eq!(layer.channel, channel);
            assert_eq!(layer.spatial, spatial);
            let sample = &game.content.sounds[layer.sound_index.unwrap()];
            assert_eq!(layer.sound.as_ref(), Some(&sample.id));
            assert!(sample.path.starts_with("embedded://") && sample.path.ends_with(".ogg"));
        }
        let sample = |key: &str| {
            let alias = &game.audio.bindings[key];
            let layer = &game.audio.aliases[alias].native[0];
            &game.content.sounds[layer.sound_index.unwrap()]
        };
        let base = sample("weapon.corona_zm.shot");
        let upgraded = sample("weapon.corona_upgraded_zm.shot");
        assert_eq!(base.path, upgraded.path);
        assert_ne!(base.pitch, upgraded.pitch);
        assert_ne!(
            sample("weapon.corona_zm.explode").path,
            sample("weapon.corona_upgraded_zm.explode").path
        );
    }
}
