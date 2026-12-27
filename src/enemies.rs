use crate::animation::BlendGraphHandle;
use crate::hit_regions::SkeletalReady as ActorReady;
use crate::{
    GameState,
    assets::GameDefinition,
    gameplay::{GameStep, Navigation},
    life::{LifeState, Vitality},
    origins::content::{
        ContentId, EnemyAnimation, EnemyCombat, EnemyCombatClip, EnemyDefinition, EnemyLocomotion,
    },
    player::Player,
};
use avian3d::prelude::*;
use bevy::{prelude::*, world_serialization::WorldInstanceReady};
use std::collections::{BTreeMap, BTreeSet, HashMap};
mod eyes;
mod gibs;
mod leg_skins;
pub(crate) mod ragdoll;
pub(crate) use leg_skins::{ActorSkin, model_owner};
pub(crate) use ragdoll::{RagdollBullet, RagdollCollisionHooks, RagdollExplosion};

pub(crate) fn reset(world: &mut World) {
    world.insert_resource(gibs::GibCounter::default());
    if let Some(mut messages) = world.get_resource_mut::<Messages<RagdollBullet>>() {
        messages.clear();
    }
    if let Some(mut messages) = world.get_resource_mut::<Messages<RagdollExplosion>>() {
        messages.clear();
    }
}

#[derive(Component)]
pub struct EnemyGoal {
    pub position: Vec3,
    pub face: Vec3,
    pub radius: f32,
}

pub(crate) fn resolve_floor_overlap(
    query: &SpatialQuery,
    shape: &Collider,
    position: Vec3,
    filter: &SpatialQueryFilter,
    tuning: &crate::origins::Tuning,
) -> Option<Vec3> {
    if query
        .shape_intersections(shape, position, Quat::IDENTITY, filter)
        .is_empty()
    {
        return Some(position);
    }
    // Uneven terrain can overlap the authored spawn hull.
    let lift = tuning.step_height + tuning.physics.ground_probe;
    let hit = query.cast_shape(
        shape,
        position + Vec3::Y * lift,
        Quat::IDENTITY,
        Dir3::NEG_Y,
        &ShapeCastConfig::from_max_distance(lift),
        filter,
    )?;
    if hit.normal1.y < 0.5 {
        return None;
    }
    let supported = position + Vec3::Y * (lift - hit.distance + tuning.physics.ground_probe);
    query
        .shape_intersections(shape, supported, Quat::IDENTITY, filter)
        .is_empty()
        .then_some(supported)
}

fn actor_grounded(
    slide: &MoveAndSlide,
    shape: &Collider,
    center: Vec3,
    half_height: f32,
    filter: &SpatialQueryFilter,
    tuning: &crate::origins::Tuning,
) -> bool {
    let feet = center - Vec3::Y * half_height;
    let query = &slide.spatial_query;
    if query
        .cast_ray(feet + Vec3::Y * 0.1, Dir3::NEG_Y, 0.25, false, filter)
        .is_some_and(|hit| hit.normal.y > 0.65)
    {
        return true;
    }

    // The front of the hull can rest on a short tread while the center
    // ray still points at the lower floor. Keep step-up available there.
    query
        .cast_shape(
            shape,
            center,
            Quat::IDENTITY,
            Dir3::NEG_Y,
            &ShapeCastConfig::from_max_distance(tuning.physics.ground_probe),
            filter,
        )
        .and_then(|hit| {
            crate::movement::physics::walkable_surface(
                slide,
                hit.entity,
                hit.point1,
                hit.normal1,
                filter,
                &tuning.physics,
            )
        })
        .is_some_and(|(_, height)| {
            height - feet.y <= tuning.step_height + tuning.physics.skin_width
        })
}

#[test]
fn ice_stairs_support_the_front_of_a_zombie_hull() {
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        PhysicsPlugins::new(PostUpdate),
        bevy::asset::AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
    ))
    .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::from_secs_f32(1. / 64.),
    ));
    app.finish();

    // Cross-section of the ice tunnel approach at node 1444. The first
    // tread is 12 inches deep and both rises are 8 inches.
    for (z, depth, top) in [(1., 2., 0.), (0.1524, 0.3048, 0.2032), (-1., 2., 0.4064)] {
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(4., 0.2032, depth),
            Transform::from_xyz(0., top - 0.1016, z),
        ));
    }
    app.update();
    app.update();
    app.world_mut()
        .run_system_once(|slide: MoveAndSlide, query: SpatialQuery| {
            let tuning = crate::origins::Tuning::default();
            let filter = crate::environment::actor_solids([]);
            let shape = Collider::cuboid(0.762, 1.8288, 0.762);
            let feet = Vec3::new(0., 0.2032 + tuning.physics.skin_width, 0.39);
            let center = feet + Vec3::Y * 0.9144;
            assert!(
                query
                    .cast_ray(feet + Vec3::Y * 0.1, Dir3::NEG_Y, 0.25, false, &filter)
                    .is_none()
            );
            let grounded = actor_grounded(&slide, &shape, center, 0.9144, &filter, &tuning);
            assert!(grounded);
            assert!(!actor_grounded(
                &slide,
                &shape,
                center + Vec3::Y,
                0.9144,
                &filter,
                &tuning
            ));
            let moved = crate::player::slide_character(
                &slide,
                &query,
                crate::player::MotionShape {
                    collider: &shape,
                    radius: 0.381,
                    step_height: tuning.step_height,
                    grounded,
                },
                center,
                Vec3::new(0., -tuning.gravity / 64., -1.),
                Duration::from_secs_f32(1. / 64.),
                &filter,
            );
            assert!(moved.position.y > center.y + 0.15);
            assert!(moved.position.z < center.z);
        })
        .unwrap();
}

fn melee_facing(rotation: Quat, delta: Vec3, continuing: bool) -> bool {
    let direction = delta.with_y(0.).normalize_or_zero();
    direction == Vec3::ZERO
        || (rotation * Vec3::X).dot(direction)
            >= if continuing {
                110_f32.to_radians().cos()
            } else {
                0.5
            }
}

pub(crate) fn body_center(enemy: &EnemyDefinition, crawler: bool) -> Vec3 {
    enemy
        .physics
        .map_or(Vec3::Y * if crawler { 0.35 } else { 0.85 }, |physics| {
            physics.center(crawler)
        })
}

pub(crate) fn body_shape(enemy: &EnemyDefinition, crawler: bool) -> Collider {
    enemy.physics.map_or_else(
        || {
            if crawler {
                Collider::capsule(0.3, 0.1)
            } else {
                crate::player::capsule(0.3, 1.7)
            }
        },
        |physics| {
            Collider::cuboid(
                physics.radius * 2.,
                physics.height(crawler),
                physics.radius * 2.,
            )
        },
    )
}

fn native_bounds(
    game: Res<GameDefinition>,
    mut actors: Query<(&Zombie, &Transform, &mut Collider)>,
) {
    for (zombie, pose, mut shape) in &mut actors {
        if let Some(enemy) = game
            .content
            .enemies
            .iter()
            .find(|enemy| enemy.id == zombie.definition)
            && let Some(physics) = enemy.physics
        {
            let rotation = pose.rotation.inverse();
            let radius = physics.radius;
            let height = physics.height(zombie.crawler);
            let hull = if let Some(parts) = shape.shape().as_compound()
                && let [(local, child)] = parts.shapes()
                && let Some(bounds) = child.as_cuboid()
                && bounds.half_extents == Vec3::new(radius, height * 0.5, radius)
            {
                if local.rotation == rotation && local.translation == Vec3::ZERO {
                    continue;
                }
                Collider::from(child.clone())
            } else {
                body_shape(enemy, zombie.crawler)
            };
            *shape = Collider::compound(vec![(Vec3::ZERO, rotation, hull)]);
        }
    }
}

#[derive(Component)]
pub(crate) struct ScriptRate(pub f32);

impl ScriptRate {
    fn scale(rate: Option<&Self>) -> f32 {
        rate.map_or(1., |rate| rate.0.clamp(0.01, 4.))
    }
}

#[derive(Component)]
#[require(
    RigidBody::Kinematic,
    CustomPositionIntegration,
    crate::hit_regions::Hitboxes,
    crate::combat_effects::Wounds,
    eyes::ActorEyes,
    crate::lures::LureTarget
)]
pub struct Zombie {
    pub definition: ContentId,
    pub gait: crate::rounds::Gait,
    pub(crate) tank_chasing: bool,
    pub(crate) tank_animation: Option<String>,
    burning: bool,
    pub(crate) velocity: Vec3,
    pub(crate) moving_at_death: bool,
    navigation: f32,
    destination: Vec3,
    pub action: EnemyAnimation,
    pub elapsed: f32,
    pub stunned: f32,
    crawler: bool,
    pub(crate) known_damage: bool,
    locomotion_seed: u32,
    next_hit: usize,
    animation_sequence: u64,
    motion_clip: Option<usize>,
    combat: Option<(EnemyCombat, usize)>,
    combat_rotation: Quat,
    attack_target: Option<Entity>,
    lure: Option<Entity>,
    last_target: Vec3,
    route_revision: u32,
    stuck: Option<(Vec2, f32)>,
    path_watch: Option<(Vec3, f32)>,
    traversal: Option<TraversalMotion>,
    traversal_clip: Option<String>,
    landing: f32,
    tear: Option<BoardTear>,
    barrier_action: Option<BarrierAnimation>,
    barrier_post: Option<(ContentId, usize)>,
    barrier_wait: f32,
    spawn_anchor: Option<SpawnAnchor>,
    spawn_show: Option<f32>,
    source_entrance: Option<crate::access::SpawnEntranceDefinition>,
    eye_spawn: eyes::EyeSpawn,
}
impl Zombie {
    pub(crate) fn resume_after_physics(&mut self) {
        self.velocity = Vec3::ZERO;
        self.navigation = 0.;
        self.route_revision = u32::MAX;
        self.traversal = None;
        self.traversal_clip = None;
        self.spawn_anchor = None;
        self.source_entrance = None;
        self.spawn_show = None;
        self.tear = None;
        self.barrier_action = None;
        self.barrier_post = None;
        self.stuck = None;
        self.path_watch = None;
        self.stunned = 0.;
        self.landing = 0.;
        self.barrier_wait = 0.;
        self.transition(EnemyAnimation::Idle);
        self.elapsed = 0.;
        self.next_hit = 0;
        self.combat = None;
    }
    pub fn new(position: Vec3, definition: ContentId, gait: crate::rounds::Gait) -> Self {
        Self {
            definition,
            gait,
            tank_chasing: false,
            tank_animation: None,
            burning: false,
            velocity: Vec3::ZERO,
            moving_at_death: false,
            navigation: 0.,
            destination: position,
            action: EnemyAnimation::Idle,
            elapsed: 0.,
            stunned: 0.,
            crawler: false,
            known_damage: false,
            locomotion_seed: position
                .x
                .to_bits()
                .wrapping_add(position.z.to_bits().rotate_left(13)),
            next_hit: 0,
            animation_sequence: 0,
            motion_clip: None,
            combat: None,
            combat_rotation: Quat::IDENTITY,
            attack_target: None,
            lure: None,
            last_target: position,
            route_revision: u32::MAX,
            stuck: None,
            path_watch: None,
            traversal: None,
            traversal_clip: None,
            landing: 0.,
            tear: None,
            barrier_action: None,
            barrier_post: None,
            barrier_wait: 0.,
            spawn_anchor: None,
            spawn_show: None,
            source_entrance: None,
            eye_spawn: eyes::EyeSpawn::Ordinary,
        }
    }
    pub(crate) fn traversal_start(&self) -> Option<Vec3> {
        self.traversal.as_ref().map(|motion| motion.start)
    }
    pub(crate) fn scripted_motion(&self) -> bool {
        self.traversal.is_some() || self.tear.is_some() || self.barrier_action.is_some()
    }
    pub(crate) fn needs_reroute(&mut self, before: Vec3, after: Vec3, dt: f32) -> bool {
        // Measure net travel over the stall interval. A small shove from the
        // crowd each frame can otherwise keep a blocked walker moving in place.
        let (origin, elapsed) = self.stuck.get_or_insert((before.xz(), 0.));
        if origin.distance_squared(after.xz()) >= 0.05_f32.powi(2) {
            self.stuck = None;
            return false;
        }
        *elapsed += dt;
        if *elapsed < 1. {
            return false;
        }
        self.stuck = None;
        true
    }
    pub fn completed_emerging(&self) -> bool {
        !self.scripted_motion()
            && self.spawn_anchor.is_none()
            && self.source_entrance.is_none()
            && !matches!(
                self.action,
                EnemyAnimation::Traverse | EnemyAnimation::Landing
            )
    }
    #[cfg(feature = "dev-tools")]
    pub(crate) fn route_state(&self) -> serde_json::Value {
        serde_json::json!({
            "destination": self.destination.to_array(),
            "traversal": self.traversal.as_ref().map(|m| &m.alias),
            "entrance": self.source_entrance.as_ref().map(|s| &s.node.0),
            "barrier": self.tear.as_ref().map(|t| &t.barrier.0),
            "stuck": self.stuck.map_or(0., |(_, seconds)| seconds),
        })
    }
    fn stalled_seconds(&mut self, feet: Vec3, elapsed: f32) -> f32 {
        if self.tear.is_some()
            || self.barrier_action.is_some()
            || self.barrier_wait > 0.
            || self.tank_animation.is_some()
            || self.lure.is_some()
            || self.action == EnemyAnimation::Attack
            || self.completed_emerging() && EnemyLocomotion::for_action(self.action).is_none()
        {
            self.path_watch = None;
            return 0.;
        }
        // A failed route can repeatedly alternate between two attempted turns.
        // Only apply the escape distance after ordinary local rerouting fails.
        let Some((last, waiting)) = self.path_watch.as_mut() else {
            self.path_watch = Some((feet, 0.));
            return 0.;
        };
        if feet.distance_squared(*last) >= 0.5_f32.powi(2) {
            *last = feet;
            *waiting = 0.;
            return 0.;
        }
        *waiting += elapsed;
        *waiting
    }
    pub fn knockdown(&mut self, seconds: f32) {
        self.stunned = self.stunned.max(seconds);
        if !self.scripted_motion() && self.tank_animation.is_none() {
            self.transition(EnemyAnimation::Idle);
        }
    }
    pub fn with_locomotion_seed(mut self, seed: u32) -> Self {
        self.set_locomotion_seed(seed);
        self
    }
    pub(crate) fn set_locomotion_seed(&mut self, seed: u32) {
        self.locomotion_seed = seed;
    }
    pub(crate) fn locomotion_clip<'a>(&self, enemy: &'a EnemyDefinition) -> Option<&'a str> {
        let state = if self.burning {
            EnemyLocomotion::Burned
        } else if self.tank_chasing {
            EnemyLocomotion::SuperSprint
        } else if self.crawler {
            match self.action {
                EnemyAnimation::Walk => EnemyLocomotion::WalkCrawl,
                EnemyAnimation::Run => EnemyLocomotion::RunCrawl,
                EnemyAnimation::Sprint => EnemyLocomotion::SprintCrawl,
                _ => EnemyLocomotion::for_action(self.action)?,
            }
        } else {
            EnemyLocomotion::for_action(self.action)?
        };
        let clips = enemy.locomotion_states.get(&state)?;
        if clips.is_empty() {
            return None;
        }
        let seed = self
            .locomotion_seed
            .wrapping_mul(1664525)
            .wrapping_add(1013904223);
        clips[(seed as usize) % clips.len()].0.rsplit('.').next()
    }
    pub fn reserves(&self, position: Vec3) -> bool {
        let near = |point: Vec3| {
            let delta = point - position;
            delta.xz().length_squared() < 0.5625 && delta.y.abs() < 1.
        };
        self.spawn_anchor.as_ref().is_some_and(|a| near(a.end))
            || self.traversal.as_ref().is_some_and(|m| near(m.end))
    }
    pub fn rising(mut self, profile: &crate::origins::content::EnemyTraversalDefinition) -> Self {
        self.eye_spawn = eyes::EyeSpawn::Ground;
        self.traversal = Some(TraversalMotion {
            start: self.destination,
            end: self.destination,
            alias: "rise".into(),
            rotation: Quat::IDENTITY,
            profile: 0,
        });
        self.traversal_clip = profile.animation.0.rsplit('.').next().map(str::to_owned);
        self.transition(EnemyAnimation::Traverse);
        self
    }
    pub(crate) fn source_spawn(
        mut self,
        spawner: &crate::access::ActorSpawnerDefinition,
        spawn: &crate::navigation::Admission,
        entrance: Option<crate::access::SpawnEntranceDefinition>,
        rise: Option<usize>,
    ) -> Self {
        let desired = spawn
            .desired_origin
            .or(spawner.desired_origin.map(Vec3::from_array));
        let center = self.destination - spawn.position;
        self.spawn_anchor = Some(SpawnAnchor {
            start: Vec3::from_array(spawner.position) + center,
            end: self.destination,
            rotation: Quat::from_rotation_y(spawner.yaw),
            target_rotation: desired.map(|target| {
                let direction = target - spawn.position;
                Quat::from_rotation_y((-direction.z).atan2(direction.x))
            }),
            elapsed: 0.,
            rise,
            rise_rotation: Quat::from_rotation_y(spawn.yaw),
        });
        self.source_entrance = entrance;
        if rise.is_some() {
            self.eye_spawn = eyes::EyeSpawn::Ground;
        }
        self
    }
    pub(crate) fn dug_rising(
        mut self,
        profile: &crate::origins::content::EnemyTraversalDefinition,
        rotation: Quat,
    ) -> Self {
        self = self.rising(profile);
        if let Some(motion) = self.traversal.as_mut() {
            motion.rotation = rotation;
            if let Some(last) = profile.motion.last() {
                motion.end = motion.start + rotation * Vec3::new(last[1], last[2], last[3]);
            }
        }
        self.eye_spawn = eyes::EyeSpawn::Dug;
        self
    }
    pub(crate) fn scripted_traverse(
        &mut self,
        origin: Vec3,
        rotation: Quat,
        alias: &str,
        profile: &crate::origins::content::EnemyTraversalDefinition,
    ) {
        let [_, x, y, z] = *profile
            .motion
            .last()
            .expect("scripted motion has a landing");
        self.traversal = Some(TraversalMotion {
            start: origin,
            end: origin + rotation * Vec3::new(x, y, z),
            alias: alias.into(),
            rotation,
            profile: 0,
        });
        self.traversal_clip = profile.animation.0.rsplit('.').next().map(str::to_owned);
        self.transition(EnemyAnimation::Traverse);
    }

    pub(crate) fn dug(mut self) -> Self {
        self.eye_spawn = eyes::EyeSpawn::Dug;
        self
    }
    pub(crate) fn transition(&mut self, action: EnemyAnimation) {
        if self.action != action {
            if action == EnemyAnimation::Attack {
                self.path_watch = None;
            }
            if EnemyLocomotion::for_action(action).is_some() {
                self.locomotion_seed = self
                    .locomotion_seed
                    .wrapping_mul(1664525)
                    .wrapping_add(1013904223);
            }
            self.action = action;
            self.elapsed = 0.;
            self.next_hit = 0;
            self.animation_sequence = self.animation_sequence.wrapping_add(1);
            self.combat = None;
            self.attack_target = None;
        }
    }
    fn start_combat(&mut self, enemy: &EnemyDefinition, state: EnemyCombat) {
        let Some(clips) = enemy.combat_states.get(&state).filter(|c| !c.is_empty()) else {
            return;
        };
        let seed = (self.locomotion_seed as u64)
            .wrapping_add(self.animation_sequence.wrapping_mul(1664525));
        self.combat = Some((state, seed as usize % clips.len()));
    }
    pub(crate) fn combat_clip<'a>(
        &self,
        enemy: &'a EnemyDefinition,
    ) -> Option<&'a EnemyCombatClip> {
        let (state, index) = self.combat?;
        enemy.combat_states.get(&state)?.get(index)
    }
    fn death_motion(
        &mut self,
        pose: &mut Transform,
        motion: Option<&crate::origins::content::AnimationRootMotion>,
        previous: f32,
        duration: f32,
        dt: f32,
    ) {
        let Some(motion) = motion else {
            self.velocity = Vec3::ZERO;
            return;
        };
        let elapsed = self.elapsed.min(duration);
        let start = Vec3::from_array(motion.translation_at(previous.min(duration)));
        let end = Vec3::from_array(motion.translation_at(elapsed));
        let delta = self.combat_rotation * (end - start);
        pose.translation += delta;
        pose.rotation = self.combat_rotation
            * Quat::from_array(motion.rotation_at(elapsed))
            * Quat::from_array(motion.rotation_at(0.)).inverse();
        self.velocity = delta / dt;
    }
    pub(crate) fn crawler(&self) -> bool {
        self.crawler
    }
    pub(crate) fn animation_sequence(&self) -> u64 {
        self.animation_sequence
    }
    pub(crate) fn barrier_vocal(&self) -> Option<&'static str> {
        self.barrier_action
            .as_ref()
            .filter(|action| !action.enter)
            .map(|action| if action.reach { "attack" } else { "taunt" })
    }
    fn barrier_behavior(
        &mut self,
        window: &crate::barriers::BarrierDefinition,
        slot: Option<usize>,
        target: Option<Entity>,
        pose: &Transform,
        session: &mut crate::gameplay::Session,
    ) -> bool {
        if self.crawler {
            return false;
        }
        let reach = slot
            .zip(window.reach_through.as_ref())
            .filter(|(_, action)| target.is_some() && action.frequency >= session.random() % 100);
        let selected = if let Some((slot, action)) = reach {
            action
                .reach_clip(slot, session.random())
                .map(|clip| (true, clip))
        } else {
            None
        };
        let selected = selected.or_else(|| {
            window
                .taunt
                .as_ref()
                .filter(|action| action.frequency >= session.random() % 100)
                .and_then(|action| {
                    action
                        .clips
                        .get(session.random() as usize % action.clips.len())
                        .map(|clip| (false, clip))
                })
        });
        let Some((reach, clip)) = selected else {
            return false;
        };
        self.transition(EnemyAnimation::Tear);
        self.elapsed = 0.;
        self.next_hit = 0;
        self.animation_sequence = self.animation_sequence.wrapping_add(1);
        self.traversal_clip = Some(clip.name.clone());
        self.barrier_action = Some(BarrierAnimation {
            barrier: window.id.clone(),
            reach,
            enter: false,
            clip: clip.clone(),
            origin: pose.translation,
            rotation: pose.rotation,
            target,
            waiting_slot: slot.is_none(),
        });
        true
    }
    fn clip_index(
        &self,
        game: &GameDefinition,
        matches: impl Fn(&crate::origins::content::AnimationDefinition) -> bool,
    ) -> Option<usize> {
        let clips = &game.content.animations;
        self.motion_clip
            .filter(|&i| clips.get(i).is_some_and(&matches))
            .or_else(|| clips.iter().position(matches))
    }
    fn named_clip_index(
        &self,
        enemy: &EnemyDefinition,
        game: &GameDefinition,
        name: &str,
    ) -> Option<usize> {
        self.clip_index(game, |clip| {
            enemy.presentation.as_ref() == Some(&clip.skeleton)
                && clip.id.0.rsplit('.').next() == Some(name)
        })
    }
    pub(crate) fn animation_clip<'a>(
        &self,
        enemy: &EnemyDefinition,
        game: &'a GameDefinition,
    ) -> Option<&'a crate::origins::content::AnimationDefinition> {
        let name = self.animation_name(enemy)?;
        let index = self.named_clip_index(enemy, game, name)?;
        game.content.animations.get(index)
    }
    fn animation_name<'a>(&'a self, enemy: &'a EnemyDefinition) -> Option<&'a str> {
        if self.action == EnemyAnimation::Attack && enemy.family == "ghost" {
            Some("ai_zombie_ghost_pointdrain")
        } else if let Some(name) = self.tank_animation.as_deref() {
            Some(name)
        } else if matches!(self.action, EnemyAnimation::Traverse | EnemyAnimation::Tear) {
            self.traversal_clip.as_deref()
        } else if let Some(clip) = self.combat_clip(enemy) {
            clip.animation.0.rsplit('.').next()
        } else if let Some(name) = self.locomotion_clip(enemy) {
            Some(name)
        } else {
            enemy
                .animation_actions
                .get(&if self.action == EnemyAnimation::Landing {
                    EnemyAnimation::Idle
                } else {
                    self.action
                })
                .and_then(|id| id.0.rsplit('.').next())
        }
    }
}

#[test]
fn blocked_entrance_timeout_resets_on_progress_and_attacks() {
    let mut zombie = Zombie::new(
        Vec3::ZERO,
        ContentId("enemy.zombie".into()),
        crate::rounds::Gait::Walk,
    );
    zombie.transition(EnemyAnimation::Traverse);
    assert!(!zombie.completed_emerging());
    assert_eq!(zombie.stalled_seconds(Vec3::ZERO, 10.), 0.);
    assert_eq!(zombie.stalled_seconds(Vec3::X * 0.05, 10.), 10.);
    assert_eq!(zombie.stalled_seconds(Vec3::X, 10.), 0.);
    assert_eq!(zombie.stalled_seconds(Vec3::X, 10.), 10.);
    assert_eq!(zombie.stalled_seconds(Vec3::X, 10.), 20.);
    zombie.transition(EnemyAnimation::Attack);
    assert_eq!(zombie.stalled_seconds(Vec3::X, 10.), 0.);
}

#[test]
fn a_stalled_pursuit_restarts_its_timeout_after_a_strike_or_a_window_wait() {
    let mut zombie = Zombie::new(
        Vec3::ZERO,
        ContentId("enemy.zombie".into()),
        crate::rounds::Gait::Walk,
    );
    for _ in 0..5 {
        assert_eq!(zombie.stalled_seconds(Vec3::ZERO, 10.), 0.);
    }
    zombie.transition(EnemyAnimation::Walk);
    assert_eq!(zombie.stalled_seconds(Vec3::ZERO, 10.), 0.);
    assert_eq!(zombie.stalled_seconds(Vec3::X * 0.1, 10.), 10.);
    assert_eq!(zombie.stalled_seconds(Vec3::ZERO, 10.), 20.);
    zombie.transition(EnemyAnimation::Attack);
    zombie.transition(EnemyAnimation::Run);
    assert_eq!(zombie.stalled_seconds(Vec3::ZERO, 10.), 0.);
    zombie.barrier_wait = 0.5;
    assert_eq!(zombie.stalled_seconds(Vec3::ZERO, 10.), 0.);
    zombie.barrier_wait = 0.;
    assert_eq!(zombie.stalled_seconds(Vec3::ZERO, 10.), 0.);
}

#[test]
fn blocked_zombies_repath_despite_small_crowd_shoves() {
    let mut zombie = Zombie::new(
        Vec3::ZERO,
        ContentId("enemy.zombie".into()),
        crate::rounds::Gait::Walk,
    );
    for i in 0..64 {
        let a = Vec3::X * (i % 2) as f32 * 0.006;
        let b = Vec3::X * ((i + 1) % 2) as f32 * 0.006;
        assert_eq!(zombie.needs_reroute(a, b, 1. / 64.), i == 63);
    }
    let mut p = Vec3::ZERO;
    for i in 0..256 {
        // Slow root motion with pauses still makes real progress.
        let next = if i % 2 == 0 { p + Vec3::Z * 0.004 } else { p };
        assert!(!zombie.needs_reroute(p, next, 1. / 64.));
        p = next;
    }
    zombie.resume_after_physics();
    assert!(!zombie.needs_reroute(p, p, 0.99));
}

struct BoardTear {
    barrier: ContentId,
    board: usize,
    slot: usize,
    pulling: bool,
    destroyed: bool,
    crawling: bool,
}
struct SpawnAnchor {
    start: Vec3,
    end: Vec3,
    rotation: Quat,
    target_rotation: Option<Quat>,
    elapsed: f32,
    rise: Option<usize>,
    rise_rotation: Quat,
}
impl SpawnAnchor {
    fn sample(&self) -> Transform {
        Transform::from_translation(
            self.start
                .lerp(self.end, (self.elapsed / 0.05).clamp(0., 1.)),
        )
        .with_rotation(self.target_rotation.map_or(self.rotation, |target| {
            self.rotation
                .slerp(target, ((self.elapsed - 0.05) / 0.05).clamp(0., 1.))
        }))
    }
    fn seconds(&self) -> f32 {
        if self.target_rotation.is_some() {
            0.1
        } else {
            0.05
        }
    }
}
struct BarrierAnimation {
    barrier: ContentId,
    reach: bool,
    enter: bool,
    clip: crate::barriers::BarrierActorClip,
    origin: Vec3,
    rotation: Quat,
    target: Option<Entity>,
    waiting_slot: bool,
}
struct TraversalMotion {
    start: Vec3,
    end: Vec3,
    alias: String,
    rotation: Quat,
    profile: usize,
}
fn landing_in_use(
    center: Vec3,
    radius: f32,
    climbing: &[Vec3],
    grounded: &[(Entity, Vec3)],
    actor: Entity,
) -> bool {
    climbing
        .iter()
        .chain(
            grounded
                .iter()
                .filter_map(|(other, point)| (*other != actor).then_some(point)),
        )
        .any(|other| {
            let delta = (*other - center).abs();
            delta.y < 1. && delta.x.max(delta.z) < radius * 2.
        })
}
#[test]
fn a_scaffold_landing_stays_reserved_until_the_climb_ends() {
    let actor = Entity::from_raw_u32(1).unwrap();
    let other = Entity::from_raw_u32(2).unwrap();
    let east = Vec3::new(11.5824, 9.20117, -1.2192);
    let radius = 0.381;
    assert!(!landing_in_use(east, radius, &[], &[(actor, east)], actor));
    assert!(landing_in_use(east, radius, &[], &[(other, east)], actor));
    let in_use = |p, r| landing_in_use(p, r, &[east], &[], actor);
    assert!(in_use(east, radius));
    assert!(in_use(east + Vec3::new(0.71, 0., 0.69), radius));
    assert!(!in_use(east + Vec3::X * 0.8, radius));
    assert!(!in_use(east + Vec3::Y * 2., radius));
    assert!(!in_use(Vec3::new(-11.4, 9.2, 1.2), radius));
}

impl TraversalMotion {
    fn single_file(&self) -> bool {
        self.alias.starts_with("zm_scaffold_")
            || self.alias.starts_with("zm_dierise_gap")
            || self.alias.starts_with("zm_jump_")
            || self.alias.starts_with("zm_mantle_")
            || self.alias.starts_with("zm_climb_")
    }

    fn ground_endpoints(
        &mut self,
        launch: Vec3,
        half_height: f32,
        clearance: f32,
        sample_floor: impl FnOnce(Vec3) -> Option<f32>,
    ) {
        // Native negotiation markers are elevated. Start at the actor's
        // actual pose and land on the floor under the destination marker.
        // Keep the existing endpoint if a safe surface cannot be found.
        self.start = launch;
        let marker = self.end - Vec3::Y * half_height;
        if let Some(distance) = sample_floor(marker) {
            self.end.y += clearance - distance;
        }
    }

    fn position(
        &self,
        profile: &crate::origins::content::EnemyTraversalDefinition,
        elapsed: f32,
    ) -> Vec3 {
        let last = profile.motion.last().copied().unwrap_or([0.; 4]);
        let mut sample = Vec3::new(last[1], last[2], last[3]);
        for pair in profile.motion.windows(2) {
            if elapsed <= pair[1][0] {
                let t = ((elapsed - pair[0][0]) / (pair[1][0] - pair[0][0])).clamp(0., 1.);
                sample = Vec3::new(pair[0][1], pair[0][2], pair[0][3])
                    .lerp(Vec3::new(pair[1][1], pair[1][2], pair[1][3]), t);
                break;
            }
        }
        let finish = self.rotation * Vec3::new(last[1], last[2], last[3]);
        let fraction = (elapsed / profile.seconds).clamp(0., 1.);
        self.start + self.rotation * sample + (self.end - self.start - finish) * fraction
    }
}
#[derive(Component)]
#[require(crate::animation::SceneClips)]
pub(crate) struct ActorRig {
    presentation: ContentId,
    replacement: bool,
    primary: bool,
    owner: Entity,
    source: Handle<Gltf>,
    socket: Option<String>,
    socket_entity: Option<Entity>,
    partial_root: Option<String>,
    ready: bool,
    attached: bool,
    sockets: HashMap<String, Entity>,
}
impl ActorRig {
    pub(crate) fn owner(&self) -> Entity {
        self.owner
    }
    pub(crate) fn ready_for(&self, owner: Entity) -> bool {
        self.owner == owner && self.primary && self.ready && self.attached
    }
    pub(crate) fn claw_socket(&self, owner: Entity) -> Option<Entity> {
        (self.owner == owner && self.presentation.0 == "actor.c_zom_mech_claw")
            .then(|| self.sockets.get("tag_claw").copied())
            .flatten()
    }
    pub(crate) fn joint(&self, owner: Entity, name: &str) -> Option<Entity> {
        (self.owner == owner && !self.replacement)
            .then(|| self.sockets.get(name).copied())
            .flatten()
    }
    pub(crate) fn socket(&self, owner: Entity, name: &str) -> Option<Entity> {
        (self.owner == owner && self.primary)
            .then(|| self.sockets.get(name).copied())
            .flatten()
    }
}

#[test]
fn scaffold_motion_starts_and_ends_at_the_supported_body_height() {
    let half_height = 0.9144;
    let skin = 0.00635;
    let profile = crate::origins::content::EnemyTraversalDefinition {
        animation: ContentId("scaffold".into()),
        seconds: 1.,
        motion: vec![[0.; 4], [0.5, 0.9, 1.3, 0.], [1., 1.7, 0.7, 0.2]],
    };
    // Native markers and sampled floors at Pack-a-Punch, east and west.
    for (start_y, floor_y, end_y, landing_y) in [
        (8.8392, 7.2644, 8.9408, 8.2804),
        (8.55726, 7.3152, 8.8392, 8.2296),
    ] {
        let mut motion = TraversalMotion {
            start: Vec3::Y * (start_y + half_height),
            end: Vec3::new(0., end_y + half_height, -2.2352),
            alias: "zm_scaffold_72".into(),
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            profile: 0,
        };
        let launch = Vec3::new(0.1, floor_y + skin + half_height, 0.3);
        motion.ground_endpoints(launch, half_height, skin, |marker| {
            assert!(marker.abs_diff_eq(Vec3::new(0., end_y, -2.2352), 0.0001));
            Some(marker.y - landing_y)
        });
        assert_eq!(motion.position(&profile, 0.), launch);
        let landing = motion.position(&profile, 1.);
        assert!(landing.abs_diff_eq(
            Vec3::new(0., landing_y + skin + half_height, -2.2352),
            0.0001
        ));
        assert!(motion.position(&profile, 0.5).y > landing.y);
    }
}

#[derive(Component)]
struct PartialRoot;
#[derive(Component)]
struct HasActor;
#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub(crate) struct EnemyRetirement;
#[derive(Component)]
pub(crate) struct ClientRagdollRequested;
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ActorCorpse {
    pub(crate) slot: u8,
}
#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub(crate) struct EnemyAnimationPlayback;
pub struct EnemyPlugin;
impl Plugin for EnemyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(crate::session::SessionTeardown, reset);
        ragdoll::plugin(app);
        gibs::plugin(app);
        leg_skins::plugin(app);
        app.add_systems(Update, eyes::update.run_if(in_state(GameState::Playing)))
            .add_systems(
                FixedUpdate,
                clone_animation
                    .in_set(GameStep::Zombies)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                lifecycle
                    .in_set(GameStep::EnemyIntent)
                    .run_if(crate::cheats::enemies_active)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                native_bounds
                    .after(GameStep::Zombies)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                (
                    corpses,
                    replace_distant.run_if(crate::cheats::enemies_active),
                )
                    .in_set(GameStep::Zombies)
                    .in_set(EnemyRetirement)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                (
                    spawn_actors,
                    wounds_visibility.run_if(resource_exists::<GameDefinition>),
                    attach_parts,
                    admit_ready,
                    animate.in_set(EnemyAnimationPlayback),
                )
                    .chain(),
            )
            .add_systems(
                PostUpdate,
                (
                    partial_roots,
                    wounded_joints.run_if(resource_exists::<GameDefinition>),
                    follow_sockets,
                )
                    .chain()
                    .in_set(crate::animation::AnimationPoseModifiers),
            )
            .add_observer(ready);
    }
}
#[derive(Component)]
struct VisualClone {
    elapsed: f32,
    clip: String,
}
pub(crate) fn spawn_visual_clone(
    commands: &mut Commands,
    server: &AssetServer,
    game: &GameDefinition,
    definition: &ContentId,
    pose: Transform,
    clip: &str,
) -> Option<Entity> {
    let enemy = game.content.enemies.iter().find(|e| e.id == *definition)?;
    let owner = commands
        .spawn((
            VisualClone {
                elapsed: 0.,
                clip: clip.to_owned(),
            },
            crate::gameplay::SessionEntity,
            pose,
            Visibility::Inherited,
        ))
        .id();
    for (id, socket, partial_root) in
        enemy
            .presentation
            .iter()
            .map(|id| (id, None, None))
            .chain(enemy.parts.iter().map(|p| {
                (
                    &p.presentation,
                    Some(p.socket.clone()),
                    p.root_joint.clone(),
                )
            }))
    {
        let Some(scene) = game
            .content
            .presentations
            .iter()
            .find(|p| p.id == *id)
            .and_then(|p| p.scene.as_ref())
        else {
            continue;
        };
        let source: Handle<Gltf> = server
            .load_builder()
            .with_settings(|settings: &mut bevy::gltf::GltfLoaderSettings| {
                settings.load_animations = false;
                settings.load_materials = bevy::asset::RenderAssetUsages::RENDER_WORLD;
            })
            .load(scene.split('#').next().unwrap_or(scene).to_owned());
        let body = socket.is_none();
        commands.spawn((
            ChildOf(owner),
            WorldAssetRoot(
                server
                    .load_builder()
                    .with_settings(|settings: &mut bevy::gltf::GltfLoaderSettings| {
                        settings.load_animations = false;
                        settings.load_materials = bevy::asset::RenderAssetUsages::RENDER_WORLD;
                    })
                    .load(scene.to_owned()),
            ),
            ActorRig {
                presentation: id.clone(),
                replacement: false,
                primary: body,
                owner,
                source: source.clone(),
                socket,
                socket_entity: None,
                partial_root,
                ready: false,
                attached: body,
                sockets: HashMap::new(),
            },
            if body {
                Transform::from_translation(-body_center(enemy, false))
            } else {
                Transform::IDENTITY
            },
            if body {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        ));
    }
    Some(owner)
}
fn clone_animation(
    time: Res<Time<Fixed>>,
    game: Res<GameDefinition>,
    mut assets: crate::animation::ClipAssets,
    mut clones: Query<&mut VisualClone>,
    mut rigs: Query<(
        &ActorRig,
        &mut crate::animation::SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
) {
    for mut clone in &mut clones {
        clone.elapsed += time.delta_secs();
    }
    for (rig, mut clips, mut player, mut graph) in &mut rigs {
        if let Ok(clone) = clones.get(rig.owner)
            && let Some(path) = crate::animation::clip_path(&game, &rig.source, &clone.clip)
        {
            clips.sample(
                path,
                clone.elapsed,
                false,
                &mut player,
                &mut graph,
                &mut assets,
            );
        }
    }
}
#[derive(Default)]
pub(crate) struct MovementScratch {
    positions: Vec<(Entity, Vec3)>,
    reserved_landings: Vec<Vec3>,
    pending_landings: PendingLandings,
    hulls: Vec<(f32, f32, Collider)>,
}

pub(crate) fn lifecycle(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    definition: Res<GameDefinition>,
    mut navigation: ResMut<Navigation>,
    access: Res<crate::access::ZoneAccess>,
    effects: (
        Res<crate::powerups::PowerupEffects>,
        ResMut<crate::gameplay::Session>,
    ),
    player: Single<(Entity, &Transform, &Vitality, &Player), (With<Player>, Without<Zombie>)>,
    mut enemies: Query<
        (
            Entity,
            &mut Zombie,
            &mut Transform,
            &Collider,
            &Vitality,
            Has<ActorReady>,
            &mut crate::combat_effects::Wounds,
            &crate::lures::LureTarget,
            Option<&ScriptRate>,
            Has<crate::maps::OnVehicle>,
        ),
        (
            Without<Player>,
            Without<crate::panzer::Panzer>,
            Without<crate::tank::TankMotion>,
            Without<crate::maps::BoardingBus>,
            Without<crate::quest_recovery::Pilot>,
            Without<crate::cheats::physics::LivingRagdoll>,
        ),
    >,
    slide: MoveAndSlide,
    query: SpatialQuery,
    mut impacts: ResMut<crate::damage::DamageQueue>,
    mut barriers: ResMut<crate::barriers::Barriers>,
    goals: Query<(&EnemyGoal, Option<&crate::buildables::ShieldAggro>)>,
    sensors: crate::environment::SceneSensors,
    mut scratch: Local<MovementScratch>,
) {
    let MovementScratch {
        positions,
        reserved_landings,
        pending_landings,
        hulls,
    } = &mut *scratch;
    positions.clear();
    reserved_landings.clear();
    pending_landings.0.clear();
    let (effects, mut session) = effects;
    let (player_entity, player_transform, health, player_state) = player.into_inner();
    let targetable = health.state() == LifeState::Standing && effects.zombie_blood <= 0.;
    let dt = time.delta_secs();
    for (entity, zombie, pose, _, vitality, ..) in &enemies {
        if vitality.state() != LifeState::ActorAlive || zombie.spawn_anchor.is_some() {
            continue;
        }
        if let Some(motion) = &zombie.traversal {
            if motion.single_file() {
                reserved_landings.push(motion.end);
            }
        } else {
            positions.push((entity, pose.translation));
        }
    }
    let sight_filter = crate::environment::solids(&sensors);
    let mut actor_filter = crate::environment::actor_solids(&sensors);
    let mut previous_body = None;
    for (
        entity,
        zombie,
        mut transform,
        shape,
        vitality,
        ready,
        mut wounds,
        lure_target,
        rate,
        on_vehicle,
    ) in &mut enemies
    {
        let dt = dt * ScriptRate::scale(rate);
        let Some(enemy) = definition
            .content
            .enemies
            .iter()
            .find(|e| e.id == zombie.definition)
        else {
            continue;
        };
        if vitality.state() == LifeState::ActorDead {
            barriers.release(entity);
            continue;
        }
        if !ready {
            continue;
        }
        // Keep scene sensors out of sight and motion queries. Swap just the
        // actor exclusion instead of rebuilding both sets for every zombie.
        if let Some(previous) = previous_body.replace(entity) {
            actor_filter.excluded_entities.remove(&previous);
        }
        actor_filter.excluded_entities.insert(entity);
        let mut landing_position = |shape: &Collider, end: Vec3, half_height: f32, wait: f32| {
            let occupied = |p: Vec3| {
                positions.iter().any(|(_, point)| {
                    (point - p).xz().length_squared() < 0.49 && (point.y - p.y).abs() < 1.
                }) || pending_landings.overlaps(shape, p)
            };
            let supported =
                resolve_floor_overlap(&query, shape, end, &actor_filter, &definition.tuning);
            let point = if let Some(point) = supported.filter(|point| !occupied(*point)) {
                point
            } else {
                if wait <= 0.3 || (wait * 10.).floor() == ((wait - dt) * 10.).floor() {
                    return None;
                }
                nearby_landing(
                    &query,
                    shape,
                    end,
                    half_height,
                    &actor_filter,
                    &crate::environment::actor_solids(
                        [entity, player_entity]
                            .into_iter()
                            .chain(positions.iter().map(|(other, _)| *other))
                            .chain(&sensors),
                    ),
                    &navigation,
                    &access,
                    &occupied,
                )?
            };
            pending_landings.reserve(shape, point);
            Some(point)
        };
        let zombie = zombie.into_inner();
        if let Some(anchor) = zombie.spawn_anchor.as_mut() {
            anchor.elapsed += dt;
            *transform = anchor.sample();
            if anchor.elapsed >= anchor.seconds() {
                let rise = anchor.rise;
                let rotation = anchor.rise_rotation;
                if rise.is_none() {
                    let Some(position) = landing_position(
                        &body_shape(enemy, false),
                        anchor.end,
                        body_center(enemy, false).y,
                        anchor.elapsed - anchor.seconds(),
                    ) else {
                        continue;
                    };
                    transform.translation = position;
                    positions.push((entity, position));
                }
                zombie.spawn_anchor = None;
                if let Some(index) = rise {
                    let Some(profile) = enemy
                        .traversals
                        .get("rise")
                        .and_then(|profiles| profiles.get(index))
                    else {
                        continue;
                    };
                    zombie.traversal = Some(TraversalMotion {
                        start: transform.translation,
                        end: transform.translation
                            + rotation
                                * Vec3::from_array(
                                    profile.motion.last().unwrap()[1..4].try_into().unwrap(),
                                ),
                        alias: "rise".into(),
                        rotation,
                        profile: index,
                    });
                    zombie.traversal_clip =
                        profile.animation.0.rsplit('.').next().map(str::to_owned);
                    zombie.transition(EnemyAnimation::Traverse);
                    zombie.spawn_show = Some(0.5);
                } else {
                    commands
                        .entity(entity)
                        .insert(Visibility::Inherited)
                        .remove::<ColliderDisabled>();
                }
            }
            zombie.velocity = Vec3::ZERO;
            continue;
        }
        if let Some(seconds) = zombie.spawn_show.as_mut() {
            *seconds -= dt;
            if *seconds <= 0. {
                zombie.spawn_show = None;
                commands.entity(entity).insert(Visibility::Inherited);
            }
        }
        let crawler_shape = if wounds.crawler && !zombie.crawler && !zombie.scripted_motion() {
            zombie.crawler = true;
            transform.translation += body_center(enemy, true) - body_center(enemy, false);
            let shape = body_shape(enemy, true);
            commands.entity(entity).insert(shape.clone());
            zombie.transition(EnemyAnimation::Idle);
            Some(shape)
        } else {
            None
        };
        let shape = if let Some(physics) = enemy.physics {
            let radius = physics.radius;
            let height = physics.height(zombie.crawler);
            let index = hulls
                .iter()
                .position(|&(r, h, _)| r == radius && h == height)
                .unwrap_or_else(|| {
                    hulls.push((radius, height, body_shape(enemy, zombie.crawler)));
                    hulls.len() - 1
                });
            &hulls[index].2
        } else {
            crawler_shape.as_ref().unwrap_or(shape)
        };
        zombie.burning = wounds.burning > 0.;
        let half_height = body_center(enemy, zombie.crawler).y;
        if wounds.wind_pull.is_some() {
            zombie.elapsed += dt;
            zombie.stunned = (zombie.stunned - dt).max(0.);
            zombie.navigation = 0.;
            continue;
        }
        if zombie.stunned > 0. {
            zombie.stunned = (zombie.stunned - dt).max(0.);
            if !zombie.scripted_motion() {
                if wounds.electrical > 0.
                    && !zombie.crawler
                    && enemy.combat_states.contains_key(&EnemyCombat::ElectricStun)
                {
                    if zombie.action != EnemyAnimation::Stunned {
                        zombie.transition(EnemyAnimation::Stunned);
                        zombie.start_combat(enemy, EnemyCombat::ElectricStun);
                        let seconds = zombie.combat_clip(enemy).unwrap().seconds;
                        wounds.electrical = seconds;
                        zombie.stunned = seconds;
                    }
                    zombie.elapsed += dt;
                } else {
                    zombie.transition(EnemyAnimation::Idle);
                }
            }
            zombie.velocity = Vec3::ZERO;
            continue;
        }

        zombie.elapsed += dt * wounds.movement_scale();
        zombie.barrier_wait -= dt;
        if let Some(id) = zombie
            .barrier_action
            .as_ref()
            .filter(|action| action.waiting_slot && zombie.barrier_wait <= 0.)
            .map(|action| action.barrier.clone())
            && let Some(window) = definition
                .content
                .barriers
                .iter()
                .find(|window| window.id == id)
        {
            zombie.barrier_wait = 0.5;
            if barriers.slot(&id, entity, session.random()).is_some() {
                zombie.barrier_action.as_mut().unwrap().waiting_slot = false;
                zombie.barrier_wait = 0.;
            } else if zombie.barrier_behavior(window, None, None, &transform, &mut session) {
                continue;
            }
        }
        if zombie.barrier_action.is_some() || zombie.tear.is_some() {
            zombie.motion_clip = zombie
                .traversal_clip
                .as_deref()
                .and_then(|name| zombie.named_clip_index(enemy, &definition, name));
        }
        if let Some(action) = zombie.barrier_action.as_ref() {
            let Some(window) = definition
                .content
                .barriers
                .iter()
                .find(|window| window.id == action.barrier)
            else {
                continue;
            };
            let elapsed = zombie.elapsed.min(action.clip.seconds);
            if let Some(motion) = &action.clip.motion {
                let initial = if action.enter {
                    Vec3::ZERO
                } else {
                    Vec3::from_array(motion.translation_at(0.))
                };
                transform.translation = action.origin
                    + action.rotation
                        * (Vec3::from_array(motion.translation_at(elapsed)) - initial);
                transform.rotation = action.rotation
                    * Quat::from_array(motion.rotation_at(elapsed))
                    * Quat::from_array(motion.rotation_at(0.)).inverse();
            }
            let target = action.target;
            let reach = action.reach;
            let enter = action.enter;
            let origin = action.origin;
            let seconds = action.clip.seconds;
            let hits = &action.clip.hits;
            while zombie.next_hit < hits.len() && elapsed >= hits[zombie.next_hit] {
                zombie.next_hit += 1;
                if reach
                    && target == Some(player_entity)
                    && targetable
                    && !wounds.melee_disabled()
                    && let Some(attack) = &window.reach_through
                {
                    let player = player_transform.translation - Vec3::Y * player_state.height * 0.5;
                    let feet = transform.translation - Vec3::Y * half_height;
                    if attack.hits_through(player, feet, Vec3::from_array(window.repair_origin)) {
                        impacts.0.push(crate::damage::Impact {
                            point: None,
                            attacker: entity,
                            target: player_entity,
                            source: crate::damage::ImpactSource::Enemy(zombie.definition.clone()),
                            category: crate::origins::content::DamageCategory::Melee,
                            region: crate::weapons::HitRegion::Torso,
                            amount: enemy.damage,
                        });
                    }
                }
            }
            if elapsed >= seconds {
                if enter {
                    zombie.source_entrance = None;
                    commands.entity(entity).remove::<ColliderDisabled>();
                } else {
                    transform.translation = origin;
                }
                zombie.barrier_action = None;
                zombie.traversal_clip = None;
                zombie.transition(EnemyAnimation::Idle);
                zombie.navigation = 0.;
            }
            zombie.velocity = Vec3::ZERO;
            continue;
        }
        if let Some((id, slot)) = zombie.barrier_post.take()
            && let Some(window) = definition
                .content
                .barriers
                .iter()
                .find(|window| window.id == id)
        {
            let player = player_transform.translation - Vec3::Y * player_state.height * 0.5;
            let feet = transform.translation - Vec3::Y * half_height;
            let target = (targetable
                && window.reach_through.as_ref().is_some_and(|attack| {
                    (player - feet).xz().length_squared() <= attack.range.powi(2)
                }))
            .then_some(player_entity);
            if zombie.barrier_behavior(window, Some(slot), target, &transform, &mut session) {
                continue;
            }
        }
        if let Some(tear) = zombie.tear.as_ref() {
            let Some(window) = definition
                .content
                .barriers
                .iter()
                .find(|b| b.id == tear.barrier)
            else {
                continue;
            };
            let board = window.boards[tear.board].attack(tear.slot, tear.crawling);
            if let Some(placement) = definition
                .content
                .placements
                .iter()
                .find(|p| p.id == window.placement)
            {
                let motion = if tear.pulling {
                    &board.tear_motion
                } else {
                    &board.grab_motion
                };
                let sample = Vec3::from_array(motion.translation_at(zombie.elapsed));
                transform.translation = Vec3::from_array(placement.position)
                    + Vec3::Y * half_height
                    + Quat::from_rotation_y(placement.yaw) * sample;
                transform.rotation = Quat::from_rotation_y(placement.yaw)
                    * Quat::from_array(motion.rotation_at(zombie.elapsed))
                    * Quat::from_array(motion.rotation_at(0.)).inverse();
            }
            if !tear.pulling && zombie.elapsed >= board.grab_seconds {
                let crawling = zombie.crawler;
                let next = window.boards[tear.board].attack(tear.slot, crawling);
                barriers.begin_pull(&tear.barrier, tear.board, entity);
                zombie.tear.as_mut().unwrap().pulling = true;
                zombie.tear.as_mut().unwrap().crawling = crawling;
                zombie.elapsed = 0.;
                zombie.traversal_clip = Some(next.tear_clip.clone());
            } else if tear.pulling {
                let post = (zombie.elapsed >= board.tear_seconds)
                    .then(|| (tear.barrier.clone(), tear.slot));
                if !tear.destroyed && zombie.elapsed >= board.destroy_seconds {
                    barriers.destroy(&tear.barrier, tear.board, entity);
                    zombie.tear.as_mut().unwrap().destroyed = true;
                }
                if let Some(post) = post {
                    zombie.barrier_post = Some(post);
                    zombie.tear = None;
                    zombie.traversal_clip = None;
                    zombie.transition(EnemyAnimation::Idle);
                    zombie.navigation = 0.;
                }
            }
            zombie.velocity = Vec3::ZERO;
            continue;
        }
        if let Some(motion) = zombie.traversal.as_ref() {
            let Some(profile) = enemy
                .traversals
                .get(&motion.alias)
                .and_then(|profiles| profiles.get(motion.profile))
            else {
                continue;
            };
            transform.translation = motion.position(profile, zombie.elapsed);
            zombie.motion_clip =
                zombie.clip_index(&definition, |clip| clip.id == profile.animation);
            if let Some(root) = zombie
                .motion_clip
                .and_then(|i| definition.content.animations[i].root_motion.as_ref())
            {
                transform.rotation = motion.rotation
                    * Quat::from_array(root.rotation_at(zombie.elapsed.min(profile.seconds)))
                    * Quat::from_array(root.rotation_at(0.)).inverse();
            }
            if zombie.elapsed >= profile.seconds {
                if let Some(landing) = landing_position(
                    shape,
                    motion.end,
                    half_height,
                    zombie.elapsed - profile.seconds,
                ) {
                    transform.translation = landing;
                    positions.push((entity, landing));
                    let rising = motion.alias == "rise"
                        && (enemy.physics.is_some()
                            || matches!(zombie.eye_spawn, eyes::EyeSpawn::Dug));
                    if motion.alias != "rise"
                        && zombie.source_entrance.as_ref().is_some_and(|entrance| {
                            navigation
                                .entry_point(&definition, &entrance.node)
                                .is_some_and(|point| {
                                    (point + Vec3::Y * half_height).distance_squared(motion.start)
                                        < 0.001
                                })
                        })
                    {
                        zombie.source_entrance = None;
                    }
                    zombie.traversal = None;
                    zombie.traversal_clip = None;
                    if rising {
                        zombie.landing = 0.;
                        let action = match zombie.gait {
                            crate::rounds::Gait::Walk => EnemyAnimation::Walk,
                            crate::rounds::Gait::Run => EnemyAnimation::Run,
                            crate::rounds::Gait::Sprint => EnemyAnimation::Sprint,
                        };
                        zombie.transition(action);
                    } else {
                        zombie.landing = 0.25;
                        zombie.transition(EnemyAnimation::Landing);
                    }
                    zombie.navigation = 0.;
                    commands.entity(entity).remove::<ColliderDisabled>();
                }
            }
            continue;
        }
        if zombie.landing > 0. {
            zombie.landing = (zombie.landing - dt).max(0.);
            zombie.velocity = Vec3::ZERO;
            continue;
        }
        let entrance = zombie.source_entrance.clone();
        let ghost = enemy.family == "ghost";
        let lure = (!ghost && entrance.is_none())
            .then_some(lure_target.0)
            .flatten();
        if zombie.lure != lure.map(|l| l.bomb) {
            zombie.lure = lure.map(|l| l.bomb);
            zombie.navigation = 0.;
            zombie.transition(EnemyAnimation::Idle);
        }
        let assigned = (!ghost && lure.is_none() && entrance.is_none())
            .then(|| goals.get(entity).ok())
            .flatten();
        let goal = assigned.map(|(goal, _)| goal);
        let shield_target = assigned.and_then(|(_, shield)| shield.map(|s| s.0));
        let attack_target = shield_target.or(goal.is_none().then_some(player_entity));
        let ignored = entrance.is_none() && lure.is_none() && goal.is_none() && !targetable;
        if ignored {
            zombie.transition(EnemyAnimation::Idle);
        }
        let target = if let Some(entrance) = &entrance {
            Vec3::from_array(entrance.position) + Vec3::Y * half_height
        } else if ignored {
            transform.translation
        } else {
            lure.map_or_else(
                || goal.map_or(player_transform.translation, |g| g.position),
                |l| l.position,
            )
        };

        let visible = |from: Vec3, to: Vec3| {
            let delta = to - from;
            Dir3::new(delta).ok().is_some_and(|d| {
                query
                    .cast_ray_predicate(from, d, delta.length(), false, &sight_filter, &|hit| {
                        hit != entity && hit != player_entity && Some(hit) != shield_target
                    })
                    .is_none()
            })
        };
        let distance = transform.translation.distance(target);
        let melee_delta = if goal.is_none() {
            target
                - Vec3::Y * (player_state.height * 0.5)
                - (transform.translation - Vec3::Y * half_height)
        } else {
            target - transform.translation
        };
        let melee_distance = melee_delta.length();
        if ghost {
            if !ignored && melee_distance < 60. * 0.0254 && visible(transform.translation, target) {
                zombie.transition(EnemyAnimation::Attack);
                transform.rotation = Quat::from_rotation_y((-melee_delta.z).atan2(melee_delta.x));
                zombie.velocity = Vec3::ZERO;
                continue;
            }
            if zombie.action == EnemyAnimation::Attack {
                zombie.transition(EnemyAnimation::Idle);
            }
            zombie.gait = if melee_distance > 144. * 0.0254 {
                crate::rounds::Gait::Run
            } else {
                crate::rounds::Gait::Walk
            };
        }
        let stop_check = zombie.combat_clip(enemy).is_some_and(|clip| {
            clip.stops.iter().any(|time| {
                *time > zombie.elapsed - dt * wounds.movement_scale() && *time <= zombie.elapsed
            })
        });
        if zombie.action == EnemyAnimation::Attack
            && (wounds.melee_disabled()
                || zombie.attack_target != attack_target
                || ignored
                || lure.is_some()
                || (stop_check
                    && (melee_distance > goal.map_or(64_f32 * 0.0254, |g| g.radius)
                        || !melee_facing(transform.rotation, melee_delta, true)
                        || !visible(transform.translation, target))))
        {
            zombie.transition(EnemyAnimation::Idle);
        }
        if !ghost
            && lure.is_none()
            && entrance.is_none()
            && !wounds.melee_disabled()
            && !ignored
            && zombie.action != EnemyAnimation::Attack
            && melee_distance <= goal.map_or(64_f32 * 0.0254, |g| g.radius)
            && melee_facing(transform.rotation, melee_delta, false)
            && visible(transform.translation, target)
        {
            zombie.transition(EnemyAnimation::Attack);
            zombie.attack_target = attack_target;
            let facing = goal.map_or(target, |goal| goal.face) - transform.translation;
            zombie.combat_rotation = Quat::from_rotation_y((-facing.z).atan2(facing.x));
            let state = if shield_target.is_some() {
                if zombie.crawler {
                    EnemyCombat::ShieldMeleeCrawl
                } else {
                    EnemyCombat::ShieldMelee
                }
            } else if goal.is_some() {
                EnemyCombat::GeneratorMelee
            } else if wounds.body_gib == Some(crate::combat_effects::BodyGib::NoLegs) {
                EnemyCombat::StumpyMelee
            } else if zombie.gait == crate::rounds::Gait::Walk {
                if zombie.crawler {
                    EnemyCombat::WalkMeleeCrawl
                } else {
                    EnemyCombat::WalkMelee
                }
            } else {
                if zombie.crawler {
                    EnemyCombat::RunMeleeCrawl
                } else {
                    EnemyCombat::RunMelee
                }
            };
            zombie.start_combat(enemy, state);
        }
        if zombie.action == EnemyAnimation::Attack {
            let clip = zombie.combat_clip(enemy);
            let hits: &[f32] = if shield_target.is_some() {
                &[]
            } else {
                clip.map_or(enemy.attack_hits.as_slice(), |c| c.hits.as_slice())
            };
            let seconds = clip.map_or(enemy.attack_seconds, |c| c.seconds);
            while zombie.next_hit < hits.len() && zombie.elapsed >= hits[zombie.next_hit] {
                zombie.next_hit += 1;
                if goal.is_none()
                    && !ignored
                    && melee_distance <= 64_f32 * 0.0254
                    && visible(transform.translation, target)
                    && health.state() == LifeState::Standing
                {
                    impacts.0.push(crate::damage::Impact {
                        point: None,
                        attacker: entity,
                        target: player_entity,
                        source: crate::damage::ImpactSource::Enemy(zombie.definition.clone()),
                        category: crate::origins::content::DamageCategory::Melee,
                        region: crate::weapons::HitRegion::Torso,
                        amount: enemy.damage,
                    });
                }
            }
            if zombie.elapsed >= seconds {
                if let Some(shield) = shield_target
                    && distance < 1.8
                    && visible(transform.translation, target)
                {
                    impacts.0.push(crate::damage::Impact {
                        point: None,
                        attacker: entity,
                        target: shield,
                        source: crate::damage::ImpactSource::Enemy(zombie.definition.clone()),
                        category: crate::origins::content::DamageCategory::Melee,
                        region: crate::weapons::HitRegion::Torso,
                        amount: 100,
                    });
                }
                zombie.transition(EnemyAnimation::Idle);
            }
        }
        let feet = transform.translation - Vec3::Y * half_height;
        let target_center = if enemy.physics.is_some() {
            if goal.is_some() || entrance.is_some() {
                half_height
            } else {
                player_state.height * 0.5
            }
        } else {
            0.9
        };
        // Moving the goal still leaves a valid corner to finish rounding.
        let refresh = zombie.navigation > 0. && zombie.route_revision == navigation.revision;
        if zombie.route_revision != navigation.revision
            || target.distance_squared(zombie.last_target) > 0.5625
        {
            zombie.navigation = 0.;
            zombie.route_revision = navigation.revision;
            zombie.last_target = target;
        }
        zombie.navigation -= dt;
        if on_vehicle {
            // The moving deck crosses world-space stairs, potholes and window links.
            zombie.destination = target;
            zombie.navigation = 0.;
        } else if zombie.navigation <= 0. {
            zombie.navigation = 0.5;
            let current = refresh.then_some(zombie.destination - Vec3::Y * half_height);
            let blocked = |next| {
                let world = crate::environment::actor_solids(
                    [entity, player_entity]
                        .into_iter()
                        .chain(positions.iter().map(|(e, _)| *e))
                        .chain(&sensors),
                );
                crate::navigation::blocked_walk_turn(
                    &query,
                    transform.translation,
                    next + Vec3::Y * half_height,
                    enemy.physics.map_or(0.3, |physics| physics.radius),
                    &world,
                )
            };
            zombie.destination = if let Some(entrance) = &entrance {
                navigation.entrance_destination(feet, entrance, current, &access, blocked)
                    + Vec3::Y * half_height
            } else if distance < 4.
                && (transform.translation.y - target.y).abs() < 0.7
                && navigation.direct_allowed(feet, target - Vec3::Y * target_center, &access)
                && visible(transform.translation, target)
            {
                target
            } else {
                navigation.chase_destination(
                    feet,
                    target - Vec3::Y * target_center,
                    current,
                    &access,
                    enemy.family == "leaper",
                    blocked,
                ) + Vec3::Y * half_height
            };
        }
        let step = if on_vehicle || ignored || zombie.action == EnemyAnimation::Attack {
            None
        } else if let Some(entrance) = &entrance {
            navigation
                .entrance_traversal(feet, entrance, &access)
                .or_else(|| {
                    navigation.traversal(feet, zombie.destination - Vec3::Y * half_height, &access)
                })
        } else {
            navigation.traversal(feet, zombie.destination - Vec3::Y * half_height, &access)
        };
        let mut approaching_barrier = false;
        if let Some(step) = step {
            let crate::navigation::TraversalStep {
                start,
                end,
                alias,
                yaw,
            } = step;
            if let Some(window) = definition.content.barriers.iter().find(|b| {
                entrance
                    .as_ref()
                    .is_none_or(|entrance| b.entry == entrance.node)
                    && navigation
                        .entry_point(&definition, &b.entry)
                        .is_some_and(|point| {
                            let d = point - start;
                            d.xz().length_squared() < 0.25 && d.y.abs() < 0.8
                        })
            }) {
                if zombie.barrier_wait > 0. {
                    continue;
                }
                let slot = barriers
                    .held_slot(&window.id, entity)
                    .or_else(|| barriers.slot(&window.id, entity, session.random()));
                let Some(slot) = slot else {
                    zombie.velocity = Vec3::ZERO;
                    zombie.barrier_wait = 0.5;
                    if !zombie.barrier_behavior(window, None, None, &transform, &mut session) {
                        zombie.transition(EnemyAnimation::Idle);
                    }
                    continue;
                };
                let Some(attack_spot) = barriers.attack_spot(&window.id, slot) else {
                    continue;
                };
                if !at_window_slot(feet, attack_spot, definition.tuning.step_height) {
                    zombie.destination = attack_spot + Vec3::Y * half_height;
                    approaching_barrier = true;
                }
                if !approaching_barrier {
                    if barriers.obstructed(&window.id) {
                        zombie.velocity = Vec3::ZERO;
                        if let Some((board, slot)) =
                            barriers.claim(&window.id, entity, session.random())
                        {
                            zombie.tear = Some(BoardTear {
                                barrier: window.id.clone(),
                                board,
                                slot,
                                pulling: false,
                                destroyed: false,
                                crawling: zombie.crawler,
                            });
                            zombie.traversal_clip = Some(
                                window.boards[board]
                                    .attack(slot, zombie.crawler)
                                    .grab_clip
                                    .clone(),
                            );
                            zombie.transition(EnemyAnimation::Tear);
                            let delta = end - start;
                            transform.rotation = Quat::from_rotation_y((-delta.z).atan2(delta.x));
                            if let Some(placement) = definition
                                .content
                                .placements
                                .iter()
                                .find(|p| p.id == window.placement)
                            {
                                let sample = Vec3::from_array(
                                    window.boards[board]
                                        .attack(slot, zombie.crawler)
                                        .grab_motion
                                        .translation_at(0.),
                                );
                                transform.translation = Vec3::from_array(placement.position)
                                    + Vec3::Y * half_height
                                    + Quat::from_rotation_y(placement.yaw) * sample;
                                transform.rotation = Quat::from_rotation_y(placement.yaw);
                            }
                        } else {
                            let player =
                                player_transform.translation - Vec3::Y * player_state.height * 0.5;
                            let feet = transform.translation - Vec3::Y * half_height;
                            let target = (targetable
                                && window.reach_through.as_ref().is_some_and(|attack| {
                                    (player - feet).xz().length_squared() <= attack.range.powi(2)
                                }))
                            .then_some(player_entity);
                            zombie.barrier_wait = 0.1;
                            if !zombie.barrier_behavior(
                                window,
                                Some(slot),
                                target,
                                &transform,
                                &mut session,
                            ) {
                                zombie.transition(EnemyAnimation::Idle);
                            }
                        }
                        continue;
                    }
                    if window.enter.is_some() {
                        let Some(clip) =
                            window.entry_clip(zombie.gait, slot, zombie.crawler, session.random())
                        else {
                            continue;
                        };
                        let Some(placement) = definition
                            .content
                            .placements
                            .iter()
                            .find(|placement| placement.id == window.placement)
                        else {
                            continue;
                        };
                        zombie.transition(EnemyAnimation::Traverse);
                        zombie.elapsed = 0.;
                        zombie.traversal_clip = Some(clip.name.clone());
                        zombie.barrier_action = Some(BarrierAnimation {
                            barrier: window.id.clone(),
                            reach: false,
                            enter: true,
                            clip: clip.clone(),
                            origin: Vec3::from_array(placement.position) + Vec3::Y * half_height,
                            rotation: Quat::from_rotation_y(placement.yaw),
                            target: None,
                            waiting_slot: false,
                        });
                        zombie.velocity = Vec3::ZERO;
                        commands.entity(entity).insert(ColliderDisabled);
                        barriers.release(entity);
                        barriers.entries += 1;
                        continue;
                    }
                    barriers.release(entity);
                    barriers.entries += 1;
                }
            }
            if !approaching_barrier {
                if let Some(profiles) = enemy
                    .traversals
                    .get(&alias)
                    .filter(|profiles| !profiles.is_empty())
                {
                    let index = zombie
                        .locomotion_seed
                        .wrapping_add(zombie.animation_sequence as u32)
                        as usize
                        % profiles.len();
                    let profile = &profiles[index];
                    let rotation = Quat::from_rotation_y(yaw);
                    let mut motion = TraversalMotion {
                        start: start + Vec3::Y * half_height,
                        end: end + Vec3::Y * half_height,
                        alias,
                        rotation,
                        profile: index,
                    };
                    if zombie.source_entrance.is_none()
                        && let Some(physics) = enemy.physics
                    {
                        let ground = crate::environment::actor_solids(
                            [entity, player_entity]
                                .into_iter()
                                .chain(positions.iter().map(|(other, _)| *other))
                                .chain(&sensors),
                        );
                        motion.ground_endpoints(
                            transform.translation,
                            half_height,
                            definition.tuning.physics.skin_width,
                            |marker| {
                                query
                                    .cast_ray(marker, Dir3::NEG_Y, physics.height, false, &ground)
                                    .filter(|hit| {
                                        hit.normal.y >= definition.tuning.physics.ground_normal_min
                                    })
                                    .map(|hit| hit.distance)
                            },
                        );
                        if motion.single_file() {
                            // Take turns through the opening. A climb needs room on
                            // the sill. A drop can still land beside a grounded actor.
                            if landing_in_use(
                                motion.end,
                                physics.radius,
                                reserved_landings,
                                if motion.alias.starts_with("zm_scaffold_")
                                    || motion.end.y > motion.start.y + definition.tuning.step_height
                                {
                                    positions
                                } else {
                                    &[]
                                },
                                entity,
                            ) {
                                zombie.velocity = Vec3::ZERO;
                                zombie.transition(EnemyAnimation::Idle);
                                continue;
                            }
                            reserved_landings.push(motion.end);
                        }
                    }
                    zombie.traversal = Some(motion);
                    zombie.traversal_clip =
                        profile.animation.0.rsplit('.').next().map(str::to_owned);
                    zombie.transition(EnemyAnimation::Traverse);
                    zombie.velocity = Vec3::ZERO;
                    transform.rotation = rotation;
                    commands.entity(entity).insert(ColliderDisabled);

                    continue;
                }
            }
        }
        let delta = zombie.destination - transform.translation;
        let direction = Vec3::new(delta.x, 0., delta.z).normalize_or_zero();
        let moving = !ignored
            && zombie.action != EnemyAnimation::Attack
            && !(lure.is_some() && distance < 0.4);
        if moving {
            let action = if zombie.tank_chasing {
                EnemyAnimation::Sprint
            } else {
                match zombie.gait {
                    crate::rounds::Gait::Walk => EnemyAnimation::Walk,
                    crate::rounds::Gait::Run => EnemyAnimation::Run,
                    crate::rounds::Gait::Sprint => EnemyAnimation::Sprint,
                }
            };
            if zombie.action != action {
                zombie.transition(action);
                zombie.elapsed = dt * wounds.movement_scale();
            }
        }
        zombie.motion_clip = if let Some(combat) = zombie.combat_clip(enemy) {
            zombie.clip_index(&definition, |clip| clip.id == combat.animation)
        } else {
            zombie
                .locomotion_clip(enemy)
                .and_then(|name| zombie.named_clip_index(enemy, &definition, name))
        };
        let motion = zombie
            .motion_clip
            .and_then(|i| definition.content.animations[i].root_motion.as_ref());
        let displacement = if moving || zombie.action == EnemyAnimation::Attack {
            motion
                .map(|motion| {
                    let start = (zombie.elapsed - dt * wounds.movement_scale()).max(0.);
                    Vec3::from_array(if zombie.action == EnemyAnimation::Attack {
                        let a = motion.translation_at(start);
                        let b = motion.translation_at(zombie.elapsed);
                        std::array::from_fn(|axis| b[axis] - a[axis])
                    } else {
                        motion.loop_displacement(start, zombie.elapsed)
                    })
                })
                .unwrap_or(Vec3::ZERO)
        } else {
            Vec3::ZERO
        };
        let velocity = if zombie.action == EnemyAnimation::Attack {
            zombie.combat_rotation * displacement / dt
        } else {
            direction * displacement.xz().length().min(delta.xz().length()) / dt
        };
        zombie.velocity.x = velocity.x;
        zombie.velocity.z = velocity.z;
        if moving && !approaching_barrier {
            let mut separate = Vec3::ZERO;
            let flank = !on_vehicle
                && entrance.is_none()
                && lure.is_none()
                && goal.is_none()
                && melee_distance < 3.25
                && direction.dot(melee_delta) > 0.;
            let mut nearest = f32::MAX;
            for (other, point) in positions.iter() {
                if *other == entity {
                    continue;
                }
                let delta = transform.translation - *point;
                if delta.y.abs() >= 1. || delta.x.abs() >= 0.85 || delta.z.abs() >= 0.85 {
                    continue;
                }
                let flat = delta.with_y(0.);
                let distance = flat.length();
                if distance > 0.001 && distance < 0.85 {
                    separate += flat / distance * (1. - distance / 0.85);
                }
                // Clear the corner of the attacker's square hull before turning in.
                // Straight separation pushes the walker back into the window.
                if flank
                    && distance < nearest
                    && -flat.dot(direction) > distance * 0.3
                    && point.distance_squared(target) < (64. * 0.0254_f32).powi(2)
                {
                    let front = (target - *point).with_y(0.).normalize_or_zero();
                    let side = front.cross(Vec3::Y);
                    let shoulder =
                        side * (0.9 / side.abs().max_element().max(0.5)).copysign(side.dot(flat));
                    let steer = (shoulder - flat).normalize_or_zero();
                    let speed = velocity.xz().length();
                    zombie.velocity.x = steer.x * speed;
                    zombie.velocity.z = steer.z * speed;
                    nearest = distance;
                }
            }
            if separate.length_squared() > 0.001 {
                let separate = separate.clamp_length_max(0.65);
                zombie.velocity += separate;
            }
        }
        if zombie.action == EnemyAnimation::Attack {
            let rotation = motion
                .map(|motion| {
                    Quat::from_array(motion.rotation_at(zombie.elapsed))
                        * Quat::from_array(motion.rotation_at(0.)).inverse()
                })
                .unwrap_or(Quat::IDENTITY);
            transform.rotation = zombie.combat_rotation * rotation;
        } else if moving && direction != Vec3::ZERO {
            transform.rotation = Quat::from_rotation_y((-direction.z).atan2(direction.x));
        }

        let grounded = actor_grounded(
            &slide,
            shape,
            transform.translation,
            half_height,
            &actor_filter,
            &definition.tuning,
        );
        if grounded {
            zombie.velocity.y = zombie.velocity.y.max(0.);
        }
        zombie.velocity.y = (zombie.velocity.y - definition.tuning.gravity * dt).max(-30.);
        let before = transform.translation;
        let result = crate::player::slide_character(
            &slide,
            &query,
            crate::player::MotionShape {
                collider: shape,
                radius: enemy.physics.map_or(0.3, |physics| physics.radius),
                step_height: definition.tuning.step_height,
                grounded,
            },
            before,
            zombie.velocity,
            time.delta(),
            &actor_filter,
        );
        transform.translation = result.position;
        zombie.velocity = result.projected_velocity;
        if moving {
            if !on_vehicle && zombie.needs_reroute(before, transform.translation, dt) {
                zombie.destination = if let Some(entrance) = &entrance {
                    let next = navigation
                        .alternate_entrance(feet, entrance, &access)
                        .unwrap_or_else(|| entrance.clone());
                    let destination =
                        navigation.entrance_destination(feet, &next, None, &access, |_| false);
                    if next.node != entrance.node {
                        barriers.release(entity);
                        zombie.source_entrance = Some(next);
                    }
                    destination
                } else {
                    navigation.alternate(
                        feet,
                        target - Vec3::Y * target_center,
                        zombie.destination - Vec3::Y * half_height,
                        &access,
                    )
                } + Vec3::Y * half_height;
                zombie.navigation = 0.5;
            }
        } else {
            zombie.stuck = None;
            if zombie.action != EnemyAnimation::Attack {
                zombie.transition(EnemyAnimation::Idle);
            }
        }
    }
}
fn at_window_slot(feet: Vec3, slot: Vec3, step_height: f32) -> bool {
    let delta = slot - feet;
    // Ground contact can leave feet above the slot, so the goal radius is planar.
    delta.xz().length_squared() <= (2. * 0.0254_f32).powi(2) && delta.y.abs() <= step_height
}
fn nearby_landing(
    query: &SpatialQuery,
    shape: &Collider,
    end: Vec3,
    half_height: f32,
    filter: &SpatialQueryFilter,
    route_filter: &SpatialQueryFilter,
    navigation: &Navigation,
    access: &crate::access::ZoneAccess,
    occupied: &impl Fn(Vec3) -> bool,
) -> Option<Vec3> {
    for radius in [0.8, 1.2, 1.6] {
        for index in 0..16 {
            let angle = index as f32 * std::f32::consts::TAU / 16.;
            let probe = end + Vec3::new(angle.cos() * radius, 0., angle.sin() * radius);
            let Some(floor) = query.cast_shape(
                shape,
                probe + Vec3::Y * 0.45,
                Quat::IDENTITY,
                Dir3::NEG_Y,
                &ShapeCastConfig::from_max_distance(0.9),
                filter,
            ) else {
                continue;
            };
            if floor.normal1.y < 0.65 {
                continue;
            }
            let candidate = probe + Vec3::Y * (0.45 - floor.distance + 0.03);
            if (candidate.y - end.y).abs() > 0.45
                || occupied(candidate)
                || !navigation.direct_allowed(
                    end - Vec3::Y * half_height,
                    candidate - Vec3::Y * half_height,
                    access,
                )
                || !query
                    .shape_intersections(shape, candidate, Quat::IDENTITY, filter)
                    .is_empty()
            {
                continue;
            }
            // Sweep above the tread. The landing marker can be partly inside a slope.
            let start = end.with_y(end.y.max(candidate.y) + 0.2);
            let delta = (candidate - end).with_y(0.);
            let Ok(dir) = Dir3::new(delta) else {
                continue;
            };
            if query
                .cast_shape(
                    shape,
                    start,
                    Quat::IDENTITY,
                    dir,
                    &ShapeCastConfig {
                        ignore_origin_penetration: true,
                        ..ShapeCastConfig::from_max_distance(delta.length())
                    },
                    route_filter,
                )
                .is_none()
            {
                return Some(candidate);
            }
        }
    }
    None
}

// ColliderDisabled is removed by deferred commands. Other actors landing in
// this tick cannot see the restored hull in SpatialQuery yet.
#[derive(Default)]
struct PendingLandings(Vec<(Vec3, Vec3)>);

impl PendingLandings {
    fn reserve(&mut self, shape: &Collider, center: Vec3) {
        if let Some(bounds) = shape.shape().as_cuboid() {
            self.0.push((center, bounds.half_extents));
        }
    }

    fn overlaps(&self, shape: &Collider, center: Vec3) -> bool {
        let Some(bounds) = shape.shape().as_cuboid() else {
            return false;
        };
        self.0.iter().any(|(other, half)| {
            (center - *other)
                .abs()
                .cmplt(bounds.half_extents + *half)
                .all()
        })
    }
}

#[test]
fn simultaneous_landings_respect_the_full_zombie_hull() {
    let mut pending = PendingLandings::default();
    let body = Collider::cuboid(0.762, 1.8288, 0.762);
    let crawler = Collider::cuboid(0.762, 0.6096, 0.762);
    assert!(!pending.overlaps(&body, Vec3::ZERO));
    pending.reserve(&body, Vec3::ZERO);

    // Both nearby-landing rings can still intersect a 30-inch square body.
    // The neighboring village exits overlap on both horizontal axes.
    assert!(pending.overlaps(&body, Vec3::new(0.4064, -0.10998, 0.6096)));
    assert!(pending.overlaps(&body, Vec3::X * 0.75));
    assert!(pending.overlaps(&body, (Vec3::X + Vec3::Z).normalize()));
    assert!(pending.overlaps(&body, Vec3::Y * 1.4));
    assert!(!pending.overlaps(&crawler, Vec3::Y * 1.4));
    assert!(!pending.overlaps(&body, Vec3::Z * 0.8));
}

fn corpses(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    definition: Res<GameDefinition>,
    mut enemies: Query<
        (
            Entity,
            &mut Zombie,
            &Vitality,
            &crate::combat_effects::Wounds,
            &mut Transform,
            &mut Visibility,
            Option<&ClientRagdollRequested>,
            Option<&ActorCorpse>,
            Option<&ragdoll::PhysicalRagdoll>,
            Has<crate::staff_fields::VortexVictim>,
        ),
        (Without<crate::panzer::Panzer>, Without<Player>),
    >,
    players: Query<(&Player, &Transform), Without<Zombie>>,
    positions: Query<&Position>,
    gun: Option<Res<crate::cheats::physics::PhysicsGun>>,
    mut occupied: Local<Vec<Option<(Entity, Vec3)>>>,
) {
    let limit = definition.rounds.corpse_limit;
    occupied.clear();
    occupied.resize(limit as usize, None);
    let held = gun.and_then(|gun| gun.held);
    let location = |physical: Option<&ragdoll::PhysicalRagdoll>, fallback: Vec3| {
        physical
            .and_then(|body| body.bodies().next())
            .and_then(|pelvis| positions.get(pelvis).ok())
            .map_or(fallback, |p| p.0)
    };
    for (entity, zombie, _, _, pose, _, _, corpse, physical, _) in enemies.iter() {
        if let Some(corpse) = corpse
            && let Some(enemy) = definition
                .content
                .enemies
                .iter()
                .find(|enemy| enemy.id == zombie.definition)
            && let Some(slot) = occupied.get_mut(corpse.slot as usize)
        {
            *slot = Some((
                entity,
                location(
                    physical,
                    pose.translation - body_center(enemy, zombie.crawler),
                ),
            ));
        }
    }
    let (eye, forward) =
        players
            .iter()
            .next()
            .map_or((Vec3::ZERO, Vec3::NEG_Z), |(player, pose)| {
                (
                    pose.translation,
                    Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.) * Vec3::NEG_Z,
                )
            });
    for (
        entity,
        mut zombie,
        vitality,
        wounds,
        mut pose,
        mut visibility,
        ragdoll,
        corpse,
        physical,
        in_vortex,
    ) in &mut enemies
    {
        if corpse.is_some() {
            zombie.elapsed += time.delta_secs();
            continue;
        }
        if vitality.state() != LifeState::ActorDead {
            continue;
        }
        let Some(enemy) = definition
            .content
            .enemies
            .iter()
            .find(|e| e.id == zombie.definition)
        else {
            continue;
        };
        if zombie.action != EnemyAnimation::Death {
            zombie.moving_at_death = matches!(
                zombie.action,
                EnemyAnimation::Walk | EnemyAnimation::Run | EnemyAnimation::Sprint
            ) && zombie.velocity.xz().length_squared() > 0.2_f32.powi(2);
            zombie.transition(EnemyAnimation::Death);
            zombie.combat_rotation = pose.rotation;
            zombie.start_combat(
                enemy,
                if wounds.shattered && wounds.crawler {
                    EnemyCombat::FreezeDeathCrawl
                } else if wounds.shattered {
                    EnemyCombat::FreezeDeath
                } else if wounds.electrical > 0. && wounds.crawler {
                    EnemyCombat::LightningDeathCrawl
                } else if wounds.electrical > 0. {
                    EnemyCombat::LightningDeath
                } else if wounds.crawler {
                    EnemyCombat::DeathCrawl
                } else if wounds.burned {
                    EnemyCombat::FireDeath
                } else {
                    EnemyCombat::Death
                },
            );
            zombie.tank_animation = None;
            zombie.motion_clip = zombie.combat_clip(enemy).and_then(|combat| {
                zombie.clip_index(&definition, |clip| clip.id == combat.animation)
            });
            commands.entity(entity).insert(ColliderDisabled);
            if wounds.disintegrated {
                *visibility = Visibility::Hidden;
            }
        }
        let previous = zombie.elapsed;
        zombie.elapsed += time.delta_secs();
        let death_seconds = zombie
            .combat_clip(enemy)
            .map_or(enemy.death_seconds, |c| c.seconds);
        if wounds.shattered {
            let clip = zombie
                .motion_clip
                .map(|i| &definition.content.animations[i]);
            let notes = clip.map_or(&[][..], |clip| clip.notifications.as_slice());
            for note in notes {
                if previous < note.seconds
                    && zombie.elapsed >= note.seconds
                    && let Some(alias) = note.event.strip_prefix("sndnt#")
                {
                    crate::audio::emit(
                        &mut commands,
                        alias,
                        crate::audio::SoundSource::World(pose.translation),
                    );
                }
            }
            let shatter = notes
                .iter()
                .find(|note| matches!(note.event.as_str(), "shatter" | "die"))
                .map_or(0., |note| note.seconds);
            if *visibility != Visibility::Hidden && zombie.elapsed >= shatter {
                *visibility = Visibility::Hidden;
                crate::native_fx::emit(
                    &mut commands,
                    "weapon/zmb_staff/fx_zmb_staff_ice_exp",
                    Transform::from_translation(pose.translation),
                );
                if !notes
                    .iter()
                    .any(|note| note.event == "sndnt#wpn_waterstaff_shatter_zombie")
                {
                    crate::audio::emit(
                        &mut commands,
                        "wpn_waterstaff_shatter_zombie",
                        crate::audio::SoundSource::World(pose.translation),
                    );
                }
            }
        } else if physical.is_none() && ragdoll.is_none() && !wounds.disintegrated {
            let clip = zombie
                .motion_clip
                .map(|i| &definition.content.animations[i]);
            let handoff = enemy.ragdoll.as_ref().map(|_| {
                if wounds.headless && matches!(zombie.combat, Some((EnemyCombat::Death, _))) {
                    0.
                } else {
                    clip.map_or(0., ragdoll::handoff_time).min(death_seconds)
                }
            });
            if handoff != Some(0.) {
                zombie.death_motion(
                    &mut pose,
                    clip.and_then(|clip| clip.root_motion.as_ref()),
                    previous,
                    death_seconds,
                    time.delta_secs(),
                );
            }
            if handoff.is_some_and(|at| zombie.elapsed >= at) {
                commands.entity(entity).insert(ClientRagdollRequested);
            }
        }
        let retirement = (death_seconds / definition.rounds.actor_think_seconds).ceil()
            * definition.rounds.actor_think_seconds;
        if !in_vortex && zombie.elapsed >= retirement {
            if occupied.is_empty() {
                commands.entity(entity).despawn();
                continue;
            }
            let mut slot = corpse_slot(&occupied, eye, forward);
            if occupied
                .get(slot)
                .is_some_and(|entry| entry.is_some_and(|(e, _)| Some(e) == held))
            {
                let Some(other) = occupied
                    .iter()
                    .position(|entry| entry.is_none_or(|(e, _)| Some(e) != held))
                else {
                    commands.entity(entity).despawn();
                    continue;
                };
                slot = other;
            }
            if let Some((evicted, _)) = occupied[slot] {
                commands.entity(evicted).despawn();
            }
            occupied[slot] = Some((
                entity,
                location(
                    physical,
                    pose.translation - body_center(enemy, zombie.crawler),
                ),
            ));
            commands
                .entity(entity)
                .insert(ActorCorpse { slot: slot as u8 });
        }
    }
}

fn corpse_slot(occupied: &[Option<(Entity, Vec3)>], eye: Vec3, forward: Vec3) -> usize {
    if let Some(free) = occupied.iter().position(Option::is_none) {
        return free;
    }
    let horizontal = forward.with_y(0.);
    let flat = horizontal.length_squared() > 0.;
    let forward = if flat {
        horizontal.normalize()
    } else {
        forward
    };
    let mut behind = None;
    let mut side = None;
    let mut farthest = None;
    for (slot, corpse) in occupied.iter().enumerate() {
        let Some((_, position)) = corpse else {
            continue;
        };
        let mut delta = *position - eye;
        if flat {
            delta.y = 0.;
        }
        let dot = delta.dot(forward);
        let distance = delta.length_squared();
        if dot < 0. && behind.is_none_or(|(_, previous)| distance > previous) {
            behind = Some((slot, distance));
        }
        if dot * dot <= distance * 0.5 && side.is_none_or(|(_, previous)| distance > previous) {
            side = Some((slot, distance));
        }
        if farthest.is_none_or(|(_, previous)| distance > previous) {
            farthest = Some((slot, distance));
        }
    }
    behind.or(side).or(farthest).map_or(0, |(slot, _)| slot)
}
fn spawn_actors(
    mut commands: Commands,
    server: Res<AssetServer>,
    definition: Option<Res<GameDefinition>>,
    enemies: Query<(Entity, &Zombie), Without<HasActor>>,
) {
    let Some(definition) = definition else {
        return;
    };
    for (owner, zombie) in &enemies {
        let Some(enemy) = definition
            .content
            .enemies
            .iter()
            .find(|e| e.id == zombie.definition)
        else {
            continue;
        };
        let mut scenes = enemy
            .presentation
            .iter()
            .map(|id| (id, None, None, false))
            .chain(enemy.parts.iter().map(|part| {
                (
                    &part.presentation,
                    Some(part.socket.clone()),
                    part.root_joint.clone(),
                    false,
                )
            }))
            .collect::<Vec<_>>();
        if let Some(gibs) = &enemy.gibs {
            let mut used = BTreeSet::new();
            scenes.extend(
                gibs.presentations()
                    .filter_map(|id| used.insert(id).then_some((id, None, None, true))),
            );
        }
        let mut pending = Vec::new();
        for (id, socket, partial_root, replacement) in scenes {
            let Some(scene) = definition
                .content
                .presentations
                .iter()
                .find(|p| p.id == *id)
                .and_then(|p| p.scene.as_ref())
            else {
                continue;
            };
            let body = socket.is_none();
            let source = server
                .load_builder()
                .with_settings(|settings: &mut bevy::gltf::GltfLoaderSettings| {
                    settings.load_animations = false;
                    settings.load_materials = bevy::asset::RenderAssetUsages::RENDER_WORLD;
                })
                .load(scene.split('#').next().unwrap_or(scene).to_owned());
            pending.push((
                WorldAssetRoot(
                    server
                        .load_builder()
                        .with_settings(|settings: &mut bevy::gltf::GltfLoaderSettings| {
                            settings.load_animations = false;
                            settings.load_materials = bevy::asset::RenderAssetUsages::RENDER_WORLD;
                        })
                        .load(scene.to_owned()),
                ),
                ActorRig {
                    presentation: id.clone(),
                    replacement,
                    primary: body && !replacement,
                    owner,
                    source,
                    socket,
                    socket_entity: None,
                    partial_root,
                    ready: false,
                    attached: body,
                    sockets: HashMap::new(),
                },
                if body {
                    Transform::from_translation(if zombie.definition.0 == "enemy.panzer" {
                        Vec3::Y * -1.2
                    } else {
                        -body_center(enemy, zombie.crawler)
                    })
                } else {
                    Transform::default()
                },
                if body && !replacement {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ));
        }
        commands.queue(move |world: &mut World| {
            if world.get::<Zombie>(owner).is_none() {
                return;
            }
            for bundle in pending {
                world.spawn((ChildOf(owner), bundle));
            }
            world.entity_mut(owner).insert(HasActor);
        });
    }
}
fn ready(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    mut rigs: Query<&mut ActorRig>,
    children: Query<&Children>,
    names: Query<&Name>,
    definition: Res<GameDefinition>,
    enemies: Query<&Zombie>,
) {
    let Ok(mut rig) = rigs.get_mut(event.entity) else {
        return;
    };
    rig.ready = true;
    rig.attached = rig.socket.is_none();
    rig.socket_entity = None;
    rig.sockets.clear();
    let owner = rig.owner;
    let body = rig.socket.is_none() && !rig.replacement;
    commands.entity(owner).remove::<ActorReady>();
    if let Ok(zombie) = enemies.get(rig.owner)
        && let Some(enemy) = definition
            .content
            .enemies
            .iter()
            .find(|e| e.id == zombie.definition)
    {
        let bones: BTreeMap<_, _> = children
            .iter_descendants(event.entity)
            .filter_map(|child| {
                names
                    .get(child)
                    .ok()
                    .map(|name| (name.as_str().to_owned(), child))
            })
            .collect();
        let bindings = enemy
            .hit_regions
            .iter()
            .filter(|r| r.presentation == rig.presentation)
            .filter_map(|r| {
                Some(crate::hit_regions::HitBinding {
                    id: r.id.clone(),
                    region: r.region,
                    joint: *bones.get(&r.joint)?,
                    bounds: r.bounds,
                    sphere: r.sphere,
                })
            })
            .collect();
        commands
            .entity(event.entity)
            .insert(crate::hit_regions::HitRig {
                owner: rig.owner,
                bindings,
                active: !rig.replacement,
            });
    }
    for child in children.iter_descendants(event.entity) {
        if (rig.socket.is_none() || !rig.replacement)
            && let Ok(name) = names.get(child)
        {
            rig.sockets.entry(name.to_string()).or_insert(child);
        }
        if rig
            .partial_root
            .as_ref()
            .is_some_and(|root| names.get(child).is_ok_and(|n| n.as_str() == root))
        {
            commands.entity(child).insert(PartialRoot);
        }
    }
    drop(rig);
    if body {
        for mut part in &mut rigs {
            if part.owner == owner && part.socket.is_some() {
                part.attached = false;
                part.socket_entity = None;
            }
        }
    }
}
fn attach_parts(
    mut commands: Commands,
    mut rigs: Query<(Entity, &mut ActorRig)>,
    children: Query<&Children>,
) {
    let _span = info_span!("enemy_attachment_lifecycle").entered();
    let attachments: Vec<_> = rigs
        .iter()
        .filter(|(_, rig)| rig.socket.is_some() && rig.ready)
        .filter_map(|(entity, rig)| {
            let socket = rig.socket.as_ref()?;
            let parent = rigs
                .iter_many(children.get(rig.owner).ok()?)
                .matched()
                .filter(|(_, body)| body.ready)
                .find_map(|(_, body)| body.socket(rig.owner, socket))?;
            (!rig.attached || rig.socket_entity != Some(parent)).then_some((entity, parent))
        })
        .collect();
    for (entity, parent) in attachments {
        let Ok((_, mut rig)) = rigs.get_mut(entity) else {
            continue;
        };
        commands.entity(entity).insert(ChildOf(rig.owner));
        rig.socket_entity = Some(parent);
        rig.attached = true;
    }
}
fn admit_ready(
    mut commands: Commands,
    enemies: Query<(Entity, &Children), (With<Zombie>, Without<ActorReady>)>,
    rigs: Query<(&ActorRig, &crate::animation::SceneClips, &AnimationPlayer)>,
) {
    for (owner, children) in &enemies {
        let mut parts = rigs.iter_many(children).matched().peekable();
        if parts.peek().is_some()
            && parts.all(|(rig, clips, player)| {
                rig.ready
                    && rig.attached
                    && clips.ready
                    && (rig.socket.is_some() || player.playing_animations().next().is_some())
            })
        {
            commands.entity(owner).insert(ActorReady);
        }
    }
}
fn animate(
    time: Res<Time>,
    state: Res<State<GameState>>,
    definition: Option<Res<GameDefinition>>,
    enemies: Query<(
        &Zombie,
        &crate::combat_effects::Wounds,
        Has<ragdoll::PhysicalRagdoll>,
        Option<Ref<ClientRagdollRequested>>,
        Option<&ScriptRate>,
    )>,
    panzers: Query<&crate::panzer::Panzer>,
    mut assets: crate::animation::ClipAssets,
    mut rigs: Query<(
        &ActorRig,
        &mut crate::animation::SceneClips,
        &mut AnimationPlayer,
        &mut BlendGraphHandle,
    )>,
) {
    let Some(definition) = definition else { return };
    for (rig, mut clips, mut player, mut graph) in &mut rigs {
        if !rig.ready || !rig.attached {
            continue;
        }
        let Ok((zombie, wounds, physical, requested, rate)) = enemies.get(rig.owner) else {
            continue;
        };
        if physical
            || (requested.is_some_and(|request| request.is_added())
                && clips.handoff(&mut player, ragdoll::handoff_delta(&time)))
        {
            continue;
        }
        let Some(enemy) = definition
            .content
            .enemies
            .iter()
            .find(|enemy| enemy.id == zombie.definition)
        else {
            continue;
        };
        let panzer = panzers.get(rig.owner).ok();
        let binding = |name: &str| crate::animation::clip_binding(&definition, &rig.source, name);
        let (name, looping, path) = if let Some(panzer) = panzer {
            let (mut name, looping) = panzer.animation();
            if rig.presentation.0 == "actor.c_zom_mech_claw" {
                name = if matches!(panzer.phase, crate::panzer::PanzerPhase::Claw { .. }) {
                    "ai_zombie_mech_grapple_arm_open_idle"
                } else {
                    "ai_zombie_mech_grapple_arm_closed_idle"
                };
            }
            (name, looping, binding(name))
        } else if let Some(name) = wounds
            .wind_pull
            .map(|pull| pull.clip(zombie.locomotion_seed))
            && let Some(path) = binding(name)
        {
            (name, true, Some(path))
        } else if let Some(clip) = zombie.animation_clip(enemy, &definition) {
            let name = clip.id.0.rsplit('.').next().unwrap();
            (name, clip.looping, binding(name))
        } else {
            continue;
        };
        let Some(path) = path else {
            assert!(
                !rig.primary,
                "Required actor animation {name} missing from {:?}",
                rig.source.path()
            );
            continue;
        };
        let elapsed = panzer.map_or(zombie.elapsed, |panzer| panzer.animation_elapsed);
        let rate = if panzer.is_some() || wounds.shattered {
            1.
        } else {
            wounds.movement_scale() * ScriptRate::scale(rate)
        };
        let blend = if rig.presentation.0 == "actor.c_zom_mech_claw"
            && name == "ai_zombie_mech_grapple_arm_open_idle"
        {
            crate::animation::ClipBlend::CUT
        } else {
            crate::animation::ClipBlend::crossfade(0.2 / rate)
        };
        clips.sample_transition(
            path,
            elapsed,
            looping,
            blend,
            rate,
            if **state == GameState::Playing {
                time.delta_secs()
            } else {
                0.
            },
            &mut player,
            &mut graph,
            &mut assets,
        );
    }
}

fn partial_roots(mut roots: Query<&mut Transform, With<PartialRoot>>) {
    for mut transform in &mut roots {
        if transform.translation != Vec3::ZERO {
            transform.translation = Vec3::ZERO;
        }
        let rotation = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        if transform.rotation != rotation {
            transform.rotation = rotation;
        }
    }
}
fn follow_sockets(
    mut poses: ParamSet<(
        Query<(&Transform, Option<&ChildOf>)>,
        Query<(Entity, &ActorRig, &mut Transform)>,
    )>,
    panzers: Query<(&crate::panzer::Panzer, &GlobalTransform)>,
) {
    let attachments: Vec<_> = poses
        .p1()
        .iter()
        .filter(|(_, rig, _)| rig.ready && rig.attached)
        .filter_map(|(entity, rig, _)| {
            Some((
                entity,
                rig.socket_entity?,
                rig.owner,
                rig.presentation.0 == "actor.c_zom_mech_claw",
            ))
        })
        .collect();
    let transforms = poses.p0();
    let followed: Vec<_> = attachments
        .into_iter()
        .filter_map(|(entity, socket, owner, claw)| {
            let mut cursor = socket;
            let mut local = Mat4::IDENTITY;
            while cursor != owner {
                let Ok((pose, Some(parent))) = transforms.get(cursor) else {
                    return None;
                };
                local = pose.to_matrix() * local;
                cursor = parent.parent();
            }
            let mut followed =
                Transform::from_matrix(local * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2))
                    .with_scale(Vec3::ONE);
            if claw && let Ok((panzer, origin)) = panzers.get(owner) {
                let tip = match panzer.phase {
                    crate::panzer::PanzerPhase::Claw { tip, .. }
                    | crate::panzer::PanzerPhase::ClawCatch { tip, .. }
                    | crate::panzer::PanzerPhase::ClawReturn { tip } => Some(tip),
                    crate::panzer::PanzerPhase::Pulling(_) => panzer
                        .captured
                        .and_then(|player| transforms.get(player).ok())
                        .map(|(pose, _)| pose.translation),
                    _ => None,
                };
                if let Some(tip) = tip {
                    followed.translation = origin.affine().inverse().transform_point3(tip);
                }
            }
            Some((entity, followed))
        })
        .collect();
    for (entity, followed) in followed {
        if let Ok((_, _, mut pose)) = poses.p1().get_mut(entity) {
            pose.set_if_neq(followed);
        }
    }
}
#[derive(Default)]
struct DistanceClock {
    player: Option<Entity>,
    remaining: f32,
}

fn tracking_range(map: crate::maps::MapId, crawler: bool) -> (f32, f32) {
    use crate::maps::MapId;
    let (distance, height) = match map {
        MapId::Origins => (1520., 1000.),
        MapId::TranZit => (1500., f32::INFINITY),
        MapId::DieRise => (1000., 500.),
        MapId::Buried => (if crawler { 2400. } else { 1600. }, 600.),
    };
    ((distance * 0.0254_f32).powi(2), height * 0.0254)
}

fn buried_group(zone: &str) -> u8 {
    match zone {
        "zone.start" | "zone.start_lower" => 1,
        "zone.mansion_backyard" | "zone.maze" | "zone.maze_staircase" => 2,
        _ => 0,
    }
}

fn replace_distant(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut clock: Local<DistanceClock>,
    riding: Query<
        (),
        Or<(
            With<crate::maps::OnVehicle>,
            With<crate::maps::BoardingBus>,
            With<crate::tank::TankMotion>,
        )>,
    >,
    actors: Query<(), Or<(With<Zombie>, With<Player>, With<Sensor>)>>,
    mut hits: MessageReader<crate::damage::DamageApplied>,
    mut enemies: Query<
        (
            Entity,
            &mut Zombie,
            &Transform,
            &Vitality,
            &crate::rounds::PopulationKind,
        ),
        (
            Without<crate::panzer::Panzer>,
            Without<crate::cheats::physics::LivingRagdoll>,
        ),
    >,
    players: Query<(Entity, &Player, &Transform), Without<Zombie>>,
    query: SpatialQuery,
    volumes: Query<&crate::access::ZoneSensor>,
    access: Res<crate::access::ZoneAccess>,
    mut session: ResMut<crate::gameplay::Session>,
    definition: Res<GameDefinition>,
    mut barriers: ResMut<crate::barriers::Barriers>,
    mut evidence: ResMut<crate::rounds::RoundEvidence>,
) {
    use crate::maps::MapId;
    for hit in hits.read() {
        if let Ok((_, mut zombie, _, _, _)) = enemies.get_mut(hit.impact.target) {
            zombie.known_damage |= hit.impact.source.player_attributed();
        }
    }
    let Ok((entity, player, body)) = players.single() else {
        return;
    };
    let map = definition.map;
    let interval = if map == MapId::Buried { 0.4 } else { 10. };
    if clock.player != Some(entity) {
        clock.player = Some(entity);
        clock.remaining = interval;
    }
    clock.remaining -= time.delta_secs();
    if clock.remaining > 0. {
        return;
    }
    clock.remaining += interval;
    evidence.distance_checks += 1;
    let tunnel = map == MapId::Origins
        && access.occupied.iter().any(|z| {
            matches!(
                z.0.as_str(),
                "zone.air_stairs" | "zone.bolt_stairs" | "zone.fire_stairs" | "zone.ice_stairs"
            )
        });
    let occupied = access
        .occupied
        .iter()
        .fold(0, |mask, z| mask | buried_group(&z.0));
    let zone_probe = (map == MapId::Buried).then(|| Collider::sphere(0.03));
    let zone_filter = SpatialQueryFilter::from_mask(crate::access::ZONE_SENSOR_LAYER);
    let fov = crate::rendering::BASE_FOV_DEGREES.to_radians();
    let forward = Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.) * Vec3::NEG_Z;
    let origin = body.translation - Vec3::Y * player.height * 0.5;
    let mut living = enemies
        .iter()
        .filter(|(_, _, _, health, _)| health.state() == LifeState::ActorAlive)
        .count();
    let shaft = map == MapId::DieRise
        && access
            .occupied
            .iter()
            .any(|z| z.0.starts_with("zone.orange_elevator_shaft"));
    for (entity, mut zombie, pose, health, kind) in &mut enemies {
        if health.state() != LifeState::ActorAlive
            || *kind != crate::rounds::PopulationKind::Ordinary
        {
            continue;
        }
        if zombie.stunned > 0. {
            zombie.path_watch = None;
            continue;
        }
        let stalled = if riding.contains(entity) {
            zombie.path_watch = None;
            0.
        } else {
            zombie.stalled_seconds(pose.translation, interval)
        };
        // _zm_spawner's failed entrance timeout includes blocked spawn landings.
        let failed_entry = !zombie.completed_emerging() && stalled >= 20.;
        if !failed_entry
            && (zombie.spawn_anchor.is_some()
                || zombie.traversal.as_ref().is_some_and(|m| m.alias == "rise"))
        {
            continue;
        }
        let Some(enemy) = definition
            .content
            .enemies
            .iter()
            .find(|e| e.id == zombie.definition)
        else {
            continue;
        };
        let feet = pose.translation - body_center(enemy, zombie.crawler);
        let delta = feet - origin;
        let distance = delta.length_squared();
        let (radius, height) = if matches!(map, MapId::DieRise | MapId::Buried)
            && zombie.completed_emerging()
            && stalled >= 2.
        {
            let (distance, height) = if shaft { (500., 200.) } else { (800., 300.) };
            ((distance * 0.0254_f32).powi(2), height * 0.0254)
        } else {
            tracking_range(map, zombie.crawler)
        };
        let near = (distance < radius * if tunnel { 2.25 } else { 1. } && delta.y.abs() < height)
            || (distance < radius * 3.
                && forward.dot(delta.normalize_or_zero()) >= (fov * 0.4).cos());
        // Keep queues within striking distance. A wall between the actor and
        // player can strand a walker even when they are only a metre apart.
        let failed_chase = if stalled >= 20. && zombie.completed_emerging() {
            let eye = origin + Vec3::Y * player.eye_height;
            let to_actor = pose.translation - eye;
            let hidden = Dir3::new(to_actor).is_ok_and(|direction| {
                query
                    .cast_ray_predicate(
                        eye,
                        direction,
                        to_actor.length(),
                        false,
                        &crate::environment::solids([]),
                        &|id| !actors.contains(id),
                    )
                    .is_some()
            });
            hidden
                || distance > (128. * 0.0254_f32).powi(2)
                    && (stalled >= 40.
                        || forward.dot(to_actor.normalize_or_zero()) < (fov * 0.5).cos())
        } else {
            false
        };
        if near
            && !failed_entry
            && !failed_chase
            && !zone_probe.as_ref().is_some_and(|probe| {
                query
                    .shape_intersections(probe, feet, Quat::IDENTITY, &zone_filter)
                    .into_iter()
                    .any(|e| {
                        volumes
                            .get(e)
                            .is_ok_and(|s| buried_group(&s.zone.0) & !occupied != 0)
                    })
            })
        {
            continue;
        }
        let current = health.current().unwrap_or(0);
        let unknown_damage = matches!(map, MapId::Origins | MapId::TranZit)
            && !zombie.known_damage
            && current < health.maximum();
        let replace = failed_entry
            || failed_chase
            || unknown_damage
            || living + session.pending as usize > 24
            || current >= health.maximum();
        evidence.retired += 1;
        if replace {
            session.pending += 1;
            evidence.requeued += 1;
            if unknown_damage || current < definition.rounds.health(session.round) {
                commands.spawn((
                    crate::rounds::ReplacementHealth {
                        current,
                        sequence: evidence.retired,
                    },
                    crate::gameplay::SessionEntity,
                ));
            }
        }
        living = living.saturating_sub(1);
        barriers.release(entity);
        commands.entity(entity).despawn();
    }
}

#[test]
fn leg_wounds_keep_the_rig_at_the_existing_body_origin_until_crawler_conversion() {
    use crate::combat_effects::{BodyGib, Wounds};
    use std::path::Path;

    #[derive(serde::Deserialize)]
    struct Catalog {
        enemies: Vec<EnemyDefinition>,
    }
    let mut game: GameDefinition = crate::origins::read(Path::new("gameplay/origins/game.json"));
    let catalog: Catalog = crate::origins::read(Path::new("gameplay/origins/enemies.json"));
    game.content.enemies = catalog.enemies;
    let enemy = game
        .content
        .enemies
        .iter()
        .find(|e| e.id.0 == "enemy.zombie")
        .unwrap();
    let standing = body_center(enemy, false);
    let crawling = body_center(enemy, true);
    assert!(standing.y > crawling.y);
    let mut app = App::new();
    let owner = app
        .world_mut()
        .spawn(Zombie::new(
            Vec3::ZERO,
            enemy.id.clone(),
            crate::rounds::Gait::Walk,
        ))
        .id();
    let mut wounds = app.world_mut().get_mut::<Wounds>(owner).unwrap();
    wounds.body_gib = Some(BodyGib::LeftLeg);
    wounds.crawler = true;
    let body = app
        .world_mut()
        .spawn((
            ActorRig {
                presentation: enemy.presentation.clone().unwrap(),
                replacement: false,
                primary: true,
                owner,
                source: default(),
                socket: None,
                socket_entity: None,
                partial_root: None,
                ready: true,
                attached: true,
                sockets: default(),
            },
            Transform::from_translation(-standing),
            Visibility::Inherited,
        ))
        .id();
    app.insert_resource(game)
        .add_systems(Update, wounds_visibility);
    // A lethal wound changes the death clip but never resizes the actor.
    app.update();
    assert_eq!(
        app.world().get::<Transform>(body).unwrap().translation,
        -standing
    );

    // A survivor's rig follows the smaller body once lifecycle lowers its center.
    app.world_mut().get_mut::<Zombie>(owner).unwrap().crawler = true;
    app.update();
    assert_eq!(
        app.world().get::<Transform>(body).unwrap().translation,
        -crawling
    );
    let ticks = |app: &App| {
        let entity = app.world().entity(body);
        (
            entity.get_ref::<Visibility>().unwrap().last_changed(),
            entity.get_ref::<Transform>().unwrap().last_changed(),
        )
    };
    let settled = ticks(&app);
    app.update();
    assert_eq!(ticks(&app), settled);
    // A ready body must still recover if another system hides it.
    *app.world_mut().get_mut::<Visibility>(body).unwrap() = Visibility::Hidden;
    app.update();
    assert_ne!(ticks(&app).0, settled.0);
    assert_eq!(
        *app.world().get::<Visibility>(body).unwrap(),
        Visibility::Inherited
    );
}

fn wounds_visibility(
    game: Res<GameDefinition>,
    mut rigs: Query<(
        &mut ActorRig,
        &mut Visibility,
        &mut Transform,
        Option<&mut crate::hit_regions::HitRig>,
    )>,
    mut actors: Query<(
        &crate::combat_effects::Wounds,
        Option<&mut crate::hit_regions::Hitboxes>,
        Option<&crate::combat_effects::Armor>,
        Option<&Zombie>,
    )>,
) {
    for (wounds, hitboxes, _, zombie) in &mut actors {
        let Some(mut hitboxes) = hitboxes else {
            continue;
        };
        if zombie.is_some_and(|zombie| {
            game.content
                .enemies
                .iter()
                .any(|enemy| enemy.id == zombie.definition && enemy.gibs.is_some())
        }) {
            continue;
        }
        let left = wounds.lost_leg(true);
        let right = wounds.lost_leg(false);
        for (disabled, region) in [
            (wounds.headless, crate::weapons::HitRegion::Head),
            (left, crate::weapons::HitRegion::LeftLowerLeg),
            (left, crate::weapons::HitRegion::LeftFoot),
            (right, crate::weapons::HitRegion::RightLowerLeg),
            (right, crate::weapons::HitRegion::RightFoot),
            (wounds.left_arm, crate::weapons::HitRegion::LeftArm),
            (wounds.right_arm, crate::weapons::HitRegion::RightArm),
        ] {
            if disabled && !hitboxes.disabled.contains(&region) {
                hitboxes.disabled.push(region);
            }
        }
    }
    for (mut rig, mut visibility, pose, hit_rig) in &mut rigs {
        if let Ok((wounds, _, armor, zombie)) = actors.get(rig.owner) {
            let enemy = zombie.and_then(|zombie| {
                game.content
                    .enemies
                    .iter()
                    .find(|enemy| enemy.id == zombie.definition)
            });
            let desired = if let Some(enemy) = enemy
                && let Some(gibs) = &enemy.gibs
            {
                let models = wounds.body_gib.and_then(|kind| gibs.models.get(&kind));
                let primary = if let Some(models) = models {
                    rig.presentation == models.body
                } else {
                    enemy.presentation.as_ref() == Some(&rig.presentation)
                };
                if rig.primary != primary {
                    rig.primary = primary;
                }
                let visible = if rig.replacement {
                    rig.presentation == gibs.beheaded && wounds.headless
                        || models.is_some_and(|models| {
                            rig.presentation == models.body || rig.presentation == models.legs
                        })
                } else if rig.socket.is_none() {
                    models.is_none()
                } else {
                    let hat = gibs
                        .hat
                        .as_ref()
                        .is_some_and(|hat| hat.presentation == rig.presentation);
                    !(wounds.headless && !hat || wounds.hatless && hat)
                };
                if visible {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                }
            } else if armor.is_some_and(|a| {
                (a.broken && rig.socket.as_deref() == Some("j_helmet"))
                    || (a.powerplant_cover == 0 && rig.socket.as_deref() == Some("tag_powersupply"))
            }) || wounds.headless && rig.presentation.0.to_lowercase().contains("head")
                || wounds.hatless && rig.presentation.0.to_lowercase().contains("hat")
            {
                Visibility::Hidden
            } else if rig.ready && rig.attached {
                Visibility::Inherited
            } else {
                *visibility
            };
            visibility.set_if_neq(desired);
            if let Some(hit_rig) = hit_rig {
                hit_rig
                    .map_unchanged(|hit| &mut hit.active)
                    .set_if_neq(desired != Visibility::Hidden);
            }
            // Body wounds also select a missing-leg death clip. Only lifecycle
            // changes the actor's center, and it never converts a dead zombie.
            if zombie.is_some_and(Zombie::crawler) && rig.socket.is_none() {
                let y = enemy.map_or(-0.35, |enemy| -body_center(enemy, true).y);
                pose.map_unchanged(|pose| &mut pose.translation.y)
                    .set_if_neq(y);
            }
        }
    }
}
fn wounded_joints(
    game: Res<GameDefinition>,
    rigs: Query<&ActorRig, Without<leg_skins::Applied>>,
    actors: Query<(&crate::combat_effects::Wounds, Option<&Zombie>)>,
    mut joints: Query<&mut Transform>,
) {
    for rig in &rigs {
        let Ok((wounds, zombie)) = actors.get(rig.owner) else {
            continue;
        };
        if zombie.is_some_and(|zombie| {
            game.content
                .enemies
                .iter()
                .any(|enemy| enemy.id == zombie.definition && enemy.gibs.is_some())
        }) {
            continue;
        }
        for (lost, name) in [
            (wounds.left_arm, "j_shoulder_le"),
            (wounds.right_arm, "j_shoulder_ri"),
            // The severed pieces begin at the knee. Keep the thigh and the
            // intact side available to animation and the ragdoll handoff.
            (wounds.lost_leg(true), "j_knee_le"),
            (wounds.lost_leg(false), "j_knee_ri"),
        ] {
            if lost
                && let Some(entity) = rig.sockets.get(name)
                && let Ok(mut pose) = joints.get_mut(*entity)
            {
                pose.scale = Vec3::ZERO;
            }
        }
    }
}

#[test]
fn fallback_gibs_remove_only_the_selected_lower_legs() {
    use crate::combat_effects::{BodyGib, Wounds};
    use crate::weapons::HitRegion::{
        LeftFoot, LeftLowerLeg, LeftUpperLeg, Leg, RightFoot, RightLowerLeg, RightUpperLeg,
    };

    let game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let mut app = App::new();
    app.insert_resource(game)
        .add_systems(Update, (wounds_visibility, wounded_joints).chain());
    for (gib, left, right) in [
        (BodyGib::LeftLeg, true, false),
        (BodyGib::RightLeg, false, true),
        (BodyGib::NoLegs, true, true),
        (BodyGib::Guts, false, false),
    ] {
        let owner = app
            .world_mut()
            .spawn(Zombie::new(
                Vec3::ZERO,
                ContentId("enemy.fallback".into()),
                crate::rounds::Gait::Walk,
            ))
            .id();
        let mut wounds = app.world_mut().get_mut::<Wounds>(owner).unwrap();
        wounds.body_gib = Some(gib);
        wounds.crawler = left || right;
        let [hip_left, hip_right, knee_left, knee_right] =
            std::array::from_fn(|_| app.world_mut().spawn(Transform::IDENTITY).id());
        app.world_mut().spawn((
            ActorRig {
                presentation: ContentId("actor.fallback".into()),
                replacement: false,
                primary: true,
                owner,
                source: default(),
                socket: None,
                socket_entity: None,
                partial_root: None,
                ready: true,
                attached: true,
                sockets: HashMap::from([
                    ("j_hip_le".into(), hip_left),
                    ("j_hip_ri".into(), hip_right),
                    ("j_knee_le".into(), knee_left),
                    ("j_knee_ri".into(), knee_right),
                ]),
            },
            Transform::IDENTITY,
            Visibility::Inherited,
        ));
        app.update();
        let disabled = &app
            .world()
            .get::<crate::hit_regions::Hitboxes>(owner)
            .unwrap()
            .disabled;
        assert!(!disabled.contains(&Leg));
        for (target, removed) in [
            (LeftUpperLeg, false),
            (RightUpperLeg, false),
            (LeftLowerLeg, left),
            (LeftFoot, left),
            (RightLowerLeg, right),
            (RightFoot, right),
        ] {
            assert_eq!(disabled.contains(&target), removed);
        }
        for (joint, removed) in [
            (hip_left, false),
            (hip_right, false),
            (knee_left, left),
            (knee_right, right),
        ] {
            let scale = app.world().get::<Transform>(joint).unwrap().scale;
            assert_eq!(scale, if removed { Vec3::ZERO } else { Vec3::ONE });
        }
    }
}
