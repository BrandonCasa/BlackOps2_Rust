use crate::{
    assets::GameDefinition,
    enemies::{self, ActorCorpse},
    gameplay::{Navigation, Session, SessionEntity, Zombie},
    life::{LifeState, Vitality},
    player::Player,
    quests::QuestStage,
    session::SessionId,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Copy, Clone, Message)]
pub struct RoundStarted {
    pub(crate) session: SessionId,
    pub round: u32,
}

#[derive(Copy, Clone, Message)]
pub struct RoundEnding {
    pub(crate) session: SessionId,
    pub round: u32,
}

fn corpse_cap() -> u8 {
    8
}

fn cadence() -> f32 {
    0.05
}

#[derive(Clone, serde::Deserialize)]
pub struct RoundProfile {
    pub health_start: u32,
    pub health_increase: u32,
    pub health_multiplier: f64,
    pub exponential_round: u32,
    pub population_base: u32,
    pub solo_population_increment: f64,
    pub population_round_divisor: u32,
    pub population_acceleration_round: u32,
    pub population_acceleration: f64,
    pub early_population: [f64; 5],
    pub ordinary_cap: u32,
    pub actor_cap: u32,
    #[serde(default = "corpse_cap")]
    pub corpse_limit: u8,
    #[serde(default = "cadence")]
    pub actor_think_seconds: f32,
    pub spawn_seconds: f32,
    pub spawn_decay: f32,
    pub minimum_spawn_seconds: f32,
    pub initial_spawn_seconds: f32,
    pub first_spawn_seconds: f32,
    pub between_round_seconds: f32,
    pub speed_multiplier: u32,
    pub speed_random_band: u32,
    pub gait_thresholds: [u32; 2],
}

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub enum Gait {
    Walk,
    Run,
    Sprint,
}

impl RoundProfile {
    pub fn health(&self, round: u32) -> u32 {
        let mut hp = self.health_start;
        for level in 2..=round.min(255) {
            let gain = if level < self.exponential_round {
                self.health_increase
            } else {
                (self.health_multiplier * hp as f64) as u32
            };
            let next = hp.saturating_add(gain);
            if next > i32::MAX as u32 {
                break;
            }
            hp = next;
        }
        hp
    }
    pub fn population(&self, round: u32) -> u32 {
        let n = round.clamp(1, 255);
        let x = n as f64;
        let factor = if n < self.population_acceleration_round {
            1.
        } else {
            x * self.population_acceleration
        };
        let scale = (x / self.population_round_divisor as f64).max(1.) * factor;
        let count = self
            .population_base
            .saturating_add((scale * self.solo_population_increment) as u32);
        (count as f64
            * self
                .early_population
                .get(n as usize - 1)
                .copied()
                .unwrap_or(1.)) as u32
    }
    pub fn gait(&self, round: u32, random: u32) -> Gait {
        let speed = match round {
            0 | 1 => 1,
            _ => self.speed_multiplier.saturating_mul(round.min(255) - 1),
        };
        let value = speed.saturating_add(random % self.speed_random_band);
        match self.gait_thresholds {
            [a, _] if value <= a => Gait::Walk,
            [_, b] if value <= b => Gait::Run,
            _ => Gait::Sprint,
        }
    }
    pub fn spawn_delay(&self, round: u32) -> f32 {
        let mut t = self.spawn_seconds;
        for _ in 2..=round.min(255) {
            t = self.spawn_decay * t;
            if t <= self.minimum_spawn_seconds {
                return self.minimum_spawn_seconds;
            }
        }
        t
    }
}

#[derive(Debug, Eq, PartialEq, Default, Copy, Clone, Component)]
pub enum PopulationKind {
    #[default]
    Ordinary,
    Special,
    GeneratorDefender,
}

#[derive(Component)]
pub struct SpawnZone(pub crate::origins::ZoneId);

#[derive(Default, Resource)]
pub struct Population {
    pub ordinary: usize,
    pub special: usize,
    pub defenders: usize,
}

impl Population {
    pub fn total(&self) -> usize {
        self.defenders + self.special + self.ordinary
    }
}

#[derive(Component)]
pub(crate) struct ReplacementHealth {
    pub current: u32,
    pub sequence: u64,
}

#[derive(Default, Resource)]
pub struct RoundEvidence {
    pub distance_checks: u64,
    pub retired: u64,
    pub requeued: u64,
    pub replacement_admissions: u64,
    pub attempts: u64,
    pub failed_admissions: u64,
    pub last_rejection: &'static str,
    pub budget_consumed_on_failure: u64,
    pub peak_ordinary: usize,
    pub cap_waits: u64,
    pub transitions: u32,
    pub intermission_seconds: f32,
    pub admitted: Vec<serde_json::Value>,
}

#[derive(Default)]
pub(crate) struct CharacterSelections {
    id: Option<SessionId>,
    seen: bool,
    usage: BTreeMap<String, [u64; 6]>,
}

impl Session {
    pub fn admitted_spawn(&mut self) -> bool {
        let Some(left) = self.pending.checked_sub(1) else {
            return false;
        };
        self.pending = left;
        true
    }
    pub fn round_complete(&self, living: usize) -> bool {
        living == 0 && self.pending == 0
    }
}

fn once(t: f32) -> Timer {
    Timer::from_seconds(t, TimerMode::Once)
}

pub(crate) fn advance(
    id: Res<SessionId>,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut run: ResMut<Session>,
    actors: Query<
        (
            &Vitality,
            &PopulationKind,
            Has<crate::panzer::Panzer>,
            &Transform,
            Option<&Zombie>,
        ),
        Without<ActorCorpse>,
    >,
    mut cmd: Commands,
    space: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    mut nav: ResMut<Navigation>,
    mut pop: ResMut<Population>,
    mut log: ResMut<RoundEvidence>,
    (mut start, mut end): (MessageWriter<RoundStarted>, MessageWriter<RoundEnding>),
    players: Query<&Transform, With<Player>>,
    gen_state: Res<crate::generators::Generators>,
    queue: Query<(Entity, &ReplacementHealth)>,
    (quest, waves, robots, mut history, dead, access): (
        Res<crate::quests::MainQuest>,
        Res<crate::panzer::PanzerWaves>,
        Res<crate::robots::Robots>,
        Local<CharacterSelections>,
        Query<Entity, With<ActorCorpse>>,
        Res<crate::access::ZoneAccess>,
    ),
) {
    if history.id != Some(*id) {
        *history = CharacterSelections {
            id: Some(*id),
            ..default()
        }
    }
    let p = &game.rounds;
    let round = run.round;
    let session = *id;
    *pop = default();
    let mut hidden = 0;
    for (h, k, boss, ..) in &actors {
        if h.state() != LifeState::ActorAlive {
            continue;
        }
        match k {
            PopulationKind::Special => {
                pop.special += 1;
                hidden += usize::from(boss && waves.awaiting_surface)
            }
            PopulationKind::GeneratorDefender => pop.defenders += 1,
            PopulationKind::Ordinary => pop.ordinary += 1,
        }
    }
    log.peak_ordinary = pop.ordinary.max(log.peak_ordinary);
    let active = pop.special + pop.ordinary;
    if let Some(wait) = &mut run.intermission {
        if !wait.tick(time.delta()).is_finished() {
            return;
        }
        log.transitions += 1;
        log.intermission_seconds = wait.elapsed_secs();
        run.spawn_timer = once(p.first_spawn_seconds);
        run.intermission = None;
        start.write(RoundStarted { round, session });
        info!("Round {} begins, budget {}", round, run.pending);
        return;
    }
    if (waves.awaiting_surface || waves.pending == 0) && run.round_complete(active - hidden) {
        end.write(RoundEnding { round, session });
        run.round = (round + 1).min(255);
        run.pending = p.population(run.round);
        run.intermission = Some(once(p.between_round_seconds));
        return;
    }
    let budget = run.pending;
    if !run.spawn_timer.tick(time.delta()).is_finished() || budget == 0 {
        return;
    }
    if !history.seen && round == 1 {
        if players.single().is_err() {
            return;
        }
        start.write(RoundStarted { round, session });
        history.seen = true
    }
    let reserved = gen_state.reserve()
        + 2 * usize::from(robots.triple_active)
        + usize::from(quest.enabled && quest.stage == QuestStage::RecoverDrone);
    let full = active >= (p.ordinary_cap as usize).saturating_sub(reserved);
    if full || actors.iter().count() + dead.iter().count() >= p.actor_cap as usize {
        if !full {
            for e in &dead {
                cmd.entity(e).despawn();
            }
        }
        run.spawn_timer = once(0.1);
        log.cap_waits += 1;
        return;
    }
    let delay = p.spawn_delay(round);
    run.spawn_timer = once(delay);
    log.attempts += 1;
    let retry = queue.iter().min_by_key(|(_, r)| r.sequence);
    let result = (|| {
        players.single().map_err(|_| "player")?;
        let mut site = nav
            .choose_spawn(&mut run)
            .ok_or("active spawn opportunity")?
            .clone();
        let probe = game.tuning.physics.ground_probe;
        let lift = probe + game.tuning.step_height;
        let filter = crate::environment::actor_solids(&sensors);
        let ray = site.position + Vec3::Y * lift;
        let hit = space
            .cast_ray_predicate(ray, Dir3::NEG_Y, lift + 3.9, false, &filter, &|e| {
                site.rising || !(players.contains(e) || actors.contains(e))
            })
            .ok_or("supporting floor")?;
        if hit.normal.y < 0.5 {
            return Err("floor slope");
        }
        let feet = spawn_feet(site.position, site.rising, ray.y - hit.distance, probe);
        let pool: Vec<_> = game
            .content
            .enemies
            .iter()
            .filter(|v| match game.map {
                crate::maps::MapId::Origins => v.family == "german",
                _ => v.character_index.is_some(),
            })
            .collect();
        let first = *pool.first().ok_or("ordinary enemy definitions")?;
        let center = feet + enemies::body_center(first, false);
        for (h, _, _, pose, z) in &actors {
            if h.state() != LifeState::ActorAlive {
                continue;
            }
            let d = center - pose.translation;
            if (d.y.abs() < 1. && d.xz().length_squared() < 0.5625)
                || z.is_some_and(|a| a.reserves(center))
            {
                return Err("occupied spawn");
            }
        }
        let collider = enemies::body_shape(first, false);
        let pos = enemies::resolve_floor_overlap(&space, &collider, center, &filter, &game.tuning)
            .ok_or("spawn collision")?;
        let max = p.health(round);
        let hp = Vitality::ordinary_actor(retry.map_or(max, |(_, r)| r.current), max)
            .map_err(|_| "health")?;
        let types: BTreeSet<_> = pool.iter().map(|v| v.archetype.as_str()).collect();
        let class = types
            .iter()
            .nth(run.random() as usize % types.len())
            .ok_or("archetype")?;
        let family: Vec<_> = pool.into_iter().filter(|v| v.archetype == *class).collect();
        let usage = history
            .usage
            .entry(family[0].character_group.clone())
            .or_default();
        let mut indices: Vec<_> = family.iter().filter_map(|v| v.character_index).collect();
        indices.sort_unstable();
        indices.dedup();
        let low = indices
            .iter()
            .map(|&i| usage[i as usize])
            .min()
            .ok_or("archetype")?;
        indices.retain(|&i| usage[i as usize] == low);
        let index = indices[run.random() as usize % indices.len()];
        let choices: Vec<_> = family
            .into_iter()
            .filter(|v| v.character_index == Some(index))
            .collect();
        let v = choices[run.random() as usize % choices.len()];
        let gates: Vec<_> = game
            .access
            .spawners
            .iter()
            .filter(|g| g.archetype == v.archetype)
            .collect();
        let gate = *gates
            .get(run.random() as usize % gates.len().max(1))
            .ok_or("native spawner")?;
        let route = if site.find_flesh {
            None
        } else {
            Some(
                nav.choose_entrance(&site, gate, &access, &mut run)
                    .ok_or("open entrance route")?,
            )
        };
        site.position = feet;
        let difficulty = run.difficulty;
        let gait = difficulty.gait(p, round, run.random());
        Ok((site, gate, route, v, index, pos, collider, hp, gait))
    })();
    let (site, gate, route, v, index, pos, collider, hp, gait) = match result {
        Ok(data) => data,
        Err(reason) => {
            log.last_rejection = reason;
            log.failed_admissions += 1;
            log.budget_consumed_on_failure += u64::from(run.pending != budget);
            return;
        }
    };
    log.last_rejection = "none";
    if !run.admitted_spawn() {
        return;
    }
    history.usage.entry(v.character_group.clone()).or_default()[index as usize] += 1;
    if let Some((e, _)) = retry {
        log.replacement_admissions += 1;
        cmd.entity(e).despawn();
    }
    if log.admitted.len() < 256 {
        log.admitted.push(serde_json::json!({
            "round": round,
            "position": pos.to_array(),
            "time": time.elapsed_secs_f64(),
            "health": hp.current(),
            "maximum_health": hp.maximum(),
            "spawn_delay": delay,
            "gait": format!("{gait:?}"),
            "pending_before": budget,
            "pending_after": run.pending,
            "spawn_source": site.source,
            "spawn_zone": site.zone,
            "rising_source": site.rising
        }));
    }
    let rise =
        (site.rising && v.traversals.get("rise").is_some_and(|a| !a.is_empty())).then_some(0);
    let z = Zombie::new(pos, v.id.clone(), gait)
        .with_locomotion_seed(run.random())
        .source_spawn(gate, &site, route, rise);
    let mut actor = cmd.spawn((
        SessionEntity,
        Name::new("Original zombie"),
        Transform::from_translation(pos),
        Visibility::Hidden,
        ColliderDisabled,
        collider,
        z,
        hp,
        SpawnZone(site.zone),
        PopulationKind::Ordinary,
    ));
    if quest.stage == QuestStage::UpgradeFists {
        actor.insert(crate::finale::FistCandidate::default());
    }
}

fn spawn_feet(marker: Vec3, rising: bool, floor_y: f32, clearance: f32) -> Vec3 {
    if rising {
        // Buried risers use their authored origin for the emergence animation.
        marker
    } else {
        marker.with_y(floor_y + clearance)
    }
}

#[test]
fn spawn_delay_reaches_its_floor_without_undershooting() {
    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let profile = &game.rounds;
    let mut previous = profile.spawn_delay(1);
    assert_eq!(previous, profile.spawn_seconds);
    for round in 2..=255 {
        let delay = profile.spawn_delay(round);
        assert!(
            (profile.minimum_spawn_seconds..=previous).contains(&delay),
            "round {round}: {delay}"
        );
        previous = delay;
    }
    assert_eq!(previous, profile.minimum_spawn_seconds);
}

#[test]
fn ordinary_spawn_uses_floor_hit_while_riser_keeps_its_buried_origin() {
    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let feet = |id: &str, floor_y: f32| {
        let spawn = game.access.spawns.iter().find(|s| s.id == id).unwrap();
        spawn_feet(
            Vec3::from_array(spawn.position),
            spawn.rising,
            floor_y,
            game.tuning.physics.ground_probe,
        )
    };
    // This starting approach's marker is 28 inches above the solid floor.
    let walked = feet("spawn.4e8480f5", -8.3312);
    assert!(walked.abs_diff_eq(Vec3::new(76.4032, -8.3058, -105.664), 0.0001));
    // Below Pack-a-Punch the marker-height hull hits the low ceiling.
    // These are the floor and overhead collision planes at each marker.
    let standing_height = 1.8288;
    for (id, floor, ceiling) in [
        ("spawn.bdce8215", 2.032, 4.3688),
        ("spawn.577ba687", 2.032, 4.3688),
        ("spawn.2f67c412", 4.572, 6.7056),
        ("spawn.b4ef7dee", 4.572, 6.7056),
        ("spawn.d6d631fe", 4.572, 6.604),
    ] {
        let marker = game.access.spawns.iter().find(|s| s.id == id).unwrap();
        assert!(marker.position[1] + standing_height > ceiling);
        let y = feet(id, floor).y;
        assert!(y > floor && y + standing_height < ceiling, "{id}");
    }
    let buried = feet("spawn.35bb494d", -9.3917);
    assert!(buried.abs_diff_eq(Vec3::new(69.9008, -9.5504, -144.6784), 0.0001));
}
