pub(crate) mod clock;
mod combat;
pub(crate) mod random;
use crate::GameState;
use bevy::prelude::*;
pub(crate) use combat::combat;

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum GameStep {
    Movement,
    Interactions,
    EnemyIntent,
    Combat,
    Damage,
    PlayerLife,
    Rewards,
    Zombies,
    Rounds,
}
#[derive(Component)]
pub struct SessionEntity;
pub use crate::enemies::Zombie;

#[derive(Resource, Clone)]
pub struct Session {
    pub difficulty: crate::frontend::Difficulty,
    pub round: u32,
    pub pending: u32,
    pub points: u32,
    pub score: u32,
    pub spent: u64,
    pub headshots: u32,
    pub challenge_headshots: u32,
    pub downs: u32,
    pub spawn_timer: Timer,
    pub intermission: Option<Timer>,
    pub spawn_cursor: usize,
    pub seed: u64,
    pub character: usize,
    pub kills: u32,
    pub shots: u32,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            difficulty: crate::frontend::Difficulty::Original,
            round: 1,
            pending: 6,
            points: 500,
            score: 500,
            spent: 0,
            headshots: 0,
            challenge_headshots: 0,
            downs: 0,
            spawn_timer: Timer::from_seconds(1., TimerMode::Once),
            intermission: None,
            spawn_cursor: 0,
            seed: 0xB02,
            character: 0,
            kills: 0,
            shots: 0,
        }
    }
}

impl Session {
    pub fn award(&mut self, points: u32) {
        self.points = self.points.saturating_add(points);
        self.score = self.score.saturating_add(points);
    }
    pub fn random(&mut self) -> u32 {
        random::next(&mut self.seed)
    }
    /// Consume exactly one draw, including when the outcome is certain.
    pub(crate) fn one_in(&mut self, count: u32) -> bool {
        self.random().is_multiple_of(count)
    }
    pub(crate) fn fraction(&mut self) -> f32 {
        self.random() as f32 / u32::MAX as f32
    }
    pub(crate) fn shuffle<T>(&mut self, values: &mut [T]) {
        for i in (1..values.len()).rev() {
            values.swap(i, self.random() as usize % (i + 1));
        }
    }

    /// Consume one random draw even if a requested source list is empty.
    /// Failed spawn attempts must leave the next draw at the same position.
    pub(crate) fn draw<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        items.get(self.random() as usize % items.len().max(1))
    }

    /// Select from a filtered list without allocating or advancing the RNG
    /// when the action cannot proceed. Intended for small, repeatable scans.
    pub(crate) fn choose<T>(&mut self, mut options: impl Iterator<Item = T> + Clone) -> Option<T> {
        let count = options.clone().count();
        if count == 0 {
            return None;
        }
        options.nth(self.random() as usize % count)
    }

    pub(crate) fn choose_spawn<T>(
        &mut self,
        options: impl Iterator<Item = T> + Clone,
    ) -> Option<T> {
        let result = self.choose(options)?;
        self.spawn_cursor = self.spawn_cursor.wrapping_add(1);
        Some(result)
    }
    pub fn spawn_index(&mut self, count: usize) -> Option<usize> {
        self.choose_spawn(0..count)
    }
}

pub(crate) use crate::navigation::Navigation;

pub struct GameplayPlugin;
impl Plugin for GameplayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            (
                crate::session::clear::<crate::rounds::RoundStarted>,
                crate::session::clear::<crate::rounds::RoundEnding>,
            ),
        );
        app.add_systems(
            OnEnter(crate::GameState::StartingSession),
            crate::session::reset::<crate::rounds::Population>
                .in_set(crate::session::SessionSetup::Prepare),
        );
        app.add_plugins(crate::projectiles::ProjectilePlugin);
        #[cfg(not(feature = "renzora"))]
        app.edit_schedule(FixedUpdate, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.init_resource::<Session>()
            .configure_sets(
                FixedUpdate,
                (
                    GameStep::Movement,
                    GameStep::Interactions,
                    GameStep::EnemyIntent,
                    GameStep::Combat,
                    GameStep::Damage,
                    GameStep::PlayerLife,
                    GameStep::Rewards,
                    GameStep::Zombies,
                    GameStep::Rounds,
                )
                    .chain(),
            )
            .add_systems(
                FixedUpdate,
                (
                    ApplyDeferred.before(GameStep::Movement),
                    ApplyDeferred
                        .after(GameStep::Interactions)
                        .before(GameStep::EnemyIntent),
                    ApplyDeferred
                        .after(GameStep::EnemyIntent)
                        .before(GameStep::Combat),
                    ApplyDeferred
                        .after(GameStep::Damage)
                        .before(GameStep::PlayerLife),
                    combat
                        .in_set(GameStep::Combat)
                        .run_if(crate::cheats::weapon_equipped),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

#[test]
fn empty_sources_and_rejected_spawns_keep_their_distinct_random_costs() {
    let mut session = Session::default();
    assert_eq!(session.spawn_index(0), None);
    assert_eq!(session.spawn_cursor, 0);
    assert_eq!(session.draw::<u8>(&[]), None);
    assert!(session.one_in(2));
    assert_eq!(session.spawn_index(4), Some(0));
    assert_eq!(session.spawn_cursor, 1);
    assert!(session.one_in(1));
    assert!(session.one_in(6));
    assert_eq!(session.seed, 0x4aa9_e694_66ba_a317);
}
