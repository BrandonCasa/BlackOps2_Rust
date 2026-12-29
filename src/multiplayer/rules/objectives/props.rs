use super::{MatchRules, Mode, ObjectiveState, Vec3};
use crate::assets::SOURCE_UNIT_METERS;
use bevy::prelude::Quat;
use std::f32::consts::{FRAC_PI_2, TAU};

pub(crate) struct ObjectiveProp {
    pub model: &'static str,
    pub position: Vec3,
    pub yaw: f32,
    pub carrier: Option<u32>,
}

impl ObjectiveProp {
    pub fn placement(&self, elapsed: f32, carrier: Option<(Vec3, f32, f32)>) -> (Vec3, Quat) {
        if let Some((center, yaw, height)) = carrier {
            // Carry models are exported in the back attachment's frame, with the pole along -X.
            let heading = Quat::from_rotation_y(yaw);
            return (
                center + heading * Vec3::new(0., 0.2 * height, 0.28),
                heading * Quat::from_rotation_z(-FRAC_PI_2),
            );
        }
        let mut yaw = self.yaw;
        let offset = match self.model {
            // The radio and loose case have centered pivots. Their markers sit one unit off the floor.
            "t6_wpn_supply_drop_hq" => 0.42,
            "t6_wpn_briefcase_bomb_world" => 0.25,
            "p6_dogtags" | "p6_dogtags_friend" => {
                yaw = elapsed * TAU;
                (18. + 6. * yaw.cos()) * SOURCE_UNIT_METERS
            }
            _ => 0.,
        };
        (
            self.position + Vec3::Y * offset,
            Quat::from_rotation_y(yaw + FRAC_PI_2),
        )
    }
}

fn flag(faction: Option<&str>, carried: bool) -> &'static str {
    let variants = match faction {
        Some("seals") => ["mp_flag_allies_1", "mp_flag_allies_1_carry"],
        Some("fbi") => ["mp_flag_allies_2", "mp_flag_allies_2_carry"],
        Some("isa") => ["mp_flag_allies_3", "mp_flag_allies_3_carry"],
        Some("pla") => ["mp_flag_axis_1", "mp_flag_axis_1_carry"],
        Some("pmc") => ["mp_flag_axis_2", "mp_flag_axis_2_carry"],
        Some("cd") => ["mp_flag_axis_3", "mp_flag_axis_3_carry"],
        _ => ["mp_flag_neutral", "mp_flag_neutral_carry"],
    };
    variants[usize::from(carried)]
}

impl MatchRules {
    pub(in crate::multiplayer::rules) fn prop_count(&self) -> usize {
        self.objectives.len() + if self.mode == Mode::OneFlag { 2 } else { 0 }
    }

    pub(in crate::multiplayer::rules) fn prop(
        &self,
        index: usize,
        viewer: Option<u32>,
        factions: [&str; 2],
    ) -> Option<ObjectiveProp> {
        // In One Flag the two stationary goals remain even while the neutral flag resets.
        if self.mode == Mode::OneFlag && index >= self.objectives.len() {
            let team = index - self.objectives.len();
            let position = *self.bases.get(team)?;
            let direction = position - self.bases[1 - team];
            return Some(ObjectiveProp {
                model: flag(Some(factions[team]), false),
                position,
                yaw: direction.x.atan2(direction.z),
                carrier: None,
            });
        }
        let obj = self.objectives.get(index)?;
        if matches!(
            obj.state,
            ObjectiveState::Destroyed | ObjectiveState::Locked
        ) || obj.carrier.is_some() && obj.carrier == viewer
        {
            return None;
        }
        let team = |id| self.player(id).map(|p| p.team);
        let model = match self.mode {
            Mode::Domination | Mode::CaptureTheFlag | Mode::OneFlag => {
                let owner = obj.owner.or_else(|| obj.carrier.and_then(team));
                let faction = owner.and_then(|t| factions.get(t as usize).copied());
                flag(faction, obj.carrier.is_some())
            }
            Mode::KillConfirmed if viewer.and_then(team) == obj.owner => "p6_dogtags_friend",
            Mode::KillConfirmed => "p6_dogtags",
            Mode::Headquarters => "t6_wpn_supply_drop_hq",
            Mode::SearchAndDestroy | Mode::Demolition if obj.state == ObjectiveState::Planted => {
                "prop_suitcase_bomb"
            }
            Mode::SearchAndDestroy if index == 2 && obj.carrier.is_none() => {
                "t6_wpn_briefcase_bomb_world"
            }
            _ => return None,
        };
        Some(ObjectiveProp {
            model,
            position: obj.position,
            yaw: obj.yaw,
            carrier: obj.carrier,
        })
    }
}
