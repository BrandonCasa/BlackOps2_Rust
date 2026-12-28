use super::InputBuffer;

#[test]
fn held_and_released_controls_occupy_distinct_simulation_ticks() {
    let mut buffer = InputBuffer::default();
    buffer.push(true);
    buffer.push(false);
    assert_eq!(buffer.sample(1. / 60.), Some(true));
    assert_eq!(buffer.sample(1. / 60.), Some(false));
    assert_eq!(buffer.sample(1. / 60.), None);
    assert!(!buffer.stale());
}

#[test]
fn delayed_burst_keeps_only_the_four_most_recent_controls() {
    let mut buffer = InputBuffer::default();
    for n in 0..20 {
        buffer.push(n);
    }
    let pending: Vec<_> = std::iter::from_fn(|| buffer.sample(1. / 60.)).collect();
    assert_eq!(pending, [16, 17, 18, 19]);
}

#[test]
fn timeout_uses_simulation_time_and_recovers_with_the_next_control() {
    let mut buffer = InputBuffer::default();
    buffer.push(1);
    assert_eq!(buffer.sample(1. / 60.), Some(1));
    for _ in 0..20 {
        assert_eq!(buffer.sample(0.), None);
    }
    assert_eq!(buffer.sample(0.25), None);
    assert!(!buffer.stale());
    assert_eq!(buffer.sample(0.01), None);
    assert!(buffer.stale());
    buffer.push(2);
    assert_eq!(buffer.sample(1. / 60.), Some(2));
    assert!(!buffer.stale());
}
