#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GoalWeight {
    pub weight: f32,
    pub target: f32,
    remaining: f32,
}

impl GoalWeight {
    pub fn set(&mut self, target: f32, seconds: f32) {
        if seconds == 0. {
            self.weight = target;
            self.remaining = 0.;
        } else {
            if self.weight == 0. {
                self.weight = target * 0.001;
            }
            let difference = self.weight - target;
            self.remaining = if difference == 0. || (self.target - target) * difference > 0. {
                seconds
            } else {
                self.remaining.min(seconds)
            };
            if target != 0. {
                let distance = if target < self.weight {
                    difference / self.weight
                } else {
                    -difference / target
                };
                self.remaining = self.remaining.max(distance * seconds);
            }
        }
        self.target = target;
    }

    pub fn advance(&mut self, dt: f32) -> f32 {
        if self.remaining <= dt {
            self.weight = self.target;
            self.remaining = 0.;
        } else {
            self.weight += (self.target - self.weight) * dt / self.remaining;
            self.remaining -= dt;
            if self.weight < 1.0000001e-6 {
                self.weight = self.target * 0.001;
            }
        }
        self.weight
    }
}

/// Aim-up and aim-down are separately authored tracks. Seek both at the
/// current weapon position and crossfade direction changes, even mid-raise.
#[derive(Clone, Default)]
pub(crate) struct AimBlend {
    requested: Option<bool>,
    weights: [GoalWeight; 2],
}

impl AimBlend {
    pub fn sample(&mut self, requested: bool, position: f32, dt: f32) -> [(f32, f32); 2] {
        if self.requested != Some(requested) {
            for (index, weight) in self.weights.iter_mut().enumerate() {
                weight.set(if requested == (index == 0) { 1. } else { 0. }, 0.1);
            }
            self.requested = Some(requested);
        }
        [
            (self.weights[0].advance(dt), position),
            (self.weights[1].advance(dt), 1. - position),
        ]
    }
}

#[test]
fn reversing_aim_crossfades_opposing_clips_at_the_same_weapon_position() {
    let mut blend = AimBlend::default();
    assert_eq!(blend.sample(true, 0.75, 0.1), [(1., 0.75), (0., 0.25)]);
    let [(up, up_at), (down, down_at)] = blend.sample(false, 0.625, 0.05);
    assert_eq!((up_at, down_at), (0.625, 0.375));
    assert!((up - 0.5).abs() < 0.001 && (down - 0.5).abs() < 0.001);
    assert_eq!(
        blend.sample(true, 0.625, 0.),
        [(up, up_at), (down, down_at)]
    );
    assert_eq!(blend.sample(true, 1., 0.1), [(1., 1.), (0., 0.)]);
    assert_eq!(blend.sample(false, 0., 0.1), [(0., 0.), (1., 1.)]);
}

#[derive(Clone, Copy)]
pub(crate) struct ClipBlend {
    pub incoming: f32,
    pub outgoing: f32,
}
impl ClipBlend {
    pub const CUT: Self = Self::crossfade(0.);
    pub const fn crossfade(seconds: f32) -> Self {
        Self {
            incoming: seconds,
            outgoing: seconds,
        }
    }
}
