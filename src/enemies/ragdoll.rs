use super::{ActorRig, ClientRagdollRequested, Zombie};
use crate::{GameState, assets::GameDefinition, origins::content::RagdollJointKind};
use avian3d::dynamics::joints::{JointBasis, joint_graph::JointGraphChange};
use avian3d::prelude::*;
use bevy::{animation::AnimatedBy, prelude::*};
use std::collections::HashMap;
use std::time::Duration;

const CLIENT_PHYSICS_LAYER: u32 = 128;
// Bodies and the physics gun share normal gravity in Avian's metre units.
pub(crate) const GRAVITY: f32 = 9.81;
mod collision;
pub(crate) use collision::{RagdollCollisionHooks, dynamic_piece};
pub(crate) mod motion;
use motion::{JointDrive, Stumble, variation};

// Give an impact time to propagate before letting Avian settle the pile.
const RAGDOLL_ACTIVE_SECONDS: f32 = 0.65;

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
    fn advance(
        &mut self,
        elapsed: Option<Duration>,
        active: bool,
        paused: bool,
        speed: f64,
    ) -> Duration {
        self.delta = Duration::ZERO;
        if !active {
            self.previous = None;
        } else if paused {
            self.previous = elapsed;
        } else if let Some(elapsed) = elapsed {
            let previous = self.previous.unwrap_or_default();
            self.previous = Some(elapsed);
            self.delta = elapsed
                .saturating_sub(previous)
                .min(Duration::from_millis(100).mul_f64(speed));
        }
        self.delta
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
    mut configured: Local<Option<u32>>,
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
    let delta = clock.advance(
        Some(source.elapsed(&time)),
        active,
        **state == GameState::Paused,
        time.relative_speed_f64(),
    );
    #[cfg(feature = "dev-tools")]
    let delta = if controller.as_ref().is_some_and(|c| c.stepping()) {
        // Assisted ticks supply their own virtual-time advance.
        clock.previous = Some(source.elapsed(&time));
        clock.delta = fixed.timestep();
        clock.delta
    } else {
        delta
    };
    // Avian shares one solver clock. Keep its configured budget outside
    // active falls. Match the 60 Hz substep duration across refresh rates,
    // bounding catch-up cost on a hitch and honoring validator speed scaling.
    let base = *configured.get_or_insert(count.0);
    let steps = if moving.is_empty() || delta.is_zero() {
        base
    } else {
        let rate = 60. * base as f64 / time.relative_speed_f64().max(1.);
        ((delta.as_secs_f64() * rate - 1e-5).ceil() as u32).clamp(3, (base * 2).max(3))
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

#[derive(Component)]
#[relationship(relationship_target = RagdollParts)]
struct RagdollEntity(Entity);

// Bodies must stay in world space, so use lifetime ownership without
// parenting their transforms to the animated actor.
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
}
impl PhysicalRagdoll {
    #[cfg(feature = "dev-tools")]
    pub(crate) fn age(&self) -> f32 {
        self.seconds
    }

    pub(crate) fn bodies(&self) -> impl Iterator<Item = Entity> + '_ {
        self.bodies.iter().flatten().copied()
    }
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
                .after(bevy::app::AnimationSystems)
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
            (align_hinges, motion::step, motion::resist)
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
    // Joint hooks also run while paused. Retain their changes until the solver
    // consumes them on the next simulation frame.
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

fn fatal_hits(
    mut commands: Commands,
    mut deaths: MessageReader<crate::damage::EnemyDeath>,
    attackers: Query<(&Transform, Option<&crate::player::Player>)>,
    victims: Query<(), With<Zombie>>,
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

// Authored bone masses total about 0.14. Bound the kick even with one-hit
// damage, and apply it once as momentum, independent of the render interval.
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
        // Preserve the blast through the animation-to-physics handoff.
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
    // Every source bone, including the pelvis, extends along its local X axis.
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
    // Hidden or severed chains can collapse. Check after removing the
    // source scale and decompose only once, before creating rigid bodies.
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
        ),
        (With<ClientRagdollRequested>, Without<PhysicalRagdoll>),
    >,
    rigs: Query<(Entity, &ActorRig, &Visibility)>,
    poses: Query<(&Transform, Option<&ChildOf>)>,
    rest: Query<&crate::animation::RestPose>,
    previous: Query<&GlobalTransform>,
    mut visible: Local<Vec<Entity>>,
) {
    for (owner, zombie, root, last_root, children, hit, wounds, blasts, living) in &actors {
        if (zombie.action != super::EnemyAnimation::Death && living.is_none())
            || wounds.is_some_and(|w| w.shattered || w.disintegrated)
        {
            continue;
        }
        let Some(profile) = crate::cheats::physics::profile(&game, zombie, living) else {
            continue;
        };
        visible.clear();
        for (entity, rig, visibility) in rigs.iter_many(children).matched() {
            if rig.ready && *visibility != Visibility::Hidden {
                if rig.primary {
                    visible.insert(0, entity);
                } else {
                    visible.push(entity);
                }
            }
        }
        if !visible
            .first()
            .is_some_and(|&e| rigs.get(e).is_ok_and(|(_, rig, _)| rig.primary))
        {
            continue;
        }
        // GlobalTransform still holds the last rendered frame. Remove actor
        // motion before differentiating so a fixed tick cannot double the speed.
        let last_root = last_root.to_matrix();
        let rebase = (last_root.determinant().abs() >= f32::EPSILON)
            .then(|| root.to_matrix() * last_root.inverse());
        let elapsed = handoff_delta(&time);
        let placed = profile
            .bones
            .iter()
            .map(|bone| {
                let joint = visible
                    .iter()
                    .find_map(|&e| rigs.get(e).ok()?.1.sockets.get(&bone.joint).copied())?;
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
            let mut velocity =
                zombie.velocity.clamp_length_max(9.) + local_velocity + angular_velocity.cross(arm);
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
            // Shoulders follow the blast while the feet lag behind. Vary
            // leverage per limb without consuming the gameplay random stream.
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
                    // apply_pose runs this frame, before Avian's next prepare.
                    // Seed physics poses too so new branches never flash at zero.
                    Position(pose.translation),
                    Rotation(rotation),
                    (
                        Mass(bone.mass),
                        AngularInertia::new(inertia),
                        CenterOfMass(center),
                        ColliderDensity(0.),
                        // The source values describe the whole bone, including
                        // its massless self-collision shape.
                        NoAutoMass,
                        NoAutoAngularInertia,
                        NoAutoCenterOfMass,
                    ),
                    (
                        LinearVelocity(velocity.clamp_length_max(25.)),
                        AngularVelocity(angular_velocity.clamp_length_max(24.)),
                        MaxAngularSpeed(30.),
                        MaxLinearSpeed(32.),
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
                    collision::limb(owner, index, bone),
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
            // Use the actual animated pivot, including any clavicle or
            // partial-rig offsets. Only the angular ranges use the bind pose.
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
                    // One anchor solve. JointDrive handles the three independent
                    // angular ranges in the same bind frame as the hinges.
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
            && !zombie.crawler()
            && !wounds.is_some_and(|w| w.crawler)
            && let Some(stumble) = Stumble::new(
                owner,
                profile,
                &bodies,
                hit.is_some_and(|h| h.head),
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
            if rig.socket.is_none() && *visibility != Visibility::Hidden {
                bind_pose(&mut bindings, rig, profile, &bodies, &poses);
                for bone in &profile.baselerp {
                    let Some(&joint) = rig.sockets.get(&bone.joint) else {
                        continue;
                    };
                    let (Ok((pose, _)), Ok(base)) = (poses.get(joint), rest.get(joint)) else {
                        continue;
                    };
                    // Blend in the real skeleton parent's frame. The exported
                    // root-relative end pose must not pull a hand off its arm.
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
            // Physics takes ownership of the sampled skeleton. Retire both
            // animation playback and the per-frame bind-pose restoration.
            for &joint in rig.sockets.values() {
                commands
                    .entity(joint)
                    .remove::<(AnimatedBy, crate::animation::RestPose)>();
            }
            commands.entity(entity).remove::<(
                AnimationPlayer,
                AnimationGraphHandle,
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
            });
    }
}

// An attack can twist the spine or elbow outside its passive hinge plane.
// Ease out just that mismatch so the first solver iteration never has to
// remove a whole animation's worth of rotation in one substep.
#[derive(Component)]
struct HingeTransition {
    start: Quat,
    end: Quat,
    elapsed: f32,
}

fn align_hinges(
    mut commands: Commands,
    clock: Res<ClientPhysicsClock>,
    mut joints: Query<(Entity, &mut RevoluteJoint, &mut JointDrive, &mut HingeTransition)>,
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

// Resolve the skeleton hierarchy once when a visible rig changes hands.
// Intermediate bones (e.g. clavicles) keep their outgoing local rotation.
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
    profile: &crate::origins::content::EnemyRagdoll,
    bodies: &[Option<Entity>],
    poses: &Query<(&Transform, Option<&ChildOf>)>,
) {
    let first = bindings.len();
    // Parents precede their descendants in the exported bone list.
    for (index, (bone, body)) in profile.bones.iter().zip(bodies).enumerate() {
        let (Some(&joint), Some(body)) = (rig.sockets.get(&bone.joint), *body) else {
            continue;
        };
        let Ok((_, Some(parent))) = poses.get(joint) else {
            continue;
        };
        let mut cursor = parent.parent();
        let mut offset = Quat::IDENTITY;
        let parent = loop {
            if let Some(binding) = bindings[first..].iter().find(|b| b.joint == cursor) {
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
        // Living rigs still receive animation writes while suspended.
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
                    // The parent includes the inch-to-metre scale. Never
                    // invert a collapsed branch to place the pelvis.
                    if !frame.is_finite() || frame.determinant().abs() <= f32::EPSILON {
                        continue;
                    }
                    if binding.pelvis {
                        local.translation = frame.inverse().transform_point3(position.0);
                    }
                    local.rotation = Transform::from_matrix(frame).rotation.inverse() * world;
                }
            }
            // Solver rotations are approximately unit length. Any scale in
            // a local rotation propagates through every child skin joint.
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
    mut actors: Query<&mut PhysicalRagdoll>,
    mut timers: Query<&mut SleepTimer, Without<Sleeping>>,
) {
    let dt = clock.delta.as_secs_f32();
    for mut ragdoll in &mut actors {
        ragdoll.seconds += dt;
        if ragdoll.active_seconds >= RAGDOLL_ACTIVE_SECONDS {
            continue;
        }
        ragdoll.active_seconds += dt;
        // SleepBody would force the entire connected island to sleep,
        // including other corpses still falling or held by the physics gun.
        // After this initial grace period leave island sleep to Avian.
        for body in ragdoll.bodies() {
            if let Ok(mut timer) = timers.get_mut(body)
                && timer.0 > 0.
            {
                timer.0 = 0.;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bone_collider_is_a_single_capsule_with_the_original_endpoints() {
        let (collider, center) = capsule(0.1143, 0.2);
        let shape = collider.shape().as_capsule().unwrap();
        assert_eq!(shape.radius, 0.1143);
        assert_eq!(shape.segment.a, Vec3::ZERO);
        assert_eq!(shape.segment.b, Vec3::X * 0.4);
        assert_eq!(center, Vec3::X * 0.2);
    }

    #[test]
    fn ragdoll_contacts_exclude_own_bones_but_keep_world_and_other_corpses() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            TransformPlugin,
            PhysicsPlugins::new(PostUpdate).with_collision_hooks::<RagdollCollisionHooks>(),
        ))
        .insert_resource(Gravity(Vec3::ZERO))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f64(1. / 120.),
        ));
        app.finish();
        app.cleanup();
        let owners = [
            app.world_mut().spawn_empty().id(),
            app.world_mut().spawn_empty().id(),
        ];
        let parts = [(owners[0], 0.), (owners[0], 0.05), (owners[1], 0.1)].map(|(owner, z)| {
            app.world_mut()
                .spawn((
                    RigidBody::Dynamic,
                    capsule(0.1, 0.2).0,
                    Transform::from_xyz(0., 0.05, z),
                    dynamic_piece(owner),
                ))
                .id()
        });
        let floor = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(10., 0.2, 10.),
                Transform::from_xyz(0., -0.1, 0.),
                CollisionLayers::new(crate::assets::DYNENT_WORLD_LAYER, CLIENT_PHYSICS_LAYER),
            ))
            .id();
        app.update();
        app.update();
        let contacts = app.world().resource::<ContactGraph>();
        assert!(!contacts.contains(parts[0], parts[1]));
        assert!(contacts.contains(parts[0], parts[2]));
        assert!(contacts.contains(parts[0], floor));
    }

    #[test]
    fn joint_cleanup_survives_frames_without_a_client_physics_step() {
        use avian3d::dynamics::{joints::joint_graph::JointGraph, solver::islands::PhysicsIslands};

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            TransformPlugin,
            PhysicsPlugins::new(PostUpdate),
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f64(1. / 120.),
        ));
        joint_messages(&mut app);
        app.finish();
        app.cleanup();
        app.world_mut().resource_mut::<Time<Physics>>().pause();
        let bodies = [0., 1.].map(|x| {
            app.world_mut()
                .spawn((RigidBody::Dynamic, Transform::from_xyz(x, 0., 0.)))
                .id()
        });
        let joint = app
            .world_mut()
            .spawn(SphericalJoint::new(bodies[0], bodies[1]))
            .id();
        app.world_mut()
            .resource_mut::<Time<Physics>>()
            .advance_by(Duration::from_secs_f64(1. / 120.));
        app.update();
        let old_id = app
            .world()
            .resource::<JointGraph>()
            .entity_to_joint(joint)
            .unwrap();
        assert!(
            app.world()
                .resource::<PhysicsIslands>()
                .joint_node(old_id)
                .is_some()
        );

        app.world_mut().despawn(joint);
        // Joint removals during a pause must survive until simulation resumes.
        for _ in 0..12 {
            app.update();
        }
        let replacement = app
            .world_mut()
            .spawn(SphericalJoint::new(bodies[0], bodies[1]))
            .id();
        let new_id = app
            .world()
            .resource::<JointGraph>()
            .entity_to_joint(replacement)
            .unwrap();
        assert_eq!(old_id, new_id, "Exercise Avian's recycled joint slot");
        app.world_mut()
            .resource_mut::<Time<Physics>>()
            .advance_by(Duration::from_secs_f64(1. / 120.));
        app.update();
        assert!(
            app.world()
                .resource::<PhysicsIslands>()
                .joint_node(new_id)
                .is_some()
        );
    }

    #[test]
    fn blast_impulses_lift_fall_off_and_respect_directional_mines() {
        let mut blast = RagdollExplosion {
            center: Vec3::ZERO,
            inner_radius: 2.,
            radius: 6.,
            direction: None,
            magnitude: 1.,
        };
        let near = blast.impulse(Vec3::X, 18.);
        assert!(near.x > 0. && near.y > 0.);
        assert!(
            blast
                .impulse(Vec3::X * 4., 18.)
                .abs_diff_eq(near * 0.5, 0.00001)
        );
        assert_eq!(blast.impulse(Vec3::X * 6., 18.), Vec3::ZERO);
        assert!(blast.impulse(Vec3::ZERO, 18.).is_finite());
        assert!(blast.impulse(Vec3::ZERO, 18.).y > 0.);
        blast.direction = Some((Vec3::X, 0.5));
        assert_eq!(blast.impulse(Vec3::NEG_X, 18.), Vec3::ZERO);
        assert_eq!(blast.impulse(Vec3::Z, 18.), Vec3::ZERO);
        assert!(blast.impulse(Vec3::X, 18.).x > 0.);
    }

    #[test]
    fn blasts_push_more_than_four_sleeping_corpses_without_a_camera() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            TransformPlugin,
            PhysicsPlugins::new(PostUpdate),
        ))
        .insert_resource(Gravity(Vec3::ZERO))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f32(1. / 60.),
        ))
        .init_resource::<super::super::gibs::GibCounter>()
        .init_resource::<ClientPhysicsClock>()
        .add_message::<RagdollExplosion>();
        app.finish();
        app.cleanup();
        let mut parts = Vec::new();
        for index in 0..6 {
            let part = app
                .world_mut()
                .spawn((
                    RigidBody::Dynamic,
                    Collider::sphere(0.05),
                    Mass(0.02),
                    NoAutoMass,
                    CollisionLayers::new(CLIENT_PHYSICS_LAYER, 1u32),
                    Transform::from_xyz(2., 0., index as f32 * 0.2),
                ))
                .id();
            app.world_mut().spawn(PhysicalRagdoll {
                bodies: vec![Some(part)],
                seconds: 10.,
                active_seconds: RAGDOLL_ACTIVE_SECONDS,
            });
            parts.push(part);
        }
        let blocked = app
            .world_mut()
            .spawn((
                RigidBody::Dynamic,
                Collider::sphere(0.05),
                CollisionLayers::new(CLIENT_PHYSICS_LAYER, 1u32),
                Transform::from_xyz(2., 0., 4.),
            ))
            .id();
        app.world_mut().spawn(PhysicalRagdoll {
            bodies: vec![Some(blocked)],
            seconds: 10.,
            active_seconds: RAGDOLL_ACTIVE_SECONDS,
        });
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(0.2, 2., 0.4),
            Transform::from_xyz(1., 0., 2.),
        ));
        let mut dead = crate::life::Vitality::ordinary_actor(100, 100).unwrap();
        dead.apply(crate::life::ResolvedDamage::new(100).unwrap())
            .unwrap();
        let dying = app
            .world_mut()
            .spawn((
                Zombie::new(
                    Vec3::new(3., 0., -2.),
                    crate::origins::ContentId("enemy.zombie".into()),
                    crate::rounds::Gait::Walk,
                ),
                dead,
                Transform::from_xyz(3., 0., -2.),
            ))
            .id();
        app.update();
        for &part in parts.iter().chain(std::iter::once(&blocked)) {
            app.world_mut().entity_mut(part).insert(Sleeping);
        }
        app.world_mut()
            .resource_mut::<Messages<RagdollExplosion>>()
            .write(RagdollExplosion {
                center: Vec3::ZERO,
                inner_radius: 0.,
                radius: 6.,
                direction: None,
                magnitude: 1.,
            });
        app.world_mut().run_system_cached(explosions).unwrap();
        assert!(
            app.world()
                .entity(dying)
                .contains::<ClientRagdollRequested>()
        );
        assert_eq!(app.world().get::<DeathBlasts>(dying).unwrap().0.len(), 1);
        assert_eq!(
            *app.world().get::<LinearVelocity>(blocked).unwrap(),
            LinearVelocity::ZERO
        );
        for &part in &parts {
            let velocity = app.world().get::<LinearVelocity>(part).unwrap();
            assert!(velocity.x > 0. && velocity.y > 0.);
        }
        let mut ragdolls = app.world_mut().query::<&PhysicalRagdoll>();
        for ragdoll in ragdolls.iter(app.world()) {
            assert_eq!(
                ragdoll.active_seconds,
                if ragdoll.bodies[0] == Some(blocked) {
                    RAGDOLL_ACTIVE_SECONDS
                } else {
                    0.
                }
            );
        }
        app.update();
        for &part in &parts {
            assert!(!app.world().entity(part).contains::<Sleeping>());
            assert_eq!(
                *app.world().get::<RigidBody>(part).unwrap(),
                RigidBody::Dynamic
            );
        }
        app.world_mut().resource_mut::<ClientPhysicsClock>().delta =
            Duration::from_secs_f32(RAGDOLL_ACTIVE_SECONDS * 0.5);
        app.world_mut().run_system_cached(tick).unwrap();
        for &part in &parts {
            assert!(!app.world().entity(part).contains::<Sleeping>());
        }
        app.world_mut().run_system_cached(tick).unwrap();
        for &part in &parts {
            assert!(app.world().entity(part).contains::<Sleeping>());
            assert_eq!(
                *app.world().get::<LinearVelocity>(part).unwrap(),
                LinearVelocity::ZERO
            );
            assert_eq!(
                *app.world().get::<AngularVelocity>(part).unwrap(),
                AngularVelocity::ZERO
            );
        }
        app.update();
        for &part in &parts {
            assert!(app.world().entity(part).contains::<Sleeping>());
        }
    }

    #[test]
    fn end_joints_follow_their_limb_and_finish_without_reviving_severed_parts() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin));
        let owner = app
            .world_mut()
            .spawn(PhysicalRagdoll {
                bodies: Vec::new(),
                seconds: 1.,
                active_seconds: 0.,
            })
            .id();
        let parent = app.world_mut().spawn(Transform::IDENTITY).id();
        let start =
            Transform::from_translation(Vec3::X * 0.3).with_rotation(Quat::from_rotation_y(0.8));
        let base = Transform::from_translation(start.translation);
        let blend = || EndJointLerp {
            owner,
            start,
            base,
            seconds: 2.,
        };
        let hand = app
            .world_mut()
            .spawn((ChildOf(parent), start, blend()))
            .id();
        let severed = app
            .world_mut()
            .spawn((ChildOf(parent), start.with_scale(Vec3::ZERO), blend()))
            .id();
        for translation in [Vec3::ZERO, Vec3::new(20., -30., 40.)] {
            *app.world_mut().get_mut::<Transform>(parent).unwrap() =
                Transform::from_translation(translation).with_rotation(Quat::from_rotation_z(1.));
            app.world_mut().run_system_cached(blend_end_joints).unwrap();
            app.update();
            let parent_world = app.world().get::<GlobalTransform>(parent).unwrap();
            let hand_world = app.world().get::<GlobalTransform>(hand).unwrap();
            assert!(
                (hand_world
                    .translation()
                    .distance(parent_world.translation())
                    - 0.3)
                    .abs()
                    < 1e-5
            );
            let pose = app.world().get::<Transform>(hand).unwrap();
            assert!(pose.rotation.abs_diff_eq(Quat::from_rotation_y(0.4), 1e-5));
            assert_eq!(
                app.world().get::<Transform>(severed).unwrap().scale,
                Vec3::ZERO
            );
        }
        app.world_mut()
            .get_mut::<PhysicalRagdoll>(owner)
            .unwrap()
            .seconds = 2.;
        app.world_mut().run_system_cached(blend_end_joints).unwrap();
        assert!(
            app.world()
                .get::<Transform>(hand)
                .unwrap()
                .rotation
                .abs_diff_eq(base.rotation, 1e-5)
        );
        assert!(!app.world().entity(hand).contains::<EndJointLerp>());
        assert!(!app.world().entity(severed).contains::<EndJointLerp>());
        assert_eq!(
            app.world().get::<Transform>(severed).unwrap().scale,
            Vec3::ZERO
        );
    }

    #[test]
    fn ragdoll_snapshots_omit_collapsed_limbs_and_preserve_source_units() {
        for scale in [Vec3::ZERO, Vec3::new(1., 0., 1.)] {
            let collapsed = GlobalTransform::from(Transform::from_scale(scale));
            assert!(bone_pose(&collapsed).is_none());
        }
        let translation = Vec3::new(2., 3., 4.);
        let source = GlobalTransform::from(
            Transform::from_translation(translation)
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::splat(crate::assets::SOURCE_UNIT_METERS)),
        );
        let pose = bone_pose(&source).unwrap();
        assert_eq!(pose.translation, translation);
        assert!(pose.scale.abs_diff_eq(Vec3::ONE, 1e-5));
        assert!(pose.rotation.abs_diff_eq(Quat::IDENTITY, 1e-5));
    }

    #[test]
    fn native_client_physics_clock_steps_every_frame_and_resets_pause_and_scene_boundaries() {
        let mut clock = ClientPhysicsClock::default();
        let at = |milliseconds| Some(Duration::from_millis(milliseconds));
        assert_eq!(clock.advance(None, true, false, 1.), Duration::ZERO);
        for (elapsed, expected) in [(50, 50), (50, 0), (51, 1), (451, 100), (449, 0)] {
            assert_eq!(
                clock.advance(at(elapsed), true, false, 1.),
                Duration::from_millis(expected)
            );
        }
        assert_eq!(clock.advance(at(500), true, true, 1.), Duration::ZERO);
        assert_eq!(
            clock.advance(at(516), true, false, 1.),
            Duration::from_millis(16)
        );
        assert_eq!(clock.advance(None, false, false, 1.), Duration::ZERO);
        assert_eq!(
            clock.advance(at(50), true, false, 1.),
            Duration::from_millis(50)
        );
    }

    #[test]
    #[cfg(feature = "dev-tools")]
    fn assisted_step_includes_native_client_physics_through_10x_speed() {
        for speed in [1., 2., 10.] {
            let mut app = crate::validation::tests::harness();
            app.init_resource::<crate::session::SessionClock>()
                .init_resource::<ClientPhysicsClock>()
                .add_systems(PostUpdate, client_clock.in_set(PhysicsSystems::First));
            app.world_mut()
                .resource_mut::<Time<Virtual>>()
                .set_relative_speed_f64(speed);
            let body = app
                .world_mut()
                .spawn((
                    RigidBody::Dynamic,
                    Collider::sphere(0.25),
                    Transform::from_xyz(0., 10., 0.),
                ))
                .id();
            crate::validation::tests::assert_physics_step(&mut app);
            assert!(
                app.world().get::<LinearVelocity>(body).unwrap().y < 0.,
                "The stepped native solver must apply gravity at {speed}x"
            );
        }
    }

    #[test]
    fn client_physics_preserves_virtual_time_through_10x_without_render_rate_drift() {
        for (speed, render_hz) in [1., 2., 10.]
            .into_iter()
            .flat_map(|speed| [30, 60, 120, 144, 240].map(|hz| (speed, hz)))
        {
            let mut clock = ClientPhysicsClock::default();
            let mut updates = 0;
            let mut simulated = Duration::ZERO;
            for frame in 1..=render_hz * 10 {
                let elapsed = Duration::from_secs_f64(frame as f64 * speed / render_hz as f64);
                let delta = clock.advance(Some(elapsed), true, false, speed);
                updates += usize::from(!delta.is_zero());
                simulated += delta;
            }
            assert_eq!(
                updates,
                render_hz * 10,
                "render rate: {render_hz}, speed: {speed}"
            );
            assert_eq!(simulated, Duration::from_secs_f64(10. * speed));
        }
    }

    #[derive(Resource, Default)]
    struct ForceOrder {
        queued: u32,
        applied: Vec<(Duration, Duration, u32)>,
    }
    fn integrate_probe(
        time: Res<Time>,
        substeps: Res<Time<Substeps>>,
        mut order: ResMut<ForceOrder>,
    ) {
        let queued = std::mem::take(&mut order.queued);
        order.applied.push((time.delta(), substeps.delta(), queued));
    }
    fn queue_probe(mut order: ResMut<ForceOrder>) {
        order.queued += 1;
    }

    #[test]
    fn native_client_physics_schedule_integrates_prior_frame_forces_and_preserves_game_time() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            avian3d::schedule::PhysicsSchedulePlugin::new(PostUpdate),
        ))
        .init_resource::<ForceOrder>()
        .add_systems(
            PhysicsSchedule,
            integrate_probe.in_set(PhysicsStepSystems::Solver),
        )
        .add_systems(PostUpdate, queue_probe.after(PhysicsSystems::Writeback));
        let gameplay_delta = Duration::from_millis(777);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(gameplay_delta);
        let count = app.world().resource::<SubstepCount>().0;
        for milliseconds in [16, 25, 0, 100] {
            app.world_mut()
                .resource_scope(|world, mut physics: Mut<Time<Physics>>| {
                    let mut substeps = world.resource_mut::<Time<Substeps>>();
                    advance_clocks(
                        &mut physics,
                        &mut substeps,
                        count,
                        Duration::from_millis(milliseconds),
                    );
                });
            app.world_mut().run_schedule(PostUpdate);
            assert_eq!(app.world().resource::<Time>().delta(), gameplay_delta);
            assert_eq!(
                app.world().resource::<Time<Physics>>().delta(),
                Duration::ZERO
            );
        }
        let order = app.world().resource::<ForceOrder>();
        assert_eq!(order.applied.len(), 3);
        for ((delta, substep, forces), (milliseconds, expected)) in
            order.applied.iter().zip([(16, 0), (25, 1), (100, 2)])
        {
            assert_eq!(*delta, Duration::from_millis(milliseconds));
            assert_eq!(*substep, delta.div_f64(count as f64));
            assert_eq!(*forces, expected);
        }
    }
}
