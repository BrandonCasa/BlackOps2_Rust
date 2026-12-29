use super::{HZ, MatchRules, Mode, ObjectiveState, Phase, Winner};

fn leader<T>(entries: impl Iterator<Item = (T, u32)>) -> Option<T> {
    let mut best = None;
    let mut highest = 0;
    for (entry, score) in entries {
        if score > highest {
            highest = score;
            best = Some(entry);
        } else if score == highest {
            best = None;
        }
    }
    best
}

impl MatchRules {
    pub fn attacking_team(&self) -> u8 {
        let switch = if self.mode == Mode::SearchAndDestroy {
            3
        } else {
            1
        };
        (((self.round - 1) / switch) % 2) as u8
    }

    pub(super) fn has_opponents(&self) -> bool {
        match self.mode {
            Mode::OneInTheChamber => self.players.len() >= 2,
            Mode::SearchAndDestroy => {
                (0..2).all(|team| self.players.values().any(|p| p.team == team))
            }
            _ => !self.players.is_empty(),
        }
    }

    pub(super) fn next_round(&mut self) {
        self.round += 1;
        self.phase = Phase::Playing;
        self.round_ticks = 0;
        self.clock.started = self.has_opponents();
        self.clock.limit = match (self.overtime, self.clock.beat) {
            (true, Some((_, time))) => time,
            (true, None) => 120 * HZ,
            _ => self.settings.time_limit * HZ,
        };
        self.remaining = self.clock.limit as f32 / HZ as f32;
        if self.settings.round_limit != 0
            && matches!(self.mode, Mode::CaptureTheFlag | Mode::OneFlag)
        {
            self.scores.fill(0);
        }
        for player in self.players.values_mut() {
            player.reset_lives(self.mode);
        }
        self.start_objectives();
    }

    fn intermission(&mut self) {
        self.phase = Phase::Intermission;
        self.round_ticks = 0;
        self.clock.limit = 5 * HZ;
        self.remaining = 5.0;
        for player in self.players.values_mut() {
            player.alive = false;
        }
    }

    fn finish(&mut self, winner: Option<Winner>) {
        self.phase = Phase::Finished;
        self.winner = winner;
    }

    fn result(&self) -> Option<Winner> {
        if self.mode.team_based() {
            leader(
                (0..self.settings.team_count)
                    .map(|team| (Winner::Team(team), self.scores[team as usize])),
            )
        } else {
            leader(
                self.players
                    .keys()
                    .map(|&id| (Winner::Player(id), self.points(id))),
            )
        }
    }

    fn final_round(&self) -> bool {
        self.settings.round_limit != 0 && self.round >= u32::from(self.settings.round_limit)
    }

    fn score_reached(&self) -> bool {
        let target = self.settings.score_limit;
        if self.mode.team_based() {
            self.scores.iter().any(|&score| score >= target)
        } else {
            self.players.keys().any(|&id| self.points(id) >= target)
        }
    }

    pub(super) fn check_score(&mut self) {
        if self.phase != Phase::Playing {
            return;
        }
        let flags = matches!(self.mode, Mode::CaptureTheFlag | Mode::OneFlag);
        if flags && self.overtime && self.scores[..2].iter().any(|&score| score != 0) {
            self.flag_round();
        } else if self.settings.score_limit > 0 && self.score_reached() {
            if flags && self.settings.round_limit != 0 {
                self.flag_round();
            } else {
                self.finish(self.result());
            }
        }
    }

    pub(in crate::multiplayer) fn check_elimination(&mut self) {
        if self.phase != Phase::Playing || !self.clock.started {
            return;
        }
        match self.mode {
            Mode::OneInTheChamber => {
                if self
                    .players
                    .values()
                    .filter(|player| player.lives != 0)
                    .count()
                    <= 1
                {
                    self.finish(self.result());
                }
            }
            Mode::SearchAndDestroy => {
                let attackers = self.attacking_team();
                let alive = |team| {
                    self.players
                        .values()
                        .any(|player| player.team == team && player.lives != 0)
                };
                if !alive(1 - attackers) {
                    self.bomb_round(attackers);
                } else if !alive(attackers) && !self.planted() {
                    self.bomb_round(1 - attackers);
                }
            }
            _ => {}
        }
    }

    pub(super) fn time_expired(&mut self) {
        match self.mode {
            Mode::SearchAndDestroy | Mode::Demolition => {
                if self.planted() {
                    return;
                }
                if self.overtime {
                    self.finish(None);
                } else {
                    self.bomb_round(1 - self.attacking_team());
                }
            }
            Mode::CaptureTheFlag | Mode::OneFlag if self.settings.round_limit != 0 => {
                self.flag_round()
            }
            _ if self.final_round() => self.finish(self.result()),
            _ => self.intermission(),
        }
    }

    pub(super) fn planted(&self) -> bool {
        self.objectives
            .iter()
            .any(|site| site.state == ObjectiveState::Planted)
    }

    pub(super) fn bomb_round(&mut self, winner: u8) {
        self.scores[winner as usize] += 1;
        if self.overtime
            || self.final_round()
            || self.settings.score_limit != 0 && self.score_reached()
        {
            self.finish(self.result());
        } else {
            self.overtime = self.mode == Mode::Demolition
                && self.scores[0] == self.scores[1]
                && self.scores[0] + 1 == self.settings.score_limit;
            self.intermission();
        }
    }

    fn flag_round(&mut self) {
        let capture = self.result();
        if let Some((defender, _)) = self.clock.beat {
            self.finish(capture.or(Some(Winner::Team(defender))));
            return;
        }
        if self.overtime {
            if let Some(Winner::Team(team)) = capture {
                self.clock.beat = Some((team, self.round_ticks.max(1)));
                self.intermission();
            } else {
                self.finish(None);
            }
            return;
        }
        if let Some(Winner::Team(team)) = capture {
            self.round_wins[team as usize] += 1;
        }
        let [first, second] = self.round_wins;
        if self.final_round() && first != second {
            self.finish(Some(Winner::Team(u8::from(second > first))));
        } else {
            self.overtime = self.final_round();
            self.intermission();
        }
    }
}
