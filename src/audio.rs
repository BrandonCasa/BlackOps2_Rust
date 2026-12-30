use crate::{
    GameState, assets::GameDefinition, gameplay::SessionEntity, input::ControlSettings,
    origins::ContentId,
};
use bevy::{prelude::*, transform::helper::TransformHelper};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    sync::{Arc, atomic::Ordering},
};
mod ambient;
#[cfg(not(feature = "renzora"))]
mod device;
mod dialogue;
mod gameplay;
mod master;
mod narrative;
mod obstruction;
mod playback;
#[cfg(not(feature = "renzora"))]
use device as output;
#[cfg(feature = "renzora")]
mod output;
mod reverb;
#[cfg(feature = "renzora")]
use output::MixTime;
use output::RoomOutput;
#[cfg(not(feature = "renzora"))]
type MixTime<'w> = Res<'w, Time<Real>>;
pub(crate) use dialogue::voice;
#[cfg(not(feature = "renzora"))]
pub(crate) use gameplay::step_gait;
pub(crate) use narrative::{NarrativeEvent, NarrativeProgress, RobotPurgeReady, samantha};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Effects,
    Ambience,
    Music,
    Dialogue,
}
#[derive(Clone, Deserialize)]
pub struct Alias {
    pub native: Vec<NativeSound>,
}

#[derive(Clone, Deserialize)]
pub struct NativeSound {
    pub id: u32,
    pub sound: Option<ContentId>,
    #[serde(skip)]
    pub(crate) sound_index: Option<usize>,
    pub seconds: Option<f32>,
    pub volume_max: f32,
    pub spatial: bool,
    pub channel: Channel,
    pub subtitle: String,
    pub secondary: Option<String>,
    pub context: [u32; 2],
    pub probability: u8,
    pub randomize: u8,
    pub never_play_twice: bool,
    pub ignore_max_distance: bool,
    pub stop_on_death: bool,
    pub voice_limit: bool,
    pub announcer: bool,
    pub pauseable: bool,
    pub motion: u8,
    pub motion_seconds: f32,
    pub bus: u8,
    pub distance_low_pass: bool,
    pub obstruction: f32,
    pub large: bool,
    pub panning: bool,
    pub pan: [[f32; 2]; 2],
    pub duck: Option<u32>,
    pub duck_group: u8,
    pub priority: [u8; 2],
    pub priority_threshold: [f32; 2],
    pub limit: NativeLimit,
    pub entity_limit: NativeLimit,
    pub delay: f32,
    pub fades: [f32; 2],
    pub curves: [SoundCurve; 2],
    pub reverb_send: f32,
    pub wet_distance: [f32; 2],
    pub reverb_curves: [SoundCurve; 2],
}

#[derive(Clone, Copy, Deserialize)]
pub struct NativeLimit {
    pub count: u8,
    pub policy: u8,
}

#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct SoundCurve(pub [[f32; 2]; 8]);

impl SoundCurve {
    pub(crate) fn falloff(curves: &[Self; 2], distance: f32, minimum: f32, maximum: f32) -> f32 {
        if distance < minimum {
            curves[1].sample(distance / minimum)
        } else if distance >= maximum {
            curves[0].sample(1.)
        } else {
            curves[0].sample((distance - minimum) / (maximum - minimum))
        }
    }

    fn sample(&self, value: f32) -> f32 {
        let value = if value.is_nan() { 0. } else { value };
        if value <= self.0[0][0] {
            return self.0[0][1];
        }
        if value >= self.0[7][0] {
            return self.0[7][1];
        }
        for points in self.0.windows(2) {
            if value >= points[0][0] && value <= points[1][0] {
                let fraction = (value - points[0][0]) / (points[1][0] - points[0][0]);
                return points[0][1] * (1. - fraction) + points[1][1] * fraction;
            }
        }
        0.
    }
}

impl NativeSound {
    fn bus_gain(&self, master: &MasterDefinition) -> f32 {
        let gain = master.buses[self.bus as usize];
        // The stereo mix shares one compressor. Keep the first-person shot and
        // handling layers audible alongside vocals, separate from HDR and LFE.
        match (self.bus, self.duck_group) {
            (1, 27) => 1.5,                // snp_wpn_1p
            (1, 8) if !self.spatial => 1., // local foley
            (1, 7 | 9 | 28) => 0.5,        // explosions, grenades, world weapons
            (2 | 6, _) => gain * 0.5,      // voice and music
            _ => gain,
        }
    }

    fn velocity(&self, listener: Vec3, emitter: Vec3) -> Vec3 {
        if !self.spatial || !matches!(self.motion, 1 | 3) || self.motion_seconds == 0. {
            return Vec3::ZERO;
        }
        let direction = (listener - emitter).normalize_or_zero();
        let sign = if self.motion == 1 { -1. } else { 1. };
        (direction * 0.7 + direction.cross(Vec3::Y) * 0.3 * sign).normalize_or_zero()
            * (self.wet_distance[1] / self.motion_seconds)
    }
    fn fade_in(&self, age: f32) -> f32 {
        if self.fades[0] > 0. {
            (age / self.fades[0]).clamp(0., 1.)
        } else {
            1.
        }
    }
    fn spatial_filter(&self, distance: f32, obstruction: f32) -> f32 {
        if !self.spatial {
            return 1.;
        }
        let mut gain = -35. * self.obstruction * obstruction;
        if self.distance_low_pass {
            gain = gain.min(((distance / 0.0254 - 800.) / 2200.).clamp(0., 1.) * -30.);
        }
        if self.large && obstruction < 1. {
            gain *= (distance / (1000. * 0.0254)).clamp(0., 1.);
        }
        1. + gain / 35.
    }
    fn range(&self, dry: f32) -> f32 {
        if self.reverb_send > 0. {
            dry.max(self.wet_distance[1])
        } else {
            dry
        }
    }
    fn priority_range(&self, minimum: f32, maximum: f32) -> f32 {
        let radius = |curve: &SoundCurve, max| {
            if curve.0.iter().any(|point| point[1] > 0.) {
                max
            } else {
                minimum
            }
        };
        let mut range = radius(&self.curves[0], maximum);
        if self.reverb_send > 0. {
            range = range.max(radius(&self.reverb_curves[0], self.wet_distance[1]));
        }
        range.max(f32::EPSILON)
    }
    fn priority_distance(&self, distance: f32, range: f32) -> f32 {
        self.priority_at(if self.spatial {
            1. - (distance / range).min(1.)
        } else {
            0.
        })
    }
    fn priority_at(&self, gain: f32) -> f32 {
        if gain <= self.priority_threshold[0] {
            return self.priority[0] as f32;
        }
        if gain >= self.priority_threshold[1] {
            return self.priority[1] as f32;
        }
        let fraction = (gain - self.priority_threshold[0])
            / (self.priority_threshold[1] - self.priority_threshold[0]);
        self.priority[0] as f32 * (1. - fraction) + self.priority[1] as f32 * fraction
    }
}
#[derive(Clone, Deserialize)]
pub struct SoundNote {
    pub seconds: f32,
    pub alias: String,
}
#[derive(Clone, Deserialize)]
pub struct EmitterDefinition {
    pub alias: String,
    pub position: [f32; 3],
}
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct WaterDefinition {
    pub volumes: Vec<Vec<[f32; 4]>>,
    pub triangles: Vec<[[f32; 3]; 3]>,
}
impl WaterDefinition {
    fn touches(&self, position: Vec3) -> bool {
        let start = position + Vec3::Y * 200. * 0.0254;
        let movement = Vec3::NEG_Y * 400. * 0.0254;
        let epsilon = 0.125 * 0.0254;
        for planes in &self.volumes {
            let mut first = 0_f32;
            let mut last = 1_f32;
            let mut hit = true;
            for plane in planes {
                let normal = Vec3::new(plane[0], plane[1], plane[2]);
                let distance = normal.dot(start) - plane[3];
                let delta = normal.dot(movement);
                if delta == 0. {
                    if distance > 0. {
                        hit = false;
                        break;
                    }
                } else if delta < 0. {
                    first = first.max((distance - epsilon) / -delta);
                } else {
                    last = last.min(distance / -delta);
                }
                if first > last {
                    hit = false;
                    break;
                }
            }
            if hit && first <= 1. && start.y + movement.y * first >= position.y {
                return true;
            }
        }
        for triangle in &self.triangles {
            let [a, b, c] = triangle.map(Vec3::from_array);
            let normal = (b - a).cross(c - a).normalize_or_zero();
            if normal.y == 0. {
                continue;
            }
            let fraction = (normal.dot(a - start) + epsilon) / normal.dot(movement);
            if !(0. ..=1.).contains(&fraction) {
                continue;
            }
            let point = start + movement * fraction;
            let inside = [(a, b), (b, c), (c, a)]
                .iter()
                .all(|(a, b)| (b - a).cross(point - a).dot(normal) >= -0.000001);
            if inside && point.y >= position.y {
                return true;
            }
        }
        false
    }
}
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct AudioDefinition {
    pub aliases: BTreeMap<String, Alias>,
    pub bindings: BTreeMap<String, String>,
    pub timelines: BTreeMap<String, Vec<SoundNote>>,
    pub emitters: Vec<EmitterDefinition>,
    pub surfaces: BTreeMap<String, String>,
    pub character: usize,
    pub absent: BTreeSet<String>,
    pub contexts: BTreeMap<u32, u32>,
    pub(crate) stance: Option<[u32; 4]>,
    pub footsteps: Vec<[Option<String>; 7]>,
    pub water: WaterDefinition,
    pub room_contexts: BTreeMap<String, BTreeMap<u32, u32>>,
    pub ducks: BTreeMap<u32, DuckProfile>,
    pub rooms: BTreeMap<String, RoomDefinition>,
    pub(crate) ambient: BTreeMap<String, ambient::Package>,
    pub(crate) default_room: String,
    pub master: Option<MasterDefinition>,
}
impl AudioDefinition {
    // Origins predates the per-map ambient room declarations.
    fn fallback_room(&self) -> &str {
        if self.default_room.is_empty() {
            "tomb_outdoor"
        } else {
            &self.default_room
        }
    }

    fn contexts_for(
        &self,
        room: &str,
        player: Option<&crate::player::Player>,
    ) -> impl Fn(u32) -> u32 + Copy {
        let room = self.room_contexts.get(room).or_else(|| {
            if self.ambient.contains_key(room) {
                // A declared room can intentionally have no overrides.
                None
            } else {
                self.room_contexts.get(self.fallback_room())
            }
        });
        let stance = self
            .stance
            .zip(player)
            .map(|([key, stand, crouch, prone], player)| {
                (
                    key,
                    if player.prone {
                        prone
                    } else if player.crouched {
                        crouch
                    } else {
                        stand
                    },
                )
            });
        move |key| {
            room.and_then(|overrides| overrides.get(&key).copied())
                .or_else(|| stance.filter(|(k, _)| *k == key).map(|(_, value)| value))
                .or_else(|| self.contexts.get(&key).copied())
                .unwrap_or(0)
        }
    }

    pub(crate) fn resolve_alias(&self, name: &str) -> Option<&str> {
        let name = match name {
            "purchase" => "zmb_cha_ching",
            "music_chest" => "zmb_music_box",
            other => other,
        };
        if let Some((key, _)) = self.named_alias(name) {
            return Some(key);
        }
        if let Some(alias) = self.bindings.get(name) {
            return self.named_alias(alias).map(|(key, _)| key);
        }
        if let Some(alias) = self.absent_alias(name) {
            return Some(alias);
        }
        self.aliases
            .iter()
            .find(|(_, alias)| {
                alias
                    .native
                    .iter()
                    .any(|sound| sound.sound.as_ref().is_some_and(|id| id.0 == name))
            })
            .map(|(name, _)| name.as_str())
    }

    fn named_alias(&self, name: &str) -> Option<(&str, &Alias)> {
        self.aliases
            .get_key_value(name)
            .or_else(|| {
                self.aliases
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
            })
            .map(|(key, alias)| (key.as_str(), alias))
    }
    fn absent_alias(&self, name: &str) -> Option<&str> {
        self.absent
            .get(name)
            .or_else(|| {
                self.absent
                    .iter()
                    .find(|key| key.eq_ignore_ascii_case(name))
            })
            .map(String::as_str)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub master: f32,
    pub effects: f32,
    pub music: f32,
    pub dialogue: f32,
    pub subtitles: bool,
}
impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master: 1.,
            effects: 1.,
            music: 0.7,
            dialogue: 1.,
            subtitles: true,
        }
    }
}
impl AudioSettings {
    fn can_duck(&self, channel: Channel, control: Option<&SoundControl>) -> bool {
        self.channel_gain(channel) > 0. && control.is_none_or(|control| control.volume > 0.)
    }

    pub(crate) fn channel_gain(&self, channel: Channel) -> f32 {
        match channel {
            Channel::Music => self.music,
            Channel::Dialogue => self.dialogue,
            Channel::Effects | Channel::Ambience => self.effects,
        }
    }
}
#[derive(Resource, Default)]
pub struct Subtitle {
    pub text: String,
    owner: Option<Entity>,
    remaining: f32,
    pauseable: bool,
}
#[derive(Component)]
pub struct SurfaceSound(pub String);
#[derive(Resource, Default)]
pub(crate) struct Mixer {
    clock: f32,
    random: crate::gameplay::random::NativeRandom,
    native_previous: BTreeMap<String, usize>,
    native_played: BTreeSet<(String, usize)>,
    native_frame: u64,
    entity_random: Vec<Option<(u32, f32)>>,
}
impl Mixer {
    fn entity_fraction(&mut self, key: u32) -> f32 {
        if self.entity_random.is_empty() {
            self.entity_random.resize(136, None);
        }
        for entry in &mut self.entity_random {
            if entry.is_some_and(|(_, time)| self.clock - time > 30.) {
                *entry = None;
            }
        }
        let index = if let Some(index) = self
            .entity_random
            .iter()
            .position(|entry| entry.is_some_and(|(id, _)| id == key))
        {
            index
        } else {
            let mut largest = (0, 0);
            let mut index = 0;
            while index < self.entity_random.len() {
                let start = index;
                while index < self.entity_random.len() && self.entity_random[index].is_none() {
                    index += 1;
                }
                if index - start > largest.1 {
                    largest = (start, index - start);
                }
                index += 1;
            }
            if largest.1 > 0 {
                largest.0 + largest.1 / 2
            } else {
                self.entity_random
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| a.unwrap().1.total_cmp(&b.unwrap().1))
                    .map(|(index, _)| index)
                    .unwrap_or(0)
            }
        };
        self.entity_random[index] = Some((key, self.clock));
        index as f32 * 0.0074074073
    }
    fn select(
        &mut self,
        name: &str,
        alias: &Alias,
        source: SoundSource,
        context: impl Fn(u32) -> u32,
    ) -> Option<usize> {
        // The source selector considers at most 64 layers. Keep their original
        // indices, since the previous choice is a rank within the filtered set.
        let mut indices = [0; 64];
        let mut len = 0;
        for (index, sound) in alias.native.iter().take(indices.len()).enumerate() {
            let [key, value] = sound.context;
            if key == 0 || value == 0 || context(key) == value {
                indices[len] = index;
                len += 1;
            }
        }
        let available = &indices[..len];
        if available.is_empty() {
            return None;
        }
        let mut choice = 0;
        if available.len() > 1 {
            if alias.native[available[0]].randomize & 4 != 0 {
                let mut seed = (std::ptr::from_ref(alias).addr() as u32).wrapping_add(source.key());
                seed = seed.wrapping_mul(0x41c64e6d).wrapping_add(0x3039);
                choice = ((seed as i32).wrapping_add(((seed as i32) >> 31) as u32 as i32 & 65535)
                    >> 16) as usize
                    & 32767;
                choice %= available.len();
            } else {
                for _ in 0..100 {
                    choice = self.random.crt() as usize % available.len();
                    if available.len() <= 2 || self.native_previous.get(name) != Some(&choice) {
                        break;
                    }
                }
            }
        }
        if let Some(previous) = self.native_previous.get_mut(name) {
            *previous = choice;
        } else {
            self.native_previous.insert(name.into(), choice);
        }
        Some(available[choice])
    }
}

#[test]
fn saturated_variation_cache_evicts_the_least_recent_emitter() {
    let mut mixer = Mixer::default();
    let first = mixer.entity_fraction(0);
    for key in 1..136 {
        mixer.clock += 0.01;
        mixer.entity_fraction(key);
    }
    mixer.clock += 0.01;
    assert_eq!(mixer.entity_fraction(0), first);
    mixer.entity_fraction(136);
    assert_eq!(mixer.entity_fraction(0), first);
    assert!(
        !mixer
            .entity_random
            .iter()
            .flatten()
            .any(|(key, _)| *key == 1)
    );
}

#[derive(Clone, Copy, Debug)]
pub enum SoundSource {
    World(Vec3),
    Entity { entity: Entity, offset: Vec3 },
}
impl SoundSource {
    fn same_emitter(self, other: Self) -> bool {
        match (self, other) {
            (Self::World(a), Self::World(b)) => a == b,
            (Self::Entity { entity: a, .. }, Self::Entity { entity: b, .. }) => a == b,
            _ => false,
        }
    }

    // A compact native key seeds variation. It is not unique across emitters.
    fn key(self) -> u32 {
        match self {
            Self::World(_) => 0xfff,
            Self::Entity { entity, .. } => entity.to_bits() as u32 & 0xfff,
        }
    }
    pub fn attached(entity: Entity) -> Self {
        Self::Entity {
            entity,
            offset: Vec3::ZERO,
        }
    }
    fn position(self, transforms: &TransformHelper) -> Option<Vec3> {
        match self {
            Self::World(position) => Some(position),
            Self::Entity { entity, offset } => transforms
                .compute_global_transform(entity)
                .ok()
                .map(|pose| pose.transform_point(offset)),
        }
    }
}
#[derive(Component, Clone)]
pub struct SoundRequest {
    alias: String,
    source: SoundSource,
    looping: bool,
}
#[derive(Component, Clone, Copy)]
pub struct SoundControl {
    pub volume: f32,
    pub pitch: f32,
}
impl Default for SoundControl {
    fn default() -> Self {
        Self {
            volume: 1.,
            pitch: 1.,
        }
    }
}
pub fn emit(commands: &mut Commands, alias: impl Into<String>, source: SoundSource) -> Entity {
    request(commands, alias.into(), source, false)
}
pub fn emit_loop(commands: &mut Commands, alias: impl Into<String>, source: SoundSource) -> Entity {
    request(commands, alias.into(), source, true)
}

fn request(commands: &mut Commands, alias: String, source: SoundSource, looping: bool) -> Entity {
    commands
        .spawn((
            SessionEntity,
            SoundRequest {
                alias,
                source,
                looping,
            },
        ))
        .id()
}

pub(crate) fn fade_in_loop(
    commands: &mut Commands,
    alias: impl Into<String>,
    source: SoundSource,
    duration: f32,
) -> Entity {
    let sound = emit_loop(commands, alias, source);
    if duration > 0. {
        commands.entity(sound).insert(SoundFade {
            remaining: duration,
            duration,
            out: false,
        });
    }
    sound
}

#[derive(Resource, Default)]
pub(crate) struct StoryReservation(pub Option<Entity>);
#[derive(Resource, Default)]
pub(crate) struct MusicOverride(pub Option<Entity>);
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct PlaybackEvent {
    pub entity: Entity,
    pub status: PlaybackStatus,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaybackStatus {
    Accepted,
    Completed,
    Rejected,
    Cancelled,
}
#[derive(Resource, Default)]
pub(crate) struct Lifetimes(BTreeMap<Entity, bool>);

#[derive(Clone, Deserialize)]
pub struct MasterDefinition {
    pub buses: [f32; 9],
    pub gain: f32,
    pub equalizers: [EqualizerDefinition; 4],
    pub compressor: DynamicsDefinition,
    pub limiter: DynamicsDefinition,
}

#[derive(Clone, Deserialize)]
pub struct EqualizerDefinition {
    pub enabled: bool,
    pub gain: f32,
    pub frequency: f32,
    pub quality: f32,
}

#[derive(Clone, Deserialize)]
pub struct DynamicsDefinition {
    pub enabled: bool,
    pub pre_gain: f32,
    pub post_gain: f32,
    pub threshold: f32,
    pub ratio: f32,
    pub attack: f32,
    pub release: f32,
}

#[derive(Clone, Deserialize)]
pub struct RoomDefinition {
    pub parameters: [f32; 16],
}

#[derive(Clone, Deserialize)]
pub struct DuckProfile {
    pub name: String,
    pub fades: [f32; 2],
    pub delay: f32,
    pub distance: f32,
    pub length: f32,
    pub attenuation: [f32; 32],
    pub filter: [f32; 32],
    pub update_while_paused: bool,
}
impl DuckProfile {
    fn amount(&self, age: f32, stopped: Option<f32>, distance: f32) -> Option<f32> {
        // A short voice can reach its scheduled release before the attack ends.
        // Freeze the attack at that instant, even if a frame crossed both edges.
        let start = stopped.map_or(age, |stop| age.min(stop)) - self.delay;
        let fade = if let Some(stopped) = stopped.filter(|stopped| age > *stopped) {
            let elapsed = age - stopped;
            if start < 0. || elapsed > self.fades[1] {
                return None;
            }
            if start >= self.fades[0] {
                1. - elapsed / self.fades[1]
            } else {
                (start / self.fades[0] - elapsed / self.fades[1]).max(0.)
            }
        } else if start < 0. {
            0.
        } else if start < self.fades[0] {
            start / self.fades[0]
        } else {
            1.
        };
        let spatial = if self.distance > 1.52879e-05 {
            (1. - distance / self.distance).max(0.)
        } else {
            1.
        };
        Some(fade.min(spatial))
    }
}

#[test]
fn a_timed_duck_cannot_keep_attacking_during_release() {
    let profile = DuckProfile {
        name: "short".into(),
        fades: [0.5, 1.],
        delay: 0.25,
        distance: 0.,
        length: 0.375,
        attenuation: [0.; 32],
        filter: [1.; 32],
        update_while_paused: false,
    };
    assert_eq!(profile.amount(0.375, Some(0.375), 0.), Some(0.25));
    assert_eq!(profile.amount(0.5, Some(0.375), 0.), Some(0.125));
    assert_eq!(profile.amount(0.5, Some(0.125), 0.), None);
}

#[test]
fn muting_a_voice_releases_the_mix_without_restarting_its_clock() {
    let mut settings = AudioSettings {
        dialogue: 0.,
        ..default()
    };
    let controls = SoundControl {
        volume: 0.,
        ..default()
    };
    assert!(settings.can_duck(Channel::Effects, None));
    assert!(!settings.can_duck(Channel::Effects, Some(&controls)));

    let id = Entity::from_raw_u32(1).unwrap();
    let profile = DuckProfile {
        name: "log".into(),
        fades: [1., 1.],
        delay: 0.,
        distance: 0.,
        length: 0.,
        attenuation: [0.75; 32],
        filter: [0.5; 32],
        update_while_paused: false,
    };
    let profiles = BTreeMap::from([(1, profile)]);
    let mut voices = [DuckVoice {
        entity: id,
        profile: 1,
        position: Vec3::ZERO,
        seconds: 17.,
        looping: false,
        playing: true,
        paused: false,
        audible: settings.can_duck(Channel::Dialogue, None),
    }];
    let mut ducks = NativeDucks::default();
    ducks.update(&profiles, &voices, Vec3::ZERO, 0.5, false);
    assert_eq!(ducks.gain(8), 1.);
    assert_eq!(ducks.filter[8], 1.);
    settings.dialogue = 0.5;
    voices[0].audible = settings.can_duck(Channel::Dialogue, None);
    ducks.update(&profiles, &voices, Vec3::ZERO, 0.5, false);
    assert_eq!(ducks.active[&id].amount, 1.);
    voices[0].audible = false;
    ducks.update(&profiles, &voices, Vec3::ZERO, 0.5, false);
    assert_eq!(ducks.gain(8), 1.);
    assert_eq!(ducks.filter[8], 1.);
}

struct DuckVoice {
    entity: Entity,
    audible: bool,
    profile: u32,
    position: Vec3,
    seconds: f32,
    looping: bool,
    playing: bool,
    paused: bool,
}
struct DuckInstance {
    profile: u32,
    position: Vec3,
    age: f32,
    stopped: Option<f32>,
    amount: f32,
}
#[derive(Resource)]
pub(crate) struct NativeDucks {
    active: BTreeMap<Entity, DuckInstance>,
    seen: BTreeSet<Entity>,
    voice_indices: HashMap<Entity, usize>,
    attenuation: [f32; 32],
    filter: [f32; 32],
}
impl Default for NativeDucks {
    fn default() -> Self {
        Self {
            active: BTreeMap::new(),
            seen: BTreeSet::new(),
            voice_indices: HashMap::new(),
            attenuation: [1.; 32],
            filter: [1.; 32],
        }
    }
}
#[test]
fn duck_release_takes_the_same_time_at_30_and_120_frames_per_second() {
    for fps in [30, 60, 120] {
        let mut ducks = NativeDucks::default();
        ducks.attenuation[0] = 0.;
        ducks.filter[0] = 0.;
        for _ in 0..fps / 10 {
            ducks.update(&BTreeMap::new(), &[], Vec3::ZERO, 1. / fps as f32, false);
        }
        assert!((ducks.gain(0) - 1.).abs() < 1e-5);
        assert!((ducks.filter[0] - 1.).abs() < 1e-5);
    }
}

impl NativeDucks {
    fn update(
        &mut self,
        profiles: &BTreeMap<u32, DuckProfile>,
        voices: &[DuckVoice],
        listener: Vec3,
        delta: f32,
        paused: bool,
    ) {
        self.voice_indices.clear();
        self.voice_indices.extend(
            voices
                .iter()
                .enumerate()
                .map(|(index, voice)| (voice.entity, index)),
        );
        self.seen
            .retain(|entity| self.voice_indices.contains_key(entity));
        for voice in voices {
            if !voice.playing || voice.paused || self.seen.contains(&voice.entity) {
                continue;
            }
            self.seen.insert(voice.entity);
            if self.active.len() >= 128 {
                continue;
            }
            let profile = &profiles[&voice.profile];
            self.active.insert(
                voice.entity,
                DuckInstance {
                    profile: voice.profile,
                    position: voice.position,
                    age: 0.,
                    amount: 0.,
                    stopped: if profile.length > 1.52879e-05 {
                        Some(profile.length)
                    } else if !voice.looping {
                        Some(voice.seconds - profile.fades[1])
                    } else {
                        None
                    },
                },
            );
        }
        self.active.retain(|entity, instance| {
            let profile = &profiles[&instance.profile];
            let voice = self.voice_indices.get(entity).map(|&index| &voices[index]);
            if paused && !profile.update_while_paused {
                return true;
            }
            let Some(voice) = voice.filter(|voice| voice.playing) else {
                // A stolen or stopped voice can end during the attack. Release
                // from its current amount instead of continuing to duck the mix.
                if profile.fades[1] <= 0. {
                    return false;
                }
                instance.amount -= delta / profile.fades[1];
                return instance.amount > 0.;
            };
            instance.position = voice.position;
            instance.age += delta;
            let Some(amount) = profile.amount(
                instance.age,
                instance.stopped,
                listener.distance(instance.position),
            ) else {
                return false;
            };
            instance.amount = amount;
            true
        });
        let mut target = [1_f32; 32];
        let mut filter = [1_f32; 32];
        for (entity, instance) in &mut self.active {
            // Keep the profile clock in sync so unmuting a long line picks up
            // at the right point. A muted voice must not leave a release tail.
            if self
                .voice_indices
                .get(entity)
                .is_some_and(|&index| !voices[index].audible)
            {
                instance.amount = 0.;
                continue;
            }
            let profile = &profiles[&instance.profile];
            for (target, attenuation) in target.iter_mut().zip(profile.attenuation) {
                *target = target.min(1. - instance.amount * (1. - attenuation));
            }
            for (target, value) in filter.iter_mut().zip(profile.filter) {
                *target = target.min(1. - instance.amount * (1. - value));
            }
        }
        // Slew a full-scale change over 100 ms on any display refresh rate.
        let step = (delta * 10.).clamp(0., 1.);
        for (current, target) in self.attenuation.iter_mut().zip(target) {
            *current += (target - *current).clamp(-step, step);
        }
        for (current, target) in self.filter.iter_mut().zip(filter) {
            *current += (target - *current).clamp(-step, step);
        }
    }
    fn gain(&self, group: u8) -> f32 {
        self.attenuation[group as usize].powi(2)
    }
}
#[test]
fn cutting_a_pistol_voice_mid_attack_cannot_duck_the_next_sound_more() {
    let profile = DuckProfile {
        name: "wpn_cmn_shot_plr".into(),
        fades: [0.1, 1.],
        delay: 0.,
        distance: 0.,
        length: 1.,
        attenuation: [0.; 32],
        filter: [1.; 32],
        update_while_paused: false,
    };
    let id = Entity::from_raw_u32(1).unwrap();
    let profiles = BTreeMap::from([(1, profile)]);
    let shot = DuckVoice {
        audible: true,
        entity: id,
        profile: 1,
        position: Vec3::ZERO,
        seconds: 0.95,
        looping: false,
        playing: true,
        paused: false,
    };
    let mut ducks = NativeDucks::default();
    ducks.update(&profiles, &[shot], Vec3::ZERO, 0.05, false);
    assert_eq!(ducks.active[&id].amount, 0.5);
    ducks.update(&profiles, &[], Vec3::ZERO, 0.05, false);
    assert!((ducks.active[&id].amount - 0.45).abs() < 1e-6);
    ducks.update(&profiles, &[], Vec3::ZERO, 0.5, false);
    assert!(ducks.active.is_empty());
}

#[derive(Component, Default)]
pub(crate) struct SemanticPlayback {
    pub(crate) accepted: bool,
    completed: bool,
    voice: Option<Arc<reverb::VoiceControl>>,
    obstruction: f32,
    obstruction_target: f32,
}

impl SemanticPlayback {
    fn finished(&self) -> bool {
        self.voice
            .as_ref()
            .is_some_and(|voice| voice.done.load(Ordering::Acquire))
    }

    #[cfg(feature = "dev-tools")]
    pub(crate) fn rendered_peak(&self) -> f32 {
        self.voice.as_ref().map_or(0., |voice| {
            f32::from_bits(voice.peak.load(Ordering::Relaxed))
        })
    }

    #[cfg(all(feature = "dev-tools", not(feature = "renzora")))]
    pub(crate) fn voice_snapshot(&self) -> Option<serde_json::Value> {
        let voice = self.voice.as_ref()?;
        let read = |v: &std::sync::atomic::AtomicU32| f32::from_bits(v.load(Ordering::Relaxed));
        Some(serde_json::json!({
            "dry": read(&voice.dry), "wet": read(&voice.wet),
            "stereo": voice.spatial.each_ref().map(read),
            "speed": read(&voice.speed), "paused": voice.paused.load(Ordering::Acquire),
            "done": self.finished(), "peak": self.rendered_peak(),
        }))
    }
}

impl Drop for SemanticPlayback {
    fn drop(&mut self) {
        if let Some(voice) = &self.voice {
            voice.stopped.store(true, Ordering::Release);
        }
    }
}
#[derive(Component)]
struct PendingRoom(Handle<AudioSource>);
#[derive(Component, Clone)]
pub struct SoundFade {
    pub remaining: f32,
    pub duration: f32,
    pub out: bool,
}
pub(crate) fn fade_out(commands: &mut Commands, sound: Entity, duration: f32) {
    // Read the fade at command application, including any fade queued this frame.
    // A loop can outlive its mixer voice.
    commands
        .entity(sound)
        .queue_silenced(move |mut entity: EntityWorldMut| {
            // Distant loops can wait indefinitely for a listener. There is
            // no voice to fade yet, and maintain only ticks playing sounds.
            if entity
                .get::<SoundRequest>()
                .is_some_and(|request| request.looping)
            {
                entity.despawn();
                return;
            }
            let current = entity.get::<SoundFade>();
            let remaining = duration * current.map_or(1., SoundFade::level);
            if current.is_some_and(|fade| fade.out && fade.remaining <= remaining) {
                return;
            }
            entity.insert(SoundFade {
                remaining,
                duration,
                out: true,
            });
        });
}
impl SoundFade {
    fn level(&self) -> f32 {
        let fraction = (self.remaining / self.duration.max(0.001)).clamp(0., 1.);
        if self.out { fraction } else { 1. - fraction }
    }
}

#[test]
fn fading_a_loop_before_it_starts_cancels_the_request() {
    let mut world = World::new();
    let sound = emit_loop(
        &mut world.commands(),
        "distant",
        SoundSource::World(Vec3::X * 100.),
    );
    fade_out(&mut world.commands(), sound, 1.);
    world.flush();
    assert!(world.get_entity(sound).is_err());
}

#[test]
fn reversing_a_fade_keeps_its_current_level() {
    let mut world = World::new();
    let sound = world.spawn_empty().id();
    world.commands().entity(sound).insert(SoundFade {
        remaining: 0.375,
        duration: 0.5,
        out: false,
    });
    fade_out(&mut world.commands(), sound, 1.);
    world.flush();
    let fade = world.get::<SoundFade>(sound).unwrap();
    assert!(fade.out);
    assert_eq!(fade.level(), 0.25);
    assert_eq!(fade.remaining, 0.25);

    // A repeat request cannot stretch the tail or turn the volume back up.
    fade_out(&mut world.commands(), sound, 2.);
    world.flush();
    let fade = world.get::<SoundFade>(sound).unwrap();
    assert_eq!(fade.level(), 0.25);
    assert_eq!(fade.remaining, 0.25);
}
pub fn binding(commands: &mut Commands, game: &GameDefinition, key: &str, source: SoundSource) {
    if let Some(alias) = game.audio.bindings.get(key) {
        emit(commands, alias.clone(), source);
    }
}
#[derive(Component)]
pub(crate) struct PlayingSound {
    pub(crate) alias: String,
    pub(crate) channel: Channel,
    pub(crate) source: SoundSource,
    pub(crate) looping: bool,
    pub(crate) base: f32,
    pub(crate) distance_min: f32,
    pub(crate) distance: f32,
    priority: f32,
    priority_range: f32,
    started: f32,
    native: usize,
    frame: u64,
    delay: f32,
    age: f32,
    stop_remaining: Option<f32>,
    speed: f32,
    velocity: Vec3,
}

fn pitch_speed(value: f32) -> f32 {
    if (value - 1.).abs() < 1.52879e-05 {
        1.
    } else {
        value.clamp(0.01, 1.9)
    }
}
fn spatial_gains(emitter: Vec3, left_ear: Vec3, right_ear: Vec3) -> [f32; 2] {
    let left = left_ear.distance(emitter);
    let right = right_ear.distance(emitter);
    let gap = left_ear.distance(right_ear);
    let pan = if gap > 0. {
        ((right - left) / gap).clamp(-1., 1.)
    } else {
        0.
    };
    [pan, -pan].map(|side| ((1. + side) * 0.5).sqrt())
}
#[derive(Component)]
pub(crate) struct RetiringSound;
pub struct GameAudioPlugin;
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct AudioPlayback;

// Both Zombies sessions use the same decoder, voice limits and listener.
// Session-specific systems decide which events to send to this playback path.
fn install_playback(app: &mut App) {
    app.init_asset::<AudioSource>()
        .init_asset_loader::<bevy::audio::AudioLoader>()
        .add_systems(Last, output::submit);
    app.init_resource::<ControlSettings>()
        .init_resource::<Subtitle>()
        .init_resource::<Mixer>()
        .init_resource::<StoryReservation>()
        .init_resource::<MusicOverride>()
        .init_resource::<Lifetimes>()
        .init_resource::<NativeDucks>()
        .init_resource::<reverb::ListenerRoom>()
        .add_message::<PlaybackEvent>()
        .add_systems(
            PostUpdate,
            (playback::play, route, lifecycle, subtitles, maintain)
                .chain()
                .after(crate::presentation::CameraPose)
                .before(bevy::transform::TransformSystems::Propagate)
                .in_set(AudioPlayback),
        );
}

#[cfg(not(feature = "renzora"))]
pub(crate) fn install_survival(app: &mut App) {
    install_playback(app);
    app.init_resource::<crate::generators::Generators>()
        .init_resource::<crate::environment::weather::Weather>()
        .init_resource::<ambient::Listener>()
        .add_systems(Update, reverb::update);
    gameplay::install_survival_weapons(app);
}

impl Plugin for GameAudioPlugin {
    fn build(&self, app: &mut App) {
        install_playback(app);
        app.add_systems(
            Update,
            (settings, reverb::update)
                .chain()
                .after(crate::input::pause_and_restart),
        )
        .add_systems(OnEnter(GameState::GameOver), (stop, game_over).chain())
        .add_systems(OnEnter(GameState::Loading), stop);
        app.add_systems(
            OnEnter(GameState::StartingSession),
            stop.before(crate::session::SessionSetup::Initialize),
        );
        app.add_systems(OnEnter(GameState::MainMenu), stop);
        app.add_systems(OnEnter(GameState::Ending), stop);
        ambient::install(app);
        gameplay::install(app);
        dialogue::install(app);
        narrative::install(app);
    }
}
fn settings(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<GameState>>,
    mut settings: ResMut<ControlSettings>,
) {
    if **state != GameState::Paused {
        return;
    }
    let step = if keys.pressed(KeyCode::ShiftLeft) {
        -0.1
    } else {
        0.1
    };
    if keys.just_pressed(KeyCode::F6) {
        settings.audio.master = (settings.audio.master + step).clamp(0., 1.);
    }
    if keys.just_pressed(KeyCode::F7) {
        settings.audio.music = (settings.audio.music + step).clamp(0., 1.);
    }
    if keys.just_pressed(KeyCode::F8) {
        settings.audio.effects = (settings.audio.effects + step).clamp(0., 1.);
    }
    if keys.just_pressed(KeyCode::F9) {
        settings.audio.dialogue = (settings.audio.dialogue + step).clamp(0., 1.);
    }
    if keys.just_pressed(KeyCode::F10) {
        settings.audio.subtitles = !settings.audio.subtitles;
    }
}
#[derive(Default)]
struct AudioFrameScratch {
    sources: Vec<(Entity, SoundSource)>,
    positions: HashMap<Entity, Option<Vec3>>,
    voices: Vec<DuckVoice>,
}

fn maintain(
    mut commands: Commands,
    state: Res<State<GameState>>,
    controls: Res<ControlSettings>,
    time: MixTime,
    game: Option<Res<GameDefinition>>,
    camera: Query<(Entity, &SpatialListener), With<crate::rendering::GameCamera>>,
    mut queries: ParamSet<(
        TransformHelper,
        Query<(
            Entity,
            &mut PlayingSound,
            &mut SemanticPlayback,
            &mut Transform,
            Option<&RetiringSound>,
            Option<&mut SoundFade>,
            Option<&SoundControl>,
        )>,
    )>,
    mut events: MessageWriter<PlaybackEvent>,
    mut lifetimes: ResMut<Lifetimes>,
    mut ducks: ResMut<NativeDucks>,
    query: avian3d::prelude::SpatialQuery,
    contents: Query<&crate::assets::WorldContents>,
    mut obstruction_frame: Local<u32>,
    mut scratch: Local<AudioFrameScratch>,
    ambient: Res<ambient::Listener>,
    mut subtitle: ResMut<Subtitle>,
) {
    let Some(game) = game else { return };
    *obstruction_frame = obstruction_frame.wrapping_add(1);
    let AudioFrameScratch {
        sources,
        positions,
        voices,
    } = &mut *scratch;
    sources.clear();
    sources.extend(queries.p1().iter().map(|(e, s, ..)| (e, s.source)));
    let transforms = queries.p0();
    let listener_pose = camera
        .single()
        .ok()
        .and_then(|(e, _)| transforms.compute_global_transform(e).ok())
        .unwrap_or_default();
    let listener = listener_pose.translation();
    let ears = camera
        .single()
        .map_or_else(|_| SpatialListener::default(), |(_, ears)| ears.clone());
    let left_ear = listener_pose.transform_point(ears.left_ear_offset);
    let right_ear = listener_pose.transform_point(ears.right_ear_offset);
    positions.clear();
    positions.extend(
        sources
            .iter()
            .map(|&(e, source)| (e, source.position(&transforms))),
    );
    voices.clear();
    voices.extend(
        queries
            .p1()
            .iter()
            .filter_map(|(entity, sound, semantic, pose, .., ctrl)| {
                let native = &game.audio.aliases[&sound.alias].native[sound.native];
                let profile = native.duck?;
                if !native.spatial && game.audio.ducks[&profile].distance > 1.52879e-05 {
                    return None;
                }
                Some(DuckVoice {
                    entity,
                    audible: controls.audio.can_duck(sound.channel, ctrl),
                    profile,
                    position: positions[&entity].unwrap_or(pose.translation),
                    seconds: native.seconds.unwrap_or(0.) / pitch_speed(sound.speed),
                    looping: sound.looping,
                    playing: semantic.voice.is_some()
                        && !semantic.finished()
                        && sound.delay <= time.delta_secs(),
                    paused: **state == GameState::Paused && native.pauseable,
                })
            }),
    );
    if matches!(**state, GameState::Playing | GameState::Paused) {
        voices.extend(ambient.snapshot(listener, **state == GameState::Paused));
    }
    ducks.update(
        &game.audio.ducks,
        voices,
        listener,
        time.delta_secs(),
        **state == GameState::Paused,
    );
    let mut sounds = queries.p1();
    for (entity, mut sound, mut semantic, mut pose, retiring, fade, control) in &mut sounds {
        if semantic.finished() {
            semantic.completed = true;
            lifetimes.0.insert(entity, true);
            events.write(PlaybackEvent {
                entity,
                status: PlaybackStatus::Completed,
            });
            commands.entity(entity).try_despawn();
            continue;
        }
        let native = &game.audio.aliases[&sound.alias].native[sound.native];
        let paused = **state == GameState::Paused && native.pauseable;
        if !paused {
            sound.delay = (sound.delay - time.delta_secs()).max(0.);
        }
        let playing = semantic.voice.is_some() && !paused && sound.delay <= 0.;
        if let Some(position) = positions[&entity] {
            pose.translation = position;
            if !paused && matches!(sound.source, SoundSource::World(_)) {
                pose.translation += sound.velocity * time.delta_secs();
                sound.source = SoundSource::World(pose.translation);
            }
        } else {
            sound.source = SoundSource::World(pose.translation);
            if sound.looping || native.stop_on_death {
                let duration = native.fades[1].max(0.) * native.fade_in(sound.age);
                sound.stop_remaining.get_or_insert(duration);
            }
        }
        let distance = if native.spatial {
            listener.distance(pose.translation)
        } else {
            0.
        };
        let mut gain = controls.audio.channel_gain(sound.channel) * ducks.gain(native.duck_group);
        if native.spatial && native.obstruction > 0. && playing {
            if !semantic.accepted
                || (entity.to_bits() as u32).wrapping_add(*obstruction_frame) & 3 == 0
            {
                semantic.obstruction_target =
                    obstruction::amount(listener, pose.translation, |start, end| {
                        let delta = end - start;
                        let Ok(direction) = Dir3::new(delta) else {
                            return None;
                        };
                        query
                            .cast_ray_predicate(
                                start,
                                direction,
                                delta.length(),
                                true,
                                &avian3d::prelude::SpatialQueryFilter::default(),
                                &|entity| {
                                    contents
                                        .get(entity)
                                        .is_ok_and(|contents| contents.0 & 0x31 != 0)
                                },
                            )
                            .map(|hit| hit.distance / delta.length())
                    });
                if !semantic.accepted {
                    semantic.obstruction = semantic.obstruction_target;
                }
            }
            semantic.obstruction += (semantic.obstruction_target - semantic.obstruction)
                .clamp(-time.delta_secs() * 6., time.delta_secs() * 6.);
        }
        sound.priority = native.priority_distance(distance, sound.priority_range);
        if playing && sound.stop_remaining.is_none() {
            sound.age += time.delta_secs();
        }
        if retiring.is_some() {
            let duration = native.fades[1].max(0.) * native.fade_in(sound.age);
            sound.stop_remaining.get_or_insert(duration);
        }
        if let Some(mut remaining) = sound.stop_remaining {
            if !paused {
                remaining = (remaining - time.delta_secs()).max(0.);
            }
            sound.stop_remaining = Some(remaining);
            if remaining == 0. {
                commands.entity(entity).try_despawn();
                continue;
            }
            gain *= (remaining / native.fades[1]).clamp(0., 1.).powi(2);
        } else {
            gain *= native.fade_in(sound.age).powi(2);
        }
        if let Some(mut fade) = fade {
            // Loading and a start delay must not consume the fade-in. A fade-out
            // can still retire a pending voice before it reaches the mixer.
            if !paused && (playing || fade.out) {
                fade.remaining = (fade.remaining - time.delta_secs()).max(0.);
            }
            gain *= fade.level().powi(2);
            if fade.remaining == 0. {
                if fade.out {
                    commands.entity(entity).try_despawn();
                    continue;
                }
                commands.entity(entity).try_remove::<SoundFade>();
            }
        }
        if playing && !semantic.accepted {
            semantic.accepted = true;
            subtitle.show(&game, native, Some(entity));
            events.write(PlaybackEvent {
                entity,
                status: PlaybackStatus::Accepted,
            });
        }
        if let Some(voice) = &semantic.voice {
            let source_gain =
                (sound.base * gain * control.map_or(1., |control| control.volume)).clamp(0., 1.);
            let falloff = if native.spatial {
                SoundCurve::falloff(&native.curves, distance, sound.distance_min, sound.distance)
            } else {
                1.
            };
            let bus = game
                .audio
                .master
                .as_ref()
                .map_or(1., |master| native.bus_gain(master));
            let volume = source_gain
                * falloff
                * (1. - semantic.obstruction * (native.obstruction * 0.5 - 0.25).max(0.))
                * bus;
            let [minimum, maximum] = native.wet_distance;
            let wet = source_gain * native.reverb_send / 100.
                * SoundCurve::falloff(&native.reverb_curves, distance, minimum, maximum)
                * (1.
                    - semantic.obstruction
                        * (1. - (0.75 + native.obstruction * 0.5).clamp(0., 1.)));
            let filter = ducks.filter[native.duck_group as usize]
                .min(native.spatial_filter(distance, semantic.obstruction));
            voice.filter.store(filter.to_bits(), Ordering::Relaxed);
            voice.wet.store(wet.to_bits(), Ordering::Relaxed);
            let speed = pitch_speed(sound.speed * control.map_or(1., |control| control.pitch));
            voice.dry.store(volume.to_bits(), Ordering::Relaxed);
            if voice.positioned {
                for (channel, gain) in spatial_gains(pose.translation, left_ear, right_ear)
                    .into_iter()
                    .enumerate()
                {
                    voice.spatial[channel].store(gain.to_bits(), Ordering::Relaxed);
                }
            }
            voice.speed.store(speed.to_bits(), Ordering::Relaxed);
            voice.paused.store(!playing, Ordering::Release);
        }
    }
}
fn stop(
    mut commands: Commands,
    sounds: Query<Entity, Or<(With<PlayingSound>, With<SoundRequest>)>>,
    mut mixer: ResMut<Mixer>,
    mut subtitle: ResMut<Subtitle>,
    mut reservation: ResMut<StoryReservation>,
    mut music: ResMut<MusicOverride>,
    mut ducks: ResMut<NativeDucks>,
    mut room: ResMut<reverb::ListenerRoom>,
    buses: Query<Entity, With<RoomOutput>>,
    mut lifetimes: ResMut<Lifetimes>,
    mut events: ResMut<Messages<PlaybackEvent>>,
    mut narrative: ResMut<Messages<NarrativeProgress>>,
    mut robots: ResMut<Messages<RobotPurgeReady>>,
) {
    lifetimes.0.clear();
    events.clear();
    narrative.clear();
    robots.clear();
    reservation.0 = None;
    music.0 = None;
    for e in &sounds {
        commands.entity(e).try_despawn();
    }
    for entity in &buses {
        commands.entity(entity).try_despawn();
    }
    *room = reverb::ListenerRoom::default();
    *mixer = Mixer::default();
    *ducks = NativeDucks::default();
    *subtitle = Subtitle::default();
}
// A generator raid can still be active when the player dies.
fn allowed_during_raid(alias: &str) -> bool {
    matches!(
        alias,
        "mus_zombie_dog_start" | "mus_zombie_dog_end" | "mus_zombie_game_over"
    )
}

#[test]
fn raids_suppress_round_cues_but_allow_game_over() {
    assert!(allowed_during_raid("mus_zombie_game_over"));
    assert!(allowed_during_raid("mus_zombie_dog_start"));
    assert!(allowed_during_raid("mus_zombie_dog_end"));
    assert!(!allowed_during_raid("mus_zombie_round_start"));
}

fn game_over(mut commands: Commands, game: Option<Res<GameDefinition>>) {
    if game.is_some_and(|g| g.audio.aliases.contains_key("mus_zombie_game_over")) {
        emit(
            &mut commands,
            "mus_zombie_game_over",
            SoundSource::World(Vec3::ZERO),
        );
    }
}
fn subtitles(
    state: Res<State<GameState>>,
    time: MixTime,
    mut subtitle: ResMut<Subtitle>,
    voices: Query<(&PlayingSound, &SemanticPlayback)>,
) {
    // Follow the real voice through pitch and pause changes. Only text-only
    // cues and loops need a timer to clear their captions.
    if subtitle.text.is_empty() {
        return;
    }
    if let Some(owner) = subtitle.owner {
        match voices.get(owner) {
            Ok((sound, voice)) if !voice.finished() => {
                if !sound.looping {
                    return;
                }
            }
            _ => subtitle.remaining = 0.,
        }
    }
    if **state != GameState::Paused || !subtitle.pauseable {
        subtitle.remaining = (subtitle.remaining - time.delta_secs()).max(0.);
    }
    if subtitle.remaining == 0. {
        subtitle.owner = None;
        subtitle.text.clear();
    }
}

#[derive(Resource)]
pub(crate) struct SilentOutput;

fn route(
    silent: Option<Res<SilentOutput>>,
    mut commands: Commands,
    server: Res<AssetServer>,
    streams: Res<Assets<AudioSource>>,
    mut room: ResMut<reverb::ListenerRoom>,
    mut pending: Query<(Entity, &PendingRoom, &mut SemanticPlayback, &PlayingSound)>,
    game: Option<Res<GameDefinition>>,
) {
    let Some(game) = game else { return };
    for (entity, pending, mut semantic, sound) in &mut pending {
        if matches!(
            server.get_load_state(pending.0.id()),
            Some(bevy::asset::LoadState::Failed(_))
        ) {
            commands.entity(entity).try_despawn();
            continue;
        }
        let input = streams.get(&pending.0);
        if let Some(input) = input {
            let native = &game.audio.aliases[&sound.alias].native[sound.native];
            let voice = match room.enqueue(input, sound.looping, native) {
                Ok(voice) => voice,
                Err(error) => {
                    warn!(
                        "Unable to decode {} ({:?}): {error}",
                        sound.alias,
                        pending.0.path()
                    );
                    commands.entity(entity).try_despawn();
                    continue;
                }
            };
            if !room.started {
                let bus = room.start_bus(game.audio.master.as_ref(), silent.is_some());
                #[cfg(feature = "renzora")]
                commands.spawn((SessionEntity, RoomOutput::new(bus.decoder())));
                #[cfg(not(feature = "renzora"))]
                commands.spawn((SessionEntity, RoomOutput::new(bus)));
            }
            semantic.voice = Some(voice);
            commands.entity(entity).try_remove::<PendingRoom>();
        }
    }
}
fn lifecycle(
    playing: Query<Entity, With<PlayingSound>>,
    mut lifetimes: ResMut<Lifetimes>,
    mut events: MessageWriter<PlaybackEvent>,
) {
    lifetimes.0.retain(|entity, completed| {
        if playing.contains(*entity) {
            true
        } else {
            if !*completed {
                events.write(PlaybackEvent {
                    entity: *entity,
                    status: PlaybackStatus::Cancelled,
                });
            }
            false
        }
    });
}

#[test]
fn pause_shortcuts_and_persistence_read_the_same_volume() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut app = App::new();
    crate::input::settings::install(&mut app, Some(path.clone()));
    app.insert_resource(State::new(GameState::Paused))
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(Update, settings);
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.press(KeyCode::ShiftLeft);
    keys.press(KeyCode::F7);
    keys.press(KeyCode::F10);
    app.update();
    let settings = app.world().resource::<ControlSettings>().clone();
    assert!((settings.audio.music - 0.6).abs() < 1e-6);
    assert!(!settings.audio.subtitles);
    assert_eq!(settings.audio.effects, 1.);
    assert_eq!(
        app.world_mut()
            .resource_mut::<crate::input::settings::SettingsStore>()
            .save_changes(&settings),
        None
    );
    assert_eq!(crate::input::settings::read(&path).unwrap(), settings);
}
