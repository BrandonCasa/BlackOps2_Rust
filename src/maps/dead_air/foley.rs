//! Handling sounds follow the same action clocks as the viewmodel. Only
//! irreversible world actions use a pre-timed secondary chain.
use crate::{
    GameState,
    audio::{self, SoundControl, SoundSource},
    gameplay::GameStep,
    maps::MapId,
    origins::{ContentId, GameDefinition, WeaponAnimation, WeaponId},
    player::Player,
    weapons::{
        WeaponInventory, WeaponSignal,
        dead_air::{self as weapons, Foley, Mechanism},
    },
};
use bevy::prelude::*;

#[cfg(test)]
mod tests;

struct Recording {
    name: &'static str,
    file: &'static str,
    mixer: &'static str,
    seconds: f32,
    gain: f32,
    send: f32,
}

macro_rules! recordings {
    ($($name:ident $file:literal $mixer:literal $seconds:literal $gain:literal $send:literal;)*) => {
        $(pub(super) const $name: &str = concat!("wpn_deadair_", $file);)*

        fn embed(app: &mut App) {
            $(bevy::asset::embedded_asset!(app, concat!("foley/", $file, ".ogg"));)*
        }

        const RECORDINGS: &[Recording] = &[$(Recording {
            name: $name, file: concat!("foley/", $file), mixer: $mixer,
            seconds: $seconds, gain: $gain, send: $send,
        }),*];
    };
}

// Retain the mix bus, priority range, voice limits and duck group for each
// type of contact. Gain is the peak of the randomized playback interval.
recordings! {
    CATCH     "catch"     "fly_ak47_mag_out"        0.43 0.063 0.05;
    BOLT_OUT  "bolt_out"  "fly_ak47_bolt_back"      0.93 0.086 0.08;
    SNAP      "snap"      "fly_ak47_bolt_release"   0.49 0.078 0.07;
    EXTRACT   "extract"   "fly_ak47_mag_out"        0.98 0.070 0.04;
    INSERT    "insert"    "fly_870mcs_mag_in"       0.51 0.062 0.04;
    TUMBLER   "tumbler"   "fly_ballista_bolt_down"  1.08 0.064 0.06;
    INDEX     "index"     "fly_870mcs_mag_in"       0.48 0.053 0.05;
    LEVER     "lever"     "fly_ballista_bolt_down"  0.76 0.080 0.08;
    SEAR      "sear"      "wpn_ak47_dryfire_plr"    0.59 0.106 0.04;
    CUFF      "cuff"      "fly_gear_reload_plr"     0.74 0.021 0.02;
    KIT       "kit"       "wpn_ak47_raise_plr"      0.95 0.038 0.04;
    POUCH     "pouch"     "fly_gear_reload_plr"     0.81 0.032 0.02;
    BUCKLE    "buckle"    "wpn_ak47_raise_plr"      1.19 0.040 0.03;
    SEAT      "seat"      "fly_ak47_mag_in"         0.89 0.090 0.07;
    LATCH     "latch"     "fly_ak47_bolt_release"   0.90 0.064 0.06;
    RATCHET   "ratchet"   "fly_ak47_bolt_back"      0.95 0.072 0.08;
    ARC       "arc"       "fly_ak47_mag_in"         1.65 0.042 0.15;
    DISCHARGE "discharge" "fly_ak47_mag_out"        1.00 0.039 0.13;
    SLAM      "slam"      "zmb_pneumatic_door"      1.25 0.176 0.43;
    SKID      "skid"      "zmb_whoosh"              1.20 0.146 0.32;
    HATCH     "hatch"     "zmb_pneumatic_door"      1.16 0.147 0.28;
    HEAVE     "heave"     "zmb_whoosh"              1.46 0.135 0.26;
    SLIDE     "slide"     "zmb_pneumatic_door"      1.67 0.164 0.32;
    DEBRIS    "debris"    "zmb_couch_slam"          1.49 0.138 0.38;
}

pub(super) fn configure(game: &mut GameDefinition) {
    for rec in RECORDINGS {
        super::soundtrack::clip(
            game,
            rec.name,
            rec.file,
            rec.mixer,
            rec.seconds,
            rec.gain,
            "",
        );
        let Some(layer) = game
            .audio
            .aliases
            .get_mut(rec.name)
            .and_then(|a| a.native.first_mut())
        else {
            continue;
        };
        let sample = &mut game.content.sounds[layer.sound_index.unwrap()];
        layer.reverb_send = rec.send;
        layer.randomize = 3;
        sample.volume = rec.gain * 0.89;
        if layer.spatial {
            sample.distance_min = 1.9;
            sample.distance = 29.;
            sample.pitch = [0.98, 1.02];
        } else {
            sample.pitch = [0.966, 1.037];
        }
        // Secondary delays in the mixer are relative to the initial request.
        // Debris already has a terminal impact from the access controller.
        let (delay, next) = match rec.name {
            HATCH => (0., Some(SLIDE)),
            SLIDE => (0.095, Some(SLAM)),
            SLAM => (0.74, None),
            HEAVE => (0., Some(SKID)),
            SKID => (0.11, Some(DEBRIS)),
            DEBRIS => (0.31, None),
            _ => continue,
        };
        layer.delay = delay;
        layer.secondary = next.map(String::from);
    }

    // Combat emits a binding on the first tick as well as the arms notifies.
    // Keep reports, echoes, zoom and melee. Absent catalogs stay untouched.
    if game.audio.aliases.contains_key(CATCH) {
        for weapon in &game.content.weapons {
            if Mechanism::of(&weapon.id).is_some() {
                for event in ["dry_fire", "reload", "reload_empty"] {
                    game.audio
                        .bindings
                        .remove(&format!("{}.{event}", weapon.id.0));
                }
            }
        }
    }
}

pub(crate) fn owns(game: &GameDefinition, id: &WeaponId) -> bool {
    game.map == MapId::DeadAir
        && Mechanism::of(id).is_some()
        && game.audio.aliases.contains_key(CATCH)
}

pub(crate) fn owns_notes(game: &GameDefinition, id: &WeaponId, clip: &ContentId) -> bool {
    use WeaponAnimation::*;
    owns(game, id)
        && game.content.weapon(id).is_some_and(|weapon| {
            weapon.animation_actions.iter().any(|(action, key)| {
                key == clip
                    && (action.equip_event().is_some()
                        || matches!(
                            action,
                            Reload
                                | ReloadEmpty
                                | ReloadStart
                                | ReloadEnd
                                | Rechamber
                                | AdsRechamber
                        ))
            })
        })
}

pub(super) fn install(app: &mut App, coop: bool) {
    embed(app);
    if coop {
        app.add_systems(
            PostUpdate,
            update
                .after(crate::presentation::CameraPose)
                .before(audio::AudioPlayback)
                .run_if(in_state(GameState::Playing)),
        );
    } else {
        app.add_systems(
            FixedUpdate,
            update
                .after(GameStep::Rounds)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

fn update(
    mut commands: Commands,
    game: Res<GameDefinition>,
    players: Query<(Entity, &WeaponInventory), With<Player>>,
    mut track: Local<Track>,
) {
    let Some((owner, inventory, id, kind, frame)) =
        players.single().ok().and_then(|(owner, inventory)| {
            let def = inventory.definition(&game.content.weapons)?;
            Some((
                owner,
                inventory,
                &def.id,
                Mechanism::of(&def.id)?,
                weapons::foley(inventory, def)?,
            ))
        })
    else {
        *track = Track::default();
        return;
    };
    let packed = id.0.ends_with("_upgraded_zm");
    let pitch = match kind {
        Mechanism::Morse => 1.09,
        Mechanism::Riptide => 1.04,
        Mechanism::Corona => 1.01,
        Mechanism::Cutlass => 0.97,
        Mechanism::Relay => 0.94,
        Mechanism::Harpoon => 0.90,
        Mechanism::Siren => 0.87,
        Mechanism::Undertow => 0.84,
    } * if packed { 1.045 } else { 1. };
    track.advance(
        (owner, kind, packed),
        inventory.sequence,
        inventory.signal,
        frame,
        |alias| {
            let entity = audio::emit(&mut commands, alias, SoundSource::attached(owner));
            commands
                .entity(entity)
                .insert(SoundControl { pitch, ..default() });
        },
    );
}

#[derive(Default)]
struct Track {
    source: Option<(Entity, Mechanism, bool)>,
    sequence: u64,
    previous: Foley,
    interrupted_cycle: bool,
}

type Marker = (f32, &'static str);

// Advance the high-water mark even if a network snapshot skips several
// contacts. Never flush pending contacts when an action is canceled.
fn cross(
    previous: Option<f32>,
    current: &mut Option<f32>,
    markers: &[Marker],
    play: &mut impl FnMut(&'static str),
) {
    let Some(now) = current else { return };
    let before = previous.unwrap_or(-f32::EPSILON);
    *now = now.max(before);
    for &(at, sound) in markers {
        if before < at && at <= *now {
            play(sound);
        }
    }
}

impl Track {
    fn advance(
        &mut self,
        source: (Entity, Mechanism, bool),
        sequence: u64,
        signal: WeaponSignal,
        mut now: Foley,
        mut play: impl FnMut(&'static str),
    ) {
        use Mechanism::*;
        let kind = source.1;
        let same = self.source == Some(source);
        let fresh = !same || sequence != self.sequence;
        let previous = if fresh {
            Foley::default()
        } else {
            self.previous
        };
        if now.dry && !previous.dry {
            play(SEAR);
        }
        cross(
            previous.raise,
            &mut now.raise,
            &[(0.05, CUFF), (0.32, KIT), (0.73, LATCH)],
            &mut play,
        );
        cross(
            previous.lower,
            &mut now.lower,
            &[(0.12, BUCKLE), (0.64, POUCH)],
            &mut play,
        );
        // Catch travel starts at .12, magazine clears the well at .375, the
        // fresh magazine makes contact at .60 and transfers ammo at .75.
        let electric = matches!(kind, Relay | Siren | Undertow);
        let release = if electric { DISCHARGE } else { SNAP };
        let rack = match kind {
            Harpoon => LEVER,
            Relay => RATCHET,
            _ => BOLT_OUT,
        };
        cross(
            previous.feed,
            &mut now.feed,
            &[
                (0.04, CUFF),
                (0.126, CATCH),
                (0.205, release),
                (0.25, EXTRACT),
                (0.44, POUCH),
                (0.602, INSERT),
                (0.75, SEAT),
                (0.782, rack),
                (0.924, if electric { ARC } else { LATCH }),
            ],
            &mut play,
        );
        let shell = match kind {
            Corona => &[(0.04, POUCH), (0.26, INDEX), (0.42, INSERT), (0.70, SNAP)],
            Undertow => &[(0.04, CUFF), (0.21, CATCH), (0.39, INSERT), (0.70, ARC)],
            _ => &[(0.04, POUCH), (0.21, CATCH), (0.39, INSERT), (0.70, SEAT)],
        };
        cross(previous.shell, &mut now.shell, shell, &mut play);
        let close = match kind {
            Corona => &[(0.05, TUMBLER), (0.57, INDEX), (0.82, LATCH)],
            Undertow => &[(0.05, RATCHET), (0.55, LEVER), (0.94, SNAP)],
            _ => &[(0.05, BOLT_OUT), (0.51, LEVER), (0.86, SNAP)],
        };
        cross(previous.closing, &mut now.closing, close, &mut play);

        // The shot and rechamber are separate inventory signals for a single
        // stroke. The elapsed-shot fallback may outlast an interrupting reload.
        let shot = fresh && signal == WeaponSignal::Fire;
        if !same || shot {
            self.interrupted_cycle = false;
        }
        if !matches!(
            signal,
            WeaponSignal::Fire | WeaponSignal::Rechamber | WeaponSignal::Idle
        ) {
            self.interrupted_cycle = true;
        }
        if self.interrupted_cycle {
            now.cycle = None;
        }
        let last = if same && !shot {
            self.previous.cycle
        } else {
            None
        };
        let cycle = match kind {
            Harpoon => &[
                (0.065, LEVER),
                (0.28, BOLT_OUT),
                (0.55, SNAP),
                (0.92, LATCH),
            ],
            Undertow => &[
                (0.06, RATCHET),
                (0.42, DISCHARGE),
                (0.54, LEVER),
                (0.92, SNAP),
            ],
            _ => &[(0.06, BOLT_OUT), (0.43, INDEX), (0.54, LEVER), (0.92, SNAP)],
        };
        cross(last, &mut now.cycle, cycle, &mut play);
        self.source = Some(source);
        self.sequence = sequence;
        self.previous = now;
    }
}
