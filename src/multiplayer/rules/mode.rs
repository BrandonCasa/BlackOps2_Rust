use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(into = "&'static str", try_from = "String")]
pub enum Mode {
    #[default]
    TeamDeathmatch,
    FreeForAll,
    Domination,
    Demolition,
    KillConfirmed,
    Hardpoint,
    Headquarters,
    CaptureTheFlag,
    SearchAndDestroy,
    GunGame,
    OneInTheChamber,
    Sharpshooter,
    SticksAndStones,
    OneFlag,
}

impl Mode {
    pub const ALL: [Self; 14] = [
        Self::TeamDeathmatch,
        Self::FreeForAll,
        Self::Domination,
        Self::Demolition,
        Self::KillConfirmed,
        Self::Hardpoint,
        Self::Headquarters,
        Self::CaptureTheFlag,
        Self::SearchAndDestroy,
        Self::GunGame,
        Self::OneInTheChamber,
        Self::Sharpshooter,
        Self::SticksAndStones,
        Self::OneFlag,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::TeamDeathmatch => "tdm",
            Self::FreeForAll => "dm",
            Self::Domination => "dom",
            Self::Demolition => "dem",
            Self::KillConfirmed => "conf",
            Self::Hardpoint => "koth",
            Self::Headquarters => "hq",
            Self::CaptureTheFlag => "ctf",
            Self::SearchAndDestroy => "sd",
            Self::GunGame => "gun",
            Self::OneInTheChamber => "oic",
            Self::Sharpshooter => "shrp",
            Self::SticksAndStones => "sas",
            Self::OneFlag => "oneflag",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.id().eq_ignore_ascii_case(id))
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::TeamDeathmatch => "Team Deathmatch",
            Self::FreeForAll => "Free-for-All",
            Self::Domination => "Domination",
            Self::Demolition => "Demolition",
            Self::KillConfirmed => "Kill Confirmed",
            Self::Hardpoint => "Hardpoint",
            Self::Headquarters => "Headquarters",
            Self::CaptureTheFlag => "Capture the Flag",
            Self::SearchAndDestroy => "Search & Destroy",
            Self::GunGame => "Gun Game",
            Self::OneInTheChamber => "One in the Chamber",
            Self::Sharpshooter => "Sharpshooter",
            Self::SticksAndStones => "Sticks and Stones",
            Self::OneFlag => "One Flag CTF",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::TeamDeathmatch => "Eliminate rival players to score for your team.",
            Self::FreeForAll => "Everyone is a target. Lead the lobby in eliminations.",
            Self::Domination => "Capture flags and hold them to earn points every five seconds.",
            Self::Demolition => "Destroy both bomb sites or keep one intact until time runs out.",
            Self::KillConfirmed => {
                "Collect enemy tags to score. Recover friendly tags to deny points."
            }
            Self::Hardpoint => "Hold the active zone to score. The zone moves every minute.",
            Self::Headquarters => "Secure the HQ. Your team cannot respawn while defending it.",
            Self::CaptureTheFlag => "Bring the enemy flag home while your own flag is at base.",
            Self::SearchAndDestroy => "Plant or defuse the bomb. One life each round.",
            Self::GunGame => "Advance a weapon with each gun kill. Melee sets rivals back.",
            Self::OneInTheChamber => {
                "Three lives. Start with one bullet and earn another per kill."
            }
            Self::Sharpshooter => "Everyone shares a weapon. It changes every 45 seconds.",
            Self::SticksAndStones => {
                "Use a crossbow, ballistic knife or axe. Axe hits wipe the victim's score."
            }
            Self::OneFlag => "Take the neutral flag to the enemy base to score.",
        }
    }

    pub fn party(self) -> bool {
        matches!(
            self,
            Self::GunGame | Self::OneInTheChamber | Self::Sharpshooter | Self::SticksAndStones
        )
    }

    pub fn team_based(self) -> bool {
        !self.party() && self != Self::FreeForAll
    }

    pub fn multi_team(self) -> bool {
        matches!(
            self,
            Self::TeamDeathmatch | Self::KillConfirmed | Self::Hardpoint
        )
    }

    pub fn defaults(self) -> MatchSettings {
        // Per-round seconds, score target and rounds from mp/gamesettings_<id>.cfg.
        let (time_limit, score_limit, round_limit) = match self {
            Self::TeamDeathmatch | Self::KillConfirmed => (600, 75, 1),
            Self::FreeForAll => (600, 30, 1),
            Self::Domination => (300, 200, 2),
            Self::Demolition => (150, 2, 0),
            Self::Hardpoint => (600, 250, 1),
            Self::Headquarters => (900, 250, 1),
            Self::CaptureTheFlag | Self::OneFlag => (300, 3, 2),
            Self::SearchAndDestroy => (120, 4, 0),
            Self::GunGame => (0, 200, 1),
            Self::OneInTheChamber => (600, 0, 1),
            Self::Sharpshooter => (45 * 7, 0, 1),
            Self::SticksAndStones => (300, 0, 1),
        };
        MatchSettings {
            time_limit,
            score_limit,
            round_limit,
            team_count: if self.team_based() { 2 } else { 1 },
            gun_selection: 0,
            hardcore: false,
            friendly_fire: false,
        }
    }
}

impl From<Mode> for &'static str {
    fn from(mode: Mode) -> Self {
        mode.id()
    }
}

impl TryFrom<String> for Mode {
    type Error = String;
    fn try_from(id: String) -> Result<Self, String> {
        Self::parse(&id).ok_or_else(|| format!("Unknown multiplayer mode {id}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchSettings {
    pub time_limit: u32,
    pub score_limit: u32,
    pub round_limit: u8,
    pub team_count: u8,
    #[serde(default)]
    pub gun_selection: u8,
    pub hardcore: bool,
    pub friendly_fire: bool,
}

impl Default for MatchSettings {
    fn default() -> Self {
        Mode::default().defaults()
    }
}

impl MatchSettings {
    pub fn validate(self, mode: Mode) -> Result<(), String> {
        let teams = if mode.multi_team() {
            2..=6
        } else if mode.team_based() {
            2..=2
        } else {
            1..=1
        };
        if !teams.contains(&self.team_count) {
            return Err(format!("Invalid team count for {}", mode.title()));
        }
        if self.gun_selection > 3 {
            return Err("Unknown Gun Game weapon set".to_owned());
        }
        if mode == Mode::GunGame && self.score_limit > 200 {
            return Err("Gun Game has 20 weapons and a maximum score limit of 200".to_owned());
        }
        if self.score_limit > 100_000 || self.time_limit > 86_400 || self.round_limit > 99 {
            return Err("Match limit exceeds the supported range".to_owned());
        }
        if self.round_limit == 0 && self.score_limit == 0 {
            return Err("Set a score or round limit".to_owned());
        }
        if self.score_limit == 0 && self.time_limit == 0 && mode != Mode::OneInTheChamber {
            return Err("Set a time or score limit".to_owned());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectable_modes_have_distinct_wire_ids_and_usable_limits() {
        for mode in Mode::ALL {
            mode.defaults().validate(mode).unwrap();
            assert_eq!(Mode::parse(mode.id()), Some(mode));
            let encoded = serde_json::to_string(&mode).unwrap();
            assert_eq!(encoded, format!("\"{}\"", mode.id()));
            assert_eq!(serde_json::from_str::<Mode>(&encoded).unwrap(), mode);
        }
        assert!(Mode::parse("unknown").is_none());
        assert!(serde_json::from_str::<Mode>("\"unknown\"").is_err());
    }

    #[test]
    fn multi_team_is_limited_to_compatible_playlists() {
        for mode in Mode::ALL {
            let mut settings = mode.defaults();
            settings.team_count = 3;
            assert_eq!(settings.validate(mode).is_ok(), mode.multi_team());
            for count in [0, 7, u8::MAX] {
                settings.team_count = count;
                assert!(settings.validate(mode).is_err());
            }
        }
    }
}
