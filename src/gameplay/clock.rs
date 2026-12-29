//! Fixed-step timers for periodic movement and recovery effects.
use serde::{Deserialize, Deserializer, de::Error};

const EPSILON: f32 = 1e-6;

pub(crate) fn interval<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(deserializer)?;
    if value.is_finite() && value > EPSILON {
        Ok(value)
    } else {
        Err(D::Error::custom("interval must exceed the clock tolerance"))
    }
}

// Keep the fractional step. Callers can apply many identical updates at
// once after a hitch, without subtracting a tiny float in an unbounded loop.
pub(crate) fn advance(elapsed: &mut f32, delta: f32, interval: f32) -> u32 {
    *elapsed += delta;
    let count = ((*elapsed + EPSILON) / interval) as u32;
    *elapsed = (*elapsed - count as f32 * interval).max(0.);
    count
}

#[test]
fn repeated_ticks_and_a_single_hitch_retain_the_same_partial_step() {
    for hz in [30, 60, 120] {
        let mut elapsed = 0.;
        let count: u32 = (0..hz)
            .map(|_| advance(&mut elapsed, 1. / hz as f32, 0.05))
            .sum();
        assert_eq!(count, 20);
        assert!(elapsed < EPSILON);
    }
    let mut elapsed = 0.02;
    assert_eq!(advance(&mut elapsed, 0.17, 0.05), 3);
    assert!((elapsed - 0.04).abs() < EPSILON);
    assert_eq!(advance(&mut elapsed, 0.01, 0.05), 1);
}

#[test]
fn malformed_periods_fail_at_load_time() {
    use serde::de::value::{Error, F32Deserializer};
    for value in [f32::NEG_INFINITY, -1., 0., EPSILON, f32::INFINITY, f32::NAN] {
        assert!(interval(F32Deserializer::<Error>::new(value)).is_err());
    }
    let period = interval(F32Deserializer::<Error>::new(0.05)).unwrap();
    assert_eq!(period, 0.05);
}
