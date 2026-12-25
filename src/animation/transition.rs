/// T6 XAnim goal weights (native 00789880 / 0078a880).
/// The curve is linear in remaining time; a reversal preserves the current weight.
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

/// Incoming SetAnim goal time and outgoing ClearAnim goal time are independent.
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
