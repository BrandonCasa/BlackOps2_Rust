//! Capture defenders and raid attackers use the same emergence and attack points.
use super::{GeneratorAttacker, GeneratorState, Generators};
use crate::{
    assets::GameDefinition,
    enemies::{EnemyGoal, Zombie, body_center, body_shape},
    gameplay::{Session, SessionEntity},
    life::{LifeState, Vitality},
    origins::{ContentId, GeneratorDefinition},
    player::Player,
    rounds::{Gait, PopulationKind},
};
use avian3d::prelude::ColliderDisabled;
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Component)]
pub(super) struct CaptureRetirement(Timer);

#[derive(Component)]
pub struct GeneratorDefender {
    pub generator: ContentId,
    attack_point: Option<usize>,
    scan: f32,
    acquired_player: bool,
}
impl GeneratorDefender {
    pub(crate) fn new(generator: ContentId) -> Self {
        Self {
            generator,
            attack_point: None,
            scan: 0.,
            acquired_player: false,
        }
    }
}

pub(super) enum Role {
    Defender,
    Raider,
}

impl Generators {
    fn emergence_index(
        &mut self,
        id: &ContentId,
        count: usize,
        session: &mut Session,
    ) -> Option<usize> {
        let used = self.used_emergence.entry(id.clone()).or_default();
        if used.len() >= count {
            used.clear();
        }
        let index = session.choose_spawn((0..count).filter(|index| !used.contains(index)))?;
        used.insert(index);
        Some(index)
    }

    pub(super) fn spawn_guard(
        &mut self,
        commands: &mut Commands,
        game: &GameDefinition,
        session: &mut Session,
        site: &GeneratorDefinition,
        role: Role,
    ) -> bool {
        let Some(enemy) = game.content.enemy(&site.capture_enemy) else {
            return false;
        };
        let Some(index) = self.emergence_index(&site.id, site.emergence.len(), session) else {
            return false;
        };
        let spot = &site.emergence[index];
        let position = Vec3::from_array(spot.position) + body_center(enemy, false);
        let rotation = Quat::from_rotation_y(spot.yaw);
        let health = game.rounds.health(session.round);
        let Ok(health) = Vitality::ordinary_actor(health, health) else {
            return false;
        };
        let mut zombie = match role {
            Role::Defender => {
                let seed = session.random();
                let gait = match session.difficulty.gait(&game.rounds, session.round, seed) {
                    Gait::Walk => Gait::Run,
                    gait => gait,
                };
                Zombie::new(position, enemy.id.clone(), gait).with_locomotion_seed(session.random())
            }
            Role::Raider => Zombie::new(position, enemy.id.clone(), Gait::Sprint),
        };
        let rise = enemy
            .traversals
            .get("rise")
            .and_then(|profiles| profiles.first());
        if let Some(rise) = rise {
            zombie = zombie.dug_rising(rise, rotation);
        }
        let mut actor = commands.spawn((
            SessionEntity,
            zombie,
            body_shape(enemy, false),
            health,
            PopulationKind::GeneratorDefender,
            Transform::from_translation(position).with_rotation(rotation),
            Visibility::Inherited,
        ));
        if rise.is_some() {
            actor.insert(ColliderDisabled);
        }
        match role {
            Role::Defender => actor.insert((
                GeneratorDefender::new(site.id.clone()),
                Name::new("Generator defender"),
            )),
            Role::Raider => actor.insert((
                GeneratorAttacker::default(),
                Name::new("Generator attacker"),
            )),
        };
        true
    }
}

pub(super) fn attack_slots<'a>(
    site: &'a GeneratorDefinition,
    used: &'a BTreeSet<usize>,
) -> impl Iterator<Item = usize> + Clone + 'a {
    let preferred = if used.range(0..4).count() < 3 {
        0..4
    } else if used.range(4..8).next().is_none() {
        4..8
    } else if used.range(8..12).next().is_none() {
        8..12
    } else {
        0..site.attack_points.len()
    };
    let available = move |index: &usize| {
        !used.contains(index)
            && site
                .attack_points
                .get(*index)
                .is_some_and(|p| !p.inaccessible)
    };
    let range = if preferred.clone().any(|i| available(&i)) {
        preferred
    } else {
        0..site.attack_points.len()
    };
    range.filter(available)
}

impl crate::origins::GeneratorAttackPoint {
    pub(super) fn goal(&self, center: Vec3) -> EnemyGoal {
        EnemyGoal {
            position: Vec3::from_array(self.position) + center,
            face: Vec3::from_array(self.face) + center,
            radius: 0.762,
        }
    }
}

pub(super) fn defender_intent(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    definition: Res<GameDefinition>,
    mut session: ResMut<Session>,
    players: Query<(&Player, &Transform, &Vitality)>,
    mut defenders: Query<
        (
            Entity,
            &mut GeneratorDefender,
            &Zombie,
            &Vitality,
            Option<&EnemyGoal>,
        ),
        Without<Player>,
    >,
) {
    let mut claimed = BTreeMap::<ContentId, BTreeSet<usize>>::new();
    for (_, guard, _, health, _) in &defenders {
        if health.state() == LifeState::ActorAlive
            && let Some(index) = guard.attack_point
        {
            claimed
                .entry(guard.generator.clone())
                .or_default()
                .insert(index);
        }
    }
    for (entity, mut guard, zombie, health, current_goal) in &mut defenders {
        if health.state() != LifeState::ActorAlive || !zombie.completed_emerging() {
            continue;
        }
        guard.scan -= time.delta_secs();
        if guard.scan > 0. {
            continue;
        }
        let Some(d) = definition.content.generator(&guard.generator) else {
            continue;
        };
        let Some(p) = definition.content.placement(&d.placement) else {
            continue;
        };
        let origin = Vec3::from_array(p.position);
        guard.acquired_player |= players
            .iter()
            .any(|(_, _, health)| health.state() == LifeState::Standing);
        if players.iter().any(|(player, t, v)| {
            v.state() == LifeState::Standing
                && (t.translation - Vec3::Y * (player.height * 0.5)).distance_squared(origin)
                    < (700. * 0.0254_f32).powi(2)
        }) {
            if let Some(index) = guard.attack_point.take() {
                claimed
                    .entry(guard.generator.clone())
                    .or_default()
                    .remove(&index);
            }
            guard.scan = 0.5;
            if current_goal.is_some() {
                commands.entity(entity).remove::<EnemyGoal>();
            }
        } else if guard.acquired_player {
            let used = claimed.entry(guard.generator.clone()).or_default();
            let index = if let Some(index) = guard.attack_point {
                index
            } else {
                let Some(index) = session.choose_spawn(attack_slots(d, used)) else {
                    continue;
                };
                used.insert(index);
                guard.attack_point = Some(index);
                index
            };
            let Some(point) = d.attack_points.get(index) else {
                continue;
            };
            let Some(enemy) = definition.content.enemy(&zombie.definition) else {
                continue;
            };
            let center = body_center(enemy, zombie.crawler());
            let goal = point.goal(center);
            guard.scan = 0.2 + 1.3 * (session.random() as f64 / u32::MAX as f64) as f32;
            if current_goal != Some(&goal) {
                commands.entity(entity).insert(goal);
            }
        }
    }
}
pub(super) fn retire_excess(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut generators: ResMut<Generators>,
    definition: Res<GameDefinition>,
    mut session: ResMut<Session>,
    actors: Query<(Entity, &Vitality, &PopulationKind, &Zombie, &Transform)>,
    mut retiring: Query<(Entity, &mut CaptureRetirement)>,
    mut barriers: ResMut<crate::barriers::Barriers>,
) {
    for (entity, mut retirement) in &mut retiring {
        if retirement.0.tick(time.delta()).is_finished() {
            commands.entity(entity).despawn();
        }
    }
    if !generators.retirement_pending {
        return;
    }
    let mut candidates = actors
        .iter()
        .filter_map(|(entity, health, kind, zombie, pose)| {
            (health.state() == LifeState::ActorAlive && *kind == PopulationKind::Ordinary)
                .then_some((entity, zombie, pose))
        });
    let count = candidates.clone().count();
    let cap = (definition.rounds.ordinary_cap as usize).saturating_sub(generators.reserve());
    if count <= cap {
        generators.retirement_pending = false;
        return;
    }
    if !generators.retirement_clock.tick(time.delta()).is_finished() {
        return;
    }
    generators.retirement_clock = Timer::from_seconds(0.1, TimerMode::Once);
    let Some((entity, zombie, pose)) = candidates.nth(session.random() as usize % count) else {
        return;
    };
    capture_retirement_fx(&mut commands, &definition, zombie, pose);
    barriers.release(entity);
    commands.entity(entity).remove::<Vitality>().insert((
        CaptureRetirement(Timer::from_seconds(0.1, TimerMode::Once)),
        ColliderDisabled,
    ));
}

fn capture_retirement_fx(
    commands: &mut Commands,
    game: &GameDefinition,
    zombie: &Zombie,
    pose: &Transform,
) {
    if let Some(profile) = game.content.enemy(&zombie.definition) {
        crate::native_fx::emit(
            commands,
            "maps/zombie_alcatraz/fx_alcatraz_afterlife_zmb_tport",
            Transform::from_translation(pose.translation - body_center(profile, false)),
        );
    }
}

pub(super) fn clear_defenders(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    definition: Res<GameDefinition>,
    mut generators: ResMut<Generators>,
    mut defenders: Query<
        (&mut Vitality, &GeneratorDefender, &Zombie, &Transform),
        With<PopulationKind>,
    >,
) {
    for (id, site) in &mut generators.sites {
        if site.state == GeneratorState::Capturing
            || !site.cleanup_clock.tick(time.delta()).is_finished()
        {
            continue;
        }
        for (mut health, guard, zombie, pose) in &mut defenders {
            if guard.generator != *id || health.state() != LifeState::ActorAlive {
                continue;
            }
            if let Ok(damage) =
                crate::life::ResolvedDamage::new(health.current().unwrap_or(1).saturating_add(100))
            {
                capture_retirement_fx(&mut commands, &definition, zombie, pose);
                let _ = health.apply(damage);
                site.cleanup_clock = Timer::from_seconds(0.1, TimerMode::Once);
            }
            break;
        }
    }
}
pub(super) fn defenders(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    definition: Res<GameDefinition>,
    mut generators: ResMut<Generators>,
    mut session: ResMut<Session>,
    actors: Query<
        (
            &Vitality,
            Option<&GeneratorDefender>,
            Has<PopulationKind>,
            Has<crate::enemies::ActorCorpse>,
        ),
        (With<Zombie>, With<Transform>),
    >,
) {
    generators.spawn_clock -= time.delta_secs();
    if generators.spawn_clock > 0. {
        return;
    }
    generators.spawn_clock = 0.5;
    let Some((id, _)) = generators
        .sites
        .iter()
        .find(|(_, s)| s.state == GeneratorState::Capturing)
    else {
        return;
    };
    // Sandbox enemies have no population and do not occupy a wave slot.
    let (mut actors_alive, mut guarding) = (0, 0);
    for (health, guard, counted, corpse) in &actors {
        actors_alive += usize::from(!corpse);
        if counted
            && health.state() == LifeState::ActorAlive
            && guard.is_some_and(|guard| &guard.generator == id)
        {
            guarding += 1;
        }
    }
    if guarding >= 4 || actors_alive >= definition.rounds.actor_cap as usize {
        return;
    }
    if let Some(site) = definition.content.generator(id)
        && generators.spawn_guard(
            &mut commands,
            &definition,
            &mut session,
            site,
            Role::Defender,
        )
    {
        generators.defenders_admitted += 1;
    }
}

#[test]
fn emergence_consumes_each_site_once_per_cycle_and_skips_empty_lists() {
    let mut generators = Generators::default();
    let mut session = Session::default();
    let seed = session.seed;
    let sites = &crate::test_support::GAME.content.generators;
    assert_eq!(
        generators.emergence_index(&sites[0].id, 0, &mut session),
        None
    );
    assert_eq!((session.seed, session.spawn_cursor), (seed, 0));
    for site in sites {
        let n = site.emergence.len();
        for _ in 0..2 {
            let positions = (0..n)
                .map(|_| {
                    generators
                        .emergence_index(&site.id, n, &mut session)
                        .unwrap()
                })
                .collect::<BTreeSet<_>>();
            assert!(positions.into_iter().eq(0..n));
        }
        let mut used = BTreeSet::new();
        while let Some(slot) = session.choose(attack_slots(site, &used)) {
            assert!(!site.attack_points[slot].inaccessible && used.insert(slot));
        }
        assert_eq!(
            used.len(),
            site.attack_points
                .iter()
                .filter(|p| !p.inaccessible)
                .count()
        );
    }
    assert_eq!(
        session.spawn_cursor,
        sites.iter().map(|s| s.emergence.len() * 2).sum::<usize>()
    );
}

#[test]
fn guards_only_disable_collision_during_an_actual_rise() {
    use crate::test_support::{ACTORS, GAME};
    let mut game = GAME.clone();
    let site = &game.content.generators[0];
    let enemy = ACTORS
        .enemies
        .iter()
        .find(|e| e.id == site.capture_enemy)
        .unwrap();
    game.content.enemies.push(enemy.clone());
    for rising in [true, false] {
        if !rising {
            game.content.enemies[0]
                .traversals
                .get_mut("rise")
                .unwrap()
                .clear();
        }
        for role in [Role::Defender, Role::Raider] {
            let mut world = World::new();
            let mut session = Session::default();
            let raider = matches!(role, Role::Raider);
            assert!(Generators::default().spawn_guard(
                &mut world.commands(),
                &game,
                &mut session,
                site,
                role
            ));
            world.flush();
            let (actor, disabled, attacking) = world
                .query::<(&Zombie, Has<ColliderDisabled>, Has<GeneratorAttacker>)>()
                .single(&world)
                .unwrap();
            assert_eq!(
                (disabled, actor.completed_emerging(), attacking),
                (rising, !rising, raider)
            );
            assert_ne!(actor.gait, Gait::Walk);
            let mut expected = Session::default();
            for _ in 0..if raider { 1 } else { 3 } {
                expected.random();
            }
            assert_eq!((session.seed, session.spawn_cursor), (expected.seed, 1));
        }
    }
}
