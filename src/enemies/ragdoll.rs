use super::{ActorRig, ClientRagdollRequested, Zombie};
use crate::{
    GameState, animation::BlendGraphHandle, assets::GameDefinition,
    origins::content::RagdollJointKind,
};
use avian3d::dynamics::joints::{JointBasis, joint_graph::JointGraphChange};
use avian3d::prelude::*;
use bevy::{animation::AnimatedBy, prelude::*};
use std::collections::HashMap;
use std::time::Duration;

const CLIENT_PHYSICS_LAYER: u32 = 128;
pub(crate) const GRAVITY: f32 = 9.81;
mod collision;
pub(crate) use collision::{RagdollCollisionHooks, dynamic_piece};
pub(crate) mod motion;
use motion::{JointDrive, Stumble, variation};

const RAGDOLL_ACTIVE_SECONDS: f32 = 0.65;
const RELEASE_SPEED_SQUARED: f32 = 0.20 * 0.20;

pub(super) fn handoff_time(clip: &crate::origins::content::AnimationDefinition) -> f32 {
    // Death clips without a ragdoll marker run for 35% of their length.
    clip.notifications
        .iter()
        .find(|note| note.event == "start_ragdoll")
        .map_or(clip.seconds * 0.35, |note| note.seconds)
}
#[test]
fn unmarked_deaths_run_to_the_fallback_but_authored_handoffs_win() {
    use crate::origins::content::AnimationDefinition;
    #[derive(serde::Deserialize)]
    struct Catalog {
        animations: Vec<AnimationDefinition>,
    }
    let catalog: Catalog =
        crate::origins::read(std::path::Path::new("gameplay/origins/enemies.json"));
    let handoff = |name: &str| {
        handoff_time(
            catalog
                .animations
                .iter()
                .find(|a| a.id.0.rsplit('.').next() == Some(name))
                .unwrap(),
        )
    };
    for (name, seconds) in [
        ("ai_zombie_crawl_death_v1", 41. / 30. * 0.35),
        ("ai_zombie_crawl_death_v2", 1.2 * 0.35),
        ("ch_dazed_a_death", 64. / 30. * 0.35),
        ("ai_zombie_firestaff_death_collapse_a", 2.9),
        ("ai_zombie_mech_death", 1.7),
    ] {
        assert!((handoff(name) - seconds).abs() < 0.0001, "{name}");
    }
}

pub(super) fn handoff_delta(time: &Time) -> f32 {
    time.delta_secs().clamp(1. / 120., 1. / 30.)
}
pub(crate) fn client_physics_filter() -> SpatialQueryFilter {
    SpatialQueryFilter::from_mask(CLIENT_PHYSICS_LAYER)
}
#[derive(Resource, Default)]
struct ClientPhysicsClock {
    previous: Option<Duration>,
    delta: Duration,
}
impl ClientPhysicsClock {
    fn advance(&mut self, elapsed: Duration, active: bool, paused: bool, speed: f64) {
        let previous = self.previous.unwrap_or_default();
        self.previous = active.then_some(elapsed);
        self.delta = if active && !paused {
            elapsed
                .saturating_sub(previous)
                .min(Duration::from_millis(100).mul_f64(speed))
        } else {
            Duration::ZERO
        };
    }
}
#[derive(SystemSet, Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) struct ClientPhysicsEffects;
pub(super) fn client_scene(state: Res<State<GameState>>) -> bool {
    matches!(
        **state,
        GameState::Playing | GameState::GameOver | GameState::Ending
    )
}

fn client_clock(
    source: Res<crate::session::SessionClock>,
    time: Res<Time<Virtual>>,
    state: Res<State<GameState>>,
    mut clock: ResMut<ClientPhysicsClock>,
    mut physics: ResMut<Time<Physics>>,
    mut substeps: ResMut<Time<Substeps>>,
    mut count: ResMut<SubstepCount>,
    #[cfg(not(feature = "renzora"))] mut configured: Local<Option<u32>>,
    #[cfg(feature = "renzora")] settings: Res<renzora_physics_api::physics::PhysicsSettings>,
    moving: Query<(), (With<Limb>, Without<Sleeping>)>,
    #[cfg(feature = "dev-tools")] controller: Option<Res<crate::validation::Controller>>,
    #[cfg(feature = "dev-tools")] fixed: Res<Time<Fixed>>,
) {
    let active = matches!(
        **state,
        GameState::StartingSession
            | GameState::Playing
            | GameState::Paused
            | GameState::GameOver
            | GameState::Ending
    );
    let elapsed = source.elapsed(&time);
    clock.advance(
        elapsed,
        active,
        **state == GameState::Paused,
        time.relative_speed_f64(),
    );
    #[cfg(feature = "dev-tools")]
    if controller.as_ref().is_some_and(|c| c.stepping()) {
        clock.previous = Some(elapsed);
        clock.delta = fixed.timestep();
    }
    // All Avian bodies share this solver clock, including during accelerated validation.
    #[cfg(feature = "renzora")]
    let base = {
        // Keep sampling the session above while Renzora holds a load or
        // pauses simulation. Releasing it must not replay the held time.
        clock.delta = if settings.is_running() {
            clock.delta.mul_f64(f64::from(settings.time_scale.max(0.)))
        } else {
            Duration::ZERO
        };
        settings.substeps.max(1)
    };
    #[cfg(not(feature = "renzora"))]
    let base = *configured.get_or_insert(count.0);
    // Validator speed may change between input batches. Its configured
    // solver count is independent of transient ragdoll substep adjustments.
    #[cfg(all(feature = "dev-tools", not(feature = "renzora")))]
    let base = controller.as_ref().map_or(base, |c| c.substeps);
    let delta = clock.delta;
    let steps = if moving.is_empty() || delta.is_zero() {
        base
    } else {
        let rate = 60. * base as f64 / time.relative_speed_f64().max(1.);
        ((delta.as_secs_f64() * rate - 1e-5).ceil() as u32).clamp(3, base.saturating_mul(2).max(3))
    };
    if steps != count.0 {
        count.0 = steps;
    }
    advance_clocks(&mut physics, &mut substeps, steps, delta);
}

fn advance_clocks(
    physics: &mut Time<Physics>,
    substeps: &mut Time<Substeps>,
    count: u32,
    delta: Duration,
) {
    physics.pause();
    physics.advance_by(delta);
    substeps.advance_by(delta.div_f64(count as f64));
}

#[cfg(all(test, feature = "renzora"))]
#[test]
fn client_clock_does_not_replay_time_held_by_scene_loading() {
    use renzora_physics_api::physics::PhysicsSettings;
    let mut app = App::new();
    app.init_resource::<crate::session::SessionClock>()
        .init_resource::<Time<Virtual>>()
        .init_resource::<Time<Fixed>>()
        .init_resource::<Time<Physics>>()
        .init_resource::<Time<Substeps>>()
        .init_resource::<SubstepCount>()
        .init_resource::<ClientPhysicsClock>()
        .insert_resource(State::new(GameState::Playing))
        .insert_resource(PhysicsSettings {
            loading: true,
            time_scale: 0.5,
            substeps: 4,
            ..default()
        })
        .add_systems(PostUpdate, client_clock);
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .advance_by(Duration::from_secs(1));
    app.update();
    assert!(app.world().resource::<Time<Physics>>().delta().is_zero());
    app.world_mut().resource_mut::<PhysicsSettings>().loading = false;
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .advance_by(Duration::from_millis(16));
    app.update();
    let physics = app.world().resource::<Time<Physics>>();
    assert!(physics.is_paused());
    assert_eq!(physics.elapsed(), Duration::from_millis(8));
    assert_eq!(
        app.world().resource::<Time<Substeps>>().delta(),
        Duration::from_millis(2)
    );
}

#[derive(Component)]
#[relationship(relationship_target = RagdollParts)]
struct RagdollEntity(Entity);

// Parenting would apply the animated actor's transform twice.
#[derive(Component, Default)]
#[relationship_target(relationship = RagdollEntity, linked_spawn)]
struct RagdollParts(Vec<Entity>);

#[derive(Component)]
pub(crate) struct Limb {
    pub(crate) owner: Entity,
    pub(crate) length: f32,
    pub(crate) radius: f32,
    pub(crate) carried_mass: f32,
    head: bool,
}

impl Limb {
    // Include rotation at the scale of the bone so a swinging foot can release the pose.
    fn motion_squared(&self, linear: Vec3, angular: Vec3) -> f32 {
        linear.length_squared()
            + angular.length_squared() * (self.length * 0.5 + self.radius).powi(2)
    }
}

#[derive(Message, Clone, Copy)]
pub(crate) struct RagdollExplosion {
    pub(crate) center: Vec3,
    pub(crate) inner_radius: f32,
    pub(crate) radius: f32,
    pub(crate) direction: Option<(Vec3, f32)>,
    pub(crate) magnitude: f32,
}
impl RagdollExplosion {
    pub(super) fn impulse(&self, point: Vec3, scale: f32) -> Vec3 {
        let delta = point - self.center;
        let distance = delta.length();
        if distance >= self.radius || self.radius <= 0. || !self.radius.is_finite() {
            return Vec3::ZERO;
        }
        if let Some((forward, cosine)) = self.direction
            && distance > 0.001
            && forward.dot(delta / distance) < cosine
        {
            return Vec3::ZERO;
        }
        let attenuation = if distance > self.inner_radius && self.inner_radius < self.radius {
            (self.radius - distance) / (self.radius - self.inner_radius)
        } else {
            1.
        };
        let direction = self
            .direction
            .map_or_else(|| delta.normalize_or_zero(), |(forward, _)| forward);
        (direction + Vec3::Y * 0.8).normalize_or_zero()
            * (scale * self.magnitude * attenuation * 0.0254)
    }
}

pub(super) fn blast_visible(
    query: &SpatialQuery,
    actors: &Query<(), With<crate::life::Vitality>>,
    center: Vec3,
    point: Vec3,
) -> bool {
    let delta = point - center;
    Dir3::new(delta).map_or(true, |direction| {
        query
            .cast_ray_predicate(
                center,
                direction,
                delta.length(),
                true,
                &crate::environment::solids([]),
                &|entity| !actors.contains(entity),
            )
            .is_none()
    })
}

#[derive(Component)]
struct DeathBlasts(Vec<RagdollExplosion>);
#[derive(Message)]
pub(crate) struct RagdollBullet {
    pub(crate) weapon: crate::origins::WeaponId,
    pub(crate) origin: Vec3,
    pub(crate) end: Vec3,
}
#[derive(Component)]
pub(crate) struct PhysicalRagdoll {
    bodies: Vec<Option<Entity>>,
    seconds: f32,
    active_seconds: f32,
    supported: bool,
    quiet_seconds: f32,
}
impl PhysicalRagdoll {
    fn settling(&self) -> f32 {
        // Ignore brief pauses, then relax before Avian's default 0.5 s sleep delay.
        ((self.quiet_seconds - 0.10) / 0.30).clamp(0., 1.)
    }

    #[cfg(feature = "dev-tools")]
    pub(crate) fn age(&self) -> f32 {
        self.seconds
    }

    pub(crate) fn bodies(&self) -> impl Iterator<Item = Entity> + '_ {
        self.bodies.iter().flatten().copied()
    }

    #[cfg(feature = "dev-tools")]
    pub(crate) fn bone_bodies(&self) -> impl Iterator<Item = (usize, Entity)> + '_ {
        self.bodies
            .iter()
            .enumerate()
            .filter_map(|(index, body)| Some((index, (*body)?)))
    }
}

#[cfg(all(test, feature = "dev-tools"))]
#[test]
fn missing_limbs_keep_their_profile_slots_in_diagnostics() {
    let mut world = World::new();
    let pelvis = world.spawn_empty().id();
    let knee = world.spawn_empty().id();
    let body = PhysicalRagdoll {
        bodies: vec![Some(pelvis), None, None, Some(knee), None],
        seconds: 0.,
        active_seconds: 0.,
        supported: false,
        quiet_seconds: 0.,
    };
    assert_eq!(
        body.bone_bodies().collect::<Vec<_>>(),
        [(0, pelvis), (3, knee)]
    );
}

pub(crate) fn remove_living(world: &mut World, owner: Entity) {
    world.entity_mut(owner).despawn_related::<RagdollParts>();
    let mut lerps = world.query::<(Entity, &EndJointLerp)>();
    let joints: Vec<_> = lerps
        .iter(world)
        .filter_map(|(entity, lerp)| (lerp.owner == owner).then_some(entity))
        .collect();
    for entity in joints {
        world.entity_mut(entity).remove::<EndJointLerp>();
    }
    world.entity_mut(owner).remove::<(
        PhysicalRagdoll,
        DrivenPose,
        ClientRagdollRequested,
        Stumble,
        DeathBlasts,
    )>();
}

#[derive(Component)]
struct EndJointLerp {
    owner: Entity,
    start: Transform,
    base: Transform,
    seconds: f32,
}

pub(super) fn plugin(app: &mut App) {
    app.add_observer(collision::exclude_actor::<Zombie>)
        .add_observer(collision::exclude_actor::<crate::player::Player>);
    joint_messages(app);
    app.init_resource::<ClientPhysicsClock>()
        .add_systems(
            OnEnter(GameState::StartingSession),
            |mut clock: ResMut<ClientPhysicsClock>| *clock = default(),
        )
        .add_message::<RagdollExplosion>()
        .add_message::<RagdollBullet>()
        .add_systems(PostUpdate, client_clock.in_set(PhysicsSystems::First))
        .add_systems(
            PostUpdate,
            begin
                .after(PhysicsSystems::Writeback)
                .after(ClientPhysicsEffects)
                .after(super::wounded_joints)
                .in_set(crate::animation::AnimationPoseModifiers)
                .before(apply_pose)
                .run_if(client_scene),
        )
        .add_systems(
            PostUpdate,
            (apply_pose, blend_end_joints)
                .chain()
                .in_set(crate::animation::AnimationPoseModifiers)
                .after(PhysicsSystems::Writeback)
                .after(ClientPhysicsEffects)
                .after(super::wounded_joints)
                .before(super::follow_sockets)
                .before(bevy::transform::TransformSystems::Propagate)
                .run_if(client_scene),
        )
        .add_systems(
            PostUpdate,
            (fatal_hits, bullets, explosions)
                .chain()
                .in_set(ClientPhysicsEffects)
                .after(PhysicsSystems::Writeback)
                .before(bevy::transform::TransformSystems::Propagate)
                .run_if(client_scene),
        )
        .add_systems(
            PhysicsSchedule,
            (align_hinges, motion::step, motion::settle, motion::resist)
                .chain()
                .after(PhysicsStepSystems::NarrowPhase)
                .before(PhysicsStepSystems::Solver)
                .run_if(client_scene),
        )
        .add_systems(
            PhysicsSchedule,
            collision::ground_resistance
                .after(SolverSystems::PostSubstep)
                .before(SolverSystems::Restitution)
                .run_if(client_scene),
        )
        .add_systems(
            PostUpdate,
            tick.after(blend_end_joints)
                .before(bevy::transform::TransformSystems::Propagate)
                .run_if(client_scene),
        );
}

fn joint_messages(app: &mut App) {
    // Joint hooks run during pause, before the next solver step.
    bevy::ecs::message::MessageRegistry::deregister_messages::<JointGraphChange>(app.world_mut());
    app.init_resource::<Messages<JointGraphChange>>()
        .add_systems(
            PhysicsSchedule,
            (|mut changes: ResMut<Messages<JointGraphChange>>| changes.update())
                .in_set(PhysicsStepSystems::Last),
        );
}

#[derive(Component)]
struct FatalHit {
    point: Vec3,
    impulse: Vec3,
    head: bool,
}

#[derive(Component)]
pub(crate) struct LaunchVelocity(pub Vec3);

fn fatal_hits(
    mut commands: Commands,
    mut deaths: MessageReader<crate::damage::EnemyDeath>,
    attackers: Query<(&Transform, Option<&crate::player::Player>)>,
    victims: Query<(), (With<Zombie>, With<ClientRagdollRequested>)>,
) {
    use crate::origins::DamageCategory;
    for crate::damage::EnemyDeath(receipt) in deaths.read() {
        let hit = &receipt.impact;
        let (Some(point), Ok((source, player))) = (hit.point, attackers.get(hit.attacker)) else {
            continue;
        };
        if !victims.contains(hit.target) {
            continue;
        }
        let strength = match hit.category {
            DamageCategory::Melee => 0.21,
            DamageCategory::Bullet => bullet_impulse(receipt.base_amount),
            _ => continue,
        };
        let eye =
            source.translation + Vec3::Y * player.map_or(0., |p| p.eye_height - p.height * 0.5);
        commands.entity(hit.target).insert(FatalHit {
            point,
            impulse: (point - eye).normalize_or_zero() * strength,
            head: hit.region.head(),
        });
    }
}

fn bullet_impulse(damage: u32) -> f32 {
    0.045 + 0.006 * (damage.min(400) as f32).sqrt()
}

fn bullets(
    mut commands: Commands,
    mut events: MessageReader<RagdollBullet>,
    game: Res<GameDefinition>,
    effects: Res<crate::native_fx::Catalog>,
    query: SpatialQuery,
    mut actors: Query<&mut PhysicalRagdoll>,
    mut bodies: Query<(Forces, &Limb)>,
) {
    for event in events.read() {
        let delta = event.end - event.origin;
        let Ok(direction) = Dir3::new(delta) else {
            continue;
        };
        let Some(hit) = query.cast_ray_predicate(
            event.origin,
            direction,
            delta.length(),
            true,
            &client_physics_filter(),
            &|entity| bodies.contains(entity),
        ) else {
            continue;
        };
        let Ok((mut body, limb)) = bodies.get_mut(hit.entity) else {
            continue;
        };
        let point = event.origin + *direction * hit.distance;
        let weapon = game
            .content
            .weapons
            .iter()
            .find(|weapon| weapon.id == event.weapon);
        if let Some(effect) = weapon.and_then(|weapon| {
            effects.impact(weapon.mechanics.impact_type, 7, 2 | u32::from(limb.head))
        }) {
            crate::native_fx::emit(
                &mut commands,
                effect,
                effects.explosion_pose(point, hit.normal),
            );
        }
        body.apply_linear_impulse_at_point(
            *direction * bullet_impulse(weapon.map_or(50, |w| w.damage)),
            point,
        );
        if let Ok(mut ragdoll) = actors.get_mut(limb.owner) {
            ragdoll.active_seconds = 0.;
        }
    }
}

fn explosions(
    mut commands: Commands,
    mut events: MessageReader<RagdollExplosion>,
    mut actors: Query<(Entity, &mut PhysicalRagdoll)>,
    dying: Query<
        (
            Entity,
            &crate::life::Vitality,
            &Transform,
            Option<&DeathBlasts>,
        ),
        (
            With<Zombie>,
            Without<PhysicalRagdoll>,
            Without<crate::panzer::Panzer>,
        ),
    >,
    targets: Query<(), With<crate::life::Vitality>>,
    query: SpatialQuery,
    mut random: ResMut<super::gibs::GibCounter>,
    mut bodies: Query<(Forces, &ComputedCenterOfMass)>,
) {
    let mut pending = HashMap::<Entity, Vec<RagdollExplosion>>::new();
    for event in events.read() {
        if event.radius <= 0. || !event.radius.is_finite() {
            continue;
        }
        for (owner, vitality, pose, previous) in &dying {
            if vitality.state() == crate::life::LifeState::ActorDead
                && event.impulse(pose.translation, 18.) != Vec3::ZERO
                && blast_visible(&query, &targets, event.center, pose.translation)
            {
                pending
                    .entry(owner)
                    .or_insert_with(|| previous.map_or_else(Vec::new, |blasts| blasts.0.clone()))
                    .push(*event);
            }
        }
        for (owner, mut ragdoll) in &mut actors {
            let count = ragdoll.bodies.iter().flatten().count();
            let mut pushed = false;
            for entity in ragdoll.bodies.iter().flatten() {
                let Ok((mut body, center)) = bodies.get_mut(*entity) else {
                    continue;
                };
                let center = body.position() + body.rotation() * center.0;
                let impulse = event.impulse(center, 18. / count as f32);
                if impulse == Vec3::ZERO || !blast_visible(&query, &targets, event.center, center) {
                    continue;
                }
                let jitter =
                    Vec3::new(random.random(), random.random(), random.random()) * 2. - Vec3::ONE;
                body.apply_linear_impulse_at_point(impulse, center + jitter * 0.0254);
                pushed = true;
            }
            if pushed {
                commands.entity(owner).remove::<Stumble>();
                ragdoll.active_seconds = 0.;
            }
        }
    }
    for (owner, blasts) in pending {
        commands
            .entity(owner)
            .insert((ClientRagdollRequested, DeathBlasts(blasts)));
    }
}

fn capsule(radius: f32, half_length: f32) -> (Collider, Vec3) {
    // All source bones extend along local X, including the pelvis.
    let center = Vec3::X * half_length;
    (
        Collider::capsule_endpoints(radius, Vec3::ZERO, center * 2.),
        center,
    )
}

fn bone_pose(pose: &GlobalTransform) -> Option<Transform> {
    let matrix = pose.to_matrix()
        * Mat4::from_scale_rotation_translation(
            Vec3::splat(1. / crate::assets::SOURCE_UNIT_METERS),
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            Vec3::ZERO,
        );
    if !matrix.is_finite() || matrix.determinant().abs() < f32::EPSILON {
        return None;
    }
    let mut pose = Transform::from_matrix(matrix);
    if !pose.is_finite() || pose.rotation.length_squared() < f32::EPSILON {
        return None;
    }
    pose.rotation = pose.rotation.normalize();
    Some(pose)
}

fn animated_world(
    mut entity: Entity,
    poses: &Query<(&Transform, Option<&ChildOf>)>,
) -> Option<Mat4> {
    let mut world = Mat4::IDENTITY;
    loop {
        let (pose, parent) = poses.get(entity).ok()?;
        world = pose.to_matrix() * world;
        let Some(parent) = parent else {
            return Some(world);
        };
        entity = parent.parent();
    }
}

fn sample_velocity(old: Transform, pose: Transform, elapsed: f32) -> (Vec3, Vec3) {
    if elapsed <= 0.000001 {
        return (Vec3::ZERO, Vec3::ZERO);
    }
    let linear = (pose.translation - old.translation) / elapsed;
    let mut delta = pose.rotation * old.rotation.inverse();
    if delta.w < 0. {
        delta = -delta;
    }
    (
        linear.clamp_length_max(8.),
        (delta.to_scaled_axis() / elapsed).clamp_length_max(18.),
    )
}

// Cut skins can still carry the knee joint to deform the stump. Its
// transform is valid, but the lower leg no longer supports the body.
fn severed(wounds: &crate::combat_effects::Wounds, joint: &str) -> bool {
    match joint {
        "j_neck" => wounds.headless,
        "j_knee_le" => wounds.lost_leg(true),
        "j_knee_ri" => wounds.lost_leg(false),
        _ => false,
    }
}

#[test]
fn amputations_keep_both_thighs_and_only_the_remaining_shins() {
    use crate::combat_effects::{BodyGib, Wounds};
    #[derive(serde::Deserialize)]
    struct Catalog {
        enemies: Vec<crate::origins::content::EnemyDefinition>,
    }
    let actors: Catalog =
        crate::origins::read(std::path::Path::new("gameplay/origins/enemies.json"));
    let profile = actors
        .enemies
        .iter()
        .find(|e| e.id.0 == "enemy.zombie")
        .unwrap()
        .ragdoll
        .as_ref()
        .unwrap();
    for (gib, left, right) in [
        (BodyGib::LeftLeg, false, true),
        (BodyGib::RightLeg, true, false),
        (BodyGib::NoLegs, false, false),
        (BodyGib::Guts, true, true),
    ] {
        let mut w = Wounds::default();
        w.body_gib = Some(gib);
        let kept: Vec<_> = profile
            .bones
            .iter()
            .filter(|b| !severed(&w, &b.joint))
            .map(|b| b.joint.as_str())
            .collect();
        assert!(
            kept.contains(&"j_hip_le") && kept.contains(&"j_hip_ri") && kept.contains(&"j_neck")
        );
        assert_eq!(kept.contains(&"j_knee_le"), left);
        assert_eq!(kept.contains(&"j_knee_ri"), right);
        w.headless = true;
        assert!(severed(&w, "j_neck"));
    }
}

fn begin(
    mut commands: Commands,
    game: Res<GameDefinition>,
    gravity: Res<Gravity>,
    time: Res<Time>,
    actors: Query<
        (
            Entity,
            &Zombie,
            &Transform,
            &GlobalTransform,
            &Children,
            Option<&FatalHit>,
            Option<&crate::combat_effects::Wounds>,
            Option<&DeathBlasts>,
            Option<&crate::cheats::physics::LivingRagdoll>,
            Option<&LaunchVelocity>,
        ),
        (With<ClientRagdollRequested>, Without<PhysicalRagdoll>),
    >,
    rigs: Query<(Entity, &ActorRig, &Visibility)>,
    poses: Query<(&Transform, Option<&ChildOf>)>,
    rest: Query<&crate::animation::RestPose>,
    previous: Query<&GlobalTransform>,
) {
    for (owner, zombie, root, last_root, children, hit, wounds, blasts, living, launch) in &actors {
        if (zombie.action != super::EnemyAnimation::Death && living.is_none())
            || wounds.is_some_and(|w| w.shattered || w.disintegrated)
        {
            continue;
        }
        let Some(profile) = crate::cheats::physics::profile(&game, zombie, living) else {
            continue;
        };
        let visible = || {
            rigs.iter_many(children)
                .matched()
                .filter_map(|(_, rig, visibility)| {
                    (rig.ready && *visibility != Visibility::Hidden).then_some(rig)
                })
        };
        let Some(primary) = visible().find(|rig| rig.primary) else {
            continue;
        };
        // GlobalTransform still includes actor motion from the last render.
        let last_root = last_root.to_matrix();
        let rebase = (last_root.determinant().abs() >= f32::EPSILON)
            .then(|| root.to_matrix() * last_root.inverse());
        let elapsed = handoff_delta(&time);
        let placed = profile
            .bones
            .iter()
            .map(|bone| {
                if wounds.is_some_and(|w| severed(w, &bone.joint)) {
                    return None;
                }
                let &joint = primary
                    .sockets
                    .get(&bone.joint)
                    .or_else(|| visible().find_map(|rig| rig.sockets.get(&bone.joint)))?;
                let world = animated_world(joint, &poses)?;
                let pose = bone_pose(&GlobalTransform::from(world))?;
                let old = previous
                    .get(joint)
                    .ok()
                    .and_then(|old| bone_pose(&GlobalTransform::from(rebase? * old.to_matrix())))
                    .unwrap_or(pose);
                Some((pose, old))
            })
            .collect::<Vec<_>>();
        if placed.iter().take(3).any(Option::is_none) {
            continue;
        }
        let mut bodies = vec![None; profile.bones.len()];
        let count = placed.iter().flatten().count();
        let carried_mass = profile
            .bones
            .iter()
            .zip(&placed)
            .filter(|(_, pose)| pose.is_some())
            .map(|(bone, _)| bone.mass)
            .sum::<f32>();
        let struck = hit.and_then(|hit| {
            placed
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let (pose, _) = (*entry)?;
                    let bone = &profile.bones[index];
                    let axis = pose.rotation * Vec3::X * if bone.mirror { -1. } else { 1. };
                    let offset = hit.point - pose.translation;
                    let nearest = axis * offset.dot(axis).clamp(0., 2. * bone.half_length);
                    Some((index, (offset - nearest).length() - bone.radius))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|pair| pair.0)
        });
        for (index, bone) in profile.bones.iter().enumerate() {
            let Some((pose, old)) = placed[index] else {
                continue;
            };
            let half_length = bone.half_length;
            let rotation = pose.rotation * mirror(bone.mirror);
            let (local_velocity, mut angular_velocity) = sample_velocity(old, pose, elapsed);
            let arm = rotation * Vec3::X * half_length;
            let carry = launch.map_or_else(|| zombie.velocity.clamp_length_max(9.), |v| v.0);
            let mut velocity = carry + local_velocity + angular_velocity.cross(arm);
            let speed = launch.map_or(25., |v| v.0.length().max(25.));
            let mut impulse = Vec3::ZERO;
            if let Some(blasts) = blasts {
                for blast in &blasts.0 {
                    impulse += blast.impulse(pose.translation + arm, 18. / count as f32);
                }
            }
            let mut torque = Vec3::ZERO;
            if let Some(hit) = hit
                && struck == Some(index)
            {
                impulse += hit.impulse;
                torque = (hit.point - pose.translation - arm)
                    .clamp_length_max(half_length + bone.radius)
                    .cross(hit.impulse);
            }
            velocity += impulse / bone.mass;
            // Ragdoll variation must leave gameplay RNG untouched.
            let kick = if blasts.is_some() {
                impulse / bone.mass
            } else {
                hit.map_or(Vec3::ZERO, |hit| hit.impulse * 12.)
            };
            let leverage = if bone.joint.starts_with("j_shoulder") {
                1.
            } else if bone.joint.starts_with("j_hip") {
                -0.65
            } else {
                0.
            };
            let variation = variation(owner, index);
            angular_velocity +=
                (rotation * Vec3::X).cross(kick) * leverage * (1.3 + 0.6 * variation);
            let (shape, center) = capsule(bone.radius, half_length);
            let size = Vec3::new(
                (half_length + bone.radius) * 2.,
                bone.radius * 2.,
                bone.radius * 2.,
            );
            let inertia = bone.mass / 12.
                * Vec3::new(
                    size.y * size.y + size.z * size.z,
                    size.x * size.x + size.z * size.z,
                    size.x * size.x + size.y * size.y,
                );
            angular_velocity += rotation * ((rotation.inverse() * torque) / inertia);
            let entity = commands
                .spawn((
                    RagdollEntity(owner),
                    Limb {
                        owner,
                        radius: bone.radius,
                        carried_mass,
                        length: 2. * half_length,
                        head: bone.joint == "j_neck",
                    },
                    RigidBody::Dynamic,
                    shape,
                    Transform::from_translation(pose.translation).with_rotation(rotation),
                    Position(pose.translation),
                    Rotation(rotation),
                    (
                        Mass(bone.mass),
                        AngularInertia::new(inertia),
                        CenterOfMass(center),
                        ColliderDensity(0.),
                        NoAutoMass,
                        NoAutoAngularInertia,
                        NoAutoCenterOfMass,
                    ),
                    (
                        LinearVelocity(velocity.clamp_length_max(speed)),
                        AngularVelocity(angular_velocity.clamp_length_max(24.)),
                        MaxAngularSpeed(30.),
                        MaxLinearSpeed(speed.max(32.)),
                        AngularDamping(0.65),
                        LinearDamping(0.08),
                        SleepThreshold {
                            linear: 0.075,
                            angular: 0.30,
                        },
                    ),
                    (
                        GravityScale(GRAVITY / gravity.0.length().max(0.001)),
                        Friction::new(bone.friction).with_combine_rule(CoefficientCombine::Max),
                        Restitution::ZERO,
                    ),
                    collision::limb(owner, index, bone, profile.collision_masks[index]),
                ))
                .id();
            bodies[index] = Some(entity);
        }
        for joint in &profile.joints {
            let index = joint.bone;
            let Some(parent) = profile.bones[index].parent else {
                continue;
            };
            let (Some(child), Some(parent_body)) = (bodies[index], bodies[parent]) else {
                continue;
            };
            let parent_pose = placed[parent].unwrap().0;
            let child_pose = placed[index].unwrap().0;
            let orientation = parent_pose.rotation * mirror(profile.bones[parent].mirror);
            let anchor = orientation.inverse() * (child_pose.translation - parent_pose.translation);
            let base = |index: usize| {
                let bone = &profile.bones[index];
                Transform::from_matrix(Mat4::from_cols_array(&bone.base)).rotation
                    * mirror(bone.mirror)
            };
            let parent_basis = base(parent).inverse() * base(index);
            let drive = JointDrive::new(
                parent_body,
                child,
                parent_basis,
                joint,
                &profile.bones[index],
                variation(owner, index),
            );
            match joint.kind {
                RagdollJointKind::Hinge => {
                    let first = &joint.limits[0];
                    let axis = Vec3::from_array(first.axis);
                    let current = orientation.inverse()
                        * child_pose.rotation
                        * mirror(profile.bones[index].mirror);
                    let mut offset = parent_basis.inverse() * current;
                    if offset.w < 0. {
                        offset = -offset;
                    }
                    let twist = (2. * offset.xyz().dot(axis).atan2(offset.w))
                        .clamp(first.minimum, first.maximum);
                    let start = (current * Quat::from_axis_angle(axis, -twist)).normalize();
                    let mut hinge = commands.spawn((
                        RagdollEntity(owner),
                        drive,
                        RevoluteJoint::new(parent_body, child)
                            .with_local_anchor1(anchor)
                            .with_local_anchor2(Vec3::ZERO)
                            .with_hinge_axis(axis)
                            .with_local_basis1(start)
                            .with_angle_limits(first.minimum, first.maximum),
                    ));
                    if start.dot(parent_basis).abs() < 0.999999 {
                        hinge.insert(HingeTransition {
                            start,
                            end: parent_basis,
                            elapsed: 0.,
                        });
                    }
                }
                RagdollJointKind::Swivel => {
                    commands.spawn((
                        RagdollEntity(owner),
                        drive,
                        SphericalJoint::new(parent_body, child)
                            .with_local_anchor1(anchor)
                            .with_local_anchor2(Vec3::ZERO),
                    ));
                }
            }
        }
        if living.is_none()
            && blasts.is_none()
            && let Some(hit) = hit
            && !zombie.crawler()
            && !wounds.is_some_and(|w| w.crawler)
            && let Some(stumble) = Stumble::new(
                owner,
                profile,
                &bodies,
                hit.head,
                zombie.moving_at_death.then_some(zombie.velocity),
                carried_mass,
            )
        {
            commands.entity(owner).insert(stumble);
        }
        let mut bindings = Vec::new();
        for (entity, rig, visibility) in rigs.iter_many(children).matched() {
            if !rig.ready {
                continue;
            }
            if *visibility != Visibility::Hidden {
                bind_pose(&mut bindings, rig, primary, profile, &bodies, &poses);
                for bone in &profile.baselerp {
                    let Some(&joint) = rig.sockets.get(&bone.joint) else {
                        continue;
                    };
                    let (Ok((pose, _)), Ok(base)) = (poses.get(joint), rest.get(joint)) else {
                        continue;
                    };
                    commands.entity(joint).insert(EndJointLerp {
                        owner,
                        start: *pose,
                        base: base.0,
                        seconds: bone.seconds,
                    });
                }
            }
            if living.is_some() {
                continue;
            }
            for &joint in rig.sockets.values() {
                commands
                    .entity(joint)
                    .remove::<(AnimatedBy, crate::animation::RestPose)>();
            }
            commands.entity(entity).remove::<(
                AnimationPlayer,
                BlendGraphHandle,
                crate::animation::SceneClips,
            )>();
        }
        commands
            .entity(owner)
            .remove::<(FatalHit, DeathBlasts)>()
            .insert(DrivenPose(bindings))
            .insert(PhysicalRagdoll {
                bodies,
                seconds: 0.,
                active_seconds: 0.,
                supported: false,
                quiet_seconds: 0.,
            });
    }
}

// An attack pose can start outside the hinge plane and cause a large first-step impulse.
#[derive(Component)]
struct HingeTransition {
    start: Quat,
    end: Quat,
    elapsed: f32,
}

fn align_hinges(
    mut commands: Commands,
    clock: Res<ClientPhysicsClock>,
    mut joints: Query<(
        Entity,
        &mut RevoluteJoint,
        &mut JointDrive,
        &mut HingeTransition,
    )>,
) {
    for (entity, mut hinge, mut drive, mut transition) in &mut joints {
        transition.elapsed += clock.delta.as_secs_f32();
        let t = (transition.elapsed / 0.18).min(1.);
        let basis = transition
            .start
            .slerp(transition.end, t * t * (3. - 2. * t));
        hinge.frame1.basis = JointBasis::Local(basis);
        drive.basis = basis;
        if t == 1. {
            commands.entity(entity).remove::<HingeTransition>();
        }
    }
}

#[derive(Component)]
pub(crate) struct DrivenPose(Vec<Binding>);

struct Binding {
    joint: Entity,
    body: Entity,
    mirror: Quat,
    parent: ParentFrame,
    pelvis: bool,
}

enum ParentFrame {
    Skeleton(Entity),
    Simulated { body: Entity, offset: Quat },
}

fn mirror(reversed: bool) -> Quat {
    if reversed {
        Quat::from_rotation_y(std::f32::consts::PI)
    } else {
        Quat::IDENTITY
    }
}

fn bind_pose(
    bindings: &mut Vec<Binding>,
    rig: &ActorRig,
    primary: &ActorRig,
    profile: &crate::origins::content::EnemyRagdoll,
    bodies: &[Option<Entity>],
    poses: &Query<(&Transform, Option<&ChildOf>)>,
) {
    let skeleton = if rig.socket.is_some() { primary } else { rig };
    // Exported parents precede their children.
    for (index, (bone, body)) in profile.bones.iter().zip(bodies).enumerate() {
        let (Some(&joint), Some(&source), Some(body)) = (
            rig.sockets.get(&bone.joint),
            skeleton.sockets.get(&bone.joint),
            *body,
        ) else {
            continue;
        };
        let Ok((_, Some(parent))) = poses.get(source) else {
            continue;
        };
        let mut cursor = parent.parent();
        let mut offset = Quat::IDENTITY;
        let parent = loop {
            if let Some(binding) = bindings.iter().find(|b| b.joint == cursor) {
                break ParentFrame::Simulated {
                    body: binding.body,
                    offset: binding.mirror
                        * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
                        * offset,
                };
            }
            let Ok((pose, Some(next))) = poses.get(cursor) else {
                break ParentFrame::Skeleton(parent.parent());
            };
            offset = pose.rotation * offset;
            cursor = next.parent();
        };
        bindings.push(Binding {
            joint,
            body,
            mirror: mirror(bone.mirror),
            parent,
            pelvis: index == 0,
        });
    }
}

pub(crate) fn apply_pose(
    actors: Query<(
        &PhysicalRagdoll,
        &DrivenPose,
        Has<crate::cheats::physics::LivingRagdoll>,
    )>,
    body_poses: Query<(&Position, &Rotation, Has<Sleeping>)>,
    mut joints: ParamSet<(Query<(&Transform, Option<&ChildOf>)>, Query<&mut Transform>)>,
    mut writes: Local<Vec<(Entity, Transform)>>,
) {
    let source_rotation = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    let poses = joints.p0();
    for (ragdoll, bindings, living) in &actors {
        if !living
            && ragdoll
                .bodies()
                .all(|body| body_poses.get(body).is_ok_and(|(_, _, sleeping)| sleeping))
        {
            continue;
        }
        for binding in &bindings.0 {
            let Ok((pose, _)) = poses.get(binding.joint) else {
                continue;
            };
            if pose.scale.cmpeq(Vec3::ZERO).any() {
                continue;
            }
            let Ok((position, rotation, _)) = body_poses.get(binding.body) else {
                continue;
            };
            let world = rotation.0 * binding.mirror * source_rotation;
            let mut local = *pose;
            match &binding.parent {
                ParentFrame::Simulated { body, offset } => {
                    let Ok((_, parent, _)) = body_poses.get(*body) else {
                        continue;
                    };
                    local.rotation = (parent.0 * *offset).inverse() * world;
                }
                ParentFrame::Skeleton(parent) => {
                    let Some(frame) = animated_world(*parent, &poses) else {
                        continue;
                    };
                    if !frame.is_finite() || frame.determinant().abs() <= f32::EPSILON {
                        continue;
                    }
                    if binding.pelvis {
                        local.translation = frame.inverse().transform_point3(position.0);
                    }
                    local.rotation = Transform::from_matrix(frame).rotation.inverse() * world;
                }
            }
            // Rotation scale errors compound down the skin hierarchy.
            let length = local.rotation.length_squared();
            if length.is_finite() && length > f32::EPSILON && local.translation.is_finite() {
                local.rotation = local.rotation.normalize();
                writes.push((binding.joint, local));
            }
        }
    }
    let mut targets = joints.p1();
    for (entity, pose) in writes.drain(..) {
        if let Ok(mut joint) = targets.get_mut(entity) {
            joint.set_if_neq(pose);
        }
    }
}

fn blend_end_joints(
    mut commands: Commands,
    actors: Query<(&PhysicalRagdoll, Has<crate::cheats::physics::LivingRagdoll>)>,
    mut joints: Query<(Entity, &EndJointLerp, &mut Transform)>,
) {
    for (entity, blend, mut pose) in &mut joints {
        let Ok((ragdoll, living)) = actors.get(blend.owner) else {
            continue;
        };
        let factor = if blend.seconds > 0. {
            (ragdoll.seconds / blend.seconds).clamp(0., 1.)
        } else {
            1.
        };
        if !pose.scale.cmpeq(Vec3::ZERO).any() {
            pose.translation = blend.start.translation.lerp(blend.base.translation, factor);
            pose.rotation = blend.start.rotation.slerp(blend.base.rotation, factor);
        }
        if factor == 1. && !living {
            commands.entity(entity).remove::<EndJointLerp>();
        }
    }
}

fn tick(
    clock: Res<ClientPhysicsClock>,
    mut actors: Query<(&mut PhysicalRagdoll, Has<crate::staff_fields::VortexVictim>)>,
    mut timers: Query<&mut SleepTimer, Without<Sleeping>>,
) {
    let dt = clock.delta.as_secs_f32();
    for (mut ragdoll, in_vortex) in &mut actors {
        ragdoll.seconds += dt;
        if in_vortex {
            ragdoll.active_seconds = 0.;
        } else if ragdoll.active_seconds >= RAGDOLL_ACTIVE_SECONDS {
            continue;
        } else {
            ragdoll.active_seconds += dt;
        }
        // SleepBody would also freeze falling or held bodies in the same island.
        for body in ragdoll.bodies() {
            if let Ok(mut timer) = timers.get_mut(body)
                && timer.0 > 0.
            {
                timer.0 = 0.;
            }
        }
    }
}
