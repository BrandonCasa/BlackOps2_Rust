//! Damage and revival share one active rescue per downed episode. Tokens also carry an
//! attempt number so delayed actions cannot complete a newer rescue.

use bevy::prelude::{Component, Entity};
pub mod bleedout;
pub use bleedout::{BleedoutClock, BleedoutClockError, BleedoutTiming};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
use LifeStateError::*;

impl std::error::Error for LifeStateError {}

impl std::fmt::Display for LifeStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResolvedDamage(u32);
const LIMIT: u32 = i32::MAX as u32;

impl ResolvedDamage {
    pub fn new(amount: u32) -> Result<Self, LifeStateError> {
        match amount {
            0 => Err(ZeroDamage),
            1..=LIMIT => Ok(Self(amount)),
            _ => Err(DamageOutOfRange),
        }
    }
    pub fn amount(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlayerLethalPolicy {
    DownWithEligibleTeammate,
    SoloOrLastEligiblePlayer,
    SoloSelfRevive,
}
use PlayerLethalPolicy::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LifeState {
    Standing,
    Downed,
    HumanTerminal,
    ActorAlive,
    ActorDead,
}
use LifeState::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DownedEpisode(u64);

impl DownedEpisode {
    pub fn number(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpiryOutcome {
    Deferred(DownedExpiry),
    Terminated { current: u32, maximum: u32 },
    Ignored,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReviveToken {
    target: Entity,
    reviver: Entity,
    episode: DownedEpisode,
    attempt: u64,
}

impl ReviveToken {
    pub fn attempt(self) -> u64 {
        self.attempt
    }
    pub fn episode(self) -> DownedEpisode {
        self.episode
    }
    pub fn reviver(self) -> Entity {
        self.reviver
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SelfReviveToken {
    target: Entity,
    episode: DownedEpisode,
    attempt: u64,
}

impl SelfReviveToken {
    pub fn episode(self) -> DownedEpisode {
        self.episode
    }
    pub fn target(self) -> Entity {
        self.target
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActorSubtraction {
    pub before: u32,
    pub amount: u32,
    pub after: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReviveRestoration {
    current: u32,
    maximum: u32,
}

impl ReviveRestoration {
    pub fn new(current: u32, maximum: u32) -> Result<Self, LifeStateError> {
        match () {
            _ if maximum == 0 => Err(ZeroMaximum),
            _ if maximum.max(current) > LIMIT => Err(HealthOutOfRange),
            _ if !(1..=maximum).contains(&current) => Err(InvalidCurrent),
            _ => Ok(Self { current, maximum }),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Rescue {
    Solo(SelfReviveToken),
    Team(ReviveToken),
}

#[derive(Component, Debug, Clone, Copy, Eq, PartialEq)]
pub struct Vitality {
    hp: ReviveRestoration,
    phase: LifeState,
    policy: Option<PlayerLethalPolicy>,
    reserve: u32,
    generation: DownedEpisode,
    serial: u64,
    rescue: Option<Rescue>,
    last: Option<ActorSubtraction>,
}

impl Vitality {
    pub fn ordinary_actor(current: u32, maximum: u32) -> Result<Self, LifeStateError> {
        Ok(Self {
            hp: ReviveRestoration::new(current, maximum)?,
            phase: ActorAlive,
            policy: None,
            reserve: 0,
            generation: DownedEpisode(0),
            serial: 0,
            rescue: None,
            last: None,
        })
    }
    pub fn human(
        current: u32,
        maximum: u32,
        downed_health: u32,
        policy: PlayerLethalPolicy,
    ) -> Result<Self, LifeStateError> {
        if downed_health > LIMIT {
            return Err(HealthOutOfRange);
        }
        if !(1..=maximum).contains(&downed_health) {
            return Err(InvalidDownedHealth);
        }
        Ok(Self {
            phase: Standing,
            policy: Some(policy),
            reserve: downed_health,
            ..Self::ordinary_actor(current, maximum)?
        })
    }
    pub fn state(self) -> LifeState {
        self.phase
    }
    pub fn current(self) -> Option<u32> {
        (self.phase != ActorDead).then_some(self.hp.current)
    }
    pub fn maximum(self) -> u32 {
        self.hp.maximum
    }
    pub fn actor_subtraction(self) -> Option<ActorSubtraction> {
        self.last
    }
    pub fn set_player_policy(&mut self, policy: PlayerLethalPolicy) {
        if let Some(p) = self.policy.as_mut() {
            *p = policy
        }
    }
    pub fn set_human_maximum(&mut self, maximum: u32) -> Result<(), LifeStateError> {
        self.policy.ok_or(NotHuman)?;
        let next = ReviveRestoration::new(self.hp.current.min(maximum), maximum)?;
        if maximum < self.reserve {
            return Err(InvalidDownedHealth);
        }
        self.hp = next;
        Ok(())
    }
    pub fn regenerate(&mut self, amount: u32) -> Result<u32, LifeStateError> {
        self.policy.ok_or(NotHuman)?;
        if self.phase != Standing {
            return Err(NotStanding);
        }
        if amount > LIMIT {
            return Err(HealthOutOfRange);
        }
        let added = amount.min(self.hp.maximum - self.hp.current);
        self.hp.current += added;
        Ok(added)
    }
    pub(crate) fn kill_human(&mut self) -> Result<DamageOutcome, LifeStateError> {
        self.policy.ok_or(NotHuman)?;
        if self.phase == HumanTerminal {
            return Ok(DamageOutcome::Ignored { state: self.phase });
        }
        self.rescue = None;
        self.phase = HumanTerminal;
        Ok(DamageOutcome::HumanDied {
            before: self.hp.current,
        })
    }
    pub fn apply(&mut self, damage: ResolvedDamage) -> Result<DamageOutcome, LifeStateError> {
        let before = self.hp.current;
        let amount = damage.amount();
        match self.phase {
            ActorAlive => {
                let subtraction = ActorSubtraction {
                    before,
                    amount,
                    after: before as i32 - amount as i32,
                };
                self.last = Some(subtraction);
                if before <= amount {
                    self.phase = ActorDead;
                    return Ok(DamageOutcome::ActorDied { subtraction });
                }
            }
            Standing if amount >= before => {
                if self.policy == Some(SoloOrLastEligiblePlayer) {
                    return self.kill_human();
                }
                self.generation.0 = self.generation.0.checked_add(1).ok_or(CounterExhausted)?;
                self.hp.current = self.reserve;
                self.phase = Downed;
                return Ok(DamageOutcome::Downed {
                    before,
                    after: self.reserve,
                    episode: self.generation,
                });
            }
            Standing => (),
            state => return Ok(DamageOutcome::Ignored { state }),
        }
        self.hp.current -= amount;
        Ok(DamageOutcome::Hurt {
            before,
            after: self.hp.current,
        })
    }
    pub fn downed_episode(self) -> Option<DownedEpisode> {
        (self.phase == Downed).then_some(self.generation)
    }
    fn valid(&self, id: DownedEpisode) -> Result<PlayerLethalPolicy, LifeStateError> {
        let p = self.policy.ok_or(NotHuman)?;
        match self.downed_episode() {
            None => Err(NotDowned),
            Some(g) if g != id => Err(StaleEpisode),
            _ => Ok(p),
        }
    }
    pub fn downed_expiry(self, target: Entity) -> Result<DownedExpiry, LifeStateError> {
        self.valid(self.generation)?;
        Ok(DownedExpiry {
            target,
            episode: self.generation,
        })
    }
    fn can_expire(self) -> Result<(), LifeStateError> {
        if self.policy == Some(SoloOrLastEligiblePlayer) {
            Err(UnsupportedPlayerPolicy)
        } else {
            Ok(())
        }
    }
    pub fn expire_downed(
        &mut self,
        target: Entity,
        expiry: DownedExpiry,
    ) -> Result<ExpiryOutcome, LifeStateError> {
        if target != expiry.target {
            return Err(WrongTarget);
        }
        self.policy.ok_or(NotHuman)?;
        if self.generation != expiry.episode {
            return Err(StaleEpisode);
        }
        match self.phase {
            HumanTerminal => return Ok(ExpiryOutcome::Ignored),
            Downed => (),
            _ => return Err(StaleEpisode),
        }
        self.can_expire()?;
        if matches!(self.rescue, Some(Rescue::Team(_))) {
            return Ok(ExpiryOutcome::Deferred(expiry));
        }
        self.kill_human()?;
        Ok(ExpiryOutcome::Terminated {
            current: self.hp.current,
            maximum: self.hp.maximum,
        })
    }
    fn reserve_attempt(
        &mut self,
        id: DownedEpisode,
        policy: PlayerLethalPolicy,
        invalid: bool,
    ) -> Result<u64, LifeStateError> {
        if self.valid(id)? != policy {
            return Err(UnsupportedPlayerPolicy);
        }
        if invalid {
            return Err(InvalidReviver);
        }
        if self.rescue.is_some() {
            return Err(AttemptAlreadyActive);
        }
        self.serial = self.serial.checked_add(1).ok_or(CounterExhausted)?;
        Ok(self.serial)
    }
    pub fn begin_revive(
        &mut self,
        target: Entity,
        reviver: Entity,
        episode: DownedEpisode,
    ) -> Result<ReviveToken, LifeStateError> {
        let attempt = self.reserve_attempt(episode, DownWithEligibleTeammate, target == reviver)?;
        let t = ReviveToken {
            attempt,
            target,
            episode,
            reviver,
        };
        self.rescue = Some(Rescue::Team(t));
        Ok(t)
    }
    pub fn begin_self_revive(
        &mut self,
        target: Entity,
        episode: DownedEpisode,
    ) -> Result<SelfReviveToken, LifeStateError> {
        let attempt = self.reserve_attempt(episode, SoloSelfRevive, false)?;
        let t = SelfReviveToken {
            attempt,
            target,
            episode,
        };
        self.rescue = Some(Rescue::Solo(t));
        Ok(t)
    }
    fn finish(
        &mut self,
        target: Entity,
        key: Rescue,
        hp: Option<ReviveRestoration>,
    ) -> Result<(), LifeStateError> {
        let (owner, id) = match key {
            Rescue::Solo(t) => (t.target, t.episode),
            Rescue::Team(t) => (t.target, t.episode),
        };
        if owner != target {
            return Err(WrongTarget);
        }
        if self.valid(id)? != SoloSelfRevive && matches!(key, Rescue::Solo(_)) {
            return Err(UnsupportedPlayerPolicy);
        }
        if self.rescue != Some(key) {
            return Err(StaleAttempt);
        }
        if let Some(value) = hp {
            if value.maximum < self.reserve {
                return Err(InvalidDownedHealth);
            }
            self.hp = value;
            self.phase = Standing;
        }
        self.rescue = None;
        Ok(())
    }
    pub fn cancel_revive(
        &mut self,
        target: Entity,
        token: ReviveToken,
    ) -> Result<(), LifeStateError> {
        self.finish(target, Rescue::Team(token), None)
    }
    pub fn complete_revive(
        &mut self,
        target: Entity,
        token: ReviveToken,
        restore: ReviveRestoration,
    ) -> Result<(), LifeStateError> {
        self.finish(target, Rescue::Team(token), Some(restore))
    }
    pub fn cancel_self_revive(
        &mut self,
        target: Entity,
        token: SelfReviveToken,
    ) -> Result<(), LifeStateError> {
        self.finish(target, Rescue::Solo(token), None)
    }
    pub fn complete_self_revive(
        &mut self,
        target: Entity,
        token: SelfReviveToken,
        restore: ReviveRestoration,
    ) -> Result<(), LifeStateError> {
        self.finish(target, Rescue::Solo(token), Some(restore))
    }
}

#[test]
fn cancelled_rescue_cannot_complete_a_later_attempt_or_episode() {
    let player = Entity::from_raw_u32(1).unwrap();
    let teammate = Entity::from_raw_u32(2).unwrap();
    let mut hp = Vitality::human(100, 100, 10, DownWithEligibleTeammate).unwrap();
    let lethal = ResolvedDamage::new(100).unwrap();
    let restored = ReviveRestoration::new(100, 100).unwrap();
    hp.apply(lethal).unwrap();
    let episode = hp.downed_episode().unwrap();
    let first = hp.begin_revive(player, teammate, episode).unwrap();
    hp.cancel_revive(player, first).unwrap();
    let current = hp.begin_revive(player, teammate, episode).unwrap();
    assert_eq!(
        hp.complete_revive(player, first, restored),
        Err(StaleAttempt)
    );
    hp.complete_revive(player, current, restored).unwrap();

    hp.set_player_policy(SoloSelfRevive);
    hp.apply(lethal).unwrap();
    let rescue = hp
        .begin_self_revive(player, hp.downed_episode().unwrap())
        .unwrap();
    assert_eq!(hp.cancel_revive(player, current), Err(StaleEpisode));
    hp.complete_self_revive(player, rescue, restored).unwrap();
    assert_eq!(hp.state(), Standing);
    assert_eq!(hp.current(), Some(100));
}
