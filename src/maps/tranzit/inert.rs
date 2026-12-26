//! Dormant depot occupants and EMP-induced inert states share wake triggers.
use super::*;
use crate::{
    damage::DamageApplied,
    enemies::{RagdollExplosion, body_center, body_shape},
    life::{LifeState, Vitality},
    movement::SprintState,
    origins::{EnemyAnimation, ZoneId},
    presentation::cues::CueParameters,
    rounds::{Gait, PopulationKind, SpawnZone},
};

pub(super) fn install(app: &mut App) {
    app.init_resource::<Sleepers>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            crate::session::reset::<Sleepers>.in_set(SessionSetup::Prepare),
        )
        .add_systems(
            FixedUpdate,
            (depot, stun, listen)
                .chain()
                .after(GameStep::Interactions)
                .before(GameStep::EnemyIntent)
                .run_if(in_state(GameState::Playing)),
        );
}

#[derive(Resource, Default)]
pub(super) struct Sleepers {
    start: f32,
    spawned: u32,
    woken: u32,
    pub largest_pulse: usize,
    order: [usize; 7],
    index: usize,
    shots: u32,
    fired: f32,
}

impl Sleepers {
    fn next(&mut self, session: &mut Session) -> usize {
        if self.index == 0 {
            self.order = [0, 1, 2, 3, 4, 5, 6];
            for i in (1..7).rev() {
                self.order.swap(i, session.random() as usize % (i + 1));
            }
        }
        let n = self.order[self.index];
        self.index = (self.index + 1) % self.order.len();
        n
    }
}

#[derive(Component, Default)]
pub(super) struct Asleep {
    delay: f32,
    variant: usize,
    idle: bool,
    crawler: bool,
    wake: bool,
    age: f32,
    bump: f32,
    ending: Option<f32>,
}

const IDLE: [&str; 7] = [
    "ai_zombie_inert_v4",
    "ai_zombie_inert_v6",
    "ai_zombie_inert_stagger_v1",
    "ai_zombie_inert_stagger_v2",
    "ai_zombie_inert_stagger_v3",
    "ai_zombie_inert_stagger_v4",
    "ai_zombie_inert_circle_v1",
];

fn depot(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut sleepers: ResMut<Sleepers>,
    mut session: ResMut<Session>,
    game: Res<GameDefinition>,
) {
    if sleepers.start >= 0.1 {
        return;
    }
    sleepers.start += time.delta_secs();
    if sleepers.start < 0.1 {
        return;
    }
    let variants: Vec<_> = game
        .content
        .enemies
        .iter()
        .filter(|e| e.character_index.is_some())
        .collect();
    for site in game
        .sites
        .iter()
        .filter(|s| s.get("script_noteworthy") == "inert_location")
    {
        let Some(index) = session.spawn_index(variants.len()) else {
            return;
        };
        let enemy = variants[index];
        let mut pose = site.pose;
        pose.translation += body_center(enemy, false);
        let hp = game.rounds.health(session.round);
        let gait = session
            .difficulty
            .gait(&game.rounds, session.round, session.random());
        commands.spawn((
            SessionEntity,
            Name::new("Depot sleeper"),
            pose,
            Visibility::Inherited,
            Zombie::new(pose.translation, enemy.id.clone(), gait)
                .with_locomotion_seed(session.random()),
            Vitality::ordinary_actor(hp, hp).unwrap(),
            body_shape(enemy, false),
            PopulationKind::Ordinary,
            SpawnZone(ZoneId("zone.pri".into())),
            Asleep {
                variant: session.random() as usize % 2,
                ..default()
            },
        ));
        sleepers.spawned += 1;
    }
}

fn stun(
    mut commands: Commands,
    mut sleepers: ResMut<Sleepers>,
    mut session: ResMut<Session>,
    mut emp: MessageReader<EmpPulse>,
    enemies: Query<(Entity, &Transform, &Vitality, Has<Asleep>), With<Zombie>>,
    players: Query<(), With<Player>>,
) {
    for pulse in emp.read() {
        let mut pending = Vec::new();
        for (entity, pose, hp, sleeping) in &enemies {
            let d = pose.translation.distance_squared(pulse.center);
            if hp.state() == LifeState::ActorAlive && d <= (600. * INCH).powi(2) {
                pending.push((d, entity, sleeping));
            }
        }
        pending.sort_by(|a, b| a.0.total_cmp(&b.0));
        if players.contains(pulse.owner) {
            sleepers.largest_pulse = sleepers.largest_pulse.max(pending.len());
        }
        for (n, (_, entity, sleeping)) in pending.into_iter().enumerate() {
            if !sleeping {
                commands.entity(entity).insert(Asleep {
                    delay: n as f32 * 0.05,
                    variant: sleepers.next(&mut session),
                    ..default()
                });
            }
        }
    }
}

fn eyes(cue: &mut CueParameters, awake: bool) {
    cue.luminous_channel = Some((2, 1));
    cue.script_vectors[2] = [0., if awake { 3. } else { 0.25 }, 0., 0.];
    cue.script_available |= 1 << 2;
}

fn listen(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut session: ResMut<Session>,
    mut sleepers: ResMut<Sleepers>,
    players: Query<(&Player, &Transform, &SprintState)>,
    mut hits: MessageReader<DamageApplied>,
    mut blasts: MessageReader<RagdollExplosion>,
    awake: Query<(&Transform, &Vitality), (With<Zombie>, Without<Asleep>)>,
    mut dormant: Query<(
        Entity,
        &mut Zombie,
        &Transform,
        &Vitality,
        &mut Asleep,
        &mut CueParameters,
        Has<BoardingBus>,
    )>,
) {
    let dt = time.delta_secs();
    sleepers.fired = if sleepers.shots != session.shots {
        0.1
    } else {
        (sleepers.fired - dt).max(0.)
    };
    sleepers.shots = session.shots;
    if dormant.is_empty() {
        hits.clear();
        blasts.clear();
        return;
    }
    let Ok((player, body, sprint)) = players.single() else {
        return;
    };
    let player_feet = body.translation - Vec3::Y * player.height * 0.5;
    for hit in hits.read() {
        if hit.impact.source.id() != "weapon.emp_grenade_zm"
            && hit.impact.category != DamageCategory::Fire
            && let Ok((_, _, _, _, mut sleep, _, _)) = dormant.get_mut(hit.impact.target)
        {
            sleep.wake = true;
        }
    }
    let blasts: Vec<_> = blasts.read().map(|b| b.center).collect();
    for (id, mut zombie, pose, hp, mut sleep, mut cue, boarding) in &mut dormant {
        if hp.state() != LifeState::ActorAlive {
            commands.entity(id).remove::<Asleep>();
            continue;
        }
        sleep.delay -= dt;
        if sleep.delay > 0.
            || boarding
            || zombie.scripted_motion()
            || !sleep.idle && !zombie.completed_emerging()
        {
            continue;
        }
        let crawler = zombie.crawler();
        if !sleep.idle || sleep.crawler != crawler {
            sound(&mut commands, "zmb_zombie_go_inert", pose.translation);
            sleep.idle = true;
            sleep.crawler = crawler;
            zombie.transition(EnemyAnimation::Idle);
            zombie.tank_animation = Some(if crawler {
                format!("ai_zombie_crawl_inert_v{}", sleep.variant + 1)
            } else {
                IDLE[sleep.variant].into()
            });
            zombie.elapsed = 0.;
        }
        zombie.stunned = zombie.stunned.max(dt);
        zombie.elapsed += dt;
        sleep.age += dt;
        eyes(&mut cue, false);
        if let Some(remaining) = sleep.ending.as_mut() {
            *remaining -= dt;
            if *remaining <= 0. {
                zombie.tank_animation = None;
                zombie.elapsed = 0.;
                eyes(&mut cue, true);
                commands.entity(id).remove::<Asleep>();
                sleepers.woken += 1;
            }
            continue;
        }
        if sleep.age < 0.1 {
            continue;
        }
        let feet = pose.translation - Vec3::Y * if crawler { 0.35 } else { 0.85 };
        let distance = feet.distance_squared(player_feet);
        sleep.bump -= dt;
        if sleep.bump <= 0. {
            sleep.bump += 0.2;
            sleep.wake |= awake.iter().any(|(other, h)| {
                h.state() == LifeState::ActorAlive
                    && pose.translation.distance_squared(other.translation) < (36. * INCH).powi(2)
            });
        }
        if !sleep.wake
            && distance >= (64. * INCH).powi(2)
            && (!sprint.sprinting || distance >= (600. * INCH).powi(2))
            && (sleepers.fired == 0. || distance >= (2400. * INCH).powi(2))
            && !blasts
                .iter()
                .any(|p| p.distance_squared(feet) < (2400. * INCH).powi(2))
        {
            continue;
        }
        let draw = session.random();
        let variant = match (crawler, zombie.gait) {
            (false, Gait::Walk) => [1, 2, 3, 8][draw as usize % 4],
            (false, Gait::Run) => 4 + draw % 2,
            (false, Gait::Sprint) => 6 + draw % 2,
            (true, Gait::Walk) => 5,
            (true, Gait::Run) => 1 + draw % 2,
            (true, Gait::Sprint) => 3 + draw % 2,
        };
        let prefix = if crawler { "crawl_" } else { "" };
        let animation = format!("ai_zombie_{prefix}inert_2_awake_v{variant}");
        zombie.tank_animation = Some(animation);
        zombie.elapsed = 0.;
        sleep.ending = Some(
            game.content
                .enemies
                .iter()
                .find(|e| e.id == zombie.definition)
                .and_then(|e| zombie.animation_clip(e, &game))
                .map_or(0., |c| c.seconds),
        );
        sound(&mut commands, "zmb_zombie_end_inert", pose.translation);
    }
}

#[cfg(feature = "dev-tools")]
pub(super) fn inspect(world: &mut World, result: &mut serde_json::Value) {
    let dormant = world.query::<&Asleep>().iter(world).count();
    let s = world.resource::<Sleepers>();
    result["sleepers"] = serde_json::json!({"spawned":s.spawned,"woken":s.woken,
        "dormant":dormant,"largest_pulse":s.largest_pulse});
}
