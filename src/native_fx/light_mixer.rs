use super::lighting::Source;
use crate::gameplay::random::NativeRandom;
use crate::{
    maps::{BuriedVision, MapId, Power},
    session::SessionClock,
};
use bevy::prelude::*;
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Copy)]
enum Mode {
    Off,
    Solid,
    Flicker,
    Burst,
}

#[derive(Clone, Copy)]
struct Side {
    mode: Mode,
    color: Vec3,
    intensity: f32,
    range: Vec2,
    delay: Vec2,
    wait: Vec2,
}

struct Light {
    index: usize,
    sides: [Side; 2],
    ramp: [f32; 2],
    event: Event,
}

enum Event {
    None,
    Power,
    Ghost,
}

#[derive(Default)]
struct Pulse {
    start: i32,
    end: i32,
    previous: f32,
    next: f32,
    burst: i32,
}

#[derive(Default)]
struct Mixer {
    fraction: f32,
    pulses: [Pulse; 2],
}

#[derive(Resource, Default)]
pub(super) struct Lights {
    lights: Vec<Light>,
    states: Vec<Mixer>,
    random: NativeRandom,
    time: i32,
}

fn number(text: &str) -> Result<f32, String> {
    text.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("Invalid light parameter {text:?}"))
}

impl Side {
    fn read(row: &Value, right: bool) -> Result<Self, String> {
        let key = |base: &str, alternate: &str| {
            right
                .then(|| row[alternate].as_str())
                .flatten()
                .or_else(|| row[base].as_str())
        };
        let name = if right {
            row["script_light2_targetname"]
                .as_str()
                .unwrap_or("light_off")
        } else {
            row["targetname"].as_str().unwrap_or("light_solid")
        };
        let (mode, delay, range) = match name {
            "light_off" => (Mode::Off, Vec2::ZERO, Vec2::ZERO),
            "light_solid" => (Mode::Solid, Vec2::ZERO, Vec2::ZERO),
            "fire_flicker" => (Mode::Flicker, Vec2::new(0.1, 0.2), Vec2::new(0.5, 1.)),
            "electrical_flicker" => (Mode::Flicker, Vec2::new(0.02, 0.1), Vec2::new(0.25, 1.)),
            "generic_flicker" | "generic_flickering" => {
                (Mode::Burst, Vec2::new(0.05, 0.1), Vec2::new(0., 0.3))
            }
            _ => return Err(format!("Unsupported source light mixer {name}")),
        };
        let mut channels = key("_color", "script_light2_color")
            .ok_or("Missing light color")?
            .split_whitespace();
        let mut channel = || {
            let c = number(channels.next().ok_or("Missing RGB light channel")?)?;
            Ok::<_, String>(if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            })
        };
        let color = Vec3::new(channel()?, channel()?, channel()?);
        if !color.is_finite() {
            return Err("Light color exceeds linear RGB range".into());
        }
        let bounds = |field: &str, defaults: Vec2| {
            let value = |suffix: &str, default| {
                key(
                    &format!("script_{field}_{suffix}"),
                    &format!("script_light2_{field}_{suffix}"),
                )
                .map_or(Ok(default), number)
            };
            let a = value("min", defaults.x)?;
            let b = value("max", defaults.y)?;
            Ok::<_, String>(Vec2::new(a.min(b), a.max(b)))
        };
        Ok(Self {
            mode,
            color,
            intensity: number(
                key("intensity", "script_light2_intensity").ok_or("Missing light intensity")?,
            )?,
            range: bounds("intensity", range)?,
            delay: bounds("delay", delay)?,
            wait: bounds("wait", Vec2::new(0.2, 1.5))?,
        })
    }

    fn value(&self, state: &mut Pulse, random: &mut NativeRandom, now: i32) -> Vec3 {
        let mut draw =
            |interval: Vec2| interval.x + random.high() as f32 / 32768. * (interval.y - interval.x);
        let mut value = self.intensity;
        match self.mode {
            Mode::Solid => {}
            Mode::Off => return Vec3::ZERO,
            Mode::Flicker => {
                if now >= state.end {
                    state.previous = if state.end == 0 {
                        self.intensity
                    } else {
                        state.next
                    };
                    state.next = draw(self.range);
                    state.start = now;
                    state.end = now.saturating_add(((draw(self.delay) * 1000.) as i32).max(1));
                }
                let t = (now - state.start) as f32 / (state.end - state.start).max(1) as f32;
                value = state.previous + (state.next - state.previous) * t;
            }
            Mode::Burst => {
                if now >= state.end {
                    if state.burst == 0 {
                        state.burst = draw(Vec2::new(1., 10.)) as i32;
                        state.next = self.intensity;
                    }
                    if state.burst > 0 {
                        state.next = if state.next > self.intensity * 0.5 {
                            draw(self.range)
                        } else {
                            self.intensity
                        };
                        state.end = now.saturating_add(((draw(self.delay) * 1000.) as i32).max(1));
                        state.burst -= 1;
                        if state.burst == 0 {
                            state.burst = -1;
                        }
                    } else {
                        state.next = self.intensity;
                        state.end = now.saturating_add(((draw(self.wait) * 1000.) as i32).max(1));
                        state.burst = 0;
                    }
                }
                value = state.next;
            }
        }
        self.color * value.max(0.)
    }
}

impl Lights {
    pub(super) fn load(root: &Path) -> Result<Self, String> {
        let entities: Value = crate::origins::try_read(&root.join("entities.json"))?;
        let mut setup = Self::default();
        for row in entities["entities"]
            .as_array()
            .ok_or("Missing source entities")?
        {
            if row["classname"] != "light" {
                continue;
            }
            let index = row["pl#"]
                .as_str()
                .and_then(|v| v.parse().ok())
                .ok_or("Missing or invalid primary light number")?;
            let event = match row["script_mixer_event"].as_str() {
                Some("power_controlled_light") => Event::Power,
                Some("ghost_round_flicker") => Event::Ghost,
                None => Event::None,
                Some(name) => return Err(format!("Unsupported light event {name}")),
            };
            let ramp = |name: &str| row[name].as_str().map_or(Ok(0.25), number);
            setup.lights.push(Light {
                index,
                sides: [Side::read(row, false)?, Side::read(row, true)?],
                ramp: [
                    ramp("script_mixer_ltr_ramp")?,
                    ramp("script_mixer_rtl_ramp")?,
                ],
                event,
            });
        }
        Ok(setup)
    }
}

pub(super) fn update(
    mut mixers: ResMut<Lights>,
    mut source: ResMut<Source>,
    map: Res<MapId>,
    power: Option<Res<Power>>,
    buried: Option<Res<BuriedVision>>,
    session: Option<Res<crate::gameplay::Session>>,
    clock: Res<SessionClock>,
    time: Res<Time<Virtual>>,
) {
    let now = clock.milliseconds(&time);
    if mixers.states.is_empty() || clock.is_changed() || now < mixers.time {
        mixers.states = (0..mixers.lights.len()).map(|_| Mixer::default()).collect();
        mixers.random.0 = session.map_or(1, |session| session.seed as u32);
        mixers.time = 0;
    } else if now == mixers.time {
        return;
    }
    let delta = (now - mixers.time) as f32 * 0.001;
    mixers.time = now;
    let powered = power.is_some_and(|p| p.on);
    let ghost = buried.is_some_and(|v| v.ghost_lights);
    let Lights {
        lights,
        states,
        random,
        ..
    } = &mut *mixers;
    for (light, mixer) in lights.iter().zip(states) {
        let right = match light.event {
            Event::None => false,
            // TranZit sends its first power notification on the unpowered branch.
            Event::Power if *map == MapId::TranZit => !powered && now >= 200,
            Event::Power => powered,
            Event::Ghost => ghost,
        };
        mixer.fraction = if right {
            (mixer.fraction + delta / light.ramp[0]).min(1.)
        } else {
            (mixer.fraction - delta / light.ramp[1]).max(0.)
        };
        let a = light.sides[0].value(&mut mixer.pulses[0], random, now);
        let b = light.sides[1].value(&mut mixer.pulses[1], random, now);
        let Some(primary) = source.primary.get_mut(light.index) else {
            error_once!(
                "Light mixer references missing primary light {}",
                light.index
            );
            continue;
        };
        primary.diffuse_color = a.lerp(b, mixer.fraction).extend(primary.diffuse_color.w);
    }
}

#[test]
fn light_sides_share_authored_defaults_but_reject_invalid_channels() {
    let mut source = serde_json::json!({
        "_color": "1 0 0.25", "intensity": "0.6", "targetname": "fire_flicker",
        "script_light2_targetname":"light_solid", "script_light2_intensity":"0.9",
        "script_wait_min":"2", "script_wait_max":"0.3"
    });
    let left = Side::read(&source, false).unwrap();
    let right = Side::read(&source, true).unwrap();
    assert_eq!(left.color, right.color);
    assert_eq!((left.intensity, right.intensity), (0.6, 0.9));
    assert_eq!(right.wait, Vec2::new(0.3, 2.));
    for channel in ["NaN", "infinity", "bad"] {
        source["_color"] = format!("1 0 {channel}").into();
        assert!(Side::read(&source, false).is_err());
    }
}
