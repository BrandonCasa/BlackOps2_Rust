mod bombs;
mod flags;
mod props;
mod zones;

use super::{HZ, MatchRules, Mode, Phase, Presence, Standing, Winner};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Site {
    pub kind: String,
    pub position: Vec3,
    #[serde(default)]
    pub yaw: f32,
    pub half_extents: Option<Vec3>,
    pub radius: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectiveState {
    #[default]
    Active,
    Locked,
    Dropped,
    Planted,
    Destroyed,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Objective {
    pub label: String,
    pub position: Vec3,
    #[serde(default)]
    pub yaw: f32,
    pub owner: Option<u8>,
    pub carrier: Option<u32>,
    pub contested: bool,
    pub progress: f32,
    pub state: ObjectiveState,
    pub capturing: Option<u8>,
    pub ticks: u32,
    #[serde(skip)]
    home: Vec3,
    #[serde(skip)]
    radius: f32,
    #[serde(skip)]
    extent: Option<Vec3>,
    #[serde(skip)]
    pub(super) actor: Option<u32>,
    #[serde(skip)]
    pub(super) source: Option<u32>,
    #[serde(skip)]
    held: u32,
    #[serde(skip)]
    stops_clock: bool,
    #[serde(skip)]
    last_holder: Option<u8>,
}

impl Objective {
    pub fn remaining(&self) -> f32 {
        self.ticks as f32 / HZ as f32
    }

    fn contains(&self, position: Vec3) -> bool {
        let delta = (position - self.position).abs();
        if let Some(extent) = self.extent {
            delta.x <= extent.x && delta.z <= extent.z && delta.y <= extent.y + 0.75
        } else {
            delta.y <= 2.5 && delta.x * delta.x + delta.z * delta.z <= self.radius * self.radius
        }
    }

    fn reset_progress(&mut self) {
        self.actor = None;
        self.capturing = None;
        self.held = 0;
        self.stops_clock = false;
        self.progress = 0.0;
    }

    fn advance(&mut self, team: u8, ticks: u32, duration: u32) -> bool {
        if self.capturing != Some(team) {
            self.capturing = Some(team);
            self.held = 0;
        }
        self.held += ticks;
        self.progress = (self.held as f32 / duration as f32).min(1.0);
        self.held >= duration
    }
}

impl Site {
    fn objective(&self, label: &str, radius: f32) -> Objective {
        Objective {
            label: label.into(),
            position: self.position,
            yaw: self.yaw,
            home: self.position,
            radius: self.radius.unwrap_or(radius),
            extent: self.half_extents,
            ..Objective::default()
        }
    }
}

fn occupant<'a>(
    objective: &Objective,
    players: &BTreeMap<u32, Standing>,
    present: &'a [Presence],
    eligible: impl Fn(&Presence, &Standing) -> bool,
) -> Option<&'a Presence> {
    present
        .iter()
        .filter(|p| {
            objective.contains(p.position)
                && players
                    .get(&p.id)
                    .is_some_and(|player| player.alive && eligible(p, player))
        })
        .min_by(|a, b| {
            a.position
                .distance_squared(objective.position)
                .total_cmp(&b.position.distance_squared(objective.position))
                .then(a.id.cmp(&b.id))
        })
}

impl MatchRules {
    pub fn validate_sites(mode: Mode, sites: &[Site]) -> Result<(), String> {
        let required: &[&str] = match mode {
            Mode::CaptureTheFlag => &["ctf_0", "ctf_1"],
            Mode::OneFlag => &["ctf_0", "ctf_1", "dom_b"],
            Mode::Domination => &["dom_a", "dom_b", "dom_c"],
            Mode::Hardpoint => &["hill"],
            Mode::Headquarters => &["hq"],
            Mode::SearchAndDestroy => &["bomb_a", "bomb_b", "sd_bomb"],
            Mode::Demolition => &["dem_a", "dem_b", "dem_overtime"],
            _ => &[],
        };
        // A later good marker cannot repair an invalid first match, and
        // rotating modes consume every hill in the exported order.
        for site in sites {
            if !site.position.is_finite()
                || !site.yaw.is_finite()
                || site.radius.is_some_and(|v| !v.is_finite() || v < 0.)
                || site
                    .half_extents
                    .is_some_and(|v| !v.is_finite() || v.min_element() < 0.)
            {
                return Err(format!("Invalid map objective {}", site.kind));
            }
        }
        for kind in required {
            if !sites.iter().any(|s| s.kind == *kind) {
                return Err(format!("{} requires map objective {kind}", mode.title()));
            }
        }
        Ok(())
    }

    pub(super) fn start_objectives(&mut self) {
        self.objectives.clear();
        let sites = &self.clock.sites;
        let find = |kind: &str| sites.iter().find(|s| s.kind == kind);
        let groups: &[(&str, &str, f32)] = match self.mode {
            Mode::Domination => &[
                ("dom_a", "A", 4.0),
                ("dom_b", "B", 4.0),
                ("dom_c", "C", 4.0),
            ],
            Mode::SearchAndDestroy => &[
                ("bomb_a", "A", 2.0),
                ("bomb_b", "B", 2.0),
                ("sd_bomb", "Bomb", 1.5),
            ],
            Mode::Demolition if self.overtime => &[("dem_overtime", "Bomb", 2.0)],
            Mode::Demolition => &[("dem_a", "A", 2.0), ("dem_b", "B", 2.0)],
            Mode::CaptureTheFlag | Mode::OneFlag => {
                let (Some(left), Some(right)) = (find("ctf_0"), find("ctf_1")) else {
                    return;
                };
                let mut homes = [left, right];
                if self.attacking_team() == 1 {
                    homes.swap(0, 1);
                }
                self.bases = homes.map(|site| site.position);
                if self.mode == Mode::OneFlag {
                    &[("dom_b", "Flag", 1.0)]
                } else {
                    for (team, site) in homes.iter().enumerate() {
                        let mut flag = site.objective(if team == 0 { "A" } else { "B" }, 1.2);
                        flag.owner = Some(team as u8);
                        self.objectives.push(flag);
                    }
                    return;
                }
            }
            Mode::Hardpoint | Mode::Headquarters => {
                self.clock.rotation = 0;
                self.next_zone();
                return;
            }
            _ => return,
        };
        for &(kind, label, radius) in groups {
            if let Some(site) = find(kind) {
                let mut objective = site.objective(label, radius);
                if self.mode == Mode::OneFlag {
                    objective.radius = 0.762;
                }
                self.objectives.push(objective);
            }
        }
    }

    pub(super) fn advance_objectives(&mut self, present: &[Presence]) {
        if self.objectives.is_empty() {
            return;
        }
        match self.mode {
            Mode::KillConfirmed => self.tags(present),
            Mode::Domination => self.domination(present),
            Mode::Hardpoint | Mode::Headquarters => self.zone(present),
            Mode::CaptureTheFlag | Mode::OneFlag => self.flags(present),
            Mode::SearchAndDestroy | Mode::Demolition => self.bombs(present),
            _ => {}
        }
    }

    pub(super) fn drop_carried(&mut self, id: u32, position: Option<Vec3>) {
        for objective in &mut self.objectives {
            if objective.carrier == Some(id) {
                objective.carrier = None;
                objective.state = ObjectiveState::Dropped;
                objective.ticks = 30 * HZ;
                if let Some(point) = position {
                    objective.position = point;
                }
            }
            if objective.actor == Some(id) && self.mode != Mode::KillConfirmed {
                objective.reset_progress();
            }
        }
    }

    pub(super) fn defense_bonus(&mut self, id: u32, victim: u32, point: Vec3) {
        let player = self.players.get_mut(&id).unwrap();
        for objective in &self.objectives {
            if objective.state == ObjectiveState::Destroyed
                || objective.state == ObjectiveState::Locked
            {
                continue;
            }
            if matches!(self.mode, Mode::CaptureTheFlag | Mode::OneFlag) {
                if objective.carrier == Some(victim) {
                    player.defends += 1;
                    player.award(50, 100);
                    return;
                }
                if objective.carrier == Some(id) {
                    player.award(100, 100);
                    return;
                }
            }
            if objective.actor == Some(victim) {
                player.defends += 1;
                player.award(50, 100);
                return;
            }
            if objective.owner == Some(player.team) && objective.contains(point) {
                player.defends += 1;
                player.award(25, 25);
                return;
            }
        }
    }

    pub(super) fn drop_tag(&mut self, victim: u32, team: u8, killer: u32, position: Vec3) {
        self.objectives.retain(|tag| tag.actor != Some(victim));
        self.objectives.push(Objective {
            label: "Tag".into(),
            position,
            radius: 1.2,
            actor: Some(victim),
            source: Some(killer),
            owner: Some(team),
            ticks: 30 * HZ,
            ..Objective::default()
        });
    }

    fn tags(&mut self, present: &[Presence]) {
        self.objectives.retain_mut(|tag| {
            let Some(p) = occupant(tag, &self.players, present, |_, _| true) else {
                tag.ticks -= 1;
                return tag.ticks != 0;
            };
            let player = self.players.get_mut(&p.id).unwrap();
            if tag.owner == Some(player.team) {
                player.defends += 1;
                player.award(25, 50);
            } else {
                self.scores[player.team as usize] += 1;
                player.captures += 1;
                player.award(100, 100);
                let team = player.team;
                if let Some(killer) = tag.source.filter(|&id| id != p.id)
                    && let Some(ally) = self.players.get_mut(&killer).filter(|p| p.team == team)
                {
                    ally.award(25, 100);
                }
            }
            false
        });
    }

    pub fn target(&self, id: u32, position: Vec3) -> Option<Vec3> {
        let team = self.player(id)?.team;
        let nearest = |eligible: fn(&Objective, u8) -> bool| {
            self.objectives
                .iter()
                .filter(|o| eligible(o, team))
                .min_by(|a, b| {
                    position
                        .distance_squared(a.position)
                        .total_cmp(&position.distance_squared(b.position))
                })
                .map(|o| o.position)
        };
        match self.mode {
            Mode::KillConfirmed => {
                nearest(|o, team| o.owner != Some(team)).or_else(|| nearest(|_, _| true))
            }
            Mode::Domination => nearest(|o, team| o.owner != Some(team) || o.contested),
            Mode::Headquarters | Mode::Hardpoint => self.objectives.first().map(|o| o.position),
            Mode::OneFlag | Mode::CaptureTheFlag => self.flag_target(id, team),
            Mode::SearchAndDestroy | Mode::Demolition => self.bomb_target(team, position),
            _ => None,
        }
    }

    pub fn hint(&self, id: u32) -> String {
        let Some(player) = self.player(id) else {
            return String::new();
        };
        match self.phase {
            Phase::Finished => {
                return match self.winner {
                    None => "Draw",
                    Some(Winner::Team(team)) if team == player.team => "Victory",
                    Some(Winner::Player(winner)) if winner == id => "Victory",
                    _ => "Defeat",
                }
                .into();
            }
            Phase::Intermission
                if self.mode == Mode::SearchAndDestroy && !self.round.is_multiple_of(3) =>
            {
                return "Next round".into();
            }
            Phase::Intermission => return "Switching sides".into(),
            Phase::Playing => {}
        }
        if !self.has_opponents() && !self.planted() {
            return "Waiting for opponents".into();
        }
        if !player.alive {
            if player.lives == 0 {
                return "Eliminated".into();
            }
            if player.respawn_delay > 0.0 {
                return format!("Respawn in {:.1}s", player.respawn_delay);
            }
            if !self.can_respawn(id) {
                return "Respawn when the HQ falls".into();
            }
        }
        match self.mode {
            Mode::Domination => "Capture and hold the flags",
            Mode::KillConfirmed => "Collect enemy tags",
            Mode::Hardpoint | Mode::Headquarters => {
                let Some(zone) = self.objectives.first() else {
                    return String::new();
                };
                let role = if zone.state == ObjectiveState::Locked {
                    "Online in"
                } else if zone.contested {
                    "Contested"
                } else if zone.owner == Some(player.team) {
                    "Defend"
                } else {
                    "Capture"
                };
                return if zone.ticks > 0 {
                    format!(
                        "{}   {}   {:.0}s",
                        zone.label,
                        role,
                        zone.remaining().ceil()
                    )
                } else {
                    format!("{}   {}", zone.label, role)
                };
            }
            Mode::SearchAndDestroy | Mode::Demolition => self.bomb_hint(id, player.team),
            Mode::CaptureTheFlag | Mode::OneFlag => self.flag_hint(id, player.team),
            Mode::GunGame => return format!("Weapon {} / 20", (player.score / 10 + 1).min(20)),
            Mode::OneInTheChamber => {
                return format!("Lives {}   Ammo {}", player.lives, player.bullets);
            }
            Mode::Sharpshooter => {
                let elapsed = self.round_ticks / HZ;
                return format!(
                    "{}   {}s",
                    if self.settings.time_limit != 0 && self.remaining <= 45.0 {
                        "Double score"
                    } else {
                        "Weapon change"
                    },
                    45 - elapsed % 45
                );
            }
            Mode::SticksAndStones => "Axe kills bankrupt opponents",
            Mode::TeamDeathmatch | Mode::FreeForAll => "",
        }
        .into()
    }
}
