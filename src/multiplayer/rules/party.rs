use super::{KillCause, MatchRules, Mode, Phase, Standing};
use crate::multiplayer::arsenal::{Gun, catalog};
use std::sync::OnceLock;

const LADDER: [(&str, &str); 20] = [
    ("beretta93r_mp", "tacknife"),
    ("kard_mp", "dw"),
    ("judge_mp", "steadyaim"),
    ("ksg_mp", "fastads"),
    ("srm1216_mp", "extclip"),
    ("insas_mp", "grip"),
    ("evoskorpion_mp", "steadyaim"),
    ("qcw05_mp", "reflex"),
    ("hk416_mp", "mms"),
    ("xm8_mp", "holo"),
    ("saritch_mp", "acog"),
    ("qbb95_mp", "rangefinder"),
    ("mk48_mp", "dualoptic"),
    ("svu_mp", "ir"),
    ("dsr50_mp", "vzoom"),
    ("ballista_mp", "is"),
    ("smaw_mp", ""),
    ("usrpg_mp", ""),
    ("crossbow_mp", ""),
    ("knife_ballistic_mp", ""),
];

const CLOSE_QUARTERS: [&str; 20] = [
    "fiveseven_mp",
    "fnp45_mp",
    "kard_mp",
    "beretta93r_mp",
    "judge_mp",
    "ksg_mp",
    "870mcs_mp",
    "saiga12_mp",
    "srm1216_mp",
    "mp7_mp",
    "evoskorpion_mp",
    "pdw57_mp",
    "insas_mp",
    "vector_mp",
    "qcw05_mp",
    "m32_wager_mp",
    "smaw_mp",
    "usrpg_mp",
    "crossbow_mp",
    "knife_ballistic_mp",
];

const MARKSMAN: [&str; 20] = [
    "hk416_mp",
    "scar_mp",
    "tar21_mp",
    "an94_mp",
    "type95_mp",
    "xm8_mp",
    "sig556_mp",
    "sa58_mp",
    "saritch_mp",
    "hamr_mp",
    "lsat_mp",
    "qbb95_mp",
    "mk48_mp",
    "svu_mp",
    "as50_mp",
    "dsr50_mp",
    "ballista_mp",
    "usrpg_mp",
    "crossbow_mp",
    "knife_ballistic_mp",
];

fn sharpshooter_pool() -> &'static [&'static str] {
    static POOL: OnceLock<Vec<&str>> = OnceLock::new();
    POOL.get_or_init(|| {
        catalog()
            .weapons
            .iter()
            .map(|w| w.id.as_str())
            .filter(|id| !matches!(*id, "fhj18_mp" | "riotshield_mp"))
            .chain(["m32_wager_mp", "minigun_wager_mp"])
            .collect()
    })
}

pub(super) fn rotation(mut seed: u64) -> [u8; 7] {
    // Keep the match identity and its other random choices independent of test rotations.
    #[cfg(feature = "dev-tools")]
    if crate::multiplayer::validation::intercept()
        && let Ok(value) = std::env::var("ORIGINS_MP_SHARPSHOOTER_SEED")
    {
        seed = value
            .parse()
            .expect("ORIGINS_MP_SHARPSHOOTER_SEED must be an unsigned integer");
    }
    let mut available = (0..sharpshooter_pool().len() as u8).collect::<Vec<_>>();
    std::array::from_fn(|_| {
        let choice = seed as usize % available.len();
        seed /= available.len() as u64;
        available.swap_remove(choice)
    })
}

#[test]
fn validator_rotation_plays_both_sharpshooter_exclusives_first() {
    let order = rotation(1480);
    let pool = sharpshooter_pool();
    assert_eq!(pool[order[0] as usize], "m32_wager_mp");
    assert_eq!(pool[order[1] as usize], "minigun_wager_mp");
    for (i, entry) in order.iter().enumerate() {
        assert!(!order[..i].contains(entry));
    }
}

fn tier(player: &Standing) -> usize {
    (player.score as usize / 10).min(LADDER.len() - 1)
}

impl MatchRules {
    fn gun_tier(&self, player: &Standing) -> (&'static str, &'static str) {
        let selection = match self.settings.gun_selection {
            3 => (self.match_id % 3) as u8,
            value => value,
        };
        let tier = tier(player);
        match selection {
            1 => (CLOSE_QUARTERS[tier], ""),
            2 => {
                let gun = MARKSMAN[tier];
                (gun, if gun == "ballista_mp" { "is" } else { "" })
            }
            _ => LADDER[tier],
        }
    }

    fn rotation_index(&self) -> usize {
        let period = 45 * super::HZ;
        let tick = self
            .round_ticks
            .saturating_sub(u32::from(self.phase == Phase::Finished));
        (tick / period) as usize % self.rotation.len()
    }

    pub fn weapon(&self, id: u32) -> Option<&'static str> {
        let player = self.player(id)?;
        match self.mode {
            Mode::GunGame => Some(self.gun_tier(player).0),
            Mode::OneInTheChamber => Some("kard_wager_mp"),
            Mode::SticksAndStones => Some("crossbow_mp"),
            Mode::Sharpshooter => sharpshooter_pool()
                .get(self.rotation[self.rotation_index()] as usize)
                .copied(),
            _ => None,
        }
    }

    pub fn attachments(&self, id: u32) -> impl Iterator<Item = &'static str> {
        let mut selected = [None; 2];
        if self.mode == Mode::GunGame
            && let Some(player) = self.player(id)
        {
            let attachment = self.gun_tier(player).1;
            selected[0] = (!attachment.is_empty()).then_some(attachment);
        } else if self.mode == Mode::Sharpshooter
            && let Some(weapon) = self.weapon(id).and_then(|id| catalog().weapon(id))
        {
            let options = &weapon.attachments;
            let roll = self.match_id.rotate_left(self.rotation_index() as u32 * 9);
            let pick = |seed: u32| {
                options
                    .get(seed as usize % (options.len() + 1))
                    .map(String::as_str)
                    .filter(|&name| name != "dw")
            };
            selected[0] = pick(roll as u32);
            if let (Some(first), Some(second)) = (selected[0], pick((roll >> 32) as u32))
                && first != second
            {
                let mut gun = Gun::new(&weapon.id);
                gun.attachments.push(first.to_owned());
                selected[1] = gun.fits(second).then_some(second);
            }
        }
        selected.into_iter().flatten()
    }

    pub fn fire(&mut self, id: u32) -> bool {
        if self.phase != Phase::Playing || !self.clock.started {
            return false;
        }
        let Some(player) = self.players.get_mut(&id).filter(|player| player.alive) else {
            return false;
        };
        if self.mode == Mode::OneInTheChamber {
            if player.bullets == 0 {
                return false;
            }
            player.bullets -= 1;
        }
        true
    }

    pub(super) fn party_kill(&mut self, killer: Option<u32>, victim: u32, cause: KillCause) {
        let fallen = self.players.get_mut(&victim).unwrap();
        match self.mode {
            Mode::GunGame if killer.is_none() || cause == KillCause::Melee => {
                fallen.score = fallen.score.saturating_sub(10);
            }
            Mode::SticksAndStones if killer.is_none() || cause == KillCause::Axe => {
                fallen.score = 0;
            }
            Mode::OneInTheChamber if fallen.lives == 0 => {
                for survivor in self.players.values_mut().filter(|player| player.lives > 0) {
                    survivor.award(5, 100);
                }
            }
            _ => {}
        }
        let Some(player) = killer.and_then(|id| self.players.get_mut(&id)) else {
            return;
        };
        let points = match self.mode {
            Mode::GunGame if cause == KillCause::Melee => 0,
            Mode::OneInTheChamber => {
                player.bullets = player.bullets.saturating_add(1);
                10
            }
            Mode::SticksAndStones if matches!(cause, KillCause::Melee | KillCause::Axe) => 5,
            Mode::Sharpshooter => {
                let base = if cause == KillCause::Melee { 5 } else { 10 };
                let streak = if player.kills_in_row >= 5 { 2 } else { 1 };
                let finale = if self.settings.time_limit != 0 && self.remaining <= 45.0 {
                    2
                } else {
                    1
                };
                base * streak * finale
            }
            _ => 10,
        };
        player.award(points, 100);
    }
}
