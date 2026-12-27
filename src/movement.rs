//! Sprint and movement state for the fixed gameplay step.

// Rounding over eight seconds of 60 Hz steps stays below 0.1 ms.
const SPRINT_EPSILON: f32 = 0.0001;
use bevy::prelude::*;
mod feedback;
pub mod physics;
pub mod platforms;
pub use feedback::MotionFeedback;

#[derive(Default, Component)]
pub struct SprintState {
    pub remaining: f32,
    pub capacity: f32,
    pub sprinting: bool,
    pub exhausted: bool,
    elapsed: f32,
    rest: f32,
    blocked: bool,
}

impl SprintState {
    pub fn continuous_seconds(&self) -> f32 {
        self.elapsed
    }
    pub(crate) fn on_takeoff(&mut self) {
        self.blocked = false
    }
    pub fn new(capacity: f32) -> Self {
        Self {
            capacity,
            remaining: capacity,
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
        if capacity != self.capacity {
            self.remaining = capacity.min(self.remaining + capacity - self.capacity);
            self.exhausted |= self.remaining == 0.;
            self.capacity = capacity;
        }
        if !requested {
            self.blocked = false;
            self.exhausted = false
        }
        let running = self.sprinting;
        let threshold = if running {
            0.
        } else {
            minimum + SPRINT_EPSILON
        };
        self.sprinting = requested
            && eligible
            && !(self.blocked || self.exhausted || jump_command)
            && self.remaining > threshold;
        if self.sprinting {
            self.rest = 0.;
            self.elapsed += dt;
            self.remaining -= dt;
            if self.remaining < SPRINT_EPSILON {
                self.remaining = 0.;
                self.exhausted = true
            }
            return;
        }
        if running {
            self.elapsed = 0.;
            self.blocked = latch_interruptions && requested;
            // A jump can leave a negative balance that must recover before sprinting.
            if jump_command && !self.exhausted {
                self.remaining -= 1.6
            }
        }
        let active = |t: f32| (t - recovery_delay).max(0.);
        let recovery = active(self.rest + dt) - active(self.rest);
        self.rest += dt;
        self.remaining = capacity.min(self.remaining + recovery * recovery_rate)
    }
}
const INCH: f32 = 0.0254;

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
            prone_speed: 190. * 0.15 * INCH,
            prone_step: 10. * INCH,
            jump_recovery: 0.5,
            dive_jump_height: 39. * INCH,
            dive_launch_multiplier: 2.,
            dive_apex_seconds: 0.4,
            dive_recovery: 0.1,
            dive_startup: 0.25,
            dive_minimum_speed: 3.16 * INCH,
            dive_exhaustion: 1.5,
            dive_slide: 0.3,
            dive_fall_minimum: 65. * INCH,
            dive_fall_fatal: 200. * INCH,
            fall_minimum: 3.2512,
            fall_fatal: 7.62,
            stance: default(),
        }
    }
}

#[derive(serde::Deserialize, Clone)]
pub struct StanceTuning {
    pub seconds: [f32; 4],
    pub curves: [Vec<[f32; 2]>; 4],
    pub other_speed: f32,
}

impl Default for StanceTuning {
    fn default() -> Self {
        let down = vec![
            [0., 1.],
            [1., 0.975],
            [4., 0.925],
            [30., 0.8],
            [80., 0.2],
            [90., 0.075],
            [95., 0.025],
            [100., 0.],
        ];
        let up = vec![
            [0., 0.],
            [5., 0.025],
            [10., 0.075],
            [20., 0.2],
            [70., 0.8],
            [96., 0.925],
            [99., 0.975],
            [100., 1.],
        ];
        let lower = vec![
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
        ];
        let raise = vec![
            [0., 0.],
            [5., -0.034],
            [30., 0.345],
            [50., 0.483],
            [67., 0.69],
            [83., 0.79],
            [100., 1.],
        ];
        Self {
            other_speed: 180. * INCH,
            curves: [down, up, lower, raise],
            seconds: [0.2, 0.2, 0.6, 0.4],
        }
    }
}

#[derive(Default)]
pub struct StanceEye(Option<(usize, f32)>);

impl StanceEye {
    pub fn speed_scale(&self, prone: f32, crouch: f32, tuning: &StanceTuning) -> Option<f32> {
        let (i, t) = self.0?;
        let (a, b) = match i {
            2 => (crouch, prone),
            3 => (prone, crouch),
            _ => return None,
        };
        Some(a + (b - a) * (t / tuning.seconds[i]).clamp(0., 1.))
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
        if ![standing, crouch, prone].contains(&target) {
            self.0 = None;
            let cap = tuning.other_speed * dt;
            return eye + (target - eye).clamp(-cap, cap);
        }
        let Some((mut i, mut t)) = self.0 else {
            if eye != target {
                let k = match (target < eye, eye > crouch, eye < crouch) {
                    (true, true, _) => 0,
                    (true, _, _) => 2,
                    (_, _, true) => 3,
                    _ => 1,
                };
                self.0 = Some((k, 0.))
            }
            return eye;
        };
        let pc = |k: usize, time: f32| {
            (100. * (time / tuning.seconds[k]) + 0.0001)
                .trunc()
                .clamp(0., 100.)
        };
        let end = [crouch, standing, prone, crouch][i];
        if target != end && (target > end) == (i % 2 == 0) {
            let left = 100. - pc(i, t);
            i ^= 1;
            t = tuning.seconds[i] * left * 0.01;
        }
        t += dt;
        let x = pc(i, t);
        self.0 = (x < 100.).then_some((i, t));
        let curve = &tuning.curves[i];
        let mut factor = curve.last().unwrap()[1];
        for pair in curve.windows(2) {
            let [a, b] = pair[0];
            let [c, d] = pair[1];
            if x <= c {
                factor = b + (d - b) * (x - a) / (c - a);
                break;
            }
        }
        let (low, high) = if i >= 2 {
            (prone, crouch)
        } else {
            (crouch, standing)
        };
        low + (high - low) * factor
    }
}

#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Stance {
    #[default]
    Standing,
    Crouched,
    Prone,
}

#[derive(Copy, Clone)]
pub struct Dive {
    pub launch_height: f32,
    pub elapsed: f32,
    pub slide_remaining: Option<f32>,
}

#[derive(Default, Component)]
pub struct Mobility {
    pub stance: Stance,
    pub stance_eye: StanceEye,
    pub dive: Option<Dive>,
    pub since_dive: Option<f32>,
    pub recovery: f32,
    pub jump_recovery: f32,
    pub landing_recovery: f32,
    pub airborne: bool,
    pub peak: f32,
    pub fall_speed: f32,
    pub fall_origin: f32,
    pub fall_velocity: f32,
    pub(crate) step_adjustment: f32,
}

impl Mobility {
    pub fn busy(&self) -> bool {
        self.recovery > 0. || self.dive.is_some()
    }
}
#[cfg(feature = "dev-tools")]
#[derive(Message)]
pub(crate) struct Jump {
    pub owner: Entity,
    pub position: Vec3,
    pub velocity: Vec3,
}

#[derive(Clone, Message)]
pub struct Landing {
    pub owner: Entity,
    pub position: Vec3,
    pub height: f32,
    pub impact_height: f32,
    pub speed: f32,
    pub diving: bool,
    pub damage_percent: u32,
}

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
