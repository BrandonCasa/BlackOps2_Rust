use super::triggers::{MapTrigger, TRIGGER_LAYER, TriggerDefinition};
use crate::{
    GameState,
    assets::GameDefinition,
    audio,
    gameplay::{GameStep, Session},
    native_fx,
    player::Player,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Default, Clone, Copy, Eq, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum WeatherKind {
    #[default]
    Clear,
    Rain,
    Snow,
}
use WeatherKind::*;
const SKY: Vec3 = Vec3::new(0.380056, 0.775788, 1.);
const STEP: f32 = 0.05;
#[derive(Serialize, Resource)]
pub struct Weather {
    #[cfg(feature = "dev-tools")]
    pub(crate) selection: Option<(u32, WeatherKind)>,
    pub kind: WeatherKind,
    pub intensity: u32,
    pub presented: WeatherKind,
    pub presented_intensity: u32,
    pub vision: WeatherKind,
    pub last_snow: u32,
    pub last_rain: u32,
    pub overrides: BTreeMap<u32, WeatherKind>,
    pub transitions: Vec<serde_json::Value>,
    pub ambient_room: String,
    pub ambient_alias: String,
    pub precipitation_bursts: u64,
    pub strikes: u64,
    sun_color: Vec3,
    sun_intensity: f32,
    delay: f32,
    next_vision: WeatherKind,
    color_from: Vec3,
    color_elapsed: f32,
    color_clock: f32,
    client_seed: u64,
    audio_delay: f32,
    precipitation_clock: f32,
    lightning_clock: f32,
    flashes_left: u32,
    flash_duration: f32,
    flash_peak: f32,
    flash_elapsed: f32,
    flash_clock: f32,
    strike_position: Vec3,
    #[serde(skip)]
    audio: Option<Entity>,
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            #[cfg(feature = "dev-tools")]
            selection: None,
            overrides: default(),
            transitions: default(),
            kind: Clear,
            presented: Clear,
            vision: Clear,
            next_vision: Clear,
            intensity: 0,
            presented_intensity: 0,
            last_snow: 0,
            last_rain: 0,
            ambient_room: default(),
            ambient_alias: default(),
            precipitation_bursts: 0,
            strikes: 0,
            sun_color: SKY,
            color_from: SKY,
            sun_intensity: 8.,
            flash_peak: 8.,
            delay: 0.,
            color_elapsed: 10.,
            color_clock: 0.,
            client_seed: 0xa17c5,
            audio_delay: 0.,
            precipitation_clock: 0.,
            lightning_clock: 0.,
            flashes_left: 0,
            flash_duration: 0.,
            flash_elapsed: 0.,
            flash_clock: 0.,
            strike_position: Vec3::ZERO,
            audio: None,
        }
    }
}

pub(crate) fn reset(w: &mut World) {
    let mut state = Weather::default();
    let mut rng = w.resource_mut::<Session>();
    state.overrides.insert(2 + rng.random() % 2, Snow);
    for n in 4..9 {
        state
            .overrides
            .insert(n, [Clear, Rain][(rng.random() % 2) as usize]);
    }
    state.overrides.insert(9, Snow);
    w.insert_resource(state);
}

pub struct WeatherPlugin;
impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Weather>();
        app.add_systems(
            FixedUpdate,
            (choose, tick)
                .chain()
                .run_if(in_state(GameState::Playing))
                .after(GameStep::Rounds),
        );
    }
}

fn choose(
    id: Res<crate::session::SessionId>,
    mut rounds: MessageReader<crate::rounds::RoundEnding>,
    mut state: ResMut<Weather>,
    mut rng: ResMut<Session>,
) {
    let s = &mut *state;
    for e in rounds.read() {
        if e.session != *id {
            continue;
        }
        let round = e.round;
        let kind = match s.overrides.get(&round) {
            Some(&k) => k,
            None => match rng.random() % 100 {
                r if r < 40 || round.saturating_sub(s.last_snow) > 3 => Snow,
                r if r < 80 || round.saturating_sub(s.last_rain) > 4 => Rain,
                _ => Clear,
            },
        };
        #[cfg(feature = "dev-tools")]
        let kind = match s.selection.take() {
            Some((n, k)) if round == n => k,
            _ => kind,
        };
        match kind {
            Snow => s.last_snow = round,
            Rain => s.last_rain = round,
            _ => (),
        }
        s.next_vision = kind;
        s.kind = kind;
        s.intensity = if kind == Clear {
            0
        } else {
            rng.random() % 4 + 1
        };
        s.delay = 2.;
        if s.transitions.len() >= 128 {
            s.transitions.remove(0);
        }
        s.transitions
            .push(serde_json::json!({"round":round,"kind":kind,"intensity":s.intensity}));
    }
}

fn advance(clock: &mut f32, elapsed: &mut f32, end: f32, dt: f32) -> Option<f32> {
    if *elapsed >= end {
        return None;
    }
    *clock += dt;
    if *clock < STEP {
        return None;
    }
    while *elapsed < end && *clock >= STEP {
        *clock -= STEP;
        *elapsed += STEP;
    }
    Some(*elapsed / end)
}

impl Weather {
    #[cfg(feature = "dev-tools")]
    pub(crate) fn select(&mut self, round: u32, kind: WeatherKind) -> Result<(), String> {
        let valid = match self.overrides.get(&round) {
            Some(&k) => kind == k,
            None => {
                kind == Snow
                    || (round.saturating_sub(self.last_snow) <= 3
                        && (kind == Rain || round.saturating_sub(self.last_rain) <= 4))
            }
        };
        if valid && self.selection.is_none() {
            self.selection = Some((round, kind));
            Ok(())
        } else {
            Err("Weather choice is ineligible or a selection is already pending".into())
        }
    }
    pub(crate) fn puzzle_precipitation(&mut self, kind: WeatherKind, intensity: u32) {
        self.kind = kind;
        self.intensity = intensity;
        self.present();
    }
    pub(crate) fn sun_diffuse(&self) -> Vec4 {
        (self.sun_intensity * self.sun_color).extend(1.)
    }
    fn present(&mut self) {
        if (self.kind == Rain) ^ (self.presented == Rain) {
            self.sun_intensity = 8.;
            self.flash_duration = 0.;
            self.flashes_left = 0;
            self.lightning_clock = 0.;
        }
        self.vision = self.next_vision;
        self.presented_intensity = self.intensity;
        self.presented = self.kind;
        self.color_from = self.sun_color;
        self.color_clock = 0.;
        self.color_elapsed = 0.;
        self.precipitation_clock = 0.;
        self.audio_delay = 1.1;
    }
    fn update(&mut self, dt: f32, cmd: &mut Commands) {
        if let Some(t) = advance(&mut self.color_clock, &mut self.color_elapsed, 10., dt) {
            let to = if self.vision == Snow {
                Vec3::new(0.769943, 0.894102, 1.)
            } else {
                SKY
            };
            self.sun_color = if t >= 1. {
                to
            } else {
                self.color_from.lerp(to, t)
            };
        }
        if let Some(t) = advance(
            &mut self.flash_clock,
            &mut self.flash_elapsed,
            self.flash_duration,
            dt,
        ) {
            self.sun_intensity = if t >= 1. {
                8.
            } else {
                self.flash_peak + (8. - self.flash_peak) * t
            };
        }
        if self.delay > 0. {
            self.delay = (self.delay - dt).max(0.);
            if self.delay == 0. {
                self.present()
            }
        }
        let old = self.audio_delay;
        self.audio_delay = (old - dt).max(0.);
        if old > 0.5 && self.audio_delay <= 0.5 {
            self.silence(cmd)
        }
    }
    fn silence(&mut self, cmd: &mut Commands) {
        if let Some(e) = self.audio.take() {
            audio::fade_out(cmd, e, 0.5)
        }
        self.ambient_alias.clear();
    }
    fn roll(&mut self, n: u32) -> u32 {
        self.client_seed = 6364136223846793005u64
            .wrapping_mul(self.client_seed)
            .wrapping_add(1);
        ((self.client_seed >> 32) as u32) % n
    }
    fn lightning(&mut self, cmd: &mut Commands, g: &GameDefinition, p: &Player, feet: Vec3) {
        let strike = self.flashes_left == 0;
        let alias = if strike {
            let mut v = Quat::from_euler(EulerRot::YXZ, p.yaw, p.pitch, 0.) * Vec3::NEG_Z;
            v.y = 0.;
            let offset = Vec3::new(
                self.roll(10000) as f32,
                self.roll(3000) as f32,
                self.roll(10000) as f32,
            );
            self.strike_position = feet + v * 635. + (offset * 0.0254 - Vec3::new(127., 0., 127.));
            let pose = Transform::from_translation(self.strike_position)
                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
            native_fx::emit(cmd, "maps/zombie_alcatraz/fx_alcatraz_lightning_lg", pose);
            self.strikes += 1;
            self.flashes_left = self.roll(2) + 3;
            self.lightning_clock = 0.2 + self.roll(1000) as f32 * 0.0001 + 0.1;
            "amb_thunder_clap_zm"
        } else {
            self.flash_duration = 0.1 + self.roll(10000) as f32 * 0.000025;
            self.flash_peak = 28. + self.roll(10000) as f32 * 0.0004;
            self.flash_elapsed = 0.;
            self.flash_clock = 0.;
            self.sun_intensity = self.flash_peak;
            self.flashes_left -= 1;
            let wait = if self.flashes_left > 0 {
                0.1
            } else {
                5. + self.roll(10000) as f32 * 0.0005
            };
            self.lightning_clock = (self.flash_duration / STEP).ceil() * STEP + wait;
            "amb_thunder_flash_zm"
        };
        if g.audio.aliases.contains_key(alias) {
            audio::emit(cmd, alias, audio::SoundSource::World(self.strike_position));
        }
    }
}

fn ambience(package: Option<&TriggerDefinition>, weather: WeatherKind) -> (&str, &'static str) {
    let field = |key: &str| package.and_then(|d| d.source.get(key)).map(String::as_str);
    let room = field("script_ambientroom").unwrap_or("tomb_outdoor");
    let indoor = field("script_noteworthy") == Some("indoor");
    let track = match room {
        "tomb_large_chamber" => "",
        "tomb_robot_head" => "amb_robot_head_2d",
        "tomb_spiral_staircase_bot" => "amb_spiral_rm_air_2d",
        "tomb_cave" => "amb_cave_wind_2d",
        _ => {
            (match weather {
                Clear => [
                    "amb_weather_2d_default_outdoor",
                    "amb_weather_2d_default_indoor",
                ],
                Snow => ["amb_weather_2d_snow_outdoor", "amb_weather_2d_snow_indoor"],
                Rain => ["amb_weather_2d_rain_outdoor", "amb_weather_2d_rain_indoor"],
            })[indoor as usize]
        }
    };
    (room, track)
}

pub(crate) fn tick(
    mut cmd: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut state: ResMut<Weather>,
    players: Query<(Entity, &Player, &Transform, &Collider)>,
    space: SpatialQuery,
    sites: Query<&MapTrigger>,
    live: Query<()>,
) {
    let Ok((id, p, t, c)) = players.single() else {
        return;
    };
    let s = &mut *state;
    let dt = time.delta_secs();
    s.update(dt, &mut cmd);
    let filter = SpatialQueryFilter::from_mask(TRIGGER_LAYER);
    let rooms = space.shape_intersections(c, t.translation, t.rotation, &filter);
    let package = rooms
        .into_iter()
        .filter_map(|e| {
            let key = &sites.get(e).ok()?.0;
            let d = game.environment.triggers.iter().find(|d| &d.id == key)?;
            (d.source.get("targetname")? == "ambient_package").then_some(d)
        })
        .min_by_key(|d| {
            d.source
                .get("script_ambientpriority")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(99)
        });
    let (room, alias) = ambience(package, s.presented);
    room.clone_into(&mut s.ambient_room);
    if s.audio.is_some_and(|e| !live.contains(e)) {
        s.audio = None;
        s.ambient_alias.clear();
    }
    if s.audio_delay == 0. && s.ambient_alias != alias {
        s.silence(&mut cmd);
        alias.clone_into(&mut s.ambient_alias);
        if game.audio.aliases.contains_key(alias) {
            let e = audio::emit_loop(&mut cmd, alias, audio::SoundSource::attached(id));
            cmd.entity(e).insert(audio::SoundFade {
                out: false,
                duration: 0.5,
                remaining: 0.5,
            });
            s.audio = Some(e);
        }
    }
    if s.presented == Clear {
        return;
    }
    let feet = t.translation - Vec3::Y * (p.height * 0.5);
    if s.presented == Rain {
        s.lightning_clock -= dt;
        if s.lightning_clock <= 0. {
            s.lightning(&mut cmd, &game, p, feet)
        }
    }
    s.precipitation_clock -= dt;
    if s.precipitation_clock > 0. {
        return;
    }
    let n = s.presented_intensity.max(1) as f32;
    let (period, fx) = if s.presented == Rain {
        (
            (0.35 / n).max(0.15),
            "maps/zombie_tomb/fx_tomb_player_weather_rain",
        )
    } else {
        (0.5 / n, "maps/zombie_tomb/fx_tomb_player_weather_snow")
    };
    s.precipitation_clock += period;
    s.precipitation_bursts += 1;
    native_fx::emit(&mut cmd, fx, Transform::from_translation(feet));
}

#[test]
fn tunnels_and_overhangs_use_the_authored_weather_mix() {
    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    for (room, alias) in [
        ("tomb_tunnel", "amb_weather_2d_rain_indoor"),
        ("tomb_overhang", "amb_weather_2d_rain_indoor"),
        ("tomb_overhang_prtl", "amb_weather_2d_rain_outdoor"),
        ("tomb_cave", "amb_cave_wind_2d"),
    ] {
        let package = game.environment.triggers.iter().find(|t| {
            t.source
                .get("script_ambientroom")
                .is_some_and(|r| r == room)
        });
        assert_eq!(ambience(package, WeatherKind::Rain), (room, alias));
    }
    assert_eq!(
        ambience(None, WeatherKind::Snow).1,
        "amb_weather_2d_snow_outdoor"
    );
}
