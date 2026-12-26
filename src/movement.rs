use bevy::prelude::*;
mod feedback;
pub mod physics;
pub mod platforms;
// Rounding over eight seconds of 60 Hz steps stays below 0.1 ms.
const SPRINT_EPSILON: f32 = 0.0001;

#[test]
fn sprint_ends_on_budget_and_respects_the_strict_restart_minimum() {
    let step = |state: &mut SprintState, requested| {
        state.update(
            1. / 60.,
            requested,
            true,
            false,
            state.capacity,
            1.,
            1.,
            0.,
            true,
        );
    };
    for seconds in [4, 8] {
        let mut sprint = SprintState::new(seconds as f32);
        for _ in 0..seconds * 60 {
            step(&mut sprint, true);
            assert!(sprint.sprinting);
        }
        assert!(sprint.exhausted);
        assert_eq!(sprint.remaining, 0.);
        step(&mut sprint, true);
        assert!(!sprint.sprinting);
    }
    let mut sprint = SprintState::new(4.);
    for _ in 0..181 {
        step(&mut sprint, true);
    }
    step(&mut sprint, false);
    assert!((sprint.remaining - 1.).abs() < SPRINT_EPSILON);
    step(&mut sprint, true);
    assert!(!sprint.sprinting);
    step(&mut sprint, true);
    assert!(sprint.sprinting);
}

#[derive(Component, Default)]
pub struct SprintState {
    pub remaining: f32,
    pub capacity: f32,
    pub sprinting: bool,
    pub exhausted: bool,
    active_seconds: f32,
    recovery_age: f32,
    restart_blocked: bool,
}
impl SprintState {
    pub fn continuous_seconds(&self) -> f32 {
        self.active_seconds
    }

    pub(crate) fn on_takeoff(&mut self) {
        self.restart_blocked = false;
    }

    pub fn new(capacity: f32) -> Self {
        Self {
            remaining: capacity,
            capacity,
            ..default()
        }
    }
    pub fn update(
        &mut self,
        dt: f32,
        requested: bool,
        eligible: bool,
        jump_command: bool,
        capacity: f32,
        minimum: f32,
        recovery_rate: f32,
        recovery_delay: f32,
        latch_interruptions: bool,
    ) {
        if self.capacity != capacity {
            self.remaining = (self.remaining + capacity - self.capacity).min(capacity);
            self.capacity = capacity;
            self.exhausted |= self.remaining == 0.;
        }
        if !requested {
            self.exhausted = false;
            self.restart_blocked = false;
        }
        let was_sprinting = self.sprinting;
        self.sprinting = requested
            && eligible
            && !jump_command
            && !self.exhausted
            && !self.restart_blocked
            && self.remaining
                > if was_sprinting {
                    0.
                } else {
                    minimum + SPRINT_EPSILON
                };
        if self.sprinting {
            self.remaining -= dt;
            if self.remaining < SPRINT_EPSILON {
                self.remaining = 0.;
            }
            self.active_seconds += dt;
            self.recovery_age = 0.;
            self.exhausted |= self.remaining == 0.;
        } else {
            if was_sprinting {
                self.restart_blocked = requested && latch_interruptions;
                if jump_command && !self.exhausted {
                    // Negative sprint time represents outstanding recovery debt.
                    self.remaining -= 1.6;
                }
                self.active_seconds = 0.;
            }
            let before = self.recovery_age;
            self.recovery_age += dt;
            let eligible_dt =
                (self.recovery_age - recovery_delay).max(0.) - (before - recovery_delay).max(0.);
            self.remaining = (self.remaining + eligible_dt * recovery_rate).min(capacity);
        }
    }
}

#[test]
fn only_a_successful_jump_rearms_a_held_sprint_without_refunding_its_cost() {
    for launched in [false, true] {
        let mut sprint = SprintState::new(4.);
        let step = |state: &mut SprintState, jump| {
            state.update(1. / 60., true, true, jump, 4., 1., 1., 0., true);
        };
        step(&mut sprint, false);
        assert!(sprint.sprinting);
        step(&mut sprint, true);
        assert!(!sprint.sprinting);
        let remaining = sprint.remaining;
        assert!((remaining - 2.4).abs() < 1e-5);
        if launched {
            sprint.on_takeoff();
        }
        assert_eq!(sprint.remaining, remaining);
        step(&mut sprint, true);
        assert!(!sprint.sprinting);
        step(&mut sprint, false);
        assert_eq!(sprint.sprinting, launched);
    }
}

#[derive(Clone, serde::Deserialize)]
#[serde(default)]
pub struct MobilityTuning {
    pub prone_height: f32,
    pub prone_eye: f32,
    pub prone_speed: f32,
    pub prone_step: f32,
    pub stance: StanceTuning,
    pub jump_recovery: f32,
    pub dive_jump_height: f32,
    pub dive_launch_multiplier: f32,
    pub dive_apex_seconds: f32,
    pub dive_recovery: f32,
    pub dive_startup: f32,
    pub dive_minimum_speed: f32,
    pub dive_exhaustion: f32,
    pub dive_slide: f32,
    pub dive_fall_minimum: f32,
    pub dive_fall_fatal: f32,
    pub fall_minimum: f32,
    pub fall_fatal: f32,
}
impl Default for MobilityTuning {
    fn default() -> Self {
        Self {
            prone_height: 0.75,
            prone_eye: 0.3048,
            prone_speed: 190. * 0.15 * 0.0254,
            prone_step: 10. * 0.0254,
            stance: StanceTuning::default(),
            jump_recovery: 0.5,
            dive_jump_height: 39. * 0.0254,
            dive_launch_multiplier: 2.,
            dive_apex_seconds: 0.4,
            dive_recovery: 0.1,
            dive_startup: 0.25,
            dive_minimum_speed: 3.16 * 0.0254,
            dive_exhaustion: 1.5,
            dive_slide: 0.3,
            dive_fall_minimum: 65. * 0.0254,
            dive_fall_fatal: 200. * 0.0254,
            fall_minimum: 3.2512,
            fall_fatal: 7.62,
        }
    }
}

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
        let canonical = target == standing || target == crouch || target == prone;
        if !canonical {
            self.transition = None;
            return eye + (target - eye).clamp(-tuning.other_speed * dt, tuning.other_speed * dt);
        }
        if let Some(mut phase) = self.transition {
            let downward = phase.kind == 0 || phase.kind == 2;
            let end = match phase.kind {
                0 | 3 => crouch,
                1 => standing,
                _ => prone,
            };
            if (downward && target > end) || (!downward && target < end) {
                let percent = (phase.elapsed / tuning.seconds[phase.kind] * 100. + 0.0001)
                    .trunc()
                    .clamp(0., 100.);
                phase.kind ^= 1;
                phase.elapsed = tuning.seconds[phase.kind] * (100. - percent) * 0.01;
            }
            phase.elapsed += dt;
            let percent = (phase.elapsed / tuning.seconds[phase.kind] * 100. + 0.0001)
                .trunc()
                .clamp(0., 100.);
            let factor = tuning.sample(phase.kind, percent);
            let value = if phase.kind < 2 {
                crouch + (standing - crouch) * factor
            } else {
                prone + (crouch - prone) * factor
            };
            self.transition = (percent < 100.).then_some(phase);
            return value;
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
        self.transition = Some(EyeTransition { kind, elapsed: 0. });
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
#[derive(Clone, Copy)]
pub struct Dive {
    pub launch_height: f32,
    pub elapsed: f32,
    pub slide_remaining: Option<f32>,
}
#[derive(Component, Default)]
pub struct Mobility {
    pub stance: Stance,
    pub dive: Option<Dive>,
    pub recovery: f32,
    pub since_dive: Option<f32>,
    pub jump_recovery: f32,
    pub landing_recovery: f32,
    pub airborne: bool,
    pub peak: f32,
    pub fall_speed: f32,
    pub fall_origin: f32,
    pub fall_velocity: f32,
    pub(crate) step_adjustment: f32,
    pub stance_eye: StanceEye,
}
impl Mobility {
    pub fn busy(&self) -> bool {
        self.dive.is_some() || self.recovery > 0.
    }
}
#[cfg(feature = "dev-tools")]
#[derive(Message)]
pub(crate) struct Jump {
    pub owner: Entity,
    pub position: Vec3,
    pub velocity: Vec3,
}
#[derive(Message, Clone)]
pub struct Landing {
    pub owner: Entity,
    pub position: Vec3,
    pub height: f32,
    pub impact_height: f32,
    pub speed: f32,
    pub diving: bool,
    pub damage_percent: u32,
}
pub use feedback::MotionFeedback;
