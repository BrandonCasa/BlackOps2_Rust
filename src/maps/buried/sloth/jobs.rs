//! Candy dispatches one context at a time, ordered by the script priority.
use super::*;
use crate::{
    equipment::TacticalInventory,
    powerups::{Pickup, PowerupEffects},
    stations::{Station, Stations},
};
use bevy::ecs::system::SystemParam;

mod fetch;

#[derive(Clone, Copy)]
enum Task {
    Cycle(Entity),
    Inspect(Entity),
    Gather(Entity),
    Assemble(Entity),
    Fetch(fetch::Delivery),
    Lock(usize),
    Collect(usize, usize, Vec3),
    Relocate(usize, usize),
    Reroll(usize),
    Chalk,
    Draw(Entity),
    Lift(Entity),
    Carry(Entity),
    PutDown(Entity),
    Stomp(Entity),
}

pub(super) struct Job {
    task: Task,
    goal: Vec3,
    working: bool,
    elapsed: f32,
    fired: bool,
}

impl Job {
    fn new(task: Task, goal: Vec3) -> Self {
        Self {
            task,
            goal,
            working: false,
            elapsed: 0.,
            fired: false,
        }
    }
    fn action(&self) -> (&'static str, Option<f32>) {
        match self.task {
            Task::Cycle(_) => ("cycle_powerup", Some(159. / 30.)),
            Task::Fetch(delivery) => delivery.action(),
            Task::Inspect(_) => ("make_buildable_intro", None),
            Task::Gather(_) => ("pickup_part", None),
            Task::Assemble(_) => ("make_buildable", Some(2.5)),
            Task::Lock(_) => ("lock_magicbox", Some(37. / 30.)),
            Task::Collect(..) => ("pull_magicbox", Some(20. / 30.)),
            Task::Relocate(..) => ("place_magicbox", Some(58. / 30.)),
            Task::Reroll(_) => ("cycle_magicbox", Some(17. / 30.)),
            Task::Chalk => ("wallbuy_remove", Some(27. / 30.)),
            Task::Draw(_) => ("wallbuy_add", None),
            Task::Lift(_) => ("pickup_crawler", None),
            Task::Carry(_) => ("crawlerhold_idle", None),
            Task::PutDown(_) => ("putdown_crawler", None),
            Task::Stomp(_) => ("kill_crawler_stomp", None),
        }
    }
}

#[derive(SystemParam)]
pub(super) struct Nearby<'w, 's> {
    devices:
        Query<'w, 's, (Entity, &'static mut devices::Device, &'static Transform), Without<Sloth>>,
    joints: Query<'w, 's, &'static GlobalTransform>,
    pickups: Query<'w, 's, (Entity, &'static Transform, &'static Pickup), Without<Sloth>>,
    parts: Query<'w, 's, (Entity, &'static Part)>,
    benches: Query<'w, 's, (Entity, &'static Transform, &'static assembly::Bench), Without<Sloth>>,
    boxes: Query<'w, 's, (&'static Transform, &'static Station), Without<Sloth>>,
    walls: Query<'w, 's, (Entity, &'static Transform, &'static town::Wall), Without<Sloth>>,
    zombies: Query<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            &'static Zombie,
            &'static Vitality,
        ),
        Without<Sloth>,
    >,
}

fn choose(
    here: Vec3,
    body: &Collider,
    game: &GameDefinition,
    assembly: &Assembly,
    stations: &Stations,
    effects: &PowerupEffects,
    near: &Nearby,
) -> Option<Job> {
    let nearby = |p: Vec3| here.distance_squared(p) < CONTEXT * CONTEXT;
    if let Some((e, t, _)) = near.pickups.iter().find(|(_, p, _)| nearby(p.translation)) {
        return Some(Job::new(Task::Cycle(e), t.translation));
    }
    for (entity, pose, bench) in &near.benches {
        if bench.recipe.deployable()
            && !assembly.built(bench.recipe)
            && nearby(pose.translation)
            && near.parts.iter().any(|(_, p)| p.recipe == bench.recipe)
        {
            return Some(Job::new(Task::Inspect(entity), pose.translation));
        }
    }
    if let Some(delivery) = fetch::choose(here, assembly, near) {
        return Some(delivery);
    }
    let active = stations.normal_box;
    let chest = near.boxes.iter().find_map(|(t, s)| match *s {
        Station::Box(i) if i == active => Some(t.translation),
        _ => None,
    });
    if effects.fire_sale <= 0.
        && let Some(point) = chest
    {
        if nearby(point) && !stations.sloth_locked && stations.sloth_box(active) == Some(false) {
            return Some(Job::new(Task::Lock(active), point));
        }
        if !stations.sloth_locked && stations.sloth_box(active) == Some(false) {
            for (pose, station) in &near.boxes {
                if let Station::Box(i) = *station
                    && i != active
                    && stations.sloth_box(i) == Some(false)
                    && nearby(pose.translation)
                {
                    return Some(Job::new(Task::Collect(active, i, pose.translation), point));
                }
            }
        }
        if nearby(point) && stations.sloth_box(active) == Some(true) {
            return Some(Job::new(Task::Reroll(active), point));
        }
    }
    if !near.walls.is_empty()
        && near.parts.iter().any(|(_, p)| p.recipe == Recipe::Chalk)
        && Volume::new(game.site("sloth_candyzone_gunshop"))
            .touches(&Transform::from_translation(here + Vec3::Y * HALF), body)
    {
        return Some(Job::new(
            Task::Chalk,
            game.site("sloth_allign_gunshop").pose.translation,
        ));
    }
    for (e, t, z, h) in &near.zombies {
        if z.crawler() && h.state() == LifeState::ActorAlive && nearby(t.translation) {
            return Some(Job::new(Task::Lift(e), t.translation));
        }
    }
    None
}

fn next_wall(here: Vec3, near: &Nearby) -> Option<Job> {
    near.walls
        .iter()
        .min_by(|(_, a, _), (_, b, _)| {
            a.translation
                .distance_squared(here)
                .total_cmp(&b.translation.distance_squared(here))
        })
        .map(|(e, t, _)| Job::new(Task::Draw(e), t.translation))
}

pub(super) fn deliver(
    commands: &mut Commands,
    server: &AssetServer,
    game: &GameDefinition,
    actor: &mut Sloth,
    point: Vec3,
) {
    for piece in actor.carry.drain(..) {
        let pose = game
            .sites
            .iter()
            .find(|s| s.id == piece.source)
            .map_or(Transform::from_translation(point), |s| s.pose);
        assembly::spawn_part(commands, server, game, piece, pose);
    }
}

pub(super) fn work(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    server: Res<AssetServer>,
    mut near: Nearby,
    spatial: SpatialQuery,
    mut town: ResMut<Town>,
    mut assembly: ResMut<Assembly>,
    mut stock: ResMut<Supplies>,
    effects: Res<PowerupEffects>,
    mut stations: ResMut<Stations>,
    mut session: ResMut<Session>,
    mut queue: ResMut<DamageQueue>,
    players: Query<(Entity, &Transform, &WeaponInventory, &TacticalInventory), With<Player>>,
    mut actors: Query<(&mut Sloth, &mut Transform), Without<Player>>,
) {
    let Ok((owner, player, inventory, tactical)) = players.single() else {
        return;
    };
    let Ok((mut actor, mut pose)) = actors.single_mut() else {
        return;
    };
    if actor.mood != Mood::Job || actor.jump.is_some() {
        return;
    }
    let here = pose.translation;
    let mut job = if let Some(job) = actor.job.take() {
        job
    } else if let Some(job) = choose(
        here,
        &actor.body,
        &game,
        &assembly,
        &stations,
        &effects,
        &near,
    ) {
        job
    } else {
        town.protects += 1;
        if town.protects == 3 {
            town.protects = 0;
            town.tasks.push("dance");
            actor.phase(Mood::Dance);
            actor.idle("dance_before_vomit");
        } else {
            town.tasks.push("protect");
            actor.phase(Mood::Protect);
            actor.idle("idle_protect");
        }
        return;
    };
    if let Task::Carry(crawler) = job.task {
        if actor.captive != Some(crawler) {
            actor.job = Some(Job::new(Task::PutDown(crawler), here));
            return;
        }
        let hunched = actor.inside;
        if player.translation.distance(here) < 160. * INCH {
            actor.idle(if hunched {
                "crawlerhold_idle_hunched"
            } else {
                "crawlerhold_idle"
            });
            face(&mut pose, player.translation - here);
        } else {
            actor.walk(
                player.translation - Vec3::Y * HALF,
                if hunched {
                    "crawlerhold_walk_hunched"
                } else {
                    "crawlerhold_walk"
                },
                if hunched { 86.90323 } else { 75.22887 },
            );
        }
        actor.job = Some(job);
        return;
    }
    if !job.working {
        if let Task::Lift(crawler) = job.task {
            let Ok((_, t, _, v)) = near.zombies.get(crawler) else {
                actor.phase(Mood::Roam);
                return;
            };
            if v.state() != LifeState::ActorAlive {
                actor.phase(Mood::Roam);
                return;
            }
            job.goal = t.translation;
        }
        if actor.stuck > 3. || actor.elapsed > 90. {
            deliver(&mut commands, &server, &game, &mut actor, here);
            actor.stop_holding(&mut commands);
            actor.phase(Mood::Roam);
            actor.idle("idle");
            return;
        }
        let delta = job.goal - here;
        let reach = match job.task {
            Task::Fetch(delivery) => delivery.reach(),
            _ => 56. * INCH,
        };
        if delta.xz().length() > reach || delta.y.abs() > 80. * INCH {
            if matches!(job.task, Task::Relocate(..)) {
                actor.walk(job.goal, "run_holding_magicbox", 108.6653);
            } else if actor.carry.is_empty() && actor.held.is_none() {
                actor.walk(job.goal, "run", 221.27335);
            } else {
                actor.walk(job.goal, "run_holding_equipment", 109.99);
            }
            actor.job = Some(job);
            return;
        }
        face(&mut pose, delta);
        actor.goal = None;
        job.working = true;
        let clip = job.action().0;
        actor.play(
            clip,
            matches!(job.task, Task::Assemble(_)) || clip == "idle_holding_equipment",
        );
        actor.frame = 0.;
        if matches!(job.task, Task::Assemble(_)) {
            native_fx::emit(
                &mut commands,
                "maps/zombie_buried/fx_buried_sloth_building",
                Transform::from_translation(job.goal),
            );
        }
    }
    job.elapsed += time.delta_secs();
    let (clip, fire) = job.action();
    let duration = town.clip(&game, clip).seconds.max(fire.unwrap_or_default());
    let mut next = None;
    if !job.fired && job.elapsed >= fire.unwrap_or(duration) {
        job.fired = true;
        match job.task {
            Task::Fetch(delivery) => {
                if !delivery.act(
                    &mut commands,
                    &game,
                    &server,
                    &mut near,
                    &spatial,
                    &assembly,
                    &mut actor,
                    *pose,
                    owner,
                    &mut town,
                ) {
                    actor.stop_holding(&mut commands);
                    actor.phase(Mood::Roam);
                    actor.idle("idle");
                    return;
                }
            }
            Task::Cycle(e) => {
                if let Ok((_, pose, old)) = near.pickups.get(e) {
                    let options: Vec<_> = game
                        .content
                        .powerups
                        .iter()
                        .enumerate()
                        .filter(|(i, k)| *i != old.definition && k.presentation.is_some())
                        .collect();
                    if !options.is_empty() {
                        let (_, new) = options[session.random() as usize % options.len()];
                        if crate::powerups::spawn_named(
                            &mut commands,
                            &game,
                            &server,
                            &new.id.0,
                            pose.translation,
                        )
                        .is_some()
                        {
                            commands.entity(e).despawn();
                            native_fx::emit(
                                &mut commands,
                                "maps/zombie_buried/fx_buried_sloth_powerup_cycle",
                                *pose,
                            );
                            town.tasks.push("powerup");
                        }
                    }
                }
            }
            Task::Inspect(e) => {
                next = Some(Job::new(
                    Task::Gather(e),
                    game.site("sloth_general_store").pose.translation,
                ))
            }
            Task::Gather(e) => {
                if let Ok((_, bench_pos, bench)) = near.benches.get(e) {
                    for (part_entity, part) in &near.parts {
                        if part.recipe == bench.recipe {
                            actor.carry.push(part.clone());
                            commands.entity(part_entity).despawn();
                        }
                    }
                    if !actor.carry.is_empty() {
                        next = Some(Job::new(Task::Assemble(e), bench_pos.translation));
                    }
                }
            }
            Task::Assemble(e) => {
                if let Ok((_, bench_pos, bench)) = near.benches.get(e) {
                    let recipe = bench.recipe;
                    assembly.attached.append(&mut actor.carry);
                    let count = assembly
                        .attached
                        .iter()
                        .filter(|p| p.recipe == recipe)
                        .count();
                    if count >= assembly.required[&recipe] {
                        assembly.completed.insert(recipe);
                        if let Some(e) = bench.result {
                            commands.entity(e).insert(Visibility::Inherited);
                        }
                        sound(
                            &mut commands,
                            "zmb_buildable_complete",
                            bench_pos.translation,
                        );
                    } else {
                        sound(
                            &mut commands,
                            "zmb_buildable_piece_add",
                            bench_pos.translation,
                        );
                    }
                    town.tasks.push("build");
                }
            }
            Task::Lock(i) => {
                if stations.sloth_lock(i) {
                    native_fx::emit(
                        &mut commands,
                        "maps/zombie_buried/fx_buried_sloth_box_slam",
                        Transform::from_translation(job.goal),
                    );
                    town.tasks.push("lock_box");
                }
            }
            Task::Collect(from, to, point) => {
                if !stations.sloth_locked
                    && stations.normal_box == from
                    && stations.sloth_box(from) == Some(false)
                {
                    next = Some(Job::new(Task::Relocate(from, to), point));
                }
            }
            Task::Relocate(from, to) => {
                if !stations.sloth_locked
                    && stations.normal_box == from
                    && stations.sloth_box(from) == Some(false)
                    && stations.sloth_box(to) == Some(false)
                {
                    stations.normal_box = to;
                    stations.uses = 0;
                    stations.moves += 1;
                    native_fx::emit(
                        &mut commands,
                        "maps/zombie_buried/fx_buried_sloth_box_slam",
                        Transform::from_translation(job.goal),
                    );
                    town.tasks.push("move_box");
                }
            }
            Task::Reroll(i) => {
                if stations.sloth_reroll(i, &mut session, &game, inventory, tactical) {
                    town.tasks.push("reroll");
                }
            }
            Task::Chalk => {
                for (e, p) in &near.parts {
                    if p.recipe == Recipe::Chalk {
                        actor.carry.push(p.clone());
                        commands.entity(e).despawn();
                    }
                }
                crate::economy::source_shuffle(&mut actor.carry, &mut session);
                if !actor.carry.is_empty() {
                    next = next_wall(here, &near);
                }
            }
            Task::Draw(e) => {
                if let Ok((_, wall_pose, wall)) = near.walls.get(e)
                    && let Some(piece) = actor.carry.pop()
                {
                    town::install(
                        &mut commands,
                        &game,
                        &server,
                        &mut stock,
                        e,
                        wall,
                        wall_pose,
                        piece,
                    );
                    town.tasks.push("chalk");
                }
                if !actor.carry.is_empty() {
                    next = near
                        .walls
                        .iter()
                        .filter(|(other, _, _)| *other != e)
                        .min_by(|(_, a, _), (_, b, _)| {
                            a.translation
                                .distance_squared(here)
                                .total_cmp(&b.translation.distance_squared(here))
                        })
                        .map(|(e, t, _)| Job::new(Task::Draw(e), t.translation));
                }
            }
            Task::Lift(e) => {
                if near
                    .zombies
                    .get(e)
                    .is_ok_and(|(_, _, z, v)| z.crawler() && v.state() == LifeState::ActorAlive)
                {
                    actor.captive = Some(e);
                    next = Some(Job::new(Task::Carry(e), here));
                    town.tasks.push("crawler");
                }
            }
            Task::PutDown(e) => next = Some(Job::new(Task::Stomp(e), here)),
            Task::Stomp(e) => {
                if let Ok((_, p, _, v)) = near.zombies.get(e)
                    && v.state() == LifeState::ActorAlive
                {
                    crush(&mut queue, owner, e, p.translation, *v);
                }
            }
            Task::Carry(_) => {}
        }
    }
    if job.elapsed >= duration
        && let Task::Fetch(delivery) = job.task
    {
        next = delivery.next(here);
    }
    if let Some(next) = next {
        actor.job = Some(next);
        actor.elapsed = 0.;
        actor.next = 0.;
        actor.stuck = 0.;
    } else if job.elapsed >= duration {
        deliver(&mut commands, &server, &game, &mut actor, here);
        actor.phase(Mood::Roam);
        actor.idle("idle");
    } else {
        actor.job = Some(job);
    }
}

pub(super) fn carry(
    mut actors: Query<(&mut Sloth, &Transform), Without<Zombie>>,
    mut zombies: Query<(&mut Zombie, &mut Transform, &Vitality)>,
    joints: Query<&GlobalTransform>,
) {
    let Ok((mut actor, pose)) = actors.single_mut() else {
        return;
    };
    let Some(e) = actor.captive else { return };
    if let Ok((mut z, mut t, v)) = zombies.get_mut(e)
        && v.state() == LifeState::ActorAlive
    {
        let grip = actor
            .hand
            .and_then(|hand| joints.get(hand).ok())
            .map(|p| p.translation())
            .unwrap_or_else(|| pose.translation + pose.rotation * Vec3::new(0.4, 1.2, 0.3));
        t.translation = grip;
        t.rotation = pose.rotation;
        z.velocity = Vec3::ZERO;
        z.stunned = 0.3;
    } else {
        actor.captive = None;
        actor.job = None;
        actor.phase(Mood::Roam);
        actor.idle("idle");
    }
}
