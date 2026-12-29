mod mode;
mod objectives;
mod party;
mod rounds;
mod scoring;
#[cfg(test)]
mod tests;
mod visuals;

pub use mode::{MatchSettings, Mode};
pub use objectives::{Objective, ObjectiveState, Site};
pub use scoring::{Profile, Record, Standing, default_streaks, valid_streaks};
pub use visuals::install_objectives;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, hash::BuildHasher};

const HZ: u32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Playing,
    Intermission,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Winner {
    Player(u32),
    Team(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KillCause {
    Gun,
    Headshot,
    Melee,
    Axe,
    Explosive,
    Streak,
}

impl KillCause {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Gun => "Gun",
            Self::Headshot => "Headshot",
            Self::Melee => "Melee",
            Self::Axe => "Combat Axe",
            Self::Explosive => "Explosive",
            Self::Streak => "Scorestreak",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Presence {
    pub id: u32,
    pub position: Vec3,
    pub interacting: bool,
}

#[derive(Clone, Debug, Default)]
struct Round {
    started: bool,
    pending: f64,
    limit: u32,
    beat: Option<(u8, u32)>,
    sites: Vec<Site>,
    rotation: usize,
    blasts: Vec<(Vec3, Option<u32>)>,
}

#[derive(Resource, Clone, Debug, Serialize, Deserialize)]
pub struct MatchRules {
    pub match_id: u64,
    pub mode: Mode,
    pub settings: MatchSettings,
    pub phase: Phase,
    pub round: u32,
    pub remaining: f32,
    pub scores: [u32; 6],
    pub round_wins: [u8; 2],
    pub overtime: bool,
    pub winner: Option<Winner>,
    pub players: BTreeMap<u32, Standing>,
    pub objectives: Vec<Objective>,
    pub bases: [Vec3; 2],
    round_ticks: u32,
    rotation: [u8; 7],
    // Clients render the authoritative snapshot. Only the server advances the round.
    #[serde(skip)]
    clock: Round,
}

impl MatchRules {
    pub fn new(mode: Mode, sites: &[Site]) -> Self {
        Self::with_settings(mode, mode.defaults(), sites)
    }

    pub fn with_settings(mode: Mode, settings: MatchSettings, sites: &[Site]) -> Self {
        settings
            .validate(mode)
            .expect("Valid multiplayer match settings");
        let match_id = std::collections::hash_map::RandomState::new().hash_one(std::process::id());
        let mut rules = Self {
            match_id,
            mode,
            settings,
            phase: Phase::Playing,
            round: 1,
            remaining: settings.time_limit as f32,
            scores: [0; 6],
            round_wins: [0; 2],
            overtime: false,
            winner: None,
            players: BTreeMap::new(),
            objectives: Vec::new(),
            bases: [Vec3::ZERO; 2],
            round_ticks: 0,
            rotation: if mode == Mode::Sharpshooter {
                party::rotation(match_id)
            } else {
                [0; 7]
            },
            clock: Round {
                limit: settings.time_limit * HZ,
                sites: sites.to_vec(),
                ..Round::default()
            },
        };
        rules.start_objectives();
        rules
    }

    pub fn join(&mut self, id: u32, team: u8) -> bool {
        let team = if self.mode.team_based() { team } else { 0 };
        if self.phase == Phase::Finished || team >= self.settings.team_count {
            return false;
        }
        if let Some(existing) = self.players.get(&id) {
            return existing.team == team;
        }
        let mut player = Standing::new(team, self.mode);
        player.alive = self.phase == Phase::Playing;
        self.players.insert(id, player);
        self.clock.started |= self.has_opponents();
        true
    }

    /// Call check_elimination once after all departures and replacements for this tick.
    pub(super) fn remove_player(&mut self, id: u32) {
        self.drop_carried(id, None);
        if self.mode == Mode::KillConfirmed {
            self.objectives.retain(|tag| tag.actor != Some(id));
        }
        for objective in &mut self.objectives {
            if objective.source == Some(id) {
                objective.source = None;
            }
        }
        self.players.remove(&id);
    }

    pub fn player(&self, id: u32) -> Option<&Standing> {
        self.players.get(&id)
    }

    pub fn drain_blasts(&mut self) -> impl Iterator<Item = (Vec3, Option<u32>)> + '_ {
        self.clock.blasts.drain(..)
    }

    pub fn alive(&self, id: u32) -> bool {
        self.player(id).is_some_and(|player| player.alive)
    }

    pub(super) fn at_round_start(&self) -> bool {
        self.phase == Phase::Playing && self.round_ticks == 0
    }

    pub fn can_respawn(&self, id: u32) -> bool {
        let Some(player) = self.player(id) else {
            return false;
        };
        self.phase == Phase::Playing
            && !player.alive
            && player.lives > 0
            && player.respawn_delay <= 0.0
            && !(self.mode == Mode::Headquarters
                && self
                    .objectives
                    .first()
                    .is_some_and(|hq| hq.owner == Some(player.team)))
    }

    pub fn respawn(&mut self, id: u32) -> bool {
        if !self.can_respawn(id) {
            return false;
        }
        let player = self.players.get_mut(&id).unwrap();
        player.alive = true;
        player.bullets = u8::from(self.mode == Mode::OneInTheChamber);
        true
    }

    pub fn can_damage(&self, attacker: Option<u32>, victim: u32) -> bool {
        let Some(target) = self.player(victim) else {
            return false;
        };
        if self.phase != Phase::Playing || !self.clock.started || !target.alive {
            return false;
        }
        let Some(attacker) = attacker else {
            return true;
        };
        self.player(attacker).is_some_and(|source| {
            attacker == victim
                || !self.mode.team_based()
                || source.team != target.team
                || self.settings.friendly_fire
                || self.settings.hardcore
        })
    }

    pub fn kill(
        &mut self,
        killer: Option<u32>,
        victim: u32,
        position: Vec3,
        cause: KillCause,
    ) -> bool {
        if !self.can_damage(killer, victim) {
            return false;
        }
        let killer = killer.filter(|&id| id != victim);
        let fallen = self.players.get_mut(&victim).unwrap();
        fallen.deaths += 1;
        fallen.alive = false;
        fallen.streak = 0;
        fallen.kills_in_row = 0;
        if fallen.lives != u8::MAX {
            fallen.lives -= 1;
        }
        fallen.respawn_delay = match self.mode {
            _ if self.settings.hardcore => 10.0,
            Mode::CaptureTheFlag => 7.5,
            Mode::OneFlag => 5.0,
            _ => 0.0,
        };
        let team = fallen.team;
        if let Some(id) = killer {
            let attacker = self.players.get_mut(&id).unwrap();
            if self.mode.team_based() && attacker.team == team {
                attacker.score = attacker.score.saturating_sub(100);
                if self.mode == Mode::TeamDeathmatch {
                    self.scores[team as usize] = self.scores[team as usize].saturating_sub(1);
                }
            } else {
                attacker.kills += 1;
                attacker.headshots += u32::from(cause == KillCause::Headshot);
                if attacker.alive {
                    attacker.kills_in_row += 1;
                    attacker.best_streak = attacker.best_streak.max(attacker.kills_in_row);
                }
                if !self.mode.party() {
                    let points = match (self.mode, cause) {
                        (_, KillCause::Streak) => 25,
                        (Mode::KillConfirmed, _) => 50,
                        _ => 100,
                    };
                    attacker.award(
                        points,
                        if cause == KillCause::Headshot {
                            200
                        } else {
                            100
                        },
                    );
                    match self.mode {
                        Mode::TeamDeathmatch => self.scores[attacker.team as usize] += 1,
                        Mode::KillConfirmed => self.drop_tag(victim, team, id, position),
                        _ => self.defense_bonus(id, victim, position),
                    }
                }
            }
        }
        if self.mode.party() {
            self.party_kill(killer, victim, cause);
        }
        self.drop_carried(victim, Some(position));
        self.check_score();
        self.check_elimination();
        true
    }

    pub fn tick(&mut self, dt: f32, players: &[Presence]) {
        if !(0.0 < dt && dt <= 86_400.0) || !self.clock.started || self.phase == Phase::Finished {
            return;
        }
        // Capture, fuse and respawn timers use the same 50 ms steps at any render rate.
        self.clock.pending += f64::from(dt * HZ as f32);
        while self.clock.pending + 1e-6 >= 1.0 {
            self.clock.pending -= 1.0;
            self.round_ticks += 1;
            if self.phase == Phase::Intermission {
                if self.round_ticks == self.clock.limit {
                    self.next_round();
                    if !self.clock.started {
                        self.clock.pending = 0.0;
                        break;
                    }
                }
            } else {
                for player in self
                    .players
                    .values_mut()
                    .filter(|player| player.respawn_delay > 0.0)
                {
                    let ticks = (player.respawn_delay * HZ as f32).round();
                    player.respawn_delay = (ticks - 1.0) / HZ as f32;
                }
                self.advance_objectives(players);
                self.check_score();
                if self.phase == Phase::Playing
                    && self.clock.limit != 0
                    && self.round_ticks >= self.clock.limit
                {
                    self.time_expired();
                }
            }
            self.remaining = self.clock.limit.saturating_sub(self.round_ticks) as f32 / HZ as f32;
            if self.phase == Phase::Finished {
                break;
            }
        }
    }
}
