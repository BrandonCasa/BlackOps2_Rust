//! Local character performances. Listen to the same gameplay state on a
//! client and in solo. Never let a delayed quip contradict a newer event.
use super::{broadcast::Signal, carrier::Carrier, fabrication::Bench, soundtrack};
use crate::{
    GameState,
    audio::{self, Channel, PlayingSound, SoundSource},
    gameplay::{GameStep, Session},
    life::{LifeState, Vitality},
    maps::Power,
    origins::GameDefinition,
    player::Player,
    session::SessionSetup,
    weapons::WeaponInventory,
};
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Beat {
    Board,
    Kill,
    Workshop,
    Dry,
    Power,
    Live,
}

struct Take {
    beat: Beat,
    alias: &'static str,
    seconds: f32,
    subtitle: &'static str,
}

macro_rules! dialogue {
    ($($actor:literal { $($beat:ident $cue:literal $length:literal $line:literal;)+ })+) => {
        pub(crate) fn embed(app: &mut App) {
            $($(bevy::asset::embedded_asset!(
                app, concat!("voice/vox_", $actor, "_", $cue, ".ogg")
            );)+)+
        }
        const CAST: &[&[Take]] = &[$(&[$(Take {
            beat: Beat::$beat,
            alias: concat!("vox_", $actor, "_", $cue),
            seconds: $length, subtitle: $line,
        },)+],)+];
    };
}

dialogue! {
    "mara" {
        Board "board" 3.94 "The west coil! Shoot the base! I can get us a signal.";
        Power "power" 4.32 "Oh, you beauty! Look at her light up!";
        Live "live" 5.14 "Station Nine to mainland. Please... somebody answer me.";
        Dry "dry" 2.90 "I'm dry! Cover me!";
        Kill "kill" 3.55 "That's my headset. That's my brother.";
        Workshop "workshop" 4.77 "Well, if this blows, we're going with it.";
    }
    "ellis" {
        Board "board" 3.58 "Hear that? West rig's got a crank. Save your rounds.";
        Power "power" 4.34 "There she is. Feel her humming through the deck?";
        Live "live" 3.44 "I know that sound. That's a distress call.";
        Dry "dry" 2.15 "Empty! Get it off me!";
        Kill "kill" 3.03 "I cut that poor bastard loose at sixty fathoms.";
        Workshop "workshop" 3.77 "She'll hold. Just don't ask me for how long.";
    }
    "kit" {
        Board "board" 4.55 "Good evening, night owls. Oh, hell. They're in the booth.";
        Power "power" 3.94 "We have lights! We have sound!";
        Live "live" 3.69 "You're on the air, caller! Stop screaming!";
        Dry "dry" 2.53 "Click? Oh, come on!";
        Kill "kill" 3.00 "That's the first time I've buried a fan twice.";
        Workshop "workshop" 2.55 "So much for my spare turntable.";
    }
    "june" {
        Board "board" 3.17 "West coil's sparking! Turn the crank, quickly!";
        Power "power" 3.72 "Power's back. Check the ward!";
        Live "live" 4.01 "This is Doctor Park! We need evacuation! Now!";
        Dry "dry" 2.96 "I'm out! Keep them off me!";
        Kill "kill" 3.69 "No pulse. How is it still moving?";
        Workshop "workshop" 3.10 "Good. Now we've got a fighting chance.";
    }
}

pub(super) fn configure(game: &mut GameDefinition) {
    for lines in CAST {
        for take in *lines {
            soundtrack::voice(game, take.alias, take.seconds, take.subtitle);
        }
    }
}

pub(super) fn install(app: &mut App) {
    embed(app);
    app.init_resource::<Performance>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            crate::session::reset::<Performance>.in_set(SessionSetup::Prepare),
        )
        .add_systems(
            FixedUpdate,
            solo.after(GameStep::Rounds)
                .run_if(in_state(GameState::Playing)),
        );
}

#[derive(Default, Clone, Copy)]
struct Moment {
    boarding: bool,
    power: bool,
    live: bool,
    built: bool,
    empty: bool,
    kills: u32,
}

#[derive(Resource, Default)]
pub(crate) struct Performance {
    age: f32,
    previous: Moment,
    cooldown: f32,
    dry_cooldown: f32,
    pending: Option<(Beat, f32)>,
}

impl Performance {
    // Network survival owns its loadouts and scores. Don't prompt a player
    // to turn the solo crank or invent workshop events from local timers.
    pub(crate) fn combat(
        &mut self,
        commands: &mut Commands,
        game: &GameDefinition,
        entity: Entity,
        slot: u8,
        inventory: &WeaponInventory,
        kills: u32,
        dt: f32,
    ) {
        let now = Moment {
            empty: empty(game, inventory),
            kills,
            ..default()
        };
        if let Some(beat) = self.tick(dt, now, false) {
            self.speak(usize::from(slot), beat, entity, commands);
        }
    }

    fn tick(&mut self, dt: f32, now: Moment, busy: bool) -> Option<Beat> {
        use Beat::*;
        let before = std::mem::replace(&mut self.previous, now);
        let start = self.age;
        self.age += dt;
        self.cooldown -= dt;
        self.dry_cooldown -= dt;
        if let Some((beat, ttl)) = &mut self.pending {
            *ttl -= dt;
            if *ttl <= 0.
                || match beat {
                    Dry => !now.empty,
                    Board => !now.boarding,
                    Live => !now.live,
                    Power => !now.power || now.live,
                    _ => false,
                }
            {
                self.pending = None;
            }
        }
        let event = if now.live && !before.live {
            Some((Live, 6.))
        } else if now.power && !before.power {
            Some((Power, 7.))
        } else if now.empty && !before.empty && self.dry_cooldown <= 0. {
            Some((Dry, 1.9))
        } else if now.built && !before.built {
            Some((Workshop, 5.))
        } else if start > 0. && now.kills >= 4 && before.kills < 4 {
            Some((Kill, 4.))
        } else if start < 2. && self.age >= 2. && now.boarding {
            Some((Board, 5.))
        } else {
            None
        };
        if let Some(next) = event
            && self.pending.is_none_or(|(priority, _)| priority < next.0)
        {
            self.pending = Some(next);
        }
        if busy || self.cooldown > 0. {
            return None;
        }
        let (beat, _) = self.pending.take()?;
        if beat == Dry {
            self.dry_cooldown = 80.;
        }
        Some(beat)
    }

    fn speak(&mut self, slot: usize, beat: Beat, speaker: Entity, commands: &mut Commands) {
        let Some(line) = CAST
            .get(slot)
            .and_then(|set| set.iter().find(|t| t.beat == beat))
        else {
            return;
        };
        self.cooldown = line.seconds + 1.2;
        audio::emit(commands, line.alias, SoundSource::attached(speaker));
    }
}

fn empty(game: &GameDefinition, weapons: &WeaponInventory) -> bool {
    let Some(def) = weapons.definition(&game.content.weapons) else {
        return false;
    };
    weapons
        .active()
        .is_some_and(|gun| gun.magazine == 0 && gun.left_magazine.unwrap_or(0) == 0)
        && weapons.reserve(def) == 0
        && def.magazine > 0
}

fn solo(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    session: Res<Session>,
    power: Res<Power>,
    signal: Res<Signal>,
    carrier: Res<Carrier>,
    benches: Query<&Bench>,
    player: Query<(Entity, &Vitality, &WeaponInventory), With<Player>>,
    voices: Query<&PlayingSound>,
    mut track: ResMut<Performance>,
) {
    let Ok((entity, life, inventory)) = player.single() else {
        return;
    };
    let now = Moment {
        boarding: carrier.locked == 0 && !power.on,
        power: power.on,
        live: matches!(*signal, Signal::Live(_)),
        built: benches.iter().any(|b| b.built),
        empty: empty(&game, inventory),
        kills: session.kills,
    };
    let busy = life.state() != LifeState::Standing
        || voices.iter().any(|s| s.channel == Channel::Dialogue);
    if let Some(beat) = track.tick(time.delta_secs(), now, busy) {
        track.speak(session.character, beat, entity, &mut commands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_cast_member_has_one_unique_subtitled_take_per_event() {
        let mut aliases = std::collections::BTreeSet::new();
        assert_eq!(CAST.len(), super::super::cast::NAMES.len());
        for takes in CAST {
            let mut beats = std::collections::BTreeSet::new();
            for take in *takes {
                assert!(beats.insert(take.beat));
                assert!(aliases.insert(take.alias));
                assert!(take.seconds > 1. && take.seconds < 6.);
                assert!(!take.subtitle.is_empty() && take.subtitle.is_ascii());
            }
            assert_eq!(beats.len(), 6);
        }
    }

    #[test]
    fn live_call_preempts_banter_and_does_not_repeat_on_each_kill() {
        let mut track = Performance::default();
        let mut moment = Moment {
            boarding: true,
            ..default()
        };
        assert_eq!(track.tick(2., moment, false), Some(Beat::Board));
        moment.kills = 4;
        assert_eq!(track.tick(1., moment, true), None);
        moment.power = true;
        moment.boarding = false;
        assert_eq!(track.tick(0.1, moment, true), None);
        moment.live = true;
        assert_eq!(track.tick(1., moment, false), Some(Beat::Live));
        moment.kills += 1;
        assert_eq!(track.tick(8., moment, false), None);
    }

    #[test]
    fn dry_call_expires_on_resupply_and_has_its_own_cooldown() {
        let mut track = Performance::default();
        let dry = Moment {
            empty: true,
            ..default()
        };
        assert_eq!(track.tick(1., dry, true), None);
        assert_eq!(track.tick(0.1, default(), false), None);
        assert_eq!(track.tick(1., dry, false), Some(Beat::Dry));
        assert_eq!(track.tick(10., default(), false), None);
        assert_eq!(track.tick(10., dry, false), None);
        assert_eq!(track.tick(61., dry, false), None);
        assert_eq!(track.tick(1., default(), false), None);
        assert_eq!(track.tick(1., dry, false), Some(Beat::Dry));
    }

    #[test]
    fn no_late_game_intro_or_first_kill_on_replica_join() {
        let mut track = Performance::default();
        let joined = Moment {
            kills: 12,
            ..default()
        };
        assert_eq!(track.tick(0.1, joined, false), None);
        assert_eq!(track.tick(5., joined, false), None);
    }
}
