#![forbid(unsafe_code)]

pub mod bleedout;
pub use bleedout::{BleedoutClock, BleedoutClockError, BleedoutTiming};
mod self_revive;
pub use self_revive::SelfReviveToken;

use std::num::NonZeroU32;

use bevy::prelude::*;

const MAX_POSITIVE_NATIVE_INTEGER: u32 = i32::MAX.unsigned_abs();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifeStateError {
    ZeroMaximum,
    InvalidCurrent,
    ZeroDamage,
    InvalidDownedHealth,
    HealthOutOfRange,
    DamageOutOfRange,
    UnsupportedPlayerPolicy,
    MissingTarget,
    NotHuman,
    NotStanding,
    NotDowned,
    StaleEpisode,
    StaleAttempt,
    WrongTarget,
    AttemptAlreadyActive,
    InvalidReviver,
    CounterExhausted,
}

impl std::fmt::Display for LifeStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for LifeStateError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedDamage(NonZeroU32);

impl ResolvedDamage {
    pub fn new(amount: u32) -> Result<Self, LifeStateError> {
        if amount > MAX_POSITIVE_NATIVE_INTEGER {
            return Err(LifeStateError::DamageOutOfRange);
        }
        NonZeroU32::new(amount)
            .map(Self)
            .ok_or(LifeStateError::ZeroDamage)
    }

    pub fn amount(self) -> u32 {
        self.0.get()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerLethalPolicy {
    DownWithEligibleTeammate,
    SoloOrLastEligiblePlayer,
    SoloSelfRevive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifeState {
    Standing,
    Downed,
    HumanTerminal,
    ActorAlive,
    ActorDead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DamageRoute {
    Human {
        policy: PlayerLethalPolicy,
        downed_health: NonZeroU32,
    },
    OrdinaryActor,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vitality {
    current: u32,
    maximum: NonZeroU32,
    state: LifeState,
    route: DamageRoute,
    episode: u64,
    attempt: u64,
    active_revive: Option<ReviveToken>,
    actor_subtraction: Option<ActorSubtraction>,
}

impl Vitality {
    fn initial(
        current: u32,
        maximum: u32,
        route: DamageRoute,
        state: LifeState,
    ) -> Result<Self, LifeStateError> {
        let health = ReviveRestoration::new(current, maximum)?;
        Ok(Self {
            current: health.current.get(),
            maximum: health.maximum,
            state,
            route,
            episode: 0,
            attempt: 0,
            active_revive: None,
            actor_subtraction: None,
        })
    }

    pub fn human(
        current: u32,
        maximum: u32,
        downed_health: u32,
        policy: PlayerLethalPolicy,
    ) -> Result<Self, LifeStateError> {
        let downed_health =
            NonZeroU32::new(downed_health).ok_or(LifeStateError::InvalidDownedHealth)?;
        if downed_health.get() > MAX_POSITIVE_NATIVE_INTEGER {
            return Err(LifeStateError::HealthOutOfRange);
        }
        if downed_health.get() > maximum {
            return Err(LifeStateError::InvalidDownedHealth);
        }
        Self::initial(
            current,
            maximum,
            DamageRoute::Human {
                policy,
                downed_health,
            },
            LifeState::Standing,
        )
    }

    pub fn ordinary_actor(current: u32, maximum: u32) -> Result<Self, LifeStateError> {
        Self::initial(
            current,
            maximum,
            DamageRoute::OrdinaryActor,
            LifeState::ActorAlive,
        )
    }

    pub fn current(self) -> Option<u32> {
        (self.state != LifeState::ActorDead).then_some(self.current)
    }

    pub fn actor_subtraction(self) -> Option<ActorSubtraction> {
        self.actor_subtraction
    }
    pub fn maximum(self) -> u32 {
        self.maximum.get()
    }
    pub fn set_human_maximum(&mut self, maximum: u32) -> Result<(), LifeStateError> {
        if !matches!(self.route, DamageRoute::Human { .. }) {
            return Err(LifeStateError::NotHuman);
        }
        let maximum = NonZeroU32::new(maximum).ok_or(LifeStateError::ZeroMaximum)?;
        if maximum.get() > MAX_POSITIVE_NATIVE_INTEGER {
            return Err(LifeStateError::HealthOutOfRange);
        }
        if let DamageRoute::Human { downed_health, .. } = self.route
            && maximum.get() < downed_health.get()
        {
            return Err(LifeStateError::InvalidDownedHealth);
        }
        self.maximum = maximum;
        self.current = self.current.min(maximum.get());
        Ok(())
    }
    pub fn state(self) -> LifeState {
        self.state
    }

    pub fn set_player_policy(&mut self, policy: PlayerLethalPolicy) {
        if let DamageRoute::Human { policy: stored, .. } = &mut self.route {
            *stored = policy;
        }
    }

    pub fn apply(&mut self, damage: ResolvedDamage) -> Result<DamageOutcome, LifeStateError> {
        if matches!(
            self.state,
            LifeState::Downed | LifeState::HumanTerminal | LifeState::ActorDead
        ) {
            return Ok(DamageOutcome::Ignored { state: self.state });
        }
        let before = self.current;
        let amount = damage.amount();
        match self.route {
            DamageRoute::OrdinaryActor => {
                // Both operands are positive native integers by construction.
                // Keep signed overkill for death and dismemberment.
                let subtraction = ActorSubtraction {
                    before,
                    amount,
                    after: before as i32 - amount as i32,
                };
                self.actor_subtraction = Some(subtraction);
                if amount >= before {
                    self.state = LifeState::ActorDead;
                    return Ok(DamageOutcome::ActorDied { subtraction });
                }
            }
            DamageRoute::Human {
                policy,
                downed_health,
            } if amount >= before => {
                if policy == PlayerLethalPolicy::SoloOrLastEligiblePlayer {
                    return self.kill_human();
                }
                self.episode = self
                    .episode
                    .checked_add(1)
                    .ok_or(LifeStateError::CounterExhausted)?;
                self.current = downed_health.get();
                self.state = LifeState::Downed;
                return Ok(DamageOutcome::Downed {
                    before,
                    after: self.current,
                    episode: DownedEpisode(self.episode),
                });
            }
            DamageRoute::Human { .. } => {}
        }
        self.current -= amount;
        Ok(DamageOutcome::Hurt {
            before,
            after: self.current,
        })
    }

    pub(crate) fn kill_human(&mut self) -> Result<DamageOutcome, LifeStateError> {
        if !matches!(self.route, DamageRoute::Human { .. }) {
            return Err(LifeStateError::NotHuman);
        }
        if self.state == LifeState::HumanTerminal {
            return Ok(DamageOutcome::Ignored { state: self.state });
        }
        let before = self.current;
        self.state = LifeState::HumanTerminal;
        self.active_revive = None;
        Ok(DamageOutcome::HumanDied { before })
    }

    pub fn regenerate(&mut self, amount: u32) -> Result<u32, LifeStateError> {
        if !matches!(self.route, DamageRoute::Human { .. }) {
            return Err(LifeStateError::NotHuman);
        }
        if self.state != LifeState::Standing {
            return Err(LifeStateError::NotStanding);
        }
        if amount > MAX_POSITIVE_NATIVE_INTEGER {
            return Err(LifeStateError::HealthOutOfRange);
        }
        let before = self.current;
        self.current = self.current.saturating_add(amount).min(self.maximum.get());
        Ok(self.current - before)
    }

    pub fn downed_episode(self) -> Option<DownedEpisode> {
        (self.state == LifeState::Downed).then_some(DownedEpisode(self.episode))
    }

    pub fn downed_expiry(self, target: Entity) -> Result<DownedExpiry, LifeStateError> {
        let episode = DownedEpisode(self.episode);
        self.check_episode(episode)?;
        Ok(DownedExpiry { target, episode })
    }

    pub fn expire_downed(
        &mut self,
        target: Entity,
        expiry: DownedExpiry,
    ) -> Result<ExpiryOutcome, LifeStateError> {
        if expiry.target != target {
            return Err(LifeStateError::WrongTarget);
        }
        if !matches!(self.route, DamageRoute::Human { .. }) {
            return Err(LifeStateError::NotHuman);
        }
        if self.episode != expiry.episode.0 {
            return Err(LifeStateError::StaleEpisode);
        }
        if self.state == LifeState::HumanTerminal {
            return Ok(ExpiryOutcome::Ignored);
        }
        if self.state != LifeState::Downed {
            return Err(LifeStateError::StaleEpisode);
        }
        if matches!(
            self.route,
            DamageRoute::Human {
                policy: PlayerLethalPolicy::SoloOrLastEligiblePlayer,
                ..
            }
        ) {
            return Err(LifeStateError::UnsupportedPlayerPolicy);
        }
        // Only another player's assistance can pause bleedout.
        if self.teammate_revive().is_some() {
            return Ok(ExpiryOutcome::Deferred(expiry));
        }
        self.state = LifeState::HumanTerminal;
        self.active_revive = None;
        Ok(ExpiryOutcome::Terminated {
            current: self.current,
            maximum: self.maximum.get(),
        })
    }

    fn check_episode(&self, episode: DownedEpisode) -> Result<(), LifeStateError> {
        if !matches!(self.route, DamageRoute::Human { .. }) {
            return Err(LifeStateError::NotHuman);
        }
        if self.state != LifeState::Downed {
            return Err(LifeStateError::NotDowned);
        }
        if self.episode != episode.0 {
            return Err(LifeStateError::StaleEpisode);
        }
        Ok(())
    }

    pub fn begin_revive(
        &mut self,
        target: Entity,
        reviver: Entity,
        episode: DownedEpisode,
    ) -> Result<ReviveToken, LifeStateError> {
        self.begin_attempt(target, Some(reviver), episode)
    }

    pub(crate) fn teammate_revive(&self) -> Option<ReviveToken> {
        self.active_revive.filter(|t| t.target != t.reviver)
    }

    fn begin_attempt(
        &mut self,
        target: Entity,
        helper: Option<Entity>,
        episode: DownedEpisode,
    ) -> Result<ReviveToken, LifeStateError> {
        self.check_episode(episode)?;
        let expected = match helper {
            Some(_) => PlayerLethalPolicy::DownWithEligibleTeammate,
            None => PlayerLethalPolicy::SoloSelfRevive,
        };
        if !matches!(self.route, DamageRoute::Human {policy,..} if policy == expected) {
            return Err(LifeStateError::UnsupportedPlayerPolicy);
        }
        if helper == Some(target) {
            return Err(LifeStateError::InvalidReviver);
        }
        if self.active_revive.is_some() {
            return Err(LifeStateError::AttemptAlreadyActive);
        }
        let attempt = self
            .attempt
            .checked_add(1)
            .ok_or(LifeStateError::CounterExhausted)?;
        let token = ReviveToken {
            target,
            reviver: helper.unwrap_or(target),
            episode,
            attempt,
        };
        self.attempt = attempt;
        self.active_revive = Some(token);
        Ok(token)
    }

    fn check_token(&self, target: Entity, token: ReviveToken) -> Result<(), LifeStateError> {
        if token.target != target {
            return Err(LifeStateError::WrongTarget);
        }
        self.check_episode(token.episode)?;
        if token.reviver == target
            && !matches!(
                self.route,
                DamageRoute::Human {
                    policy: PlayerLethalPolicy::SoloSelfRevive,
                    ..
                }
            )
        {
            return Err(LifeStateError::UnsupportedPlayerPolicy);
        }
        if self.active_revive != Some(token) {
            return Err(LifeStateError::StaleAttempt);
        }
        Ok(())
    }

    pub fn cancel_revive(
        &mut self,
        target: Entity,
        token: ReviveToken,
    ) -> Result<(), LifeStateError> {
        self.check_token(target, token)?;
        self.active_revive = None;
        Ok(())
    }

    pub fn complete_revive(
        &mut self,
        target: Entity,
        token: ReviveToken,
        restore: ReviveRestoration,
    ) -> Result<(), LifeStateError> {
        self.check_token(target, token)?;
        if let DamageRoute::Human { downed_health, .. } = self.route
            && downed_health.get() > restore.maximum.get()
        {
            return Err(LifeStateError::InvalidDownedHealth);
        }
        self.current = restore.current.get();
        self.maximum = restore.maximum;
        self.state = LifeState::Standing;
        self.active_revive = None;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownedEpisode(u64);

impl DownedEpisode {
    pub fn number(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownedExpiry {
    target: Entity,
    episode: DownedEpisode,
}

impl DownedExpiry {
    pub fn target(self) -> Entity {
        self.target
    }
    pub fn episode(self) -> DownedEpisode {
        self.episode
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpiryOutcome {
    Deferred(DownedExpiry),
    Terminated { current: u32, maximum: u32 },
    Ignored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviveToken {
    target: Entity,
    reviver: Entity,
    episode: DownedEpisode,
    attempt: u64,
}

impl ReviveToken {
    pub fn reviver(self) -> Entity {
        self.reviver
    }
    pub fn episode(self) -> DownedEpisode {
        self.episode
    }
    pub fn attempt(self) -> u64 {
        self.attempt
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviveRestoration {
    current: NonZeroU32,
    maximum: NonZeroU32,
}

impl ReviveRestoration {
    pub(crate) fn full(maximum: u32) -> Self {
        Self::new(maximum, maximum).expect("Validated player maximum")
    }

    pub fn new(current: u32, maximum: u32) -> Result<Self, LifeStateError> {
        let maximum = NonZeroU32::new(maximum).ok_or(LifeStateError::ZeroMaximum)?;
        if maximum.get() > MAX_POSITIVE_NATIVE_INTEGER || current > MAX_POSITIVE_NATIVE_INTEGER {
            return Err(LifeStateError::HealthOutOfRange);
        }
        let current = NonZeroU32::new(current)
            .filter(|v| v.get() <= maximum.get())
            .ok_or(LifeStateError::InvalidCurrent)?;
        Ok(Self { current, maximum })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActorSubtraction {
    pub before: u32,
    pub amount: u32,
    pub after: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageOutcome {
    HumanDied {
        before: u32,
    },
    Hurt {
        before: u32,
        after: u32,
    },
    Downed {
        before: u32,
        after: u32,
        episode: DownedEpisode,
    },
    ActorDied {
        subtraction: ActorSubtraction,
    },
    Ignored {
        state: LifeState,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_active_teammate_can_pause_bleedout_and_complete_a_revive() {
        let mut world = World::new();
        let [target, first, second] = [(); 3].map(|_| world.spawn_empty().id());
        let mut life =
            Vitality::human(100, 100, 10, PlayerLethalPolicy::DownWithEligibleTeammate).unwrap();
        let lethal = ResolvedDamage::new(100).unwrap();
        life.apply(lethal).unwrap();
        let expiry = life.downed_expiry(target).unwrap();
        let episode = expiry.episode();
        assert_eq!(
            life.begin_revive(target, target, episode),
            Err(LifeStateError::InvalidReviver)
        );
        let old = life.begin_revive(target, first, episode).unwrap();
        assert_eq!(
            life.begin_revive(target, second, episode),
            Err(LifeStateError::AttemptAlreadyActive)
        );
        assert_eq!(
            life.expire_downed(target, expiry),
            Ok(ExpiryOutcome::Deferred(expiry))
        );
        life.cancel_revive(target, old).unwrap();
        let new = life.begin_revive(target, second, episode).unwrap();
        let restore = ReviveRestoration::new(50, 100).unwrap();
        assert_eq!(
            life.complete_revive(target, old, restore),
            Err(LifeStateError::StaleAttempt)
        );
        assert_eq!(
            life.cancel_revive(second, new),
            Err(LifeStateError::WrongTarget)
        );
        assert_eq!(
            life.complete_revive(target, new, ReviveRestoration::full(5)),
            Err(LifeStateError::InvalidDownedHealth)
        );
        life.complete_revive(target, new, restore).unwrap();
        assert_eq!(life.regenerate(100), Ok(50));
        life.apply(lethal).unwrap();
        assert_eq!(
            life.expire_downed(target, expiry),
            Err(LifeStateError::StaleEpisode)
        );
        assert_eq!(
            life.complete_revive(target, new, restore),
            Err(LifeStateError::StaleEpisode)
        );
    }

    #[test]
    fn solo_attempt_cannot_defer_bleedout_or_restore_a_terminal_player() {
        let target = Entity::PLACEHOLDER;
        let mut life = Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloSelfRevive).unwrap();
        life.apply(ResolvedDamage::new(100).unwrap()).unwrap();
        let expiry = life.downed_expiry(target).unwrap();
        let token = life.begin_self_revive(target, expiry.episode()).unwrap();
        assert_eq!(
            life.expire_downed(target, expiry),
            Ok(ExpiryOutcome::Terminated {
                current: 1,
                maximum: 100
            })
        );
        assert_eq!(
            life.expire_downed(target, expiry),
            Ok(ExpiryOutcome::Ignored)
        );
        assert_eq!(
            life.complete_self_revive(target, token, ReviveRestoration::full(100)),
            Err(LifeStateError::NotDowned)
        );
        assert_eq!(life.state(), LifeState::HumanTerminal);
    }

    #[test]
    fn actor_subtraction_preserves_signed_overkill_at_native_limits() {
        let max = i32::MAX as u32;
        assert_eq!(
            ResolvedDamage::new(max + 1),
            Err(LifeStateError::DamageOutOfRange)
        );
        assert_eq!(
            Vitality::ordinary_actor(1, max + 1),
            Err(LifeStateError::HealthOutOfRange)
        );
        let mut actor = Vitality::ordinary_actor(max, max).unwrap();
        actor.apply(ResolvedDamage::new(max - 1).unwrap()).unwrap();
        assert_eq!(actor.current(), Some(1));
        actor.apply(ResolvedDamage::new(max).unwrap()).unwrap();
        assert_eq!(
            actor.actor_subtraction(),
            Some(ActorSubtraction {
                before: 1,
                amount: max,
                after: 1 - i32::MAX
            })
        );
        assert_eq!(actor.current(), None);
    }
}
