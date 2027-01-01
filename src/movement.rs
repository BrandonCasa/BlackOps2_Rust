use crate::{assets::Tuning, player::Player};
use bevy::prelude::*;
mod stance;
pub use stance::{Stance, StanceEye, StanceTuning};
mod feedback;
mod mantle;
pub(crate) use mantle::Mantle;
pub mod physics;
pub mod platforms;
// Rounding over eight seconds of 60 Hz steps stays below 0.1 ms.
const TIMER_EPSILON: f32 = 0.0001;

fn tick_down(seconds: &mut f32, dt: f32) {
    *seconds -= dt;
    if *seconds < TIMER_EPSILON {
        *seconds = 0.;
    }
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
    assert!((sprint.remaining - 1.).abs() < TIMER_EPSILON);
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

    pub(crate) fn on_sprint_press(&mut self) {
        // A release and repress between ticks has no empty command.
        self.exhausted = false;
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
                    minimum + TIMER_EPSILON
                };
        if self.sprinting {
            tick_down(&mut self.remaining, dt);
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

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Dive {
    pub launch_height: f32,
    pub elapsed: f32,
    pub slide_remaining: Option<f32>,
}
impl Dive {
    pub(crate) fn valid(self) -> bool {
        self.launch_height.is_finite()
            && self.elapsed.is_finite()
            && self.elapsed >= 0.
            && self
                .slide_remaining
                .is_none_or(|t| t.is_finite() && t >= 0.)
    }
}
#[derive(Component, Default)]
pub struct Mobility {
    pub stance: Stance,
    pub dive: Option<Dive>,
    pub(crate) mantle: Option<Mantle>,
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
    pub(crate) fn recover(&mut self, dt: f32, velocity: &mut Vec3, tuning: &MobilityTuning) {
        tick_down(&mut self.recovery, dt);
        tick_down(&mut self.jump_recovery, dt);
        tick_down(&mut self.landing_recovery, dt);
        if let Some(age) = &mut self.since_dive {
            *age += dt;
        }
        let Some(dive) = &mut self.dive else { return };
        dive.elapsed += dt;
        let Some(remaining) = &mut dive.slide_remaining else {
            return;
        };
        tick_down(remaining, dt);
        if *remaining == 0. || velocity.length_squared() < tuning.dive_minimum_speed.powi(2) {
            self.dive = None;
            self.recovery = tuning.dive_recovery;
            self.since_dive = Some(0.);
            *velocity = Vec3::ZERO;
        }
    }

    pub(crate) fn can_dive(
        &self,
        player: &Player,
        sprint: &SprintState,
        m: &MobilityTuning,
    ) -> bool {
        sprint.sprinting
            && player.grounded
            && self.stance == Stance::Standing
            && sprint.continuous_seconds() > m.dive_startup
            && player.velocity.xz().length_squared() > m.dive_minimum_speed.powi(2)
            && self.since_dive.is_none_or(|age| age > m.dive_exhaustion)
    }

    pub(crate) fn launch_dive(&mut self, height: f32) {
        self.dive = Some(Dive {
            launch_height: height,
            elapsed: 0.,
            slide_remaining: None,
        });
        self.airborne = true;
        self.peak = height;
        self.fall_speed = 0.;
    }

    // The map and game mode decide damage before applying the landing slowdown.
    pub(crate) fn land(
        &mut self,
        owner: Entity,
        position: Vec3,
        velocity: &mut Vec3,
        tuning: &Tuning,
        slick: bool,
        damage: impl FnOnce(f32, bool) -> u32,
    ) -> Landing {
        let height = (self.peak - position.y).max(0.);
        let impact_height = (self.fall_velocity.powi(2) / (2. * tuning.gravity) + self.fall_origin
            - position.y)
            .max(0.);
        let diving = self.dive.is_some();
        let damage_percent = damage(impact_height, diving);
        let (scale, recovery) = physics::landing_response(impact_height, damage_percent, slick);
        *velocity *= scale;
        self.landing_recovery = recovery;
        self.airborne = false;
        if let Some(dive) = &mut self.dive {
            dive.slide_remaining = Some(tuning.mobility.dive_slide);
        }
        Landing {
            owner,
            position,
            height,
            impact_height,
            speed: self.fall_speed,
            diving,
            damage_percent,
        }
    }

    pub fn busy(&self) -> bool {
        self.dive.is_some() || self.mantle.is_some() || self.recovery > 0.
    }
}

#[test]
fn recovery_ends_on_the_first_tick_that_covers_its_duration() {
    let tuning = MobilityTuning::default();
    let mut velocity = Vec3::X;
    let mut motion = Mobility {
        recovery: tuning.dive_recovery,
        jump_recovery: tuning.jump_recovery,
        landing_recovery: physics::landing_response(6., 50, false).1,
        ..default()
    };
    for tick in 1..=120 {
        motion.recover(1. / 60., &mut velocity, &tuning);
        assert_eq!(motion.busy(), tick < 6);
        assert_eq!(motion.jump_recovery > 0., tick < 30);
        assert_eq!(motion.landing_recovery > 0., tick < 120);
    }
    motion.landing_recovery = physics::landing_response(4., 1, false).1;
    for tick in 1..=33 {
        motion.recover(1. / 60., &mut velocity, &tuning);
        assert_eq!(motion.landing_recovery > 0., tick < 33);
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
