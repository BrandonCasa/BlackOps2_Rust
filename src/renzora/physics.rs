//! Renzora's 3D backend for Origins. Adapted from renzora/engine at
//! f9e9a77a22bc132ceea61b7fd54b003a29033aca, crates/renzora_avian_physics.
//! The game's ragdoll solver modifies impulses between substeps and restitution.
//! Scene components, scripts and editor queries share that simulation.

// MIT License
//
// Copyright (c) 2025 Nixi Studios
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

use std::collections::HashMap;
use std::sync::Mutex;

use avian3d::prelude::*;
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use renzora_physics_api::physics::{
    AppPhysicsBackendExt, BodyAsleep, BodyVelocity, Caps, CastBatch, CastHit, CastShape,
    CoefficientCombine as Combine, CollisionShapeData, Contact, JointKind, OverlapBatch,
    PhysicsBackend, PhysicsBodyData, PhysicsBodyType, PhysicsCommand, PhysicsCommands,
    PhysicsContacts, PhysicsDim, PhysicsJoint, PhysicsSet, PhysicsSettings, ResolvedCollider,
    ResolvedShape, RuntimePhysics, RuntimePhysics2d, physics_backend_selected,
};
use renzora_project_api::EditorSession;

mod meshes;

#[derive(Component)]
struct CommandForce;

/// Only a fallback static body may be replaced when its collider is moved
/// under an authored body. Explicit bodies must retain their own settings.
#[derive(Component)]
struct ImplicitStatic;

fn has_body_ancestor(
    entity: Entity,
    bodies: &Query<(), With<PhysicsBodyData>>,
    parents: &Query<&ChildOf>,
) -> bool {
    parents.iter_ancestors(entity).any(|e| bodies.contains(e))
}

/// The name this backend registers under, and the one project settings use.
const NAME: &str = "avian3d";

struct Avian3dBackend;

impl PhysicsBackend for Avian3dBackend {
    fn name(&self) -> &str {
        NAME
    }

    fn caps(&self) -> Caps {
        Caps::DIM_3D
            .union(Caps::TRIMESH)
            .union(Caps::JOINTS)
            .union(Caps::CCD)
            .union(Caps::DOMINANCE)
            .union(Caps::SPEED_LIMITS)
            .union(Caps::COMBINE_RULES)
    }

    fn cast(&self, world: &World, batch: &mut CastBatch) {
        with_queries(world, |q| cast(q, batch));
    }

    fn overlap(&self, world: &World, batch: &mut OverlapBatch) {
        with_queries(world, |q| overlap(q, batch));
    }

    fn runtime_type_prefixes(&self) -> &[&'static str] {
        &["avian3d::"]
    }

    /// Strip every 3D entity of its avian parts and stop avian's clock, so an
    /// unselected avian neither steps nor collides with the new backend's bodies.
    /// Selecting it again marks the settings changed, which unpauses it.
    fn detach(&self, world: &mut World, dim: PhysicsDim) {
        if dim != PhysicsDim::D3 {
            return;
        }
        let entities: Vec<Entity> = world
            .query_filtered::<Entity, (With<RuntimePhysics>, Without<RuntimePhysics2d>)>()
            .iter(world)
            .collect();
        for entity in entities {
            let mut e = world.entity_mut(entity);
            e.remove::<BodyParts>().remove::<ColliderParts>();
            if let Some(child) = e.take::<HeightfieldChild>() {
                if let Ok(c) = world.get_entity_mut(child.0) {
                    c.despawn();
                }
            }
        }
        let joints: Vec<Entity> = world
            .query_filtered::<Entity, With<PhysicsJoint>>()
            .iter(world)
            .collect();
        for entity in joints {
            world.entity_mut(entity).remove::<JointParts>();
        }
        if let Some(mut time) = world.get_resource_mut::<Time<Physics>>() {
            time.pause();
        }
    }
}

pub(super) enum OriginsPhysicsPlugin {
    /// Simulate and ordinary scenes both use the engine's fixed step.
    Scene,
    /// Only install_game registers the session clock that advances Avian.
    Gameplay,
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct AvianStep;

impl Plugin for OriginsPhysicsPlugin {
    fn build(&self, app: &mut App) {
        let active = physics_backend_selected(NAME, PhysicsDim::D3);
        if matches!(self, Self::Scene) {
            if app.world().resource::<EditorSession>().is_editor() {
                meshes::install_editor(app);
            }
            app.add_plugins(PhysicsPlugins::default())
                .configure_sets(FixedPostUpdate, AvianStep.run_if(active.clone()))
                .configure_sets(FixedPostUpdate, avian_steps())
                // Renzora updates the scene load hold in PreUpdate.
                .add_systems(
                    FixedPreUpdate,
                    (apply_gravity, apply_settings).run_if(active.clone()),
                )
                .add_systems(
                    PostUpdate,
                    clear_frame_forces
                        .before(PhysicsSet::Commands)
                        .run_if(active.clone()),
                );
        } else {
            meshes::install_game(app);
            // client_clock advances the solver and selects substeps in PhysicsSystems::First.
            // An automatic fixed step or a settings refresh would advance the player twice.
            app.add_plugins(
                PhysicsPlugins::new(PostUpdate)
                    .with_collision_hooks::<crate::enemies::RagdollCollisionHooks>(),
            )
            .configure_sets(
                PostUpdate,
                PhysicsSet::Commands.before(PhysicsSystems::First),
            )
            .configure_sets(PostUpdate, AvianStep.run_if(active.clone()))
            .configure_sets(PostUpdate, avian_steps())
            .add_systems(PostUpdate, apply_gravity.in_set(PhysicsSystems::First))
            // In this session fixed commands and regular commands feed one
            // PostUpdate step. Both must stay live through that step.
            .add_systems(
                PostUpdate,
                clear_frame_forces
                    .after(PhysicsSystems::Last)
                    .run_if(active.clone()),
            );
        }
        app.world_mut().resource_mut::<Time<Physics>>().pause();
        app.add_physics_backend(Avian3dBackend);
        // Built here, with the world in hand, so a cast later needs only `&World`.
        let state = SystemState::<QueryParams>::new(app.world_mut());
        app.insert_resource(QueryState(Mutex::new(state)));

        app.add_systems(
            Update,
            (
                remove_dropped_bodies,
                remove_dropped_colliders,
                sync_bodies,
                sync_colliders,
                sync_joints,
            )
                .chain()
                .in_set(PhysicsSet::Sync)
                .run_if(active.clone()),
        );
        app.add_systems(
            Update,
            (write_velocities, write_contacts, write_sleep)
                .in_set(PhysicsSet::Writeback)
                .run_if(active.clone()),
        );
        app.add_systems(
            PostUpdate,
            apply_commands
                .in_set(PhysicsSet::Commands)
                .run_if(active.clone()),
        );
        app.add_systems(
            FixedUpdate,
            apply_commands.in_set(PhysicsSet::Commands).run_if(active),
        );
    }
}

fn avian_steps() -> impl IntoScheduleConfigs<bevy::ecs::schedule::InternedSystemSet, ()> {
    (
        PhysicsSystems::First,
        PhysicsSystems::Prepare,
        PhysicsSystems::StepSimulation,
        PhysicsSystems::Writeback,
        PhysicsSystems::Last,
    )
        .in_set(AvianStep)
}

fn apply_gravity(settings: Res<PhysicsSettings>, mut gravity: ResMut<Gravity>) {
    if settings.is_changed() {
        gravity.0 = settings.gravity;
    }
}

fn apply_settings(
    settings: Res<PhysicsSettings>,
    mut time: ResMut<Time<Physics>>,
    mut substeps: ResMut<SubstepCount>,
    state: Option<Res<State<crate::GameState>>>,
    levels: Query<(), With<super::LevelPreview>>,
    solids: Query<(), With<crate::assets::WorldCollider>>,
    mut was_loading: Local<bool>,
) {
    // Renzora can unpause Simulate while the native level is still loading.
    // Hold only this map's clock, preserving the editor's requested pause.
    let loading = state.is_some_and(|state| {
        !levels.is_empty()
            && (*state.get() != crate::GameState::StartingSession || solids.is_empty())
    });
    if !settings.is_changed() && loading == *was_loading {
        return;
    }
    *was_loading = loading;
    time.set_relative_speed(settings.time_scale.max(0.));
    substeps.0 = settings.substeps.max(1);
    if loading || !settings.is_running() {
        time.pause();
        // Avian treats a nonzero paused delta as a manual single step.
        time.advance_by(std::time::Duration::ZERO);
    } else {
        time.unpause();
    }
}

/// Avian components that make up a body, removed by `Strip`. Split from
/// [`ColliderParts`] because a bundle tuple stops at fifteen.
type BodyParts = (
    RigidBody,
    Mass,
    GravityScale,
    LinearDamping,
    AngularDamping,
    LockedAxes,
    LinearVelocity,
    AngularVelocity,
    ConstantForce,
    ConstantTorque,
    CommandForce,
    SweptCcd,
    (
        Dominance,
        MaxLinearSpeed,
        MaxAngularSpeed,
        SleepingDisabled,
        BodyAsleep,
        ImplicitStatic,
    ),
);

/// Avian components that make up a collider.
type ColliderParts = (
    Collider,
    ColliderTransform,
    Friction,
    Restitution,
    Sensor,
    CollisionLayers,
    ColliderDensity,
);

/// Keep the joint data intact while its two scene bodies finish loading.
#[derive(Component)]
struct PendingJoint;

/// Avian components a [`PhysicsJoint`] becomes.
type JointParts = (
    FixedJoint,
    SphericalJoint,
    RevoluteJoint,
    PrismaticJoint,
    DistanceJoint,
    JointCollisionDisabled,
    PendingJoint,
);

fn body_parts(body: &PhysicsBodyData) -> impl Bundle {
    let rigid_body = match body.body_type {
        PhysicsBodyType::RigidBody => RigidBody::Dynamic,
        PhysicsBodyType::StaticBody => RigidBody::Static,
        PhysicsBodyType::KinematicBody => RigidBody::Kinematic,
    };
    let mut locked = LockedAxes::new();
    if body.lock_rotation_x {
        locked = locked.lock_rotation_x();
    }
    if body.lock_rotation_y {
        locked = locked.lock_rotation_y();
    }
    if body.lock_rotation_z {
        locked = locked.lock_rotation_z();
    }
    if body.lock_translation_x {
        locked = locked.lock_translation_x();
    }
    if body.lock_translation_y {
        locked = locked.lock_translation_y();
    }
    if body.lock_translation_z {
        locked = locked.lock_translation_z();
    }
    (
        rigid_body,
        Mass(body.mass),
        GravityScale(body.gravity_scale),
        LinearDamping(body.linear_damping),
        AngularDamping(body.angular_damping),
        Dominance(body.dominance),
        if body.max_linear_speed > 0. {
            MaxLinearSpeed(body.max_linear_speed)
        } else {
            default()
        },
        if body.max_angular_speed > 0. {
            MaxAngularSpeed(body.max_angular_speed)
        } else {
            default()
        },
        locked,
    )
}

fn combine(rule: Combine) -> CoefficientCombine {
    match rule {
        Combine::Average => CoefficientCombine::Average,
        Combine::GeometricMean => CoefficientCombine::GeometricMean,
        Combine::Min => CoefficientCombine::Min,
        Combine::Multiply => CoefficientCombine::Multiply,
        Combine::Max => CoefficientCombine::Max,
    }
}

/// The avian collider for a resolved shape. `None` for a 2D shape, which never
/// reaches this world.
fn collider_for(shape: &ResolvedShape) -> Option<Collider> {
    Some(match shape {
        ResolvedShape::Cuboid { half_extents } => {
            let size = *half_extents * 2.0;
            Collider::cuboid(size.x, size.y, size.z)
        }
        ResolvedShape::Sphere { radius } => Collider::sphere(*radius),
        ResolvedShape::Capsule {
            radius,
            half_height,
        } => Collider::capsule(*radius, half_height * 2.0),
        ResolvedShape::Cylinder {
            radius,
            half_height,
        } => Collider::cylinder(*radius, half_height * 2.0),
        ResolvedShape::TriMesh(mesh) => {
            Collider::trimesh(mesh.vertices.clone(), mesh.indices.clone())
        }
        ResolvedShape::Heightfield(field) => heightfield_collider(field)?,
        ResolvedShape::Rectangle { .. }
        | ResolvedShape::Circle { .. }
        | ResolvedShape::Capsule2d { .. }
        | ResolvedShape::Polygon2d(_) => return None,
    })
}

/// avian's heightfield for a grid, centred on its own origin, and where that
/// origin sits in a grid that spans `0..size` from the entity's.
///
/// Two conventions meet here. parry's heightfield is centred on its origin,
/// with rows along Z and columns along X, stored column-major; avian's
/// constructor flattens its `Vec<Vec<_>>` one inner vec after another into
/// that column-major store, which only lines up when the grid is square and
/// the OUTER index is X. Every terrain chunk is square; a grid that is not
/// falls back to triangles ([`collider_for`]) rather than come out transposed,
/// and returns `None` here.
fn heightfield_parts(
    field: &renzora_physics_api::physics::HeightfieldData,
) -> Option<(Collider, Vec3)> {
    if field.columns < 2 || field.rows < 2 || field.heights.len() != field.columns * field.rows {
        return None;
    }
    if field.columns != field.rows {
        return None;
    }
    let by_x: Vec<Vec<f32>> = (0..field.columns)
        .map(|x| {
            (0..field.rows)
                .map(|z| field.heights[z * field.columns + x])
                .collect()
        })
        .collect();
    let shape = Collider::heightfield(by_x, Vec3::new(field.size.x, 1.0, field.size.y));
    Some((
        shape,
        Vec3::new(field.size.x * 0.5, 0.0, field.size.y * 0.5),
    ))
}

/// A heightfield as one collider, for casting a shape and for the uncommon
/// grid that is not square. A body's own heightfield is never built this way:
/// see [`HeightfieldPart`].
fn heightfield_collider(field: &renzora_physics_api::physics::HeightfieldData) -> Option<Collider> {
    if field.columns < 2 || field.rows < 2 || field.heights.len() != field.columns * field.rows {
        return None;
    }
    match heightfield_parts(field) {
        Some((shape, centre)) => Some(Collider::compound(vec![(centre, Quat::IDENTITY, shape)])),
        None => {
            let mesh = field.triangles();
            Some(Collider::trimesh(mesh.vertices, mesh.indices))
        }
    }
}

/// The entity that carries a terrain chunk's heightfield collider, a child of
/// the chunk placed at the grid's centre.
///
/// A heightfield cannot be moved off its own centre inside its shape, and the
/// chunk's grid starts at the chunk's origin. Wrapping it in a one-shape
/// compound to move it was tried, and rays hit it, but parry makes contacts
/// for a compound only from convex parts: a box, a car, anything but a
/// sphere, fell straight through the ground. A child collider is moved by its
/// own transform and belongs to the chunk's body like any other.
#[derive(Component)]
struct HeightfieldPart(Entity);

/// On a chunk: the [`HeightfieldPart`] carrying its collider.
#[derive(Component)]
pub(crate) struct HeightfieldChild(pub(crate) Entity);

/// Take away an entity's heightfield child, if it has one.
fn drop_heightfield_child(commands: &mut Commands, entity: Entity) {
    commands.queue(move |world: &mut World| {
        let Some(child) = world.get::<HeightfieldChild>(entity).map(|c| c.0) else {
            return;
        };
        if let Ok(mut e) = world.get_entity_mut(entity) {
            e.remove::<HeightfieldChild>();
        }
        if let Ok(e) = world.get_entity_mut(child) {
            e.despawn();
        }
    });
}

/// The entity a collider belongs to as the engine sees it: a heightfield's
/// owner rather than its carrier.
fn owner_of(parts: &Query<&HeightfieldPart>, entity: Entity) -> Entity {
    parts.get(entity).map_or(entity, |p| p.0)
}

/// The entity's collider with its offset and turn baked in.
///
/// Baked as a one-shape compound rather than set as a `ColliderTransform`:
/// avian recomputes that component every step, to identity for a collider on
/// its body's own entity, so an offset put there is silently discarded (the 2D
/// backend found this first; see `offset_2d_collider_collides_at_offset`).
/// Baking it also keeps a `Collider` cast honest: the shape a cast sweeps is
/// the shape the body collides with, offset included.
fn placed_collider(resolved: &ResolvedCollider) -> Option<Collider> {
    let collider = collider_for(&resolved.shape)?;
    if resolved.offset == Vec3::ZERO && resolved.rotation == Quat::IDENTITY {
        return Some(collider);
    }
    Some(Collider::compound(vec![(
        resolved.offset,
        resolved.rotation,
        collider,
    )]))
}

/// An entity un-wired from physics loses everything avian built for it; one
/// that only lost its `PhysicsBodyData` loses the body and keeps its collider,
/// which avian then treats as fixed scenery. See `PhysicsSet::Sync`.
fn remove_dropped_bodies(
    mut commands: Commands,
    mut removed_runtime: RemovedComponents<RuntimePhysics>,
    mut removed_bodies: RemovedComponents<PhysicsBodyData>,
    wired: Query<(), With<RuntimePhysics>>,
    has_body: Query<(), With<PhysicsBodyData>>,
    colliders: Query<(), (With<CollisionShapeData>, Without<RuntimePhysics2d>)>,
    parents: Query<&ChildOf>,
) {
    for entity in removed_runtime.read() {
        if !wired.contains(entity) {
            if let Ok(mut e) = commands.get_entity(entity) {
                e.try_remove::<BodyParts>().try_remove::<ColliderParts>();
            }
            drop_heightfield_child(&mut commands, entity);
        }
    }
    for entity in removed_bodies.read() {
        if wired.contains(entity) && !has_body.contains(entity) {
            if let Ok(mut e) = commands.get_entity(entity) {
                e.try_remove::<BodyParts>();
                // A collider left behind is still solid; see `has_body_ancestor`.
                if colliders.contains(entity) && !has_body_ancestor(entity, &has_body, &parents) {
                    e.try_insert((RigidBody::Static, ImplicitStatic));
                }
            }
        }
    }
}

/// A collider whose `ResolvedCollider` went away (its shape became a mesh that
/// has not loaded yet, or the engine dropped it) leaves the world too.
fn remove_dropped_colliders(
    mut commands: Commands,
    mut removed: RemovedComponents<ResolvedCollider>,
    still_has: Query<(), With<ResolvedCollider>>,
) {
    for entity in removed.read() {
        if still_has.contains(entity) {
            continue;
        }
        if let Ok(mut e) = commands.get_entity(entity) {
            e.try_remove::<ColliderParts>();
        }
        drop_heightfield_child(&mut commands, entity);
    }
}

fn sync_bodies(
    mut commands: Commands,
    bodies: Query<
        (Entity, &PhysicsBodyData),
        (
            With<RuntimePhysics>,
            Without<RuntimePhysics2d>,
            Or<(Added<RuntimePhysics>, Changed<PhysicsBodyData>)>,
        ),
    >,
    shape_only: Query<
        (
            Entity,
            Has<RigidBody>,
            Has<ImplicitStatic>,
            Option<&HeightfieldChild>,
        ),
        (
            With<RuntimePhysics>,
            Without<RuntimePhysics2d>,
            With<CollisionShapeData>,
            Without<PhysicsBodyData>,
        ),
    >,
    attached: Query<Option<&ColliderOf>, With<Collider>>,
    all_bodies: Query<(), With<PhysicsBodyData>>,
    parents: Query<&ChildOf>,
) {
    for (entity, body) in &bodies {
        insert_body(&mut commands, entity, body);
    }
    // Reparenting an existing group, or adding/removing a body above it,
    // changes ownership without changing any data on the shape itself.
    // Only authored shape-only entities need this check, never baked meshes.
    for (entity, has_body, implicit, field) in &shape_only {
        if has_body && !implicit {
            continue;
        }
        let collider = field.map_or(entity, |child| child.0);
        let Some(body) = parents
            .iter_ancestors(entity)
            .find(|&e| all_bodies.contains(e))
        else {
            if !has_body {
                // A detached group can leave the collider's own ChildOf
                // unchanged. Force Avian to recalculate its relative scale.
                if matches!(attached.get(collider), Ok(Some(_))) {
                    commands
                        .entity(collider)
                        .try_remove::<(ColliderOf, ColliderTransform)>();
                }
                commands
                    .entity(entity)
                    .try_insert((RigidBody::Static, ImplicitStatic));
            }
            continue;
        };
        if implicit {
            commands.entity(entity).try_remove::<BodyParts>();
        }
        // Avian clears ColliderOf when the old body is removed. Re-attach
        // explicitly even when the hierarchy edit was on an ancestor.
        if let Ok(owner) = attached.get(collider)
            && (implicit || owner.is_none_or(|old| old.body != body))
        {
            commands.entity(collider).try_insert(ColliderOf { body });
        }
    }
}

fn insert_body(commands: &mut Commands, entity: Entity, body: &PhysicsBodyData) {
    let mut e = commands.entity(entity);
    e.try_remove::<ImplicitStatic>()
        .try_insert(body_parts(body));
    if body.ccd {
        e.try_insert(SweptCcd::default());
    } else {
        e.try_remove::<SweptCcd>();
    }
    if body.never_sleep {
        e.try_insert(SleepingDisabled);
    } else {
        e.try_remove::<SleepingDisabled>();
    }
}

/// A collider to rebuild, with what is needed to put back a body a strip took.
type ColliderSync<'a> = (
    Entity,
    &'a ResolvedCollider,
    Option<&'a PhysicsBodyData>,
    Has<RigidBody>,
);

fn sync_colliders(
    mut commands: Commands,
    colliders: Query<
        ColliderSync,
        (
            With<RuntimePhysics>,
            Without<RuntimePhysics2d>,
            Changed<ResolvedCollider>,
        ),
    >,
    heightfield_children: Query<&HeightfieldChild>,
    all_bodies: Query<(), With<PhysicsBodyData>>,
    parents: Query<&ChildOf>,
) {
    for (entity, resolved, body, has_rigid_body) in &colliders {
        // `Strip` took the body as well as the collider, and nothing else puts
        // it back: `sync_bodies` only acts on new or edited body data. A shape
        // re-inserted after a strip (a terrain chunk streaming back in) would
        // otherwise return as a body-less collider, which avian files in its
        // standalone tree, where it stops nothing. On an entity's first frame
        // this repeats what `sync_bodies` inserts, which is harmless.
        if !has_rigid_body {
            match body {
                Some(body) => insert_body(&mut commands, entity, body),
                None if !has_body_ancestor(entity, &all_bodies, &parents) => {
                    commands
                        .entity(entity)
                        .try_insert((RigidBody::Static, ImplicitStatic));
                }
                None => {}
            }
        }
        let surface = (
            Friction::new(resolved.friction).with_combine_rule(combine(resolved.friction_combine)),
            Restitution::new(resolved.restitution)
                .with_combine_rule(combine(resolved.restitution_combine)),
            ColliderDensity(resolved.density),
            CollisionLayers::from_bits(resolved.layers.memberships, resolved.layers.filters),
        );
        // A heightfield goes on a child; see `HeightfieldPart`.
        let field = match &resolved.shape {
            ResolvedShape::Heightfield(field)
                if resolved.offset == Vec3::ZERO && resolved.rotation == Quat::IDENTITY =>
            {
                heightfield_parts(field)
            }
            _ => None,
        };
        if let Some((shape, centre)) = field {
            commands.entity(entity).try_remove::<ColliderParts>();
            let parts = (shape, surface, Transform::from_translation(centre));
            let child = match heightfield_children.get(entity) {
                Ok(child) => {
                    commands.entity(child.0).try_insert(parts);
                    child.0
                }
                Err(_) => {
                    let child = commands
                        .spawn((
                            parts,
                            HeightfieldPart(entity),
                            renzora_scene_api::HideInHierarchy,
                            ChildOf(entity),
                        ))
                        .id();
                    commands.entity(entity).try_insert(HeightfieldChild(child));
                    child
                }
            };
            if resolved.sensor {
                commands.entity(child).try_insert(Sensor);
            } else {
                commands.entity(child).try_remove::<Sensor>();
            }
            continue;
        }
        if heightfield_children.contains(entity) {
            drop_heightfield_child(&mut commands, entity);
        }
        let Some(collider) = placed_collider(resolved) else {
            // An invalid replacement must not leave the previous solid in
            // the simulation while the author repairs the shape.
            commands.entity(entity).try_remove::<ColliderParts>();
            continue;
        };
        let mut e = commands.entity(entity);
        // Avian owns ColliderTransform, including the scale of a child collider.
        // Replacing its shape must preserve that relationship to the body.
        e.try_insert((collider, surface));
        if resolved.sensor {
            e.try_insert(Sensor);
        } else {
            e.try_remove::<Sensor>();
        }
    }
}

/// Each 3D [`PhysicsJoint`] becomes the matching avian joint on the same entity.
fn sync_joints(
    mut commands: Commands,
    mut removed: RemovedComponents<PhysicsJoint>,
    joints: Query<
        (Entity, &PhysicsJoint, Has<PendingJoint>),
        Or<(Changed<PhysicsJoint>, With<PendingJoint>)>,
    >,
    bodies: Query<(Has<RuntimePhysics2d>, Has<RigidBody>)>,
) {
    for entity in removed.read() {
        if let Ok(mut e) = commands.get_entity(entity) {
            e.try_remove::<JointParts>();
        }
    }
    for (entity, joint, pending) in &joints {
        let ends = [joint.body1, joint.body2].map(|body| bodies.get(body));
        if ends.iter().any(|end| matches!(end, Ok((true, _)))) {
            commands.entity(entity).try_remove::<JointParts>();
            continue;
        }
        if !ends.iter().all(|end| matches!(end, Ok((_, true)))) {
            if !pending {
                commands
                    .entity(entity)
                    .try_remove::<JointParts>()
                    .try_insert(PendingJoint);
            }
            continue;
        }
        let mut e = commands.entity(entity);
        e.try_remove::<JointParts>();
        let (b1, b2, c) = (joint.body1, joint.body2, joint.compliance);
        match joint.kind {
            JointKind::Fixed => {
                e.try_insert(
                    FixedJoint::new(b1, b2)
                        .with_local_anchor1(joint.anchor1)
                        .with_local_anchor2(joint.anchor2)
                        .with_angle_compliance(c),
                );
            }
            JointKind::Spherical {
                twist_axis,
                swing_limit,
                twist_limit,
            } => {
                let mut j = SphericalJoint::new(b1, b2)
                    .with_local_anchor1(joint.anchor1)
                    .with_local_anchor2(joint.anchor2)
                    .with_twist_axis(twist_axis.normalize_or(Vec3::Y))
                    .with_swing_compliance(c)
                    .with_twist_compliance(c);
                if let Some(swing) = swing_limit {
                    j = j.with_swing_limits(-swing, swing);
                }
                if let Some(twist) = twist_limit {
                    j = j.with_twist_limits(-twist, twist);
                }
                e.try_insert(j);
            }
            JointKind::Revolute { axis, limits } => {
                let mut j = RevoluteJoint::new(b1, b2)
                    .with_local_anchor1(joint.anchor1)
                    .with_local_anchor2(joint.anchor2)
                    .with_hinge_axis(axis.normalize_or(Vec3::Y))
                    .with_align_compliance(c)
                    .with_limit_compliance(c);
                if let Some((min, max)) = limits {
                    j = j.with_angle_limits(min, max);
                }
                e.try_insert(j);
            }
            JointKind::Prismatic { axis, limits } => {
                let mut j = PrismaticJoint::new(b1, b2)
                    .with_local_anchor1(joint.anchor1)
                    .with_local_anchor2(joint.anchor2)
                    .with_slider_axis(axis.normalize_or(Vec3::X))
                    .with_align_compliance(c)
                    .with_angle_compliance(c)
                    .with_limit_compliance(c);
                if let Some((min, max)) = limits {
                    j = j.with_limits(min, max);
                }
                e.try_insert(j);
            }
            JointKind::Distance { min, max } => {
                e.try_insert(
                    DistanceJoint::new(b1, b2)
                        .with_local_anchor1(joint.anchor1)
                        .with_local_anchor2(joint.anchor2)
                        .with_limits(min, max)
                        .with_compliance(c),
                );
            }
        }
        if !joint.collide_connected {
            e.try_insert(JointCollisionDisabled);
        }
    }
}

fn write_velocities(
    mut q: Query<
        (
            Option<&LinearVelocity>,
            Option<&AngularVelocity>,
            &mut BodyVelocity,
        ),
        Without<RuntimePhysics2d>,
    >,
) {
    for (linear, angular, mut velocity) in &mut q {
        velocity.set_if_neq(BodyVelocity {
            linear: linear.map(|v| v.0).unwrap_or(Vec3::ZERO),
            angular: angular.map(|v| v.0).unwrap_or(Vec3::ZERO),
        });
    }
}

fn write_sleep(
    mut commands: Commands,
    sleeping: Query<
        Entity,
        (
            With<RuntimePhysics>,
            Without<RuntimePhysics2d>,
            With<Sleeping>,
            Without<BodyAsleep>,
        ),
    >,
    awake: Query<
        Entity,
        (
            Without<RuntimePhysics2d>,
            Without<Sleeping>,
            With<BodyAsleep>,
        ),
    >,
) {
    for entity in &sleeping {
        commands.entity(entity).try_insert(BodyAsleep);
    }
    for entity in &awake {
        commands.entity(entity).try_remove::<BodyAsleep>();
    }
}

fn write_contacts(
    mut q: Query<
        (Entity, &mut PhysicsContacts, Option<&GlobalTransform>),
        Without<RuntimePhysics2d>,
    >,
    collisions: Collisions,
    heightfield_children: Query<&HeightfieldChild>,
    parts: Query<&HeightfieldPart>,
    mut current: Local<Vec<Contact>>,
) {
    for (entity, mut contacts, transform) in &mut q {
        // A chunk's collider is on its heightfield child, and what touches it
        // is reported as touching the chunk.
        let collider = heightfield_children.get(entity).map_or(entity, |c| c.0);
        current.clear();
        current.extend(collisions.collisions_with(collider).map(|pair| {
            let first = pair.collider1 == collider;
            let other = owner_of(
                &parts,
                if first {
                    pair.collider2
                } else {
                    pair.collider1
                },
            );
            // Manifold normals point from collider1 to collider2; ours points
            // at this body, which is the opposite way when it is collider1.
            let deepest = pair
                .manifolds
                .iter()
                .flat_map(|m| m.points.iter().map(move |p| (m.normal, p)))
                .max_by(|a, b| a.1.penetration.total_cmp(&b.1.penetration));
            let (point, normal) = match deepest {
                Some((normal, p)) => (p.point, if first { -normal } else { normal }),
                // A sensor overlap has no manifold.
                None => (
                    transform.map(|t| t.translation()).unwrap_or_default(),
                    Vec3::ZERO,
                ),
            };
            Contact {
                entity: other,
                point,
                normal,
                impulse: pair.total_normal_impulse_magnitude(),
            }
        }));
        if contacts.0 != *current {
            std::mem::swap(&mut contacts.0, &mut *current);
        }
    }
}

/// A command force lasts one frame, including all its physics steps.
fn clear_frame_forces(previous_forces: Query<Entity, With<CommandForce>>, mut commands: Commands) {
    for entity in &previous_forces {
        commands
            .entity(entity)
            .try_remove::<(ConstantForce, ConstantTorque, CommandForce)>();
    }
}

/// Fixed and variable callbacks replace forces only on bodies they target.
fn apply_commands(
    queue: Res<PhysicsCommands>,
    dims: Query<Has<RuntimePhysics2d>, With<RuntimePhysics>>,
    poses: Query<(&Position, &Rotation, &ComputedCenterOfMass)>,
    mut motion: ParamSet<(
        Query<Forces>,
        Query<(&mut LinearVelocity, &mut AngularVelocity)>,
    )>,
    mut commands: Commands,
) {
    let mut forces: HashMap<Entity, (Vec3, Vec3)> = HashMap::new();
    for command in &queue.0 {
        let entity = command.entity();
        if let PhysicsCommand::Strip { entity } = *command {
            // Whatever world the entity was in: removing absent parts is a no-op.
            if let Ok(mut e) = commands.get_entity(entity) {
                e.try_remove::<BodyParts>().try_remove::<ColliderParts>();
            }
            forces.remove(&entity);
            drop_heightfield_child(&mut commands, entity);
            continue;
        }
        if dims.get(entity) != Ok(false) {
            continue;
        }
        match *command {
            PhysicsCommand::AddForce { force, .. } => {
                forces.entry(entity).or_default().0 += force;
            }
            PhysicsCommand::AddTorque { torque, .. } => {
                forces.entry(entity).or_default().1 += torque;
            }
            PhysicsCommand::AddImpulse { impulse, .. } => {
                if let Ok(mut f) = motion.p0().get_mut(entity) {
                    f.apply_linear_impulse(impulse);
                }
            }
            PhysicsCommand::AddAngularImpulse { impulse, .. } => {
                if let Ok(mut f) = motion.p0().get_mut(entity) {
                    f.apply_angular_impulse(impulse);
                }
            }
            PhysicsCommand::SetLinearVelocity { velocity, .. } => {
                // Keep command order: an impulse later in the same queue
                // must add to this velocity.
                if let Ok((mut v, _)) = motion.p1().get_mut(entity) {
                    v.0 = velocity;
                }
            }
            PhysicsCommand::SetAngularVelocity { velocity, .. } => {
                if let Ok((_, mut v)) = motion.p1().get_mut(entity) {
                    v.0 = velocity;
                }
            }
            PhysicsCommand::AddForceAtPoint { force, point, .. } => {
                if let Ok((position, rotation, center)) = poses.get(entity) {
                    let world_center = position.0 + rotation.0 * center.0;
                    let (linear, torque) = forces.entry(entity).or_default();
                    *linear += force;
                    *torque += (point - world_center).cross(force);
                }
            }
            PhysicsCommand::AddImpulseAtPoint { impulse, point, .. } => {
                if let Ok(mut f) = motion.p0().get_mut(entity) {
                    f.apply_linear_impulse_at_point(impulse, point);
                }
            }
            PhysicsCommand::Sleep { .. } => commands.queue(SleepBody(entity)),
            PhysicsCommand::Wake { .. } => commands.queue(WakeBody(entity)),
            PhysicsCommand::Strip { .. } => {}
        }
    }
    for (entity, (force, torque)) in forces {
        commands.entity(entity).try_insert((
            ConstantForce(force),
            ConstantTorque(torque),
            CommandForce,
        ));
    }
}

// ── Queries ──────────────────────────────────────────────────────────────

type QueryParams = (
    SpatialQuery<'static, 'static>,
    Query<'static, 'static, (), With<Sensor>>,
    Query<'static, 'static, &'static Collider>,
    Query<'static, 'static, &'static HeightfieldPart>,
);

/// The spatial-query parameters, built once so a cast needs only `&World`.
/// A mutex because fetching from it takes `&mut`, and casts arrive through
/// `&self`.
#[derive(Resource)]
struct QueryState(Mutex<SystemState<QueryParams>>);

struct Queries<'a, 'w, 's> {
    spatial: &'a SpatialQuery<'w, 's>,
    sensors: &'a Query<'w, 's, (), With<Sensor>>,
    colliders: &'a Query<'w, 's, &'static Collider>,
    /// To report a heightfield's owner, not its carrier.
    parts: &'a Query<'w, 's, &'static HeightfieldPart>,
}

fn with_queries(world: &World, run: impl FnOnce(Queries)) {
    // Missing only when avian's own plugins were not added; every query is
    // then a miss, which is the same answer as an empty scene.
    let Some(state) = world.get_resource::<QueryState>() else {
        return;
    };
    let Ok(mut state) = state.0.lock() else {
        return;
    };
    let Ok((spatial, sensors, colliders, parts)) = state.get(world) else {
        return;
    };
    run(Queries {
        spatial: &spatial,
        sensors: &sensors,
        colliders: &colliders,
        parts: &parts,
    });
}

fn cast(q: Queries, batch: &mut CastBatch) {
    // Shapes are shared between consecutive casts of one shape, which a burst
    // of one emitter's particles nearly always is.
    let mut built: Option<(ResolvedShape, Collider)> = None;
    let CastBatch { casts, hits } = batch;
    for (cast, hit) in casts.iter().zip(hits.iter_mut()) {
        if cast.dim != PhysicsDim::D3 {
            continue;
        }
        let Ok(dir) = Dir3::new(cast.direction) else {
            continue;
        };
        let filter = SpatialQueryFilter::from_mask(cast.collides_with)
            .with_excluded_entities(cast.exclude.iter().copied());
        let solid = |e: Entity| {
            (cast.include_sensors || !q.sensors.contains(e))
                && !q
                    .parts
                    .get(e)
                    .is_ok_and(|part| cast.exclude.contains(&part.0))
        };
        let shape = match &cast.shape {
            CastShape::Ray => {
                if let Some(h) = q.spatial.cast_ray_predicate(
                    cast.origin,
                    dir,
                    cast.max_distance,
                    !cast.ignore_origin_penetration,
                    &filter,
                    &solid,
                ) {
                    *hit = Some(CastHit {
                        distance: h.distance,
                        point: cast.origin + *dir * h.distance,
                        normal: h.normal,
                        entity: owner_of(q.parts, h.entity),
                    });
                }
                continue;
            }
            CastShape::Shape(shape) => {
                if built.as_ref().is_none_or(|(s, _)| s != shape) {
                    built = collider_for(shape).map(|c| (shape.clone(), c));
                }
                match &built {
                    Some((_, c)) => c.clone(),
                    None => continue,
                }
            }
            // The entity's own collider, offset and turn included (see
            // `placed_collider`), so the cast is placed by the entity's pose.
            CastShape::Collider(entity) => match q.colliders.get(*entity) {
                Ok(c) => c.clone(),
                Err(_) => continue,
            },
        };
        let config = ShapeCastConfig {
            max_distance: cast.max_distance,
            ignore_origin_penetration: cast.ignore_origin_penetration,
            ..Default::default()
        };
        if let Some(h) = q.spatial.cast_shape_predicate(
            &shape,
            cast.origin,
            cast.rotation,
            dir,
            &config,
            &filter,
            &solid,
        ) {
            *hit = Some(CastHit {
                distance: h.distance,
                point: h.point1,
                normal: h.normal1,
                entity: owner_of(q.parts, h.entity),
            });
        }
    }
}

fn overlap(q: Queries, batch: &mut OverlapBatch) {
    let OverlapBatch { queries, hits } = batch;
    for (query, found) in queries.iter().zip(hits.iter_mut()) {
        if query.dim != PhysicsDim::D3 {
            continue;
        }
        let Some(shape) = collider_for(&query.shape) else {
            continue;
        };
        let filter = SpatialQueryFilter::from_mask(query.collides_with)
            .with_excluded_entities(query.exclude.iter().copied());
        q.spatial.shape_intersections_callback(
            &shape,
            query.position,
            query.rotation,
            &filter,
            |e| {
                if query.include_sensors || !q.sensors.contains(e) {
                    let e = owner_of(q.parts, e);
                    if !query.exclude.contains(&e) && !found.contains(&e) {
                        found.push(e);
                    }
                }
                true
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renzora_physics_api::physics::{Cast, HeightfieldData, Overlap, PhysicsBackends};

    fn scene_app(editor: bool) -> App {
        let mut app = App::new();
        app.insert_resource(EditorSession(editor))
            .init_resource::<PhysicsSettings>()
            .init_resource::<PhysicsCommands>()
            .add_plugins((
                MinimalPlugins,
                TransformPlugin,
                AssetPlugin::default(),
                bevy::mesh::MeshPlugin,
                OriginsPhysicsPlugin::Scene,
            ))
            .configure_sets(Update, (PhysicsSet::Sync, PhysicsSet::Writeback).chain())
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(20),
            ));
        app.finish();
        app
    }

    #[test]
    fn ordinary_scene_runs_without_an_origins_session_clock() {
        let mut app = scene_app(false);
        app.insert_resource(PhysicsSettings {
            loading: false,
            paused: false,
            gravity: Vec3::NEG_Y * 10.,
            ..default()
        });
        let body = app
            .world_mut()
            .spawn((
                Transform::IDENTITY,
                RuntimePhysics,
                PhysicsBodyData {
                    body_type: PhysicsBodyType::RigidBody,
                    ..default()
                },
                ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 }),
            ))
            .id();
        for _ in 0..5 {
            app.update();
        }
        assert!(app.world().get::<LinearVelocity>(body).unwrap().0.y < 0.);
        app.world_mut().resource_mut::<PhysicsSettings>().paused = true;
        app.update();
        assert!(app.world().resource::<Time<Physics>>().is_paused());
    }

    #[test]
    fn authored_shape_follows_a_reparented_group_and_detaches_as_static() {
        let mut app = scene_app(true);
        app.world_mut().resource_mut::<PhysicsSettings>().gravity = Vec3::ZERO;
        let world = app.world_mut();
        let actor = world
            .spawn((
                RuntimePhysics,
                PhysicsBodyData::default(),
                Transform::from_xyz(8., 0., 0.),
            ))
            .id();
        let group = world.spawn(Transform::IDENTITY).id();
        let shape = world
            .spawn((
                ChildOf(group),
                Transform::from_scale(Vec3::splat(2.)),
                RuntimePhysics,
                CollisionShapeData::sphere(1.),
                ResolvedCollider::new(ResolvedShape::Sphere { radius: 1. }),
            ))
            .id();
        let ray = |app: &App, x| {
            PhysicsBackends::cast_one(
                app.world(),
                Cast::ray(PhysicsDim::D3, Vec3::new(x, 5., 0.), Vec3::NEG_Y, 10.),
            )
        };
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world().get::<RigidBody>(shape),
            Some(&RigidBody::Static)
        );
        assert!((ray(&app, 0.).unwrap().distance - 3.).abs() < 1e-4);
        app.world_mut().entity_mut(group).insert(ChildOf(actor));
        for _ in 0..3 {
            app.update();
        }
        assert!(app.world().get::<RigidBody>(shape).is_none());
        assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, actor);
        assert!(ray(&app, 0.).is_none());
        assert!((ray(&app, 8.).unwrap().distance - 3.).abs() < 1e-4);
        app.world_mut().entity_mut(group).remove::<ChildOf>();
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world().get::<RigidBody>(shape),
            Some(&RigidBody::Static)
        );
        assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, shape);
        assert!(ray(&app, 8.).is_none());
        assert!((ray(&app, 0.).unwrap().distance - 3.).abs() < 1e-4);
    }

    #[test]
    fn adding_and_removing_a_body_on_an_existing_ancestor_rebinds_the_shape() {
        let mut app = scene_app(true);
        let group = app
            .world_mut()
            .spawn((Transform::IDENTITY, RuntimePhysics))
            .id();
        let shape = app
            .world_mut()
            .spawn((
                ChildOf(group),
                Transform::IDENTITY,
                RuntimePhysics,
                CollisionShapeData::sphere(1.),
                ResolvedCollider::new(ResolvedShape::Sphere { radius: 1. }),
            ))
            .id();
        app.update();
        assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, shape);
        app.world_mut()
            .entity_mut(group)
            .insert(PhysicsBodyData::kinematic_body());
        app.update();
        assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, group);
        assert!(app.world().get::<RigidBody>(shape).is_none());
        app.world_mut()
            .entity_mut(group)
            .remove::<PhysicsBodyData>();
        app.update();
        assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, shape);
        assert_eq!(
            app.world().get::<RigidBody>(shape),
            Some(&RigidBody::Static)
        );
        // A shape the 3D backend cannot resolve must not keep the old sphere.
        app.world_mut()
            .entity_mut(shape)
            .insert(ResolvedCollider::new(ResolvedShape::Circle { radius: 1. }));
        app.update();
        assert!(app.world().get::<Collider>(shape).is_none());
    }

    #[test]
    fn editing_a_child_shape_keeps_its_scale_in_physics_queries() {
        let mut app = scene_app(true);
        let parent = app
            .world_mut()
            .spawn((
                Transform::IDENTITY,
                RuntimePhysics,
                PhysicsBodyData::static_body(),
            ))
            .id();
        let child = app
            .world_mut()
            .spawn((
                ChildOf(parent),
                Transform::from_scale(Vec3::splat(2.0)),
                RuntimePhysics,
                ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 }),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .get_mut::<ResolvedCollider>(child)
            .unwrap()
            .friction = 0.9;
        for _ in 0..2 {
            app.update();
        }
        assert!(app.world().get::<ColliderTransform>(child).is_some());
        let ray = Cast::ray(PhysicsDim::D3, Vec3::Y * 5.0, Vec3::NEG_Y, 10.0);
        let hit = PhysicsBackends::cast_one(app.world(), ray).unwrap();
        assert!((hit.distance - 3.0).abs() < 1e-4, "{hit:?}");
    }

    #[test]
    fn renzora_queries_see_authored_and_game_colliders_in_the_same_world() {
        let mut app = scene_app(true);
        let scene = app
            .world_mut()
            .spawn((
                Transform::from_xyz(0., 3., 0.),
                RuntimePhysics,
                PhysicsBodyData {
                    body_type: PhysicsBodyType::StaticBody,
                    ..default()
                },
                ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 }),
            ))
            .id();
        let game = app
            .world_mut()
            .spawn((
                Transform::IDENTITY,
                RigidBody::Static,
                Collider::sphere(1.0),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let mut ray = Cast::ray(PhysicsDim::D3, Vec3::Y * 6.0, Vec3::NEG_Y, 10.0);
        assert_eq!(
            PhysicsBackends::cast_one(app.world(), ray.clone())
                .unwrap()
                .entity,
            scene
        );
        ray.exclude.push(scene);
        assert_eq!(
            PhysicsBackends::cast_one(app.world(), ray).unwrap().entity,
            game
        );
        let mut batch = OverlapBatch {
            queries: vec![Overlap::new(
                PhysicsDim::D3,
                ResolvedShape::Sphere { radius: 1.0 },
                Vec3::Y * 1.5,
            )],
            hits: Vec::new(),
        };
        PhysicsBackends::overlap(app.world(), &mut batch);
        assert_eq!(batch.hits[0].len(), 2);
        assert!(batch.hits[0].contains(&scene));
        assert!(batch.hits[0].contains(&game));
    }

    #[test]
    fn authored_trigger_is_queryable_but_never_a_floor_for_gameplay() {
        use crate::environment::{SceneSensors, actor_solids, player_solids, solids};
        use bevy::ecs::system::RunSystemOnce;

        let mut app = scene_app(true);
        let mut shape = ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 });
        shape.sensor = true;
        let trigger = app
            .world_mut()
            .spawn((
                Transform::from_xyz(0., 3., 0.),
                RuntimePhysics,
                PhysicsBodyData::static_body(),
                shape,
            ))
            .id();
        let floor = app
            .world_mut()
            .spawn((
                Transform::IDENTITY,
                RigidBody::Static,
                Collider::sphere(1.0),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let from = Vec3::Y * 6.;
        let mut ray = Cast::ray(PhysicsDim::D3, from, Vec3::NEG_Y, 10.);
        ray.include_sensors = true;
        assert_eq!(
            PhysicsBackends::cast_one(app.world(), ray).unwrap().entity,
            trigger
        );
        app.world_mut()
            .run_system_once(move |sensors: SceneSensors, spatial: SpatialQuery| {
                for filter in [
                    player_solids(&sensors),
                    actor_solids(&sensors),
                    solids(&sensors),
                ] {
                    let hit = spatial
                        .cast_ray(from, Dir3::NEG_Y, 10., false, &filter)
                        .unwrap();
                    assert_eq!(hit.entity, floor);
                }
            })
            .unwrap();
    }

    #[test]
    fn backend_owns_only_the_3d_world_and_its_runtime_components() {
        let mut app = App::new();
        app.add_physics_backend(Avian3dBackend);
        let backends = app.world().resource::<PhysicsBackends>();
        assert!(backends.is_selected(NAME, PhysicsDim::D3));
        assert!(backends.selected(PhysicsDim::D2).is_none());
        assert!(backends.is_runtime_type(std::any::type_name::<RigidBody>()));
        assert!(!backends.is_runtime_type(std::any::type_name::<PhysicsBodyData>()));
    }

    #[test]
    fn simulate_waits_for_baked_collision_even_when_unpaused_early() {
        let mut app = App::new();
        app.init_resource::<Time<Physics>>()
            .init_resource::<SubstepCount>()
            .insert_resource(PhysicsSettings {
                loading: false,
                paused: false,
                ..default()
            })
            .insert_resource(State::new(crate::GameState::Loading))
            .add_systems(PreUpdate, apply_settings);
        app.world_mut().spawn(crate::renzora::LevelPreview);
        app.update();
        assert!(app.world().resource::<Time<Physics>>().is_paused());
        app.insert_resource(State::new(crate::GameState::StartingSession));
        app.update();
        assert!(app.world().resource::<Time<Physics>>().is_paused());
        let floor = app.world_mut().spawn(crate::assets::WorldCollider).id();
        app.update();
        assert!(!app.world().resource::<Time<Physics>>().is_paused());
        app.world_mut().despawn(floor);
        app.update();
        assert!(app.world().resource::<Time<Physics>>().is_paused());
    }

    #[test]
    fn finishing_a_load_respects_editor_pause_and_simulation_settings() {
        let mut app = App::new();
        app.init_resource::<Gravity>()
            .init_resource::<Time<Physics>>()
            .init_resource::<SubstepCount>()
            .insert_resource(PhysicsSettings {
                loading: true,
                gravity: Vec3::NEG_Y * 5.0,
                substeps: 3,
                ..default()
            })
            .add_systems(PreUpdate, (apply_gravity, apply_settings));
        app.update();
        assert!(app.world().resource::<Time<Physics>>().is_paused());
        assert_eq!(app.world().resource::<Gravity>().0, Vec3::NEG_Y * 5.0);
        assert_eq!(app.world().resource::<SubstepCount>().0, 3);
        {
            let mut settings = app.world_mut().resource_mut::<PhysicsSettings>();
            settings.paused = true;
            settings.loading = false;
        }
        app.update();
        assert!(app.world().resource::<Time<Physics>>().is_paused());
        app.world_mut().resource_mut::<PhysicsSettings>().paused = false;
        app.update();
        assert!(!app.world().resource::<Time<Physics>>().is_paused());
        app.world_mut()
            .resource_mut::<Time<Physics>>()
            .advance_by(std::time::Duration::from_millis(16));
        app.world_mut().resource_mut::<PhysicsSettings>().paused = true;
        app.update();
        assert!(app.world().resource::<Time<Physics>>().delta().is_zero());
    }

    #[test]
    fn command_forces_sum_about_world_center_and_leave_game_forces_alone() {
        let mut app = App::new();
        app.add_systems(Update, apply_commands)
            .add_systems(PostUpdate, clear_frame_forces);
        let entity = app
            .world_mut()
            .spawn((
                RuntimePhysics,
                Position(Vec3::X),
                Rotation(Quat::IDENTITY),
                ComputedCenterOfMass(Vec3::X),
            ))
            .id();
        let untouched = app.world_mut().spawn(ConstantForce(Vec3::Y)).id();
        app.insert_resource(PhysicsCommands(vec![
            PhysicsCommand::AddForceAtPoint {
                entity,
                force: Vec3::Y,
                point: Vec3::X * 4.0,
            },
            PhysicsCommand::AddForce {
                entity,
                force: Vec3::Z,
            },
            PhysicsCommand::AddTorque {
                entity,
                torque: Vec3::X,
            },
        ]));
        app.world_mut().run_schedule(Update);
        assert_eq!(
            app.world().get::<ConstantForce>(entity).unwrap().0,
            Vec3::Y + Vec3::Z
        );
        assert_eq!(
            app.world().get::<ConstantTorque>(entity).unwrap().0,
            Vec3::X + Vec3::Z * 2.
        );
        app.world_mut().run_schedule(PostUpdate);
        assert!(app.world().get::<ConstantForce>(entity).is_none());
        assert!(app.world().get::<ConstantTorque>(entity).is_none());
        assert_eq!(
            app.world().get::<ConstantForce>(untouched).unwrap().0,
            Vec3::Y
        );
    }

    #[test]
    fn scene_data_builds_one_world_and_detaches_without_losing_authored_data() {
        let mut app = App::new();
        app.add_systems(Update, (sync_bodies, sync_colliders, sync_joints).chain());
        let mut shape = ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 });
        shape.friction_combine = Combine::Multiply;
        let body = app
            .world_mut()
            .spawn((
                RuntimePhysics,
                PhysicsBodyData {
                    dominance: 1,
                    max_linear_speed: 7.0,
                    never_sleep: true,
                    ..default()
                },
                shape,
            ))
            .id();
        let other = app.world_mut().spawn_empty().id();
        let joint = app
            .world_mut()
            .spawn(PhysicsJoint::new(body, other, JointKind::Fixed))
            .id();
        let sprite = app
            .world_mut()
            .spawn((RuntimePhysics, RuntimePhysics2d, PhysicsBodyData::default()))
            .id();
        app.update();
        assert!(app.world().get::<RigidBody>(sprite).is_none());
        assert_eq!(app.world().get::<Dominance>(body).unwrap().0, 1);
        assert_eq!(app.world().get::<MaxLinearSpeed>(body).unwrap().0, 7.0);
        assert!(app.world().get::<SleepingDisabled>(body).is_some());
        assert_eq!(
            app.world().get::<Friction>(body).unwrap().combine_rule,
            CoefficientCombine::Multiply
        );
        assert!(app.world().get::<FixedJoint>(joint).is_none());
        app.world_mut()
            .entity_mut(other)
            .insert((RuntimePhysics, PhysicsBodyData::default()));
        app.update();
        assert!(app.world().get::<FixedJoint>(joint).is_some());
        Avian3dBackend.detach(app.world_mut(), PhysicsDim::D3);
        assert!(app.world().get::<FixedJoint>(joint).is_none());
        assert!(app.world().get::<PhysicsJoint>(joint).is_some());
        assert!(app.world().get::<RigidBody>(body).is_none());
        assert!(app.world().get::<Collider>(body).is_none());
        assert!(app.world().get::<PhysicsBodyData>(body).is_some());
        assert!(app.world().get::<ResolvedCollider>(body).is_some());
    }

    /// A slope rising along X only, so a transposed grid (rows and columns
    /// swapped between the engine's layout and avian's) would put the slope
    /// along Z and the rays below would land at the wrong heights.
    #[test]
    fn a_heightfield_rises_the_way_its_grid_does() {
        let n = 9;
        let mut heights = vec![0.0; n * n];
        for z in 0..n {
            for x in 0..n {
                heights[z * n + x] = x as f32;
            }
        }
        let field = HeightfieldData {
            heights,
            columns: n,
            rows: n,
            size: Vec2::new(16.0, 16.0),
        };
        let collider = heightfield_collider(&field).expect("a square grid builds");
        let ground = |x: f32, z: f32| {
            let (toi, _) = collider
                .cast_ray(
                    Vec3::ZERO,
                    Quat::IDENTITY,
                    Vec3::new(x, 100.0, z),
                    Vec3::NEG_Y,
                    1000.0,
                    true,
                )
                .expect("the ray hits the ground");
            100.0 - toi
        };
        // Sample spacing is 2 m and height is the column index, so 4 m along X
        // is height 2 whatever Z is.
        assert!(
            (ground(4.0, 1.0) - 2.0).abs() < 1e-3,
            "{}",
            ground(4.0, 1.0)
        );
        assert!(
            (ground(4.0, 13.0) - 2.0).abs() < 1e-3,
            "{}",
            ground(4.0, 13.0)
        );
        assert!(
            (ground(12.0, 6.0) - 6.0).abs() < 1e-3,
            "{}",
            ground(12.0, 6.0)
        );
    }
}
