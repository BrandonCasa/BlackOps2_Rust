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

use avian3d::prelude::*;
use bevy::prelude::*;
use renzora_physics_api::physics::{
    AppPhysicsBackendExt, BodyAsleep, BodyVelocity, Caps, CastBatch, Contact, OverlapBatch,
    PhysicsBackend, PhysicsBodyData, PhysicsBodyType, PhysicsContacts, PhysicsDim, PhysicsJoint,
    PhysicsSet, PhysicsSettings, ResolvedCollider, RuntimePhysics, RuntimePhysics2d,
    physics_backend_selected,
};
use renzora_project_api::EditorSession;

mod colliders;
mod commands;
mod joints;
mod meshes;
mod queries;
#[cfg(test)]
mod tests;

pub(crate) use colliders::HeightfieldChild;
use colliders::HeightfieldPart;
use colliders::{ColliderParts, drop_heightfield_child, owner_of, sync_colliders};
use commands::{CommandForce, apply_commands, clear_frame_forces};
use joints::{JointParts, sync_joints};

/// Only a fallback static body may be replaced when its collider is moved
/// under an authored body. Explicit bodies must retain their own settings.
#[derive(Component)]
struct ImplicitStatic;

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
        queries::cast(world, batch);
    }

    fn overlap(&self, world: &World, batch: &mut OverlapBatch) {
        queries::overlap(world, batch);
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
            .query_filtered::<Entity, Scene3d>()
            .iter(world)
            .collect();
        for entity in entities {
            strip(world.entity_mut(entity));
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
        app.init_resource::<queries::QueryState>();
        app.add_systems(
            Update,
            (
                remove_dropped_parts,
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

/// Remove the body independently when its collider stays in the scene.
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

/// All three removal paths (backend switch, unbinding, and terrain streaming)
/// must also remove the generated heightfield collider.
fn strip(mut e: EntityWorldMut) {
    e.remove::<(BodyParts, ColliderParts)>();
    drop_heightfield_child(e);
}

fn remove_dropped_parts(
    mut commands: Commands,
    mut removed_runtime: RemovedComponents<RuntimePhysics>,
    mut removed_bodies: RemovedComponents<PhysicsBodyData>,
    mut removed_shapes: RemovedComponents<ResolvedCollider>,
    wired: Query<(), Scene3d>,
    bodies: Query<(), With<PhysicsBodyData>>,
    shapes: Query<(), With<ResolvedCollider>>,
) {
    for entity in removed_runtime.read() {
        if !wired.contains(entity)
            && let Ok(mut e) = commands.get_entity(entity)
        {
            e.queue_silenced(strip);
        }
    }
    for entity in removed_bodies.read() {
        if wired.contains(entity) && !bodies.contains(entity) {
            commands.entity(entity).try_remove::<BodyParts>();
        }
    }
    for entity in removed_shapes.read() {
        if !shapes.contains(entity)
            && let Ok(mut e) = commands.get_entity(entity)
        {
            e.try_remove::<ColliderParts>()
                .queue_silenced(drop_heightfield_child);
        }
    }
}

type Scene3d = (With<RuntimePhysics>, Without<RuntimePhysics2d>);

fn sync_bodies(
    mut commands: Commands,
    bodies: Query<
        (Entity, &PhysicsBodyData),
        (
            Scene3d,
            // A streamed chunk keeps its authored data while stripped. Restore its
            // body only when the collider returns.
            Or<(
                Added<RuntimePhysics>,
                Changed<PhysicsBodyData>,
                (Without<RigidBody>, Changed<ResolvedCollider>),
            )>,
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
            Scene3d,
            Without<PhysicsBodyData>,
            With<ResolvedCollider>,
            Or<(
                Added<RuntimePhysics>,
                Changed<ResolvedCollider>,
                With<Collider>,
                With<HeightfieldChild>,
            )>,
        ),
    >,
    attached: Query<Option<&ColliderOf>, With<Collider>>,
    all_bodies: Query<(), (Scene3d, With<PhysicsBodyData>)>,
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
        (
            Entity,
            &mut PhysicsContacts,
            Option<&GlobalTransform>,
            Option<&RigidBodyColliders>,
            Option<&HeightfieldChild>,
        ),
        Without<RuntimePhysics2d>,
    >,
    collisions: Collisions,
    parts: Query<&HeightfieldPart>,
    mut current: Local<Vec<(Contact, f32)>>,
) {
    for (entity, mut contacts, transform, attached, field) in &mut q {
        // Avian indexes contacts by collider. Renzora reads them on the body,
        // including shapes attached through an intermediate scene group.
        let single = field.map_or(entity, |c| c.0);
        let shapes = attached.map_or(std::slice::from_ref(&single), |list| &list[..]);
        current.clear();
        for &collider in shapes {
            current.extend(collisions.collisions_with(collider).map(|pair| {
                let first = pair.collider1 == collider;
                let other = if first {
                    pair.collider2
                } else {
                    pair.collider1
                };
                let deepest = pair
                    .manifolds
                    .iter()
                    .flat_map(|m| m.points.iter().map(move |p| (m.normal, p)))
                    .max_by(|a, b| a.1.penetration.total_cmp(&b.1.penetration));
                // Turn Avian's collider1-to-collider2 normal toward this body.
                // Sensor overlaps have no manifold.
                let (point, normal, depth) = match deepest {
                    Some((n, p)) => (p.point, if first { -n } else { n }, p.penetration),
                    None => (
                        transform.map_or(Vec3::ZERO, GlobalTransform::translation),
                        Vec3::ZERO,
                        f32::NEG_INFINITY,
                    ),
                };
                (
                    Contact {
                        entity: owner_of(&parts, other),
                        point,
                        normal,
                        impulse: pair.total_normal_impulse_magnitude(),
                    },
                    depth,
                )
            }));
        }
        // Several child shapes can touch the same collider. Keep the deepest
        // point and sum their loads for a single enter/exit and impact.
        if shapes.len() > 1 && current.len() > 1 {
            current.sort_unstable_by(|(a, da), (b, db)| {
                a.entity.cmp(&b.entity).then_with(|| db.total_cmp(da))
            });
            current.dedup_by(|(next, _), (kept, _)| {
                if next.entity != kept.entity {
                    return false;
                }
                kept.impulse += next.impulse;
                true
            });
        }
        let updated = current.iter().map(|(contact, _)| *contact);
        if contacts.0.iter().copied().ne(updated.clone()) {
            contacts.0.clear();
            contacts.0.extend(updated);
        }
    }
}
