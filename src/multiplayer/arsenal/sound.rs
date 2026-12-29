use super::{models::Library, rigs::Playback};
use crate::{input::ControlSettings, multiplayer::combat::CombatCamera};
use bevy::{audio::Volume, prelude::*};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct Variation {
    file: Option<String>,
    secondary: Option<String>,
    weight: u32,
    gain: f32,
    rate: f32,
    distance: [f32; 2],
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
}

impl Cue {
    pub fn new(owner: Entity, alias: &str, local: bool) -> Self {
        Self {
            owner,
            alias: alias.into(),
            local,
            driver: None,
        }
    }

    pub fn sustain(mut self, driver: Entity) -> Self {
        self.driver = Some(driver);
        self
    }
}

#[derive(Component)]
pub(super) struct Looping(Entity);

struct Pending {
    delay: f32,
    source: Handle<AudioSource>,
    gain: f32,
    rate: f32,
    driver: Option<Entity>,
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

fn attenuation(distance: f32, [near, far]: [f32; 2]) -> f32 {
    if distance <= near || far <= near {
        return 1.;
    }
    (1. - (distance - near) / (far - near)).max(0.) / (1. + (distance - near) * 0.07)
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
    camera: Query<&Transform, With<CombatCamera>>,
    transforms: Query<&Transform>,
    controls: Option<Res<ControlSettings>>,
    drivers: Query<&Playback>,
    loops: Query<(Entity, &Looping)>,
) {
    let stopped = |driver| !drivers.get(driver).is_ok_and(|p| p.clock.sustained);
    for (voice, driver) in &loops {
        if stopped(driver.0) {
            commands.entity(voice).despawn();
        }
    }
    let effects = controls.as_ref().map_or(1., |c| c.audio.effects);
    for cue in events.read() {
        let distance = if cue.local {
            0.
        } else {
            let (Ok(camera), Ok(actor)) = (camera.single(), transforms.get(cue.owner)) else {
                continue;
            };
            camera.translation.distance(actor.translation)
        };
        let mut alias = Some(cue.alias.as_str());
        let mut delay = 0.;
        // A single trigger can layer the report, low frequencies and tail.
        for _ in 0..8 {
            let Some(entries) = alias.and_then(|a| library.sounds.get(a)) else {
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
            let gain = effects * voice.gain * attenuation(distance, voice.distance);
            if gain <= 0.001 {
                continue;
            }
            let source = mixer
                .files
                .entry(file.clone())
                .or_insert_with(|| {
                    server.load(format!("library://multiplayer/arsenal/audio/{file}"))
                })
                .clone();
            mixer.pending.push(Pending {
                delay,
                source,
                gain,
                rate: voice.rate,
                driver: cue.driver.filter(|_| voice.looping),
            });
        }
    }
    mixer.pending.retain_mut(|voice| {
        if voice.driver.is_some_and(stopped) {
            return false;
        }
        voice.delay -= time.delta_secs();
        if voice.delay > 0. {
            return true;
        }
        let settings = if voice.driver.is_some() {
            PlaybackSettings::LOOP
        } else {
            PlaybackSettings::DESPAWN
        };
        let mut entity = commands.spawn((
            AudioPlayer::new(voice.source.clone()),
            PlaybackSettings {
                volume: Volume::Linear(voice.gain),
                speed: playback_rate(voice.rate),
                ..settings
            },
        ));
        if let Some(driver) = voice.driver {
            entity.insert(Looping(driver));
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

    #[test]
    fn distance_gain_respects_the_source_range() {
        assert_eq!(attenuation(5., [5., 15.]), 1.);
        assert_eq!(attenuation(15., [5., 15.]), 0.);
        assert_eq!(attenuation(30., [5., 15.]), 0.);
        assert!(attenuation(6., [5., 15.]) > attenuation(12., [5., 15.]));
    }
}
