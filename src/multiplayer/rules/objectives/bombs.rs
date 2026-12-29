use super::{HZ, MatchRules, Mode, ObjectiveState, Presence, Vec3, occupant};

impl MatchRules {
    pub fn planting_or_defusing(&self, id: u32) -> bool {
        matches!(self.mode, Mode::SearchAndDestroy | Mode::Demolition)
            && self.phase == super::Phase::Playing
            && self.alive(id)
            && self.objectives.iter().any(|site| site.actor == Some(id))
    }

    fn bomb_count(&self) -> usize {
        if self.overtime { 1 } else { 2 }
    }

    fn bomb_carrier(&mut self, present: &[Presence]) -> Option<u32> {
        let attacking = self.attacking_team();
        let bomb = self.objectives.get_mut(2)?;
        if bomb.state == ObjectiveState::Locked {
            return None;
        }
        if let Some(id) = bomb.carrier {
            if let Some(p) = present.iter().find(|p| p.id == id) {
                bomb.position = p.position;
            }
        } else if let Some(p) = occupant(bomb, &self.players, present, |_, p| p.team == attacking) {
            bomb.carrier = Some(p.id);
            bomb.position = p.position;
            bomb.state = ObjectiveState::Active;
            bomb.ticks = 0;
        }
        bomb.carrier
    }

    pub(super) fn bombs(&mut self, present: &[Presence]) {
        const USE_TICKS: u32 = 5 * HZ;
        let search = self.mode == Mode::SearchAndDestroy;
        let attacking = self.attacking_team();
        let carrier = if search {
            self.bomb_carrier(present)
        } else {
            None
        };
        let planted = self.planted();
        let mut pause_clock = !search && planted;
        for index in 0..self.bomb_count().min(self.objectives.len()) {
            let site = &mut self.objectives[index];
            if site.state == ObjectiveState::Destroyed {
                continue;
            }
            let armed = site.state == ObjectiveState::Planted;
            if armed {
                site.ticks -= 1;
                if site.ticks == 0 {
                    let team = site.owner.unwrap();
                    self.clock.blasts.push((site.position, site.source));
                    if let Some(player) = site.source.and_then(|id| self.players.get_mut(&id)) {
                        player.award(300, 500);
                    }
                    site.state = ObjectiveState::Destroyed;
                    site.reset_progress();
                    if search
                        || self.overtime
                        || self
                            .objectives
                            .iter()
                            .all(|o| o.state == ObjectiveState::Destroyed)
                    {
                        self.bomb_round(team);
                        return;
                    }
                    if self.clock.limit != 0 {
                        self.clock.limit = self.clock.limit.max(self.round_ticks) + 120 * HZ;
                    }
                    continue;
                }
            } else if search && planted {
                continue;
            }
            let user = occupant(site, &self.players, present, |p, player| {
                p.interacting
                    && if armed {
                        site.owner != Some(player.team)
                    } else if search {
                        carrier == Some(p.id)
                    } else {
                        self.overtime || player.team == attacking
                    }
            });
            let Some(p) = user else {
                site.reset_progress();
                continue;
            };
            let player = self.players.get_mut(&p.id).unwrap();
            if site.actor != Some(p.id) {
                site.reset_progress();
                site.actor = Some(p.id);
                site.stops_clock = !search
                    && !armed
                    && self.clock.limit.saturating_sub(self.round_ticks) < USE_TICKS;
            }
            pause_clock |= site.stops_clock;
            if !site.advance(player.team, 1, USE_TICKS) {
                continue;
            }
            site.reset_progress();
            player.award(if search { 100 } else { 200 }, 100);
            if armed {
                player.defends += 1;
                site.owner = None;
                site.source = None;
                site.state = ObjectiveState::Active;
                site.ticks = 0;
                if search {
                    self.bomb_round(1 - attacking);
                    return;
                }
            } else {
                player.captures += 1;
                site.owner = Some(player.team);
                site.source = Some(p.id);
                site.state = ObjectiveState::Planted;
                site.ticks = 45 * HZ;
                if search {
                    self.clock.limit = self.round_ticks + site.ticks;
                    let bomb = &mut self.objectives[2];
                    bomb.carrier = None;
                    bomb.state = ObjectiveState::Locked;
                    return;
                }
            }
        }
        // Demolition suspends regulation time once, even with two active fuses.
        if pause_clock && self.clock.limit != 0 {
            self.clock.limit += 1;
        }
    }

    pub(super) fn bomb_target(&self, team: u8, position: Vec3) -> Option<Vec3> {
        let search = self.mode == Mode::SearchAndDestroy;
        let attacking = self.attacking_team() == team;
        if search
            && attacking
            && let Some(bomb) = self.objectives.get(2)
            && bomb.carrier.is_none()
            && bomb.state != ObjectiveState::Locked
        {
            return Some(bomb.position);
        }
        let sites = self.objectives.iter().take(self.bomb_count());
        let distance = |point: &Vec3| position.distance_squared(*point);
        let nearest = |state| {
            sites
                .clone()
                .filter(|o| o.state == state)
                .map(|o| o.position)
                .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        };
        if attacking && !search {
            nearest(ObjectiveState::Active).or_else(|| nearest(ObjectiveState::Planted))
        } else {
            nearest(ObjectiveState::Planted).or_else(|| nearest(ObjectiveState::Active))
        }
    }

    pub(super) fn bomb_hint(&self, id: u32, team: u8) -> &'static str {
        let attacking = self.attacking_team() == team;
        if self
            .objectives
            .iter()
            .any(|o| o.state == ObjectiveState::Planted && o.owner != Some(team))
        {
            return "Hold interact to defuse";
        }
        if self.planted()
            && (self.mode == Mode::SearchAndDestroy
                || self.overtime
                || !self
                    .objectives
                    .iter()
                    .any(|o| o.state == ObjectiveState::Active))
        {
            return "Defend the planted bomb";
        }
        if !attacking && !self.overtime {
            return "Defend the bomb sites";
        }
        if self.mode == Mode::SearchAndDestroy
            && let Some(bomb) = self.objectives.get(2)
        {
            match bomb.carrier {
                None => return "Pick up the bomb",
                Some(carrier) if carrier != id => return "Protect the bomb carrier",
                _ => {}
            }
        }
        "Hold interact to plant"
    }
}
