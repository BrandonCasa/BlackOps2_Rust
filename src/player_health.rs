use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::GameStep,
    life::{LifeState, Vitality},
    player::Player,
};
use bevy::prelude::*;
use serde_json::json;

#[derive(Clone, serde::Deserialize)]
pub struct HealthProfile {
    pub maximum: u32,
    pub regular_delay: f32,
    pub regular_step_fraction: f32,
    pub critical_delay: f32,
    pub critical_ratio: f32,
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
    skip: bool,
    credit: f32,
    baseline: f32,
    swipe: Option<(Entity, f32)>,
}

impl Default for Recovery {
    fn default() -> Self {
        Self {
            skip: false,
            credit: 0.,
            baseline: 1.,
            swipe: None,
            age: 0.,
            immunity: 0.,
            feedback: 0.,
            critical: false,
        }
    }
}

impl Recovery {
    pub(crate) fn accepts_swipe(&mut self, attacker: Entity) -> bool {
        if matches!(self.swipe,Some((id,_)) if id==attacker) {
            return false;
        }
        self.swipe = Some((attacker, 0.4));
        true
    }
    pub fn hit(&mut self, before: u32, after: u32, maximum: u32, profile: &HealthProfile) {
        let max = maximum as f32;
        let fraction = after as f32 / max;
        let old = self.critical;
        self.critical = old || fraction <= profile.critical_ratio;
        self.skip = true;
        self.credit = 0.;
        self.age = 0.;
        self.feedback = ((before - after) as f32 / max).clamp(0., 1.);
        if after > 1 && self.baseline - fraction <= profile.worthy_damage_ratio {
            return;
        }
        self.baseline = fraction;
        self.immunity = match (old, self.critical) {
            (_, false) => profile.immunity_regular,
            (true, true) => profile.immunity_critical_repeat,
            _ => profile.immunity_critical_enter,
        };
    }
    fn advance(
        &mut self,
        dt: f32,
        h: &mut Vitality,
        p: &HealthProfile,
        id: Entity,
        log: &mut HealthEvidence,
    ) {
        if h.state() != LifeState::Standing || std::mem::take(&mut self.skip) {
            return;
        }
        self.age += dt;
        self.immunity = (self.immunity - dt).max(0.);
        self.swipe = self
            .swipe
            .and_then(|(e, t)| (t - dt > 1e-6).then_some((e, t - dt)));
        let max = h.maximum();
        if h.current() != Some(max) {
            let interval = p.critical_step_seconds;
            self.credit += dt;
            let count = ((self.credit + 1e-6) / interval) as u32;
            self.credit = (self.credit - count as f32 * interval).max(0.);
            let (delay, scale) = if self.critical {
                (p.critical_delay, p.critical_step_fraction)
            } else {
                (p.regular_delay, p.regular_step_fraction)
            };
            for left in (0..count).rev() {
                let stamp = self.age - self.credit - left as f32 * interval;
                let due = if self.critical {
                    stamp > delay + 1e-4
                } else {
                    stamp + 1e-4 >= delay
                };
                for floor in [true, false] {
                    let before = h.current().unwrap_or_default();
                    if !(if floor { before == 1 } else { due }) {
                        continue;
                    }
                    let amount = if floor {
                        1
                    } else {
                        (scale * max as f32) as u32
                    };
                    if !h.regenerate(amount.max(1)).is_ok_and(|n| n > 0) {
                        continue;
                    }
                    if floor {
                        self.baseline = 2. / max as f32
                    }
                    if log.heals.len() < 128 {
                        let mut row = json!({
                            "target": id.to_bits(),
                            "since_hit": self.age,
                            "state": format!("{:?}",h.state()),
                            "critical": self.critical,
                            "before": before,
                            "after": h.current()
                        });
                        if floor {
                            row["kind"] = json!("damage_floor")
                        } else {
                            row["delay"] = json!(delay)
                        }
                        log.heals.push(row)
                    }
                }
                if h.current() == Some(max) {
                    break;
                }
            }
        }
        if h.current() == Some(max) {
            self.baseline = 1.;
            self.credit = 0.;
            self.critical = false
        }
    }
}

#[derive(Clone, Message)]
pub struct PlayerDamage {
    pub impact: crate::damage::Impact,
    pub before: u32,
    pub after: u32,
    pub terminal: bool,
}

#[derive(Clone, Message)]
pub struct PlayerDeath {
    pub target: Entity,
    pub attacker: Entity,
}

#[derive(Default, Resource)]
pub struct HealthEvidence {
    pub nonterminal_hits: u32,
    pub immunity_rejections: u32,
    pub terminal_rejections: u32,
    pub death_events: u32,
    pub feedback_events: u32,
    pub hits: Vec<serde_json::Value>,
    pub heals: Vec<serde_json::Value>,
}

#[derive(Debug, Hash, Copy, Clone, PartialEq, Eq, SystemSet)]
pub(crate) struct HealthUpdate;
pub struct PlayerHealthPlugin;

impl Plugin for PlayerHealthPlugin {
    fn build(&self, app: &mut App) {
        use crate::session::{SessionTeardown, clear};
        app.init_resource::<HealthEvidence>()
            .add_message::<PlayerDamage>()
            .add_message::<PlayerDeath>()
            .add_systems(
                SessionTeardown,
                (clear::<PlayerDeath>, clear::<PlayerDamage>),
            )
            .add_systems(
                FixedUpdate,
                (report, regenerate)
                    .chain()
                    .in_set(HealthUpdate)
                    .in_set(GameStep::PlayerLife)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn report(
    mut hits: MessageReader<PlayerDamage>,
    mut deaths: MessageReader<PlayerDeath>,
    mut next: ResMut<NextState<GameState>>,
    mut log: ResMut<HealthEvidence>,
    states: Query<&Recovery>,
) {
    for d in hits.read() {
        log.feedback_events += 1;
        log.nonterminal_hits += u32::from(!d.terminal);
        if log.hits.len() >= 128 {
            continue;
        }
        let i = &d.impact;
        let state = states.get(i.target).ok();
        log.hits.push(json!({
            "damage": i.amount,
            "source": i.source.id(),
            "target": i.target.to_bits(),
            "attacker": i.attacker.to_bits(),
            "before": d.before,
            "after": d.after,
            "terminal": d.terminal,
            "critical": state.map(|s|s.critical),
            "immunity_seconds": state.map(|s|s.immunity)
        }));
    }
    for _ in deaths.read() {
        log.death_events += 1;
        next.set(GameState::GameOver)
    }
}

fn regenerate(
    clock: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut log: ResMut<HealthEvidence>,
    mut q: Query<(Entity, &mut Recovery, &mut Vitality), With<Player>>,
) {
    for (id, mut r, mut h) in &mut q {
        r.advance(
            clock.delta_secs(),
            &mut h,
            &game.player_health,
            id,
            &mut log,
        )
    }
}

#[test]
fn regeneration_respects_regular_and_critical_delay_boundaries_at_60_hz() {
    use crate::life::PlayerLethalPolicy;

    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let mut time = Time::<Fixed>::from_hz(60.);
    time.advance_by(time.timestep());
    let mut app = App::new();
    app.insert_resource(time)
        .insert_resource(game)
        .init_resource::<HealthEvidence>()
        .add_systems(Update, regenerate);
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
                Player {
                    yaw: 0.,
                    pitch: 0.,
                    velocity: Vec3::ZERO,
                    height: 1.8,
                    eye_height: 1.62,
                    grounded: true,
                    crouched: false,
                    prone: false,
                },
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
