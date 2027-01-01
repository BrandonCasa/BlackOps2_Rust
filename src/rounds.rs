mod roster;
use crate::{
    assets::GameDefinition,
    gameplay::{Navigation, Session, SessionEntity, Zombie},
    life::{LifeState, Vitality},
    player::Player,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::Deserialize;

#[derive(Message, Clone, Copy)]
pub struct RoundStarted {
    pub(crate) session: crate::session::SessionId,
    pub round: u32,
}

#[derive(Message, Clone, Copy)]
pub struct RoundEnding {
    pub(crate) session: crate::session::SessionId,
    pub round: u32,
}

#[derive(Clone, Deserialize)]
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
    #[serde(default = "native_corpse_limit")]
    pub corpse_limit: u8,
    #[serde(default = "native_actor_think_seconds")]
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
fn native_corpse_limit() -> u8 {
    8
}
fn native_actor_think_seconds() -> f32 {
    0.05
}
impl RoundProfile {
    pub fn health(&self, round: u32) -> u32 {
        let mut health = self.health_start;
        for r in 2..=round.clamp(1, 255) {
            let increment = if r >= self.exponential_round {
                (health as f64 * self.health_multiplier) as u32
            } else {
                self.health_increase
            };
            let Some(next) = health
                .checked_add(increment)
                .filter(|v| *v <= i32::MAX as u32)
            else {
                return health;
            };
            health = next;
        }
        health
    }
    pub fn population(&self, round: u32) -> u32 {
        let round = round.clamp(1, 255);
        let mut multiplier = (round as f64 / self.population_round_divisor as f64).max(1.);
        if round >= self.population_acceleration_round {
            multiplier *= round as f64 * self.population_acceleration;
        }
        let base = self
            .population_base
            .saturating_add((self.solo_population_increment * multiplier) as u32);
        if round <= self.early_population.len() as u32 {
            (base as f64 * self.early_population[(round - 1) as usize]) as u32
        } else {
            base
        }
    }
    pub fn spawn_delay(&self, round: u32) -> f32 {
        let mut delay = self.spawn_seconds;
        for _ in 1..round.clamp(1, 255) {
            delay *= self.spawn_decay;
            if delay <= self.minimum_spawn_seconds {
                return self.minimum_spawn_seconds;
            }
        }
        delay
    }
    pub fn gait(&self, round: u32, random: u32) -> Gait {
        let base = if round <= 1 {
            1
        } else {
            round
                .clamp(1, 255)
                .saturating_sub(1)
                .saturating_mul(self.speed_multiplier)
        };
        let roll = base.saturating_add(random % self.speed_random_band);
        if roll <= self.gait_thresholds[0] {
            Gait::Walk
        } else if roll <= self.gait_thresholds[1] {
            Gait::Run
        } else {
            Gait::Sprint
        }
    }
}

#[test]
fn spawn_delay_reaches_its_floor_without_undershooting() {
    let game = &*crate::test_support::GAME;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gait {
    Walk,
    Run,
    Sprint,
}
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PopulationKind {
    #[default]
    Ordinary,
    Special,
    GeneratorDefender,
}
#[derive(Component)]
pub struct SpawnZone(pub crate::origins::ZoneId);
#[derive(Resource, Default)]
pub struct Population {
    pub ordinary: usize,
    pub special: usize,
    pub defenders: usize,
}
impl Population {
    pub fn total(&self) -> usize {
        self.ordinary + self.special + self.defenders
    }
}
#[derive(Component)]
pub(crate) struct ReplacementHealth {
    pub current: u32,
    pub sequence: u64,
}

#[derive(Resource, Default)]
pub struct RoundEvidence {
    pub retired: u64,
    pub requeued: u64,
    pub attempts: u64,
    pub failed_admissions: u64,
    pub last_rejection: &'static str,
    pub cap_waits: u64,
    #[cfg(feature = "dev-tools")]
    pub admitted: std::collections::VecDeque<serde_json::Value>,
}

#[cfg(feature = "dev-tools")]
impl RoundEvidence {
    fn admission(&mut self, spawn: serde_json::Value) {
        if self.admitted.len() == 8 {
            self.admitted.pop_front();
        }
        self.admitted.push_back(spawn);
    }
}

#[cfg(feature = "dev-tools")]
#[test]
fn late_rounds_report_the_last_eight_admissions() {
    let mut evidence = RoundEvidence::default();
    for i in 0..300 {
        evidence.admission(i.into());
    }
    assert_eq!(evidence.admitted.len(), 8);
    assert_eq!(evidence.admitted[0], 292);
    assert_eq!(evidence.admitted[7], 299);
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
fn ordinary_spawn_uses_floor_hit_while_riser_keeps_its_buried_origin() {
    let game = &*crate::test_support::GAME;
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

// Keep two native 48-inch clearances along the player's path through
// the half-second reveal. A barrier entry has its own protected approach.
fn clear_of_player(delta: Vec3, travel: Vec3) -> bool {
    let t = (delta.dot(travel) / travel.length_squared().max(f32::EPSILON)).clamp(0., 1.);
    (delta - travel * t).length_squared() >= (96. * 0.0254_f32).powi(2)
}

#[test]
fn a_ground_rise_requires_room_ahead_of_a_running_player() {
    let sprint = Vec3::X * (285. * 0.0254 * 0.55);
    assert!(!clear_of_player(Vec3::X * 1.7, Vec3::ZERO));
    assert!(!clear_of_player(Vec3::X * 5., sprint));
    assert!(clear_of_player(-Vec3::X * 5., sprint));
    assert!(clear_of_player(Vec3::Y * 3., sprint));
    assert!(clear_of_player(Vec3::Z * 3., sprint));
}

// A vehicle's triangle mesh leaves empty space under the chassis and
// inside the cabin. Neither is valid ground for an emerging actor.
fn under_vehicle(pose: &Transform, hull: &Collider, position: Vec3, body: &Collider) -> bool {
    let rotation = pose.rotation.inverse();
    let bounds = body.aabb(rotation * (position - pose.translation), rotation, 0.);
    hull.aabb(Vec3::ZERO, Quat::IDENTITY, 0.)
        .intersects(&bounds)
}

#[test]
fn spawn_clearance_tracks_the_turned_vehicle_and_the_zombie_width() {
    let pose = Transform::from_xyz(10., 1., 20.).with_rotation(Quat::from_rotation_y(0.8));
    let hull = Collider::cuboid(12., 4., 3.6);
    let body = Collider::capsule(0.38, 1.);
    let blocked = |local| under_vehicle(&pose, &hull, pose.transform_point(local), &body);
    assert!(blocked(Vec3::new(5., -2.5, 0.)));
    assert!(blocked(Vec3::new(4., 0., 2.)));
    assert!(!blocked(Vec3::new(4., 0., 2.4)));
    assert!(!blocked(Vec3::new(0., -4., 0.)));
}

pub(crate) fn advance(
    session_id: Res<crate::session::SessionId>,
    time: Res<Time<Fixed>>,
    definition: Res<GameDefinition>,
    mut session: ResMut<Session>,
    enemies: Query<
        (
            Has<crate::panzer::Panzer>,
            &Vitality,
            &PopulationKind,
            &Transform,
            Option<&Zombie>,
        ),
        Without<crate::enemies::ActorCorpse>,
    >,
    mut commands: Commands,
    query: SpatialQuery,
    sensors: crate::environment::SceneSensors,
    mut navigation: ResMut<Navigation>,
    mut population: ResMut<Population>,
    mut evidence: ResMut<RoundEvidence>,
    events: (MessageWriter<RoundStarted>, MessageWriter<RoundEnding>),
    players: Query<(&Player, &Transform)>,
    generators: Res<crate::generators::Generators>,
    replacements: Query<(Entity, &ReplacementHealth)>,
    special: (
        Res<crate::quests::MainQuest>,
        Res<crate::panzer::PanzerWaves>,
        Res<crate::robots::Robots>,
        Local<roster::Roster>,
        Query<Entity, With<crate::enemies::ActorCorpse>>,
        Res<crate::access::ZoneAccess>,
        Query<(&Transform, &Collider), With<crate::movement::platforms::PassengerDeck>>,
    ),
) {
    let (mut started, mut ending) = events;
    let (quest, panzer_waves, robots, mut characters, corpses, access, decks) = special;
    if characters.session != Some(*session_id) {
        *characters = roster::Roster::new(*session_id, &definition);
    }
    *population = default();
    let mut waiting_panzers = 0;
    for (panzer, vitality, kind, _, _) in &enemies {
        if vitality.state() != LifeState::ActorAlive {
            continue;
        }
        match kind {
            PopulationKind::Ordinary => population.ordinary += 1,
            PopulationKind::Special => {
                population.special += 1;
                waiting_panzers += usize::from(panzer && panzer_waves.awaiting_surface);
            }
            PopulationKind::GeneratorDefender => population.defenders += 1,
        }
    }
    let profile = &definition.rounds;
    if let Some(timer) = session.intermission.as_mut() {
        timer.tick(time.delta());
        if timer.is_finished() {
            session.intermission = None;
            session.spawn_timer = Timer::from_seconds(profile.first_spawn_seconds, TimerMode::Once);
            started.write(RoundStarted {
                session: *session_id,
                round: session.round,
            });
            info!("Round {} begins, budget {}", session.round, session.pending);
        }
        return;
    }
    if session.round_complete(population.ordinary + population.special - waiting_panzers)
        && (panzer_waves.pending == 0 || panzer_waves.awaiting_surface)
    {
        ending.write(RoundEnding {
            session: *session_id,
            round: session.round,
        });
        session.round = (session.round + 1).min(255);
        session.pending = profile.population(session.round);
        session.intermission = Some(Timer::from_seconds(
            profile.between_round_seconds,
            TimerMode::Once,
        ));
        return;
    }
    session.spawn_timer.tick(time.delta());
    if session.pending == 0 || !session.spawn_timer.is_finished() {
        return;
    }
    if session.round == 1 && !characters.first_round_started {
        if players.single().is_err() {
            return;
        }
        characters.first_round_started = true;
        started.write(RoundStarted {
            session: *session_id,
            round: session.round,
        });
    }
    let reserve = generators.reserve()
        + usize::from(robots.triple_active) * 2
        + usize::from(quest.enabled && quest.stage == crate::quests::QuestStage::RecoverDrone);
    if population.ordinary + population.special
        >= (profile.ordinary_cap as usize).saturating_sub(reserve)
    {
        evidence.cap_waits += 1;
        session.spawn_timer = Timer::from_seconds(0.1, TimerMode::Once);
        return;
    }
    if enemies.iter().count() + corpses.iter().count() >= profile.actor_cap as usize {
        for entity in &corpses {
            commands.entity(entity).despawn();
        }
        evidence.cap_waits += 1;
        session.spawn_timer = Timer::from_seconds(0.1, TimerMode::Once);
        return;
    }
    session.spawn_timer = Timer::from_seconds(profile.spawn_delay(session.round), TimerMode::Once);
    evidence.attempts += 1;
    #[cfg(feature = "dev-tools")]
    let pending = session.pending;
    let replacement = replacements
        .iter()
        .min_by_key(|(_, health)| health.sequence);
    let candidate = (|| {
        let (player, pose) = players.single().map_err(|_| "player")?;
        let player_feet = pose.translation - Vec3::Y * (player.height * 0.5);
        let travel = player.velocity.with_y(0.) * 0.55;
        let forward = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
        let round = session.round;
        let mut admission = navigation
            .choose_spawn(&mut session, |spawn| {
                if !spawn.find_flesh {
                    return true;
                }
                if definition.map == crate::maps::MapId::DeadAir
                    && !crate::maps::dead_air::nearby_riser(player_feet, spawn.position, round)
                {
                    return false;
                }
                let delta = spawn.position - player_feet;
                // Prefer outside the forward cone within one second of sprinting.
                clear_of_player(delta, travel)
                    && (delta.length_squared() > definition.tuning.sprint_speed.powi(2)
                        || delta.dot(forward) < std::f32::consts::FRAC_1_SQRT_2 * delta.length())
            })
            .ok_or("active spawn opportunity")?
            .clone();
        let base = admission.position;
        let lift = definition.tuning.step_height + definition.tuning.physics.ground_probe;
        let solids = crate::environment::actor_solids(sensors);
        let floor = query
            .cast_ray_predicate(
                base + Vec3::Y * lift,
                Dir3::NEG_Y,
                3.9 + lift,
                false,
                &solids,
                &|entity| {
                    admission.rising || (!players.contains(entity) && !enemies.contains(entity))
                },
            )
            .ok_or("supporting floor")?;
        if floor.normal.y < 0.5 {
            return Err("floor slope");
        }

        let source_enemy = characters
            .source(&definition)
            .ok_or("ordinary enemy definitions")?;
        let feet = spawn_feet(
            base,
            admission.rising,
            base.y + lift - floor.distance,
            definition.tuning.physics.ground_probe,
        );
        if admission.find_flesh && !clear_of_player(feet - player_feet, travel) {
            return Err("player near open spawn");
        }
        let position = feet + crate::enemies::body_center(source_enemy, false);
        if enemies.iter().any(|(_, health, _, body, zombie)| {
            let delta = body.translation - position;
            health.state() == LifeState::ActorAlive
                && ((delta.xz().length_squared() < 0.5625 && delta.y.abs() < 1.)
                    || zombie.is_some_and(|z| z.reserves(position)))
        }) {
            return Err("occupied spawn");
        }
        let shape = crate::enemies::body_shape(source_enemy, false);
        if decks
            .iter()
            .any(|(pose, hull)| under_vehicle(pose, hull, position, &shape))
        {
            return Err("vehicle over spawn");
        }
        let position = crate::enemies::resolve_floor_overlap(
            &query,
            &shape,
            position,
            &solids,
            &definition.tuning,
        )
        .ok_or("spawn collision")?;
        let amount = profile.health(session.round);
        let health = Vitality::ordinary_actor(
            replacement.map_or(amount, |(_, health)| health.current),
            amount,
        )
        .map_err(|_| "health")?;
        let selected = characters.choose(&definition, &mut session)?;
        let entrance = if admission.find_flesh {
            None
        } else {
            Some(
                navigation
                    .choose_entrance(&admission, selected.spawner, &access, &mut session)
                    .ok_or("open entrance route")?,
            )
        };
        // Preserve the source marker for entrance selection, then animate to the grounded origin.
        admission.position = feet;
        let gait = session
            .difficulty
            .gait(profile, session.round, session.random());
        Ok((position, shape, health, selected, gait, admission, entrance))
    })();
    let (position, shape, health, selected, gait, admission, entrance) = match candidate {
        Ok(spawn) => spawn,
        Err(reason) => {
            evidence.last_rejection = reason;
            evidence.failed_admissions += 1;
            return;
        }
    };
    if !session.admitted_spawn() {
        return;
    }
    evidence.last_rejection = "none";
    characters.admit(&selected);
    if let Some((entity, _)) = replacement {
        commands.entity(entity).despawn();
    }
    #[cfg(feature = "dev-tools")]
    evidence.admission(serde_json::json!({
        "round": session.round, "health": health.current(), "maximum_health": health.maximum(),
        "gait": format!("{gait:?}"), "time": time.elapsed_secs_f64(), "position": position.to_array(),
        "spawn_source": admission.source, "spawn_zone": admission.zone, "rising_source": admission.rising,
        "spawn_delay": profile.spawn_delay(session.round), "pending_before": pending, "pending_after": session.pending,
    }));
    let rise = admission.rising
        && selected
            .enemy
            .traversals
            .get("rise")
            .is_some_and(|clips| !clips.is_empty());
    let zombie = Zombie::new(position, selected.enemy.id.clone(), gait)
        .with_locomotion_seed(session.random())
        .source_spawn(selected.spawner, &admission, entrance, rise.then_some(0));
    let mut actor = commands.spawn((
        zombie,
        shape,
        health,
        PopulationKind::Ordinary,
        SpawnZone(admission.zone),
        SessionEntity,
        Visibility::Hidden,
        avian3d::prelude::ColliderDisabled,
        Transform::from_translation(position),
        Name::new("Original zombie"),
    ));
    if quest.stage == crate::quests::QuestStage::UpgradeFists {
        actor.insert(crate::finale::FistCandidate::default());
    }
}

impl Session {
    pub fn admitted_spawn(&mut self) -> bool {
        if self.pending == 0 {
            return false;
        }
        self.pending -= 1;
        true
    }
    pub fn round_complete(&self, living: usize) -> bool {
        self.pending == 0 && living == 0
    }
}
