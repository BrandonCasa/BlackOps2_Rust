use super::{Survival, Survivor, Walker, collision, ordnance, survivors};
use crate::{
    access::{DoorBlocker, ZoneAccess},
    assets::GameDefinition,
    environment::actor_solids,
    gameplay::Session,
    hit_regions::Hitboxes,
    life::{LifeState, Vitality},
    navigation::Navigation,
    player::{MotionShape, capsule, slide_character},
    player_health::Recovery,
    rounds::Gait,
};
use avian3d::prelude::*;
use bevy::prelude::*;

const HEIGHT: f32 = 1.8;
const RADIUS: f32 = 0.31;
const CENTER: Vec3 = Vec3::new(0., HEIGHT * 0.5, 0.);

fn population(game: &GameDefinition, round: u32, players: usize) -> u32 {
    let solo = game.rounds.population(round);
    solo.saturating_add((solo / 2).saturating_mul(players.saturating_sub(1) as u32))
}

pub(super) fn rounds(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut survival: ResMut<Survival>,
    mut session: ResMut<Session>,
    players: Query<(Entity, &Survivor, &Transform, &Vitality)>,
    walkers: Query<(Entity, &Transform), With<Walker>>,
    mut access: ResMut<ZoneAccess>,
    blockers: Query<Entity, With<DoorBlocker>>,
    spatial: SpatialQuery,
) {
    let dt = time.delta_secs();
    if players.is_empty() || survival.over {
        survival.intermission = (survival.intermission - dt).max(0.);
        if !players.is_empty() && survival.intermission > 0. {
            return;
        }
        if survival.round == 0 {
            return;
        }
        for (entity, _) in &walkers {
            commands.entity(entity).despawn();
        }
        for (entity, player, _, _) in &players {
            commands
                .entity(entity)
                .insert(Survivor::spawn(player.id, player.name.clone(), &game));
        }
        if access.purchases > 0 {
            for entity in &blockers {
                commands.entity(entity).try_despawn();
            }
            *access = collision::initial_access(&game);
            commands.spawn_batch(collision::door_bodies(&game, &access));
        }
        *survival = default();
        *session = default();
        return;
    }
    if survival.remaining == 0 {
        if survival.round > 0 {
            if survival.intermission <= 0. {
                survival.intermission = game.rounds.between_round_seconds;
            }
            survival.intermission = (survival.intermission - dt).max(0.);
            if survival.intermission > 0. {
                return;
            }
        }
        survival.round += 1;
        if game.map == crate::maps::MapId::DeadAir {
            survival.salvage.get_or_insert_default();
        }
        survival.remaining = population(&game, survival.round, players.iter().count());
        session.round = survival.round;
        survival.next_spawn = if survival.round == 1 {
            game.rounds.initial_spawn_seconds
        } else {
            game.rounds.first_spawn_seconds
        };
        for (entity, s, _, life) in &players {
            if life.state() == LifeState::HumanTerminal {
                let mut player = Survivor::new(s.id, s.name.clone(), &game);
                player.kills = s.kills;
                commands.entity(entity).insert(player.into_bundle(&game));
            }
        }
    }
    survival.next_spawn -= dt;
    if survival.next_spawn > 0. {
        return;
    }
    let alive = walkers.iter().count() as u32;
    if alive >= survival.remaining.min(game.rounds.ordinary_cap) {
        return;
    }
    let standing = players
        .iter()
        .filter(|(_, _, _, life)| life.state() == LifeState::Standing)
        .map(|(_, _, pose, _)| pose.translation - CENTER);
    let count = standing.clone().count();
    if count == 0 {
        return;
    }
    let filter = actor_solids([]);
    let desired = 7. + 7. * session.fraction();
    let candidates = game
        .content
        .navigation_nodes
        .iter()
        .filter(|node| access.reachable.contains(&node.zone) || node.zone.0 == "zone.unassigned")
        .map(|node| Vec3::from_array(node.position))
        .chain(game.spawn_points.iter().copied().map(Vec3::from_array));
    // Rotate the first choice on each spawn. If a survivor has no usable
    // ground nearby, try the others before delaying the whole wave.
    let mut targets = standing
        .cycle()
        .skip(survival.serial as usize % count)
        .take(count);
    let best = targets.find_map(|target| {
        let mut best = None;
        let mut rating = f32::INFINITY;
        for point in candidates.clone() {
            let distance = point.distance(target);
            let score = (desired - distance).abs() + (target.y - point.y).abs() * 3.;
            if score >= rating || distance < 3. || distance > 42. {
                continue;
            }
            if players
                .iter()
                .any(|(_, _, pose, _)| point.distance_squared(pose.translation) < 9.)
                || walkers
                    .iter()
                    .any(|(_, pose)| point.distance_squared(pose.translation) < 1.)
            {
                continue;
            }
            let start = point + Vec3::Y;
            let Some(hit) = spatial.cast_ray(start, Dir3::NEG_Y, 3., false, &filter) else {
                continue;
            };
            if hit.normal.y < 0.55 {
                continue;
            }
            let feet = start - Vec3::Y * (hit.distance - 0.02);
            if spatial
                .cast_ray(feet, Dir3::Y, HEIGHT, true, &filter)
                .is_some()
            {
                continue;
            }
            rating = score;
            best = Some(feet);
        }
        best
    });
    let Some(feet) = best else {
        survival.next_spawn = 0.25;
        return;
    };
    survival.serial = survival.serial.wrapping_add(1);
    let health = game.rounds.health(survival.round);
    let mut walker = Walker::new(survival.serial);
    walker.speed = match game.rounds.gait(survival.round, session.random()) {
        Gait::Walk => game.tuning.zombie_speed,
        Gait::Run => game.tuning.zombie_speed * 2.1,
        Gait::Sprint => game.tuning.zombie_speed * 3.4,
    };
    commands.spawn((
        walker,
        Transform::from_translation(feet),
        Hitboxes::humanoid(HEIGHT, RADIUS),
        Vitality::ordinary_actor(health, health).expect("Round health"),
        Visibility::Inherited,
    ));
    survival.next_spawn = game.rounds.spawn_delay(survival.round);
}

pub(super) fn chase(
    mut commands: Commands,
    game: Res<GameDefinition>,
    time: Res<Time<Fixed>>,
    mut survival: ResMut<Survival>,
    goo: Option<Res<crate::maps::dierise::Goo>>,
    mut navigation: ResMut<Navigation>,
    access: Res<ZoneAccess>,
    slide: MoveAndSlide,
    spatial: SpatialQuery,
    mut players: Query<
        (Entity, &Transform, &mut Vitality, &mut Recovery),
        (With<Survivor>, Without<Walker>),
    >,
    mut enemies: Query<(Entity, &mut Walker, &mut Transform)>,
    mut shape: Local<Option<Collider>>,
) {
    if survival.over || enemies.is_empty() {
        return;
    }
    let shape = shape.get_or_insert_with(|| capsule(RADIUS, HEIGHT));
    let dt = time.delta_secs();
    let filter = actor_solids([]);
    for (entity, mut walker, mut pose) in &mut enemies {
        let feet = pose.translation;
        let origin = feet + CENTER;
        let Some((player, target, _, _)) = players
            .iter()
            .filter(|(_, _, life, _)| life.state() == LifeState::Standing)
            .min_by(|a, b| {
                a.1.translation
                    .distance_squared(origin)
                    .total_cmp(&b.1.translation.distance_squared(origin))
            })
        else {
            continue;
        };
        let delta = target.translation - origin;
        let goal = target.translation - CENTER;
        walker.attack = (walker.attack - dt).max(0.);
        walker.rethink -= dt;
        if walker.rethink <= 0. {
            let direct = Dir3::new(delta).is_ok_and(|ray| {
                spatial
                    .cast_ray(origin, ray, delta.length(), true, &filter)
                    .is_none()
            });
            let destination = if direct {
                goal
            } else {
                navigation.walk_destination(feet, goal, walker.goal, &access)
            };
            walker.goal = Some(destination);
            walker.rethink = game.rounds.actor_think_seconds.max(0.1);
        }
        let heading = (walker.goal.unwrap_or(goal) - feet)
            .with_y(0.)
            .normalize_or_zero();
        let wet = walker.vertical >= -1. && goo.as_deref().is_some_and(|f| f.wet_at(feet));
        if wet && walker.slide.is_none() {
            survival.ordnance.contact(Some(walker.id), feet);
        }
        let slipping = ordnance::Slide::step(&mut walker, heading, wet, &game, dt);
        if slipping.is_none() && heading != Vec3::ZERO {
            pose.rotation = Transform::IDENTITY.looking_to(heading, Vec3::Y).rotation;
        }
        let close = delta.length_squared() < 1.45_f32.powi(2);
        if close
            && slipping.is_none()
            && walker.attack <= 0.
            && Dir3::new(delta).is_ok_and(|ray| {
                spatial
                    .cast_ray(origin, ray, delta.length(), true, &filter)
                    .is_none()
            })
            && let Ok((_, _, mut life, mut recovery)) = players.get_mut(player)
            && recovery.immunity <= 0.
            && recovery.accepts_swipe(entity)
        {
            survivors::hurt(&mut life, &mut recovery, &game, game.tuning.zombie_damage);
            walker.attack = 1.25;
        }
        let speed = if close && walker.attack > 0. {
            0.
        } else {
            walker.speed
        };
        walker.vertical -= game.tuning.gravity * dt;
        let motion = slide_character(
            &slide,
            &spatial,
            MotionShape {
                collider: shape,
                radius: RADIUS,
                step_height: game.tuning.step_height,
                grounded: walker.vertical >= -1.,
            },
            origin,
            slipping.unwrap_or(heading * speed) + Vec3::Y * walker.vertical,
            time.delta(),
            &filter,
        );
        if motion.position.y >= origin.y - 0.001 {
            walker.vertical = 0.;
        }
        pose.translation = motion.position - CENTER;
        if slipping.is_none()
            && speed > 0.
            && pose.translation.distance_squared(feet) < (speed * dt * 0.2).powi(2)
        {
            walker.stuck += dt;
        } else {
            walker.stuck = 0.;
        }
        // A rejected path returns its spawn to the pending population.
        if walker.stuck > 8. || pose.translation.y < -100. {
            commands.entity(entity).despawn();
        }
    }
}
