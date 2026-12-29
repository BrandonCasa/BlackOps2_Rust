use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelfReviveToken(ReviveToken);

impl SelfReviveToken {
    pub fn target(self) -> Entity {
        self.0.target
    }
    pub fn episode(self) -> DownedEpisode {
        self.0.episode
    }
}
impl Vitality {
    pub fn begin_self_revive(
        &mut self,
        target: Entity,
        episode: DownedEpisode,
    ) -> Result<SelfReviveToken, LifeStateError> {
        self.begin_attempt(target, None, episode)
            .map(SelfReviveToken)
    }

    pub fn cancel_self_revive(
        &mut self,
        target: Entity,
        token: SelfReviveToken,
    ) -> Result<(), LifeStateError> {
        self.cancel_revive(target, token.0)
    }

    pub fn complete_self_revive(
        &mut self,
        target: Entity,
        token: SelfReviveToken,
        restore: ReviveRestoration,
    ) -> Result<(), LifeStateError> {
        self.complete_revive(target, token.0, restore)
    }
}
