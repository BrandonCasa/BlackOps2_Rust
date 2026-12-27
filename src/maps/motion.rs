// The engine keeps mover phases in whole milliseconds. Waiting in a level
// script uses the 20 Hz server clock even with a faster physics update.
pub(super) fn wait(seconds: f32) -> f32 {
    if seconds <= 0.0 {
        return 0.0;
    }
    (seconds * 20.0).round().max(1.0) / 20.0
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Motion {
    time: f32,
    acceleration: f32,
    deceleration: f32,
}

impl Motion {
    pub(super) fn new(time: f32, acceleration: f32, deceleration: f32) -> Self {
        assert!(
            acceleration >= 0.
                && deceleration >= 0.
                && acceleration + deceleration <= time * 1.0000005
        );
        let truncate = |s: f32| (s * 1000.).trunc() / 1000.;
        Self {
            time: truncate(time.max(0.001)),
            acceleration: truncate(acceleration),
            deceleration: truncate(deceleration),
        }
    }

    pub(super) fn linear(time: f32) -> Self {
        Self::new(time, 0., 0.)
    }

    pub(crate) fn door(seconds: f32, slides: bool) -> Self {
        let ramp = if seconds >= 0.5 && slides {
            seconds * 0.25
        } else {
            0.
        };
        Self::new(seconds, ramp, ramp)
    }

    pub(crate) fn sample(self, elapsed: f32) -> f32 {
        if elapsed <= 0. {
            return 0.;
        }
        if elapsed >= self.time {
            return 1.;
        }
        let speed = 2. / (2. * self.time - self.acceleration - self.deceleration);
        if elapsed < self.acceleration {
            0.5 * speed * elapsed * elapsed / self.acceleration
        } else if elapsed > self.time - self.deceleration {
            let remaining = self.time - elapsed;
            1. - 0.5 * speed * remaining * remaining / self.deceleration
        } else {
            speed * (elapsed - 0.5 * self.acceleration)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_mover_and_script_clocks() {
        assert_eq!(wait(0.), 0.);
        assert_eq!(wait(0.001), 0.05);
        assert_eq!(wait(0.075), 0.1);
        assert_eq!(Motion::linear(0.).sample(0.001), 1.);
        let trajectory = Motion::new(2.0005, 0.5, 0.5);
        for (t, x) in [
            (0., 0.),
            (0.25, 1. / 24.),
            (0.5, 1. / 6.),
            (1., 0.5),
            (1.75, 23. / 24.),
            (2., 1.),
        ] {
            assert!((trajectory.sample(t) - x).abs() < 0.00001)
        }
    }
}
