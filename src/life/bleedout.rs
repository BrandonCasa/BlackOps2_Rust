use super::{Component, DownedExpiry, Entity, ExpiryOutcome, LifeStateError, Vitality};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BleedoutClockError {
    ZeroCountdown,
    UnsupportedFractionalCountdown,
    ZeroPollInterval,
    Lifecycle(LifeStateError),
}
use BleedoutClockError::*;

impl std::error::Error for BleedoutClockError {}

impl std::fmt::Display for BleedoutClockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BleedoutTiming {
    countdown: Duration,
    poll: Duration,
}

impl BleedoutTiming {
    pub fn new(countdown: Duration, poll: Duration) -> Result<Self, BleedoutClockError> {
        match (countdown, countdown.subsec_nanos(), poll) {
            (Duration::ZERO, ..) => Err(ZeroCountdown),
            (_, 1.., _) => Err(UnsupportedFractionalCountdown),
            (_, _, Duration::ZERO) => Err(ZeroPollInterval),
            _ => Ok(Self { countdown, poll }),
        }
    }
    pub fn countdown(self) -> Duration {
        self.countdown
    }
    pub fn poll_interval(self) -> Duration {
        self.poll
    }
}

#[derive(Clone, Component, Debug, Eq, PartialEq)]
pub struct BleedoutClock {
    event: DownedExpiry,
    timer: bevy::prelude::Timer,
    retry: Duration,
    done: bool,
}

impl BleedoutClock {
    pub fn new(
        target: Entity,
        vitality: Vitality,
        timing: BleedoutTiming,
    ) -> Result<Self, BleedoutClockError> {
        let event = vitality.downed_expiry(target).map_err(Lifecycle)?;
        vitality.can_expire().map_err(Lifecycle)?;
        Ok(Self {
            event,
            timer: bevy::prelude::Timer::new(timing.countdown, bevy::prelude::TimerMode::Once),
            retry: timing.poll,
            done: false,
        })
    }
    pub fn expiry(&self) -> DownedExpiry {
        self.event
    }
    pub fn is_retired(&self) -> bool {
        self.done
    }
    pub fn retire(&mut self) {
        self.done = true
    }
    pub fn tick(
        &mut self,
        target: Entity,
        vitality: Option<Vitality>,
        delta: Duration,
    ) -> Result<Option<DownedExpiry>, BleedoutClockError> {
        if self.event.target != target {
            return Err(Lifecycle(LifeStateError::WrongTarget));
        }
        if self.done {
            return Ok(None);
        }
        self.done = true;
        let v = vitality.ok_or(Lifecycle(LifeStateError::MissingTarget))?;
        if Some(self.event.episode) != v.downed_episode() {
            return Ok(None);
        }
        v.can_expire().map_err(Lifecycle)?;
        self.done = false;
        let elapsed = delta.min(self.timer.remaining());
        self.timer.tick(elapsed);
        Ok(self.timer.is_finished().then_some(self.event))
    }
    pub fn expire(&mut self, target: Entity, vitality: &mut Vitality) -> ExpiryOutcome {
        use ExpiryOutcome::*;
        if self.done || self.event.target != target || !self.timer.is_finished() {
            return Ignored;
        }
        let result = vitality
            .expire_downed(target, self.event)
            .unwrap_or(Ignored);
        if matches!(result, Deferred(_)) {
            self.timer = bevy::prelude::Timer::new(self.retry, bevy::prelude::TimerMode::Once)
        } else {
            self.done = true
        }
        result
    }
}

#[cfg(test)]
use super::PlayerLethalPolicy;

#[test]
fn only_a_due_bleedout_can_end_the_current_downed_episode() {
    use super::{ResolvedDamage, ReviveRestoration};
    let target = Entity::PLACEHOLDER;
    let mut health = Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloSelfRevive).unwrap();
    health.apply(ResolvedDamage::new(100).unwrap()).unwrap();
    let timing = BleedoutTiming::new(Duration::from_secs(10), Duration::from_millis(100)).unwrap();
    let mut clock = BleedoutClock::new(target, health, timing).unwrap();
    assert_eq!(clock.expire(target, &mut health), ExpiryOutcome::Ignored);
    assert_eq!(
        clock
            .tick(target, Some(health), timing.countdown())
            .unwrap(),
        Some(clock.expiry())
    );

    let mut retired = clock.clone();
    retired.retire();
    assert_eq!(retired.expire(target, &mut health), ExpiryOutcome::Ignored);
    let mut due_health = health;
    assert!(matches!(
        clock.clone().expire(target, &mut due_health),
        ExpiryOutcome::Terminated { .. }
    ));

    let token = health
        .begin_self_revive(target, clock.expiry().episode())
        .unwrap();
    health
        .complete_self_revive(target, token, ReviveRestoration::new(100, 100).unwrap())
        .unwrap();
    let revived = health;
    assert_eq!(clock.expire(target, &mut health), ExpiryOutcome::Ignored);
    assert!(clock.is_retired());
    assert_eq!(health, revived);
}
