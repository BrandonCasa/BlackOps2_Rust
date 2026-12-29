use super::{BTreeMap, HZ, MatchRules, Mode, Objective, ObjectiveState, Presence, Standing};

impl Objective {
    fn occupants(
        &mut self,
        players: &BTreeMap<u32, Standing>,
        present: &[Presence],
    ) -> Option<(u8, u32)> {
        self.contested = false;
        let mut side = None;
        let mut count = 0;
        for p in present {
            let Some(player) = players.get(&p.id).filter(|p| p.alive) else {
                continue;
            };
            if !self.contains(p.position) {
                continue;
            }
            if side.is_some_and(|team| team != player.team) {
                self.contested = true;
                return None;
            }
            side = Some(player.team);
            count += 1;
        }
        side.map(|team| (team, count))
    }

    fn credit_zone(
        &self,
        players: &mut BTreeMap<u32, Standing>,
        present: &[Presence],
        team: u8,
        points: u32,
        xp: u32,
    ) {
        for p in present {
            if self.contains(p.position)
                && let Some(player) = players.get_mut(&p.id).filter(|p| p.alive && p.team == team)
            {
                player.captures += 1;
                player.award(points, xp);
            }
        }
    }
}

impl MatchRules {
    pub(super) fn domination(&mut self, present: &[Presence]) {
        for flag in &mut self.objectives {
            if self.round_ticks.is_multiple_of(5 * HZ)
                && let Some(team) = flag.owner
            {
                self.scores[team as usize] += 1;
            }
            let Some((team, count)) = flag.occupants(&self.players, present) else {
                if !flag.contested {
                    flag.reset_progress();
                }
                continue;
            };
            if flag.owner == Some(team) {
                flag.reset_progress();
                continue;
            }
            if flag.advance(team, count, 10 * HZ) {
                let (points, xp) = match flag.owner {
                    Some(_) => (200, 100),
                    None if flag.label == "B" => (200, 500),
                    None => (50, 50),
                };
                flag.credit_zone(&mut self.players, present, team, points, xp);
                flag.owner = Some(team);
                flag.reset_progress();
            }
        }
    }

    pub(super) fn next_zone(&mut self) {
        let hq = self.mode == Mode::Headquarters;
        let kind = if hq { "hq" } else { "hill" };
        let mut sites = self.clock.sites.iter().filter(|s| s.kind == kind);
        let Some(site) = sites.nth(self.clock.rotation) else {
            if self.clock.rotation != 0 {
                self.clock.rotation = 0;
                self.next_zone();
            }
            return;
        };
        self.clock.rotation += 1;
        let mut zone = if hq {
            site.objective("HQ", 3.0)
        } else {
            site.objective("Hardpoint", 5.0)
        };
        if hq {
            zone.state = ObjectiveState::Locked;
            zone.ticks = 30 * HZ;
        } else {
            zone.ticks = 60 * HZ;
        }
        self.objectives.clear();
        self.objectives.push(zone);
    }

    pub(super) fn zone(&mut self, present: &[Presence]) {
        let zone = &mut self.objectives[0];
        if zone.state == ObjectiveState::Locked {
            zone.ticks -= 1;
            if zone.ticks == 0 {
                zone.state = ObjectiveState::Active;
            }
            return;
        }
        let occupying = zone.occupants(&self.players, present);
        if self.mode == Mode::Hardpoint {
            if let Some((team, _)) = occupying {
                if zone.owner != Some(team) {
                    zone.owner = Some(team);
                    if zone.last_holder != Some(team) {
                        let quick_capture = zone.ticks - 1 > 57 * HZ;
                        let xp = if quick_capture { 350 } else { 100 };
                        zone.credit_zone(&mut self.players, present, team, 200, xp);
                        zone.last_holder = Some(team);
                    }
                    zone.held = 0;
                }
                zone.held += 1;
                if zone.held == HZ {
                    self.scores[team as usize] += 1;
                    zone.held = 0;
                }
            } else if !zone.contested {
                zone.owner = None;
            }
            zone.ticks -= 1;
            if zone.ticks == 0 {
                self.next_zone();
            }
            return;
        }
        if let Some(team) = zone.owner {
            zone.ticks -= 1;
            if zone.ticks.is_multiple_of(5 * HZ) {
                self.scores[team as usize] += 5;
            }
            if zone.ticks == 0 {
                self.next_zone();
                return;
            }
        }
        let Some((team, count)) = occupying else {
            if !zone.contested {
                zone.reset_progress();
            }
            return;
        };
        if zone.owner == Some(team) {
            zone.reset_progress();
        } else if zone.advance(team, count, 20 * HZ) {
            if zone.owner.is_some() {
                zone.credit_zone(&mut self.players, present, team, 25, 50);
                self.next_zone();
            } else {
                zone.credit_zone(&mut self.players, present, team, 200, 100);
                zone.owner = Some(team);
                zone.ticks = 60 * HZ;
                zone.reset_progress();
            }
        }
    }
}
