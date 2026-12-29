use super::{MatchRules, Mode, Phase, Winner};
use crate::multiplayer::arsenal::catalog;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub fn default_streaks() -> [String; 3] {
    ["spyplane", "missile_drone", "supply_drop"].map(String::from)
}

fn costs(streaks: &[String; 3]) -> Option<[u32; 3]> {
    let mut costs = [0; 3];
    for (slot, id) in streaks.iter().enumerate() {
        if streaks[..slot].contains(id) {
            return None;
        }
        costs[slot] = catalog()
            .scorestreaks
            .iter()
            .find(|item| item.id == *id)?
            .score;
        if costs[slot] == 0 {
            return None;
        }
    }
    Some(costs)
}

pub fn valid_streaks(streaks: &[String; 3]) -> bool {
    costs(streaks).is_some()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Standing {
    pub team: u8,
    pub score: u32,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub captures: u32,
    pub defends: u32,
    pub alive: bool,
    pub lives: u8,
    pub bullets: u8,
    pub kills_in_row: u32,
    pub best_streak: u32,
    pub headshots: u32,
    pub respawn_delay: f32,
    pub streak: u32,
    pub ready: [bool; 3],
    pub streaks: [String; 3],
    pub xp: u32,
    #[serde(skip)]
    costs: [u32; 3],
    #[serde(skip)]
    hardline: bool,
}

impl Standing {
    pub(super) fn new(team: u8, mode: Mode) -> Self {
        let mut player = Self {
            team,
            ..Self::default()
        };
        if !mode.party() {
            player.streaks = default_streaks();
            player.costs = costs(&player.streaks).expect("Default scorestreaks in weapon catalog");
        }
        player.reset_lives(mode);
        player.alive = true;
        player
    }

    pub(super) fn reset_lives(&mut self, mode: Mode) {
        self.lives = match mode {
            Mode::SearchAndDestroy => 1,
            Mode::OneInTheChamber => 3,
            _ => u8::MAX,
        };
        self.bullets = u8::from(mode == Mode::OneInTheChamber);
        self.respawn_delay = 0.0;
    }

    pub(super) fn award(&mut self, points: u32, xp: u32) {
        self.score = self.score.saturating_add(points);
        self.xp = self.xp.saturating_add(xp);
        if !self.alive || points == 0 || self.costs[0] == 0 {
            return;
        }
        let before = self.streak;
        self.streak += if self.hardline {
            points * 6 / 5
        } else {
            points
        };
        let cycle = self.costs.into_iter().max().unwrap();
        for (ready, cost) in self.ready.iter_mut().zip(self.costs) {
            if before < cost && self.streak >= cost || self.streak >= cycle + cost {
                *ready = true;
            }
        }
        self.streak %= cycle;
    }
}

impl MatchRules {
    pub fn select_streaks(&mut self, id: u32, streaks: [String; 3]) -> bool {
        if self.mode.party() {
            return false;
        }
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        if player.streaks == streaks {
            return true;
        }
        let Some(costs) = costs(&streaks) else {
            return false;
        };
        player.streaks = streaks;
        player.costs = costs;
        player.ready.fill(false);
        player.streak = 0;
        true
    }

    pub fn set_hardline(&mut self, id: u32, enabled: bool) {
        if let Some(player) = self.players.get_mut(&id) {
            player.hardline = enabled;
        }
    }

    pub fn spend_streak(&mut self, id: u32, index: usize) -> Option<String> {
        if self.phase != Phase::Playing {
            return None;
        }
        let player = self.players.get_mut(&id)?;
        if !player.alive || !*player.ready.get(index)? {
            return None;
        }
        player.ready[index] = false;
        Some(player.streaks[index].clone())
    }

    pub fn assist(&mut self, id: u32, points: u32) {
        self.credit_assist(id, points.min(50), points.min(75));
    }

    pub fn damage_assist(&mut self, id: u32, percent: u32) {
        let (points, xp) = match percent {
            0 => return,
            1..=49 => (25, 25),
            50..=74 => (25, 50),
            _ => (50, 75),
        };
        self.credit_assist(id, points, xp);
    }

    fn credit_assist(&mut self, id: u32, points: u32, xp: u32) {
        if self.phase == Phase::Playing
            && self.mode.team_based()
            && points != 0
            && let Some(player) = self.players.get_mut(&id)
        {
            player.assists += 1;
            player.award(points, xp);
        }
    }

    pub fn leaderboard(&self) -> Vec<u32> {
        let mut ids = self.players.keys().copied().collect::<Vec<_>>();
        ids.sort_unstable_by_key(|&id| {
            use std::cmp::Reverse;
            let player = &self.players[&id];
            (
                Reverse(self.points(id)),
                Reverse(player.kills),
                player.deaths,
                id,
            )
        });
        ids
    }

    pub fn points(&self, id: u32) -> u32 {
        self.player(id).map_or(0, |player| {
            if self.mode == Mode::FreeForAll {
                player.kills
            } else {
                player.score
            }
        })
    }
}

// The last threshold is the end of level 55, where prestige becomes available.
const LEVELS: [u32; 56] = [
    0, 800, 1900, 3300, 5300, 7900, 11100, 14900, 19300, 24300, 30100, 36700, 44100, 52300, 61300,
    71100, 81700, 93100, 105300, 118300, 132100, 146700, 162100, 178300, 195300, 213100, 231700,
    251100, 271300, 292300, 314100, 337100, 361300, 386700, 413300, 441100, 470100, 500300, 531700,
    564300, 598100, 633100, 669300, 706700, 745300, 785100, 826100, 868300, 911700, 956300,
    1002100, 1049100, 1097300, 1146700, 1197300, 1249100,
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub matches: u32,
    pub wins: u32,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub captures: u32,
    pub defends: u32,
    pub score: u32,
    pub headshots: u32,
    pub best_streak: u32,
}

impl Record {
    fn include(&mut self, other: Self) {
        self.matches = self.matches.saturating_add(other.matches);
        self.wins = self.wins.saturating_add(other.wins);
        self.kills = self.kills.saturating_add(other.kills);
        self.deaths = self.deaths.saturating_add(other.deaths);
        self.assists = self.assists.saturating_add(other.assists);
        self.captures = self.captures.saturating_add(other.captures);
        self.defends = self.defends.saturating_add(other.defends);
        self.score = self.score.saturating_add(other.score);
        self.headshots = self.headshots.saturating_add(other.headshots);
        self.best_streak = self.best_streak.max(other.best_streak);
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub xp: u32,
    pub prestige: u8,
    records: BTreeMap<Mode, Record>,
    last_match: Option<u64>,
}

impl Profile {
    pub fn level(&self) -> u8 {
        LEVELS[..55].partition_point(|&xp| xp <= self.xp) as u8
    }

    pub fn next_level_xp(&self) -> u32 {
        LEVELS[self.level() as usize]
    }

    pub fn rank(&self) -> &'static str {
        const RANKS: [&str; 19] = [
            "Private First Class",
            "Lance Corporal",
            "Corporal",
            "Sergeant",
            "Staff Sergeant",
            "Gunnery Sergeant",
            "Master Sergeant",
            "Master Gunnery Sergeant",
            "Second Lieutenant",
            "First Lieutenant",
            "Captain",
            "Major",
            "Lieutenant Colonel",
            "Colonel",
            "Brigadier General",
            "Major General",
            "Lieutenant General",
            "General",
            "Commander",
        ];
        if self.prestige == 10 && self.xp >= LEVELS[55] {
            "Prestige Master"
        } else {
            RANKS[(self.level() as usize - 1) / 3]
        }
    }

    pub fn record(&self, mode: Mode) -> Record {
        self.records.get(&mode).copied().unwrap_or_default()
    }

    pub fn career(&self) -> Record {
        let mut career = Record::default();
        for &record in self.records.values() {
            career.include(record);
        }
        career
    }

    pub fn enter_prestige(&mut self) -> bool {
        if self.xp < LEVELS[55] || self.prestige >= 10 {
            return false;
        }
        self.xp = 0;
        self.prestige += 1;
        true
    }

    pub fn apply(&mut self, rules: &MatchRules, id: u32) -> bool {
        if rules.phase != Phase::Finished || self.last_match == Some(rules.match_id) {
            return false;
        }
        let Some(player) = rules.player(id) else {
            return false;
        };
        self.last_match = Some(rules.match_id);
        self.xp = self.xp.saturating_add(player.xp).min(LEVELS[55]);
        let won = rules.winner == Some(Winner::Player(id))
            || rules.winner == Some(Winner::Team(player.team));
        self.records.entry(rules.mode).or_default().include(Record {
            matches: 1,
            wins: u32::from(won),
            kills: player.kills,
            deaths: player.deaths,
            assists: player.assists,
            captures: player.captures,
            defends: player.defends,
            score: player.score,
            headshots: player.headshots,
            best_streak: player.best_streak,
        });
        true
    }
}
