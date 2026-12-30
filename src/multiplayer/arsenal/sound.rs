use super::{models::Library, rigs::Playback};
use crate::{input::ControlSettings, multiplayer::combat::CombatCamera};
use bevy::{audio::Volume, prelude::*};
use serde::Deserialize;
use std::collections::BTreeMap;

mod mix;
pub(super) mod movement;
#[cfg(feature = "dev-tools")]
pub(super) mod trace;

#[derive(Deserialize)]
pub(super) struct Variation {
    file: Option<String>,
    secondary: Option<String>,
    weight: u32,
    gain: f32,
    rate: f32,
    distance: [f32; 2],
    #[serde(skip)]
    curves: Option<mix::Curves>,
    delay: f32,
    #[serde(default)]
    looping: bool,
}

#[derive(Message)]
pub(super) struct Cue {
    owner: Entity,
    alias: String,
    local: bool,
    driver: Option<Entity>,
    movement: Option<(u32, crate::multiplayer::combat::MovementCue)>,
}

impl Cue {
    pub fn new(owner: Entity, alias: &str, local: bool) -> Self {
        Self {
            owner,
            alias: alias.into(),
            local,
            driver: None,
            movement: None,
        }
    }

    pub fn sustain(mut self, driver: Entity) -> Self {
        self.driver = Some(driver);
        self
    }
}

#[derive(Component)]
pub(super) struct Active {
    queued: f64,
    driver: Option<Entity>,
    voice: mix::Voice,
    #[cfg(feature = "dev-tools")]
    seq: u64,
}

struct Pending {
    delay: f32,
    source: Handle<AudioSource>,
    voice: mix::Voice,
    threshold: f32,
    rate: f32,
    driver: Option<Entity>,
    #[cfg(feature = "dev-tools")]
    alias: String,
    #[cfg(feature = "dev-tools")]
    owner: Option<u32>,
    #[cfg(feature = "dev-tools")]
    movement: Option<movement::Voice>,
}

#[derive(Default)]
pub(super) struct Mixer {
    files: BTreeMap<String, Handle<AudioSource>>,
    pending: Vec<Pending>,
    count: u32,
}

fn choose(rows: &[Variation], random: u32) -> &Variation {
    let sum = rows.iter().map(|v| v.weight).sum::<u32>();
    let mut offset = random % sum.max(1);
    for entry in rows {
        if offset < entry.weight {
            return entry;
        }
        offset -= entry.weight;
    }
    &rows[0]
}

fn playback_rate(rate: f32) -> f32 {
    // The banks are 48 kHz. Exact binary steps yield multiples of 375 Hz, so
    // rodio's reduced source/destination ratio fits its u32 phase accumulator
    // even on 192 kHz devices. Arbitrary pitch ratios can be coprime.
    (rate * 128.).round().clamp(1., 512.) / 128.
}

pub(super) fn play(
    mut commands: Commands,
    mut mixer: Local<Mixer>,
    mut events: MessageReader<Cue>,
    library: Res<Library>,
    server: Res<AssetServer>,
    time: Res<Time>,
    real: Res<Time<Real>>,
    #[cfg(feature = "dev-tools")] mut previous: Local<Option<std::time::Duration>>,
    camera: Query<&Transform, With<CombatCamera>>,
    transforms: Query<(&Transform, Option<&crate::multiplayer::combat::Soldier>)>,
    controls: Option<Res<ControlSettings>>,
    drivers: Query<&Playback>,
    mut active: Query<(
        Entity,
        &Active,
        &mut PlaybackSettings,
        Option<&mut AudioSink>,
    )>,
    #[cfg(feature = "dev-tools")] mut trace: ResMut<movement::Trace>,
    #[cfg(feature = "dev-tools")] mut levels: ResMut<trace::Trace>,
) {
    #[cfg(feature = "dev-tools")]
    let dt = super::playback::sample_delta(&time, &mut previous);
    #[cfg(not(feature = "dev-tools"))]
    let dt = time.delta_secs();
    let listener = camera.single().ok().map(|pose| pose.translation);
    let position = |entity| {
        transforms
            .get(entity)
            .ok()
            .map(|(pose, _)| pose.translation)
    };
    let sample = |voice: &mix::Voice| voice.sample(listener, position, controls.as_deref());
    let stopped = |driver| !drivers.get(driver).is_ok_and(|p| p.clock.sustained);
    for (entity, playing, mut settings, mut sink) in &mut active {
        // With no device, Bevy never starts or auto-despawns queued voices.
        if playing.driver.is_some_and(stopped)
            || (sink.is_none() && real.elapsed_secs_f64() - playing.queued > 8.)
        {
            commands.entity(entity).try_despawn();
            continue;
        }
        let current = sample(&playing.voice);
        current.apply(&mut settings, sink.as_deref_mut());
        #[cfg(feature = "dev-tools")]
        levels.update(playing.seq, current, sink.as_deref());
    }
    for cue in events.read() {
        let mut alias = Some(cue.alias.as_str());
        let threshold = if cue.movement.is_some() {
            0.0001
        } else {
            0.001
        };
        let mut delay = 0.;
        // A single trigger can layer the report, low frequencies and tail.
        for _layer in 0..8 {
            let Some(name) = alias else { break };
            let Some(entries) = library.sounds.get(name) else {
                break;
            };
            if entries.is_empty() {
                break;
            }
            mixer.count = mixer.count.wrapping_mul(1664525).wrapping_add(1013904223);
            let voice = choose(entries, mixer.count);
            delay += voice.delay;
            alias = voice.secondary.as_deref();
            let Some(file) = &voice.file else { continue };
            let driver = cue.driver.filter(|_| voice.looping);
            let emitter = if cue.local {
                mix::Emitter::Local
            } else if driver.is_some() {
                mix::Emitter::Follow(cue.owner)
            } else if let Some(origin) = position(cue.owner) {
                mix::Emitter::Position(origin)
            } else {
                continue;
            };
            let mix = mix::Voice::new(name, voice, emitter);
            let gain = sample(&mix).gain;
            // A presently silent loop can become audible without a new trigger.
            // Delayed reports are evaluated again when their delay expires.
            if driver.is_none() && delay <= 0. && gain <= threshold {
                continue;
            }
            let source = if let Some(handle) = mixer.files.get(file) {
                handle.clone()
            } else {
                let path = if file.starts_with("sound/") {
                    format!("library://{file}")
                } else {
                    format!("library://multiplayer/arsenal/audio/{file}")
                };
                let handle = server.load(path);
                mixer.files.insert(file.clone(), handle.clone());
                handle
            };
            mixer.pending.push(Pending {
                delay,
                source,
                voice: mix,
                threshold,
                rate: voice.rate,
                driver,
                #[cfg(feature = "dev-tools")]
                alias: name.to_owned(),
                #[cfg(feature = "dev-tools")]
                owner: transforms
                    .get(cue.owner)
                    .ok()
                    .and_then(|(_, soldier)| soldier.map(|s| s.id)),
                #[cfg(feature = "dev-tools")]
                movement: if _layer == 0 {
                    trace.record(cue, gain)
                } else {
                    None
                },
            });
        }
    }
    mixer.pending.retain_mut(|voice| {
        if voice.driver.is_some_and(stopped) {
            return false;
        }
        voice.delay -= dt;
        if voice.delay > 0. {
            return true;
        }
        let current = sample(&voice.voice);
        if voice.driver.is_none() && current.gain <= voice.threshold {
            return false;
        }
        let settings = if voice.driver.is_some() {
            PlaybackSettings::LOOP
        } else {
            PlaybackSettings::DESPAWN
        };
        let _entity = commands
            .spawn((
                AudioPlayer::new(voice.source.clone()),
                Active {
                    queued: real.elapsed_secs_f64(),
                    driver: voice.driver,
                    voice: voice.voice.clone(),
                    #[cfg(feature = "dev-tools")]
                    seq: levels.record(voice, current),
                },
                PlaybackSettings {
                    volume: Volume::Linear(current.gain),
                    speed: playback_rate(voice.rate),
                    ..settings
                },
            ))
            .id();
        #[cfg(feature = "dev-tools")]
        if let Some(movement) = voice.movement {
            commands.entity(_entity).insert(movement);
        }
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_pitch_does_not_overflow_the_resampler_at_high_output_rates() {
        fn gcd(mut a: u32, mut b: u32) -> u32 {
            while b != 0 {
                (a, b) = (b, a % b);
            }
            a
        }
        for pitch in [0.8782, 0.9857, 1., 1.0001, 1.0011, 1.0037, 1.015] {
            let speed = playback_rate(pitch);
            assert!((speed - pitch).abs() < 0.004);
            let from = (48_000. * speed) as u32;
            for to in [44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 384_000] {
                let divisor = gcd(from, to);
                assert!((from / divisor).checked_mul(to / divisor).is_some());
            }
        }
    }
}
