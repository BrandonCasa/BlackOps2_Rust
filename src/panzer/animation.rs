//! Source clip selection, notetrack timing and scripted movement.
use super::{GameDefinition, KnockdownKind, PainKind, Panzer, PanzerAnimations, PanzerPhase};
use crate::origins::AnimationDefinition;
use avian3d::prelude::ColliderDisabled;
use bevy::{ecs::system::EntityCommands, prelude::*};

const FLAME_AIM: [&str; 9] = [
    "ai_zombie_mech_ft_aim_1",
    "ai_zombie_mech_ft_aim_2",
    "ai_zombie_mech_ft_aim_3",
    "ai_zombie_mech_ft_aim_4",
    "ai_zombie_mech_ft_aim_5",
    "ai_zombie_mech_ft_aim_6",
    "ai_zombie_mech_ft_aim_7",
    "ai_zombie_mech_ft_aim_8",
    "ai_zombie_mech_ft_aim_9",
];
const CLAW_AIM: [&str; 9] = [
    "ai_zombie_mech_grapple_aim_1",
    "ai_zombie_mech_grapple_aim_2",
    "ai_zombie_mech_grapple_aim_3",
    "ai_zombie_mech_grapple_aim_4",
    "ai_zombie_mech_grapple_aim_5",
    "ai_zombie_mech_grapple_aim_6",
    "ai_zombie_mech_grapple_aim_7",
    "ai_zombie_mech_grapple_aim_8",
    "ai_zombie_mech_grapple_aim_9",
];

fn crossed_note(seconds: f32, start: f32, end: f32, duration: f32, looping: bool) -> bool {
    if looping {
        ((end - seconds) / duration).ceil().max(0.) > ((start - seconds) / duration).ceil().max(0.)
    } else {
        seconds >= start && seconds < end
    }
}
impl Panzer {
    fn finishing_claw_intro(&self) -> bool {
        self.claw_intro_seconds > 0.
            && matches!(
                self.phase,
                PanzerPhase::Claw { .. }
                    | PanzerPhase::ClawCatch { .. }
                    | PanzerPhase::ClawReturn { .. }
                    | PanzerPhase::Pulling(_)
                    | PanzerPhase::ShieldBreak(_)
            )
    }
    pub fn animation(&self) -> (&'static str, bool) {
        if self.finishing_claw_intro() {
            return ("ai_zombie_mech_grapple_intro_sprint_to_aim_5", false);
        }
        match self.phase {
            PanzerPhase::Landing => ("ai_zombie_mech_intro_jump_in", false),
            PanzerPhase::Exit { .. } => ("ai_zombie_mech_exit", false),
            PanzerPhase::Hover { .. } => ("ai_zombie_mech_exit_hover", true),
            PanzerPhase::Arrive { .. } => ("ai_zombie_mech_arrive", false),
            PanzerPhase::Pursuit => ("ai_zombie_mech_run", true),
            PanzerPhase::LiftOff => ("ai_zombie_mech_sprint_booster_liftoff", false),
            PanzerPhase::Sprint => ("ai_zombie_mech_sprint_booster_loop", true),
            PanzerPhase::TouchDown => ("ai_zombie_mech_sprint_booster_touchdown", false),
            PanzerPhase::Melee => (
                ["ai_zombie_mech_melee_a", "ai_zombie_mech_melee_b"][self.melee],
                false,
            ),
            PanzerPhase::FlameWindup => ("ai_zombie_mech_ft_intro_sprint_to_aim_5", false),
            PanzerPhase::Flame => (FLAME_AIM[self.aim], true),
            PanzerPhase::FlameSweep => ("ai_zombie_mech_ft_sweep_up", false),
            PanzerPhase::ClawWindup => ("ai_zombie_mech_grapple_intro_sprint_to_aim_5", false),
            PanzerPhase::Claw { .. }
            | PanzerPhase::ClawCatch { .. }
            | PanzerPhase::ClawReturn { .. }
            | PanzerPhase::Pulling(_)
            | PanzerPhase::ShieldBreak(_) => (CLAW_AIM[self.aim], true),
            PanzerPhase::HeldBurn => ("ai_zombie_mech_ft_burn_player", false),
            PanzerPhase::Stunned(_) => ("ai_zombie_mech_stunned", true),
            PanzerPhase::Pain(kind) => (
                match kind {
                    PainKind::Head => "ai_zombie_mech_head_pain",
                    PainKind::Faceplate => "ai_zombie_mech_faceplate_pain",
                    PainKind::Powercore => "ai_zombie_mech_powercore_pain",
                },
                false,
            ),
            PanzerPhase::Knockdown { kind, stage, .. } => (
                match kind {
                    KnockdownKind::Robot => [
                        "ai_zombie_mech_injury_hit_by_footstep",
                        "ai_zombie_mech_injury_down_by_footstep_loop",
                        "ai_zombie_mech_injury_recover_from_footstep",
                    ][stage as usize],
                    KnockdownKind::Tank => [
                        "ai_zombie_mech_injury_hit_by_tank",
                        "ai_zombie_mech_injury_down_by_tank_loop",
                        "ai_zombie_mech_injury_recover_from_tank",
                    ][stage as usize],
                },
                stage == 1,
            ),
            PanzerPhase::Dead(_) => ("ai_zombie_mech_death", false),
        }
    }
}
/// One source clip sampled over the half-open interval [start, end).
/// Changes of aim or phase take effect after the current frame's notetracks.
pub(super) struct Frame<'a> {
    name: &'static str,
    clip: &'a AnimationDefinition,
    start: f32,
    end: f32,
    dt: f32,
    looping: bool,
}

impl Panzer {
    pub(super) fn frame<'a>(
        &mut self,
        dt: f32,
        animations: &PanzerAnimations,
        game: &'a GameDefinition,
    ) -> Frame<'a> {
        if self.finishing_claw_intro() && self.animation_elapsed >= self.claw_intro_seconds {
            self.claw_intro_seconds = 0.;
            self.animation_elapsed = 0.;
        }
        let (name, looping) = self.animation();
        let start = self.animation_elapsed;
        Frame {
            name,
            clip: animations.clip(game, name),
            start,
            end: start + dt,
            dt,
            looping,
        }
    }
}

impl<'a> Frame<'a> {
    pub fn finished(&self) -> bool {
        self.end >= self.clip.seconds
    }
    pub fn duration(&self) -> f32 {
        self.clip.seconds
    }
    pub fn events(&self) -> impl Iterator<Item = &'a str> {
        self.clip
            .notifications
            .iter()
            .filter(|n| {
                crossed_note(
                    n.seconds,
                    self.start,
                    self.end,
                    self.clip.seconds,
                    self.looping,
                )
            })
            .map(|n| n.event.as_str())
    }

    pub fn displacement(&self) -> Vec3 {
        let motion = self
            .clip
            .root_motion
            .as_ref()
            .expect("Panzer movement source root motion");
        if self.looping {
            Vec3::from_array(motion.loop_displacement(self.start, self.end))
        } else {
            Vec3::from_array(motion.translation_at(self.end))
                - Vec3::from_array(motion.translation_at(self.start))
        }
    }

    pub fn finish(&self, actor: &mut Panzer) {
        actor.animation_elapsed = if self.name == actor.animation().0 {
            self.end
        } else {
            0.
        };
    }

    /// Landing, injuries and traveling between spawn points continue when
    /// the player is down or hidden. These phases have no steering target.
    pub fn scripted(
        &self,
        actor: &mut Panzer,
        pose: &mut Transform,
        visible: &mut Visibility,
        mut entity: EntityCommands,
        arrival: impl FnOnce() -> &'a AnimationDefinition,
    ) -> bool {
        let center = Vec3::Y * 1.2;
        let sample = |clip: &AnimationDefinition, at: f32| {
            Vec3::from_array(
                clip.root_motion
                    .as_ref()
                    .expect("Panzer source root motion")
                    .translation_at(at),
            )
        };
        match actor.phase {
            PanzerPhase::Exit {
                origin,
                yaw,
                landing,
            } => {
                pose.translation =
                    origin + center + Quat::from_rotation_y(yaw) * sample(self.clip, self.end);
                if self.finished() {
                    *visible = Visibility::Hidden;
                    entity.insert(ColliderDisabled);
                    actor.phase = PanzerPhase::Hover { landing };
                }
            }
            PanzerPhase::Hover { landing } => {
                if self.end >= 3.1 {
                    pose.rotation = Quat::from_rotation_y(actor.arrival_yaw);
                    pose.translation = landing + center + pose.rotation * sample(arrival(), 0.);
                    *visible = Visibility::Inherited;
                    actor.phase = PanzerPhase::Arrive { landing };
                }
            }
            PanzerPhase::Arrive { landing } => {
                pose.rotation = Quat::from_rotation_y(actor.arrival_yaw);
                pose.translation = landing + center + pose.rotation * sample(self.clip, self.end);
                if self.finished() {
                    entity.remove::<ColliderDisabled>();
                    actor.phase = PanzerPhase::Pursuit;
                }
            }
            PanzerPhase::Stunned(left) => {
                actor.phase = if left > self.dt {
                    PanzerPhase::Stunned(left - self.dt)
                } else {
                    PanzerPhase::Pursuit
                };
            }
            PanzerPhase::Landing | PanzerPhase::Pain(_) | PanzerPhase::Knockdown { .. } => {
                let landing = matches!(actor.phase, PanzerPhase::Landing);
                if landing || self.clip.root_motion.is_some() {
                    pose.translation = actor.anchor.translation
                        + actor.anchor.rotation * sample(self.clip, self.end);
                }
                if self.finished() {
                    if landing {
                        entity.remove::<ColliderDisabled>();
                        actor.boosting = false;
                    }
                    if let PanzerPhase::Knockdown {
                        stage, remaining, ..
                    } = &mut actor.phase
                    {
                        match *stage {
                            0 => *stage = 1,
                            1 if *remaining > self.clip.seconds => *remaining -= self.clip.seconds,
                            1 => {
                                *stage = 2;
                                *remaining = 0.;
                            }
                            _ => actor.phase = PanzerPhase::Pursuit,
                        }
                        // Even another loop of the same down clip gets a new
                        // anchor, since each loop accumulates its displacement.
                        actor.anchor = *pose;
                        actor.animation_elapsed = 0.;
                        return true;
                    }
                    actor.phase = PanzerPhase::Pursuit;
                }
            }
            _ => return false,
        }
        self.finish(actor);
        true
    }
}

#[test]
fn notes_belong_to_the_tick_starting_at_the_marker_including_loop_boundaries() {
    for looping in [false, true] {
        assert!(crossed_note(0., 0., 0.25, 1., looping));
        assert!(!crossed_note(0.25, 0., 0.25, 1., looping));
        assert!(crossed_note(0.25, 0.25, 0.5, 1., looping));
        assert!(!crossed_note(0., 0.75, 1., 1., looping));
        assert_eq!(crossed_note(0., 1., 1.25, 1., looping), looping);
        assert_eq!(crossed_note(0.25, 3., 3.5, 1., looping), looping);
    }
}
