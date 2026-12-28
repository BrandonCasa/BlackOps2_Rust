use super::{KillCause, MatchRules, Mode, Phase, Standing};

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

const ROTATION: &[&str] = &[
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
    "m32_wager_mp",
    "minigun_wager_mp",
    "smaw_mp",
    "usrpg_mp",
    "crossbow_mp",
    "knife_ballistic_mp",
    "peacekeeper_mp",
];

pub(super) fn rotation(mut seed: u64) -> [u8; 7] {
    let mut available = std::array::from_fn::<_, { ROTATION.len() }, _>(|i| i as u8);
    std::array::from_fn(|i| {
        let count = available.len() - i;
        let choice = seed as usize % count;
        seed /= count as u64;
        available.swap(choice, count - 1);
        available[count - 1]
    })
}

fn tier(player: &Standing) -> usize {
    (player.score as usize / 10).min(LADDER.len() - 1)
}

impl MatchRules {
    pub fn weapon(&self, id: u32) -> Option<&'static str> {
        let player = self.player(id)?;
        match self.mode {
            Mode::GunGame => Some(LADDER[tier(player)].0),
            Mode::OneInTheChamber => Some("kard_wager_mp"),
            Mode::SticksAndStones => Some("crossbow_mp"),
            Mode::Sharpshooter => {
                let elapsed = self.settings.time_limit as f32 - self.remaining;
                let index = (elapsed as usize / 45) % self.rotation.len();
                ROTATION.get(self.rotation[index] as usize).copied()
            }
            _ => None,
        }
    }

    pub fn attachment(&self, id: u32) -> Option<&'static str> {
        if self.mode != Mode::GunGame {
            return None;
        }
        let attachment = LADDER[tier(self.player(id)?)].1;
        (!attachment.is_empty()).then_some(attachment)
    }

    pub fn fire(&mut self, id: u32) -> bool {
        if self.phase != Phase::Playing {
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
                let finale = if self.remaining <= 45.0 { 2 } else { 1 };
                base * streak * finale
            }
            _ => 10,
        };
        player.award(points, 100);
    }
}
