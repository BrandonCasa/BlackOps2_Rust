use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::GameStep,
    life::{LifeState, Vitality},
    player::Player,
};
use bevy::prelude::*;
use serde::Deserialize;

#[derive(Clone, Deserialize)]
pub struct HealthProfile {
    pub maximum: u32,
    pub regular_delay: f32,
    pub regular_step_fraction: f32,
    pub critical_delay: f32,
    pub critical_ratio: f32,
    #[serde(deserialize_with = "crate::gameplay::clock::interval")]
    pub critical_step_seconds: f32,
    pub critical_step_fraction: f32,
    pub worthy_damage_ratio: f32,
    pub immunity_regular: f32,
    pub immunity_critical_enter: f32,
    pub immunity_critical_repeat: f32,
    pub feedback_seconds: f32,
}
#[derive(Component)]
pub struct Recovery {
    pub age: f32,
    pub immunity: f32,
    pub critical: bool,
    pub feedback: f32,
    just_hurt: bool,
    step: f32,
    last_immune_ratio: f32,
    ignored_attacker: Option<(Entity, f32)>,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            age: 0.,
            immunity: 0.,
            critical: false,
            feedback: 0.,
            just_hurt: false,
            step: 0.,
            last_immune_ratio: 1.,
            ignored_attacker: None,
        }
    }
}
impl Recovery {
    fn finish_healing(&mut self) {
        self.critical = false;
        self.last_immune_ratio = 1.;
        self.step = 0.;
    }

    pub(crate) fn accepts_swipe(&mut self, attacker: Entity) -> bool {
        if self
            .ignored_attacker
            .is_some_and(|(ignored, _)| ignored == attacker)
        {
            return false;
        }
        self.ignored_attacker = Some((attacker, 0.4));
        true
    }

    pub fn hit(&mut self, before: u32, after: u32, maximum: u32, profile: &HealthProfile) {
        let ratio = after as f32 / maximum as f32;
        let entered = !self.critical && ratio <= profile.critical_ratio;
        self.critical |= ratio <= profile.critical_ratio;
        self.age = 0.;
        self.step = 0.;
        self.just_hurt = true;
        self.feedback = (before.saturating_sub(after) as f32 / maximum as f32).clamp(0., 1.);
        if after <= 1 || self.last_immune_ratio - ratio > profile.worthy_damage_ratio {
            self.immunity = if entered {
                profile.immunity_critical_enter
            } else if self.critical {
                profile.immunity_critical_repeat
            } else {
                profile.immunity_regular
            };
            self.last_immune_ratio = ratio;
        }
    }
}
#[derive(Message, Clone)]
pub struct PlayerDamage {
    pub impact: crate::damage::Impact,
    pub before: u32,
    pub after: u32,
    pub terminal: bool,
}
#[derive(Message, Clone)]
pub struct PlayerDeath {
    pub target: Entity,
    pub attacker: Entity,
}
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct HealthUpdate;
pub struct PlayerHealthPlugin;
impl Plugin for PlayerHealthPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::session::SessionTeardown,
            (
                crate::session::clear::<PlayerDamage>,
                crate::session::clear::<PlayerDeath>,
            ),
        );
        app.add_message::<PlayerDamage>()
            .add_message::<PlayerDeath>()
            .add_systems(
                FixedUpdate,
                (regenerate::<Player>, terminal)
                    .chain()
                    .in_set(GameStep::PlayerLife)
                    .in_set(HealthUpdate)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
impl HealthProfile {
    // Count only the polls after the heal delay, even when the current tick
    // straddles it. Regular healing includes the boundary, critical excludes it.
    fn healing_polls(&self, last: f32, polls: u32, critical: bool) -> (u32, f32) {
        // Five seconds of 60 Hz steps can accumulate over 10 µs of error.
        const EPSILON: f32 = 1e-4;
        let (due, fraction) = if critical {
            (
                ((last - (self.critical_delay + EPSILON)) / self.critical_step_seconds).ceil(),
                self.critical_step_fraction,
            )
        } else {
            (
                ((last + EPSILON - self.regular_delay) / self.critical_step_seconds).floor() + 1.,
                self.regular_step_fraction,
            )
        };
        ((due as u32).min(polls), fraction)
    }
}

pub(crate) fn regenerate<P: Component>(
    time: Res<Time<Fixed>>,
    definition: Res<GameDefinition>,
    mut players: Query<(&mut Vitality, &mut Recovery), With<P>>,
) {
    let profile = &definition.player_health;
    let dt = time.delta_secs();
    for (mut health, mut recovery) in &mut players {
        if health.state() != LifeState::Standing {
            continue;
        }
        if recovery.just_hurt {
            recovery.just_hurt = false;
            continue;
        }
        recovery.age += dt;
        recovery.immunity = (recovery.immunity - dt).max(0.);
        if let Some((_, remaining)) = &mut recovery.ignored_attacker {
            *remaining -= dt;
            if *remaining <= 0.000001 {
                recovery.ignored_attacker = None;
            }
        }
        if health.current() == Some(health.maximum()) {
            recovery.finish_healing();
            continue;
        }
        let interval = profile.critical_step_seconds;
        let polls = crate::gameplay::clock::advance(&mut recovery.step, dt, interval);
        if polls == 0 {
            continue;
        }
        // The first poll lifts a standing player above the damage floor,
        // even before regular healing starts.
        if health.current() == Some(1) && health.regenerate(1).is_ok_and(|n| n > 0) {
            recovery.last_immune_ratio = 2. / health.maximum() as f32;
        }
        let last = recovery.age - recovery.step;
        let (count, fraction) = profile.healing_polls(last, polls, recovery.critical);
        if count == 0 {
            continue;
        }
        let step = ((health.maximum() as f32 * fraction) as u32).max(1);
        let amount = step.saturating_mul(count).min(health.maximum());
        if health.regenerate(amount).is_ok() && health.current() == Some(health.maximum()) {
            recovery.finish_healing();
        }
    }
}

#[cfg(test)]
fn recovery_app() -> App {
    let game = crate::test_support::GAME.clone();
    let mut time = Time::<Fixed>::from_hz(60.);
    time.advance_by(time.timestep());
    let mut app = App::new();
    app.insert_resource(time)
        .insert_resource(game)
        .add_systems(Update, regenerate::<Player>);
    app
}

#[test]
fn regeneration_respects_regular_and_critical_delay_boundaries_at_60_hz() {
    use crate::life::PlayerLethalPolicy;

    let mut app = recovery_app();
    for (current, first_tick, healed) in [(50, 144, 100), (20, 303, 30)] {
        let mut recovery = Recovery::default();
        recovery.hit(
            100,
            current,
            100,
            &app.world().resource::<GameDefinition>().player_health,
        );
        let player = app
            .world_mut()
            .spawn((
                crate::test_support::standing_player(1.8, 1.62),
                Vitality::human(
                    current,
                    100,
                    1,
                    PlayerLethalPolicy::SoloOrLastEligiblePlayer,
                )
                .unwrap(),
                recovery,
            ))
            .id();
        app.update(); // The hit itself is not a healing tick.
        for tick in 1..=first_tick {
            app.update();
            let expected = if tick < first_tick { current } else { healed };
            assert_eq!(
                app.world().get::<Vitality>(player).unwrap().current(),
                Some(expected),
                "tick {tick}"
            );
        }
    }
}

fn terminal(mut events: MessageReader<PlayerDeath>, mut next: ResMut<NextState<GameState>>) {
    if !events.is_empty() {
        events.clear();
        next.set(GameState::GameOver);
    }
}

#[test]
fn regeneration_leaves_downed_players_in_last_stand() {
    use crate::life::{PlayerLethalPolicy, ResolvedDamage};
    let mut app = recovery_app();
    let mut health =
        Vitality::human(100, 100, 1, PlayerLethalPolicy::DownWithEligibleTeammate).unwrap();
    health.apply(ResolvedDamage::new(100).unwrap()).unwrap();
    let entity = app
        .world_mut()
        .spawn((crate::test_support::standing_player(1.8, 1.62), health))
        .id();
    for _ in 0..360 {
        app.update();
    }
    let health = app.world().get::<Vitality>(entity).unwrap();
    assert_eq!(health.state(), LifeState::Downed);
    assert_eq!(health.current(), Some(1));
    assert_eq!(app.world().get::<Recovery>(entity).unwrap().age, 0.);
}

#[test]
fn recovery_catch_up_matches_individual_polls_on_both_sides_of_the_delay() {
    let profile = &crate::test_support::GAME.player_health;
    let interval = profile.critical_step_seconds;
    for (critical, delay) in [
        (true, profile.critical_delay),
        (false, profile.regular_delay),
    ] {
        for count in [1, 2, 15, 240] {
            for offset in [-4., -1., -0.1, 0., 0.1, 1., 2., 14., 240.] {
                let last = delay + offset * interval;
                let due = (0..count)
                    .filter(|&i| {
                        let age = last - i as f32 * interval;
                        if critical {
                            age > delay + 1e-4
                        } else {
                            age + 1e-4 >= delay
                        }
                    })
                    .count();
                assert_eq!(profile.healing_polls(last, count, critical).0, due as u32);
            }
        }
    }
}

#[test]
fn damage_floor_lifts_once_and_a_second_hit_restarts_the_delay() {
    use crate::life::{PlayerLethalPolicy, ResolvedDamage};
    let mut app = recovery_app();
    let profile = &crate::test_support::GAME.player_health;
    let mut recovery = Recovery::default();
    recovery.hit(100, 1, 100, profile);
    let entity = app
        .world_mut()
        .spawn((
            crate::test_support::standing_player(1.8, 1.62),
            Vitality::human(1, 100, 1, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
            recovery,
        ))
        .id();
    for _ in 0..120 {
        app.update();
    }
    assert_eq!(
        app.world().get::<Vitality>(entity).unwrap().current(),
        Some(2)
    );
    app.world_mut()
        .get_mut::<Vitality>(entity)
        .unwrap()
        .apply(ResolvedDamage::new(1).unwrap())
        .unwrap();
    app.world_mut()
        .get_mut::<Recovery>(entity)
        .unwrap()
        .hit(2, 1, 100, profile);
    for _ in 0..240 {
        app.update();
    }
    assert_eq!(
        app.world().get::<Vitality>(entity).unwrap().current(),
        Some(2)
    );
}
