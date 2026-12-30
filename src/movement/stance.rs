//! Stance changes take two stages between standing and prone. The collider
//! can be blocked by a ceiling while the eye is still following its curve.
use super::{Mobility, SprintState};
use crate::{assets::Tuning, player::Player};

#[derive(Clone, serde::Deserialize)]
pub struct StanceTuning {
    pub seconds: [f32; 4],
    pub curves: [Vec<[f32; 2]>; 4],
    pub other_speed: f32,
}
impl Default for StanceTuning {
    fn default() -> Self {
        Self {
            seconds: [0.2, 0.2, 0.6, 0.4],
            curves: [
                vec![
                    [0., 1.],
                    [1., 0.975],
                    [4., 0.925],
                    [30., 0.8],
                    [80., 0.2],
                    [90., 0.075],
                    [95., 0.025],
                    [100., 0.],
                ],
                vec![
                    [0., 0.],
                    [5., 0.025],
                    [10., 0.075],
                    [20., 0.2],
                    [70., 0.8],
                    [96., 0.925],
                    [99., 0.975],
                    [100., 1.],
                ],
                vec![
                    [0., 1.],
                    [11., 0.931],
                    [22., 0.759],
                    [34., 0.483],
                    [45., 0.172],
                    [50., 0.138],
                    [55., 0.172],
                    [70., 0.241],
                    [90., 0.207],
                    [100., 0.],
                ],
                vec![
                    [0., 0.],
                    [5., -0.034],
                    [30., 0.345],
                    [50., 0.483],
                    [67., 0.69],
                    [83., 0.79],
                    [100., 1.],
                ],
            ],
            other_speed: 180. * 0.0254,
        }
    }
}
impl StanceTuning {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.seconds.iter().any(|&x| !x.is_finite() || x <= 0.)
            || !self.other_speed.is_finite()
            || self.other_speed < 0.
        {
            return Err("Invalid stance transition timing");
        }
        for curve in &self.curves {
            if curve.is_empty()
                || curve.iter().flatten().any(|x| !x.is_finite())
                || !curve.is_sorted_by(|a, b| a[0] < b[0])
            {
                return Err("Stance curve needs finite points in strictly increasing time order");
            }
        }
        Ok(())
    }

    fn sample(&self, kind: usize, percent: f32) -> f32 {
        let points = &self.curves[kind];
        let Some(pair) = points.windows(2).find(|pair| percent <= pair[1][0]) else {
            return points.last().unwrap()[1];
        };
        pair[0][1] + (pair[1][1] - pair[0][1]) * (percent - pair[0][0]) / (pair[1][0] - pair[0][0])
    }
}

#[derive(Clone, Copy)]
struct EyeTransition {
    kind: usize,
    elapsed: f32,
    offset_per_percent: f32,
}

impl EyeTransition {
    fn percent(self, tuning: &StanceTuning) -> f32 {
        (self.elapsed / tuning.seconds[self.kind] * 100. + 0.0001)
            .trunc()
            .clamp(0., 100.)
    }
}

#[derive(Default)]
pub struct StanceEye {
    transition: Option<EyeTransition>,
}
impl StanceEye {
    pub fn speed_scale(&self, prone: f32, crouch: f32, tuning: &StanceTuning) -> Option<f32> {
        let phase = self.transition?;
        if phase.kind < 2 {
            return None;
        }
        let fraction = (phase.elapsed / tuning.seconds[phase.kind]).clamp(0., 1.);
        Some(if phase.kind == 2 {
            crouch + (prone - crouch) * fraction
        } else {
            prone + (crouch - prone) * fraction
        })
    }

    pub fn update(
        &mut self,
        eye: f32,
        target: f32,
        standing: f32,
        crouch: f32,
        prone: f32,
        dt: f32,
        tuning: &StanceTuning,
    ) -> f32 {
        let canonical = |height| height == standing || height == crouch || height == prone;
        if !canonical(target) || (self.transition.is_none() && !canonical(eye)) {
            // A downed eye sits between authored poses. Move to the next
            // pose at the same bounded rate in either direction, then
            // resume the ordinary curve if another stage remains.
            self.transition = None;
            let end = if (target == standing && eye < crouch) || (target == prone && eye > crouch) {
                crouch
            } else {
                target
            };
            let step = tuning.other_speed * dt;
            return eye + (end - eye).clamp(-step, step);
        }
        let height = |kind, percent| {
            let factor = tuning.sample(kind, percent);
            if kind < 2 {
                crouch + (standing - crouch) * factor
            } else {
                prone + (crouch - prone) * factor
            }
        };
        if let Some(mut phase) = self.transition {
            let downward = phase.kind == 0 || phase.kind == 2;
            let end = match phase.kind {
                0 | 3 => crouch,
                1 => standing,
                _ => prone,
            };
            if (downward && target > end) || (!downward && target < end) {
                // The prone curves are asymmetric. Fade out their height
                // difference over the remaining time when reversing.
                let remaining = phase.percent(tuning);
                phase.kind ^= 1;
                phase.elapsed = tuning.seconds[phase.kind] * (100. - remaining) * 0.01;
                phase.offset_per_percent =
                    (eye - height(phase.kind, 100. - remaining)) / remaining.max(1.);
            }
            phase.elapsed += dt;
            let percent = phase.percent(tuning);
            self.transition = (percent < 100.).then_some(phase);
            return height(phase.kind, percent) + phase.offset_per_percent * (100. - percent);
        }
        if eye == target {
            return eye;
        }
        let kind = if target < eye {
            if eye > crouch { 0 } else { 2 }
        } else if eye < crouch {
            3
        } else {
            1
        };
        self.transition = Some(EyeTransition {
            kind,
            elapsed: 0.,
            offset_per_percent: 0.,
        });
        eye
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stance {
    #[default]
    Standing,
    Crouched,
    Prone,
}

impl Stance {
    pub(crate) fn height(self, eye: f32, tuning: &Tuning) -> f32 {
        match self {
            Self::Standing if eye >= tuning.crouch_eye => tuning.standing_height,
            Self::Prone if eye <= tuning.crouch_eye => tuning.mobility.prone_height,
            _ => tuning.crouch_height,
        }
    }

    pub(crate) fn toggle_prone(self) -> Self {
        if self == Self::Prone {
            Self::Standing
        } else {
            Self::Prone
        }
    }
}

impl Mobility {
    pub(crate) fn apply_stance(
        &mut self,
        player: &mut Player,
        requested: Stance,
        desired_height: f32,
        downed_eye: Option<f32>,
        dt: f32,
        tuning: &Tuning,
    ) {
        let m = &tuning.mobility;
        let blocked = desired_height != player.height;
        if !blocked {
            self.stance = requested;
        }
        player.crouched = player.height < tuning.standing_height || downed_eye.is_some();
        player.prone = player.height == m.prone_height && downed_eye.is_none();
        let target = match (downed_eye, blocked, self.stance) {
            (Some(eye), _, _) => eye,
            (_, true, _) if player.prone => m.prone_eye,
            (_, true, _) | (_, _, Stance::Crouched) => tuning.crouch_eye,
            (_, _, Stance::Prone) => m.prone_eye,
            (_, _, Stance::Standing) => tuning.eye_height,
        };
        player.eye_height = self.stance_eye.update(
            player.eye_height,
            target,
            tuning.eye_height,
            tuning.crouch_eye,
            m.prone_eye,
            dt,
            &m.stance,
        );
    }

    pub(crate) fn speed(
        &self,
        player: &Player,
        sprint: &SprintState,
        scale: f32,
        tuning: &Tuning,
    ) -> f32 {
        let m = &tuning.mobility;
        if let Some(fraction) = self.stance_eye.speed_scale(
            m.prone_speed / tuning.walk_speed,
            tuning.crouch_speed / tuning.walk_speed,
            &m.stance,
        ) {
            tuning.walk_speed * fraction
        } else if player.prone {
            m.prone_speed
        } else if player.crouched {
            tuning.crouch_speed
        } else if sprint.sprinting {
            tuning.sprint_speed * scale
        } else {
            tuning.walk_speed * scale
        }
    }
}

#[cfg(test)]
#[test]
fn camera_curves_allow_overshoot_but_require_ordered_times() {
    let mut stance = StanceTuning::default();
    assert!(stance.validate().is_ok());
    assert!(stance.sample(3, 5.) < 0.);
    for invalid in [vec![], vec![[0., 1.], [0., 0.]], vec![[20., 0.], [10., 1.]]] {
        stance.curves[0] = invalid;
        assert!(stance.validate().is_err());
    }
}

#[test]
fn reversing_prone_or_reviving_continues_from_the_current_eye_height() {
    let game = &crate::test_support::GAME;
    let tuning = &game.tuning;
    let curve = &tuning.mobility.stance;
    let crouch = tuning.crouch_eye;
    let prone = tuning.mobility.prone_eye;
    let dt = 1. / 60.;
    let step = |state: &mut StanceEye, eye, target| {
        state.update(eye, target, tuning.eye_height, crouch, prone, dt, curve)
    };
    for (from, to, kind) in [(crouch, prone, 2), (prone, crouch, 3)] {
        let mut state = StanceEye::default();
        let mut eye = step(&mut state, from, to);
        for tick in 0..(curve.seconds[kind] / dt).round() as usize {
            let mut reverse = StanceEye {
                transition: state.transition,
            };
            let next = step(&mut reverse, eye, from);
            assert!(
                (next - eye).abs() <= curve.other_speed * dt,
                "{eye} -> {next}"
            );
            eye = step(&mut state, eye, to);
            if kind == 3 && tick == 0 {
                assert!(eye < prone, "the authored rise starts with a dip");
            }
        }
        assert_eq!(eye, to);
        assert!(state.transition.is_none());
    }
    let downed = game.solo_revive.downed_eye;
    for (stand_ticks, target) in [(0, crouch), (0, prone), (1, prone), (0, tuning.eye_height)] {
        let mut state = StanceEye::default();
        let mut eye = downed;
        for tick in 0..60 {
            let goal = if tick < stand_ticks {
                tuning.eye_height
            } else {
                target
            };
            let next = step(&mut state, eye, goal);
            assert!(
                (next - eye).abs() <= curve.other_speed * dt + f32::EPSILON,
                "{eye} -> {next}"
            );
            assert!((eye.min(goal)..=eye.max(goal)).contains(&next));
            eye = next;
        }
        assert_eq!(eye, target);
    }
}
