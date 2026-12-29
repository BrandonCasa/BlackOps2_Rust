use super::{HZ, MatchRules, Mode, Objective, ObjectiveState, Presence, Vec3, occupant};

impl Objective {
    fn return_home(&mut self) {
        self.state = ObjectiveState::Active;
        self.position = self.home;
        self.carrier = None;
        self.ticks = 0;
    }

    fn at_base(&self) -> bool {
        self.state == ObjectiveState::Active && self.carrier.is_none()
    }
}

impl MatchRules {
    pub(super) fn flags(&mut self, present: &[Presence]) {
        let neutral = self.mode == Mode::OneFlag;
        for flag in &mut self.objectives {
            if let Some(carrier) = flag.carrier {
                if let Some(p) = present.iter().find(|p| p.id == carrier) {
                    flag.position = p.position;
                }
                continue;
            }
            if flag.ticks > 0 {
                flag.ticks -= 1;
                if flag.ticks == 0 {
                    flag.return_home();
                }
            }
            if flag.state == ObjectiveState::Locked {
                continue;
            }
            let dropped = flag.state == ObjectiveState::Dropped;
            let Some(p) = occupant(flag, &self.players, present, |_, player| {
                dropped || flag.owner != Some(player.team)
            }) else {
                continue;
            };
            let player = self.players.get_mut(&p.id).unwrap();
            if flag.owner == Some(player.team) {
                flag.return_home();
                player.defends += 1;
                player.award(100, 100);
            } else {
                flag.state = ObjectiveState::Active;
                flag.carrier = Some(p.id);
                flag.position = p.position;
                flag.ticks = 0;
                if !dropped {
                    player.award(50, 100);
                }
            }
        }
        for index in 0..self.objectives.len() {
            let Some(carrier) = self.objectives[index].carrier else {
                continue;
            };
            let player = self.players.get_mut(&carrier).unwrap();
            let team = player.team as usize;
            if !neutral && !self.objectives[team].at_base() {
                continue;
            }
            let destination = if neutral { 1 - team } else { team };
            let flag = &mut self.objectives[index];
            let delta = flag.position - self.bases[destination];
            if delta.y.abs() > 2.5 || delta.x * delta.x + delta.z * delta.z > 2.0 * 2.0 {
                continue;
            }
            self.scores[team] += 1;
            player.captures += 1;
            player.award(200, 250);
            flag.return_home();
            if neutral {
                flag.state = ObjectiveState::Locked;
                flag.ticks = 10 * HZ;
            }
        }
    }

    pub(super) fn flag_target(&self, id: u32, team: u8) -> Option<Vec3> {
        let home = team as usize;
        if self.mode == Mode::OneFlag {
            let flag = self.objectives.first()?;
            return Some(if flag.carrier == Some(id) {
                self.bases[1 - home]
            } else {
                flag.position
            });
        }
        let own = self.objectives.get(home)?;
        let enemy = self.objectives.get(1 - home)?;
        Some(if !own.at_base() {
            own.position
        } else if enemy.carrier == Some(id) {
            self.bases[home]
        } else {
            enemy.position
        })
    }

    pub(super) fn flag_hint(&self, id: u32, team: u8) -> &'static str {
        let carrying = self.objectives.iter().any(|flag| flag.carrier == Some(id));
        if self.mode == Mode::OneFlag {
            if carrying {
                "Take the flag to the enemy base"
            } else {
                "Secure the neutral flag"
            }
        } else if self
            .objectives
            .get(team as usize)
            .is_some_and(|flag| !flag.at_base())
        {
            "Recover your flag"
        } else if carrying {
            "Return to your base"
        } else {
            "Capture the enemy flag"
        }
    }
}
