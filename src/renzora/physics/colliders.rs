//! Build the collider used for both Avian simulation and Renzora queries.
use super::Scene3d;
use crate::environment::SceneSensor;
use avian3d::{
    parry::{shape::SharedShape, utils::Array2},
    prelude::*,
};
use bevy::prelude::*;
use renzora_physics_api::physics::{
    CoefficientCombine as Combine, HeightfieldData, ResolvedCollider, ResolvedShape, RuntimePhysics,
};

pub(super) type ColliderParts = (
    Collider,
    ColliderTransform,
    Friction,
    Restitution,
    Sensor,
    SceneSensor,
    CollisionLayers,
    ColliderDensity,
);

/// Terrain starts at the chunk's corner. Parry centers a heightfield and only
/// generates reliable compound contacts for convex parts, so put it on a child.
#[derive(Component)]
pub(super) struct HeightfieldPart(Entity);

#[derive(Component)]
pub(crate) struct HeightfieldChild(pub(crate) Entity);

pub(super) fn drop_heightfield_child(mut chunk: EntityWorldMut) {
    if let Some(child) = chunk.take::<HeightfieldChild>() {
        chunk.world_scope(|world| {
            let _ = world.try_despawn(child.0);
        });
    }
}

pub(super) fn owner_of(parts: &Query<&HeightfieldPart>, entity: Entity) -> Entity {
    parts.get(entity).map_or(entity, |part| part.0)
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

fn heightfield(field: &HeightfieldData) -> Option<(Collider, Vec3)> {
    if field.columns < 2
        || field.rows < 2
        || field.columns.checked_mul(field.rows) != Some(field.heights.len())
        || !field.size.is_finite()
        || field.size.min_element() <= 0.
        || !field.heights.iter().all(|h| h.is_finite())
    {
        return None;
    }
    // Renzora stores rows contiguously. Parry stores columns contiguously.
    let heights = Array2::from_fn(field.rows, field.columns, |z, x| {
        field.heights[z * field.columns + x]
    });
    let scale = Vec3::new(field.size.x, 1., field.size.y);
    let center = Vec3::new(field.size.x, 0., field.size.y) * 0.5;
    Some((SharedShape::heightfield(heights, scale).into(), center))
}

/// Avian recalculates ColliderTransform each step, so bake local offsets
/// into the shape on a body. For heightfields only, return the child's pose.
fn placed_collider(
    shape: &ResolvedShape,
    offset: Vec3,
    rotation: Quat,
) -> Option<(Collider, Option<Transform>)> {
    if !offset.is_finite() || !rotation.is_normalized() {
        return None;
    }
    let moved = offset != Vec3::ZERO || rotation != Quat::IDENTITY;
    // Renzora forwards editable dimensions verbatim. Parry asserts on a
    // negative cylinder and would build invalid bounds for non-finite sizes.
    let positive = |x: f32| x.is_finite() && x > 0.;
    let collider = match shape {
        ResolvedShape::Cuboid { half_extents } => {
            let size = *half_extents * 2.;
            if !size.is_finite() || size.min_element() <= 0. {
                return None;
            }
            Collider::cuboid(size.x, size.y, size.z)
        }
        ResolvedShape::Sphere { radius } if positive(*radius) => Collider::sphere(*radius),
        ResolvedShape::Capsule {
            radius,
            half_height,
        } if positive(*radius) && *half_height >= 0. && (half_height * 2.).is_finite() => {
            Collider::capsule(*radius, half_height * 2.)
        }
        ResolvedShape::Cylinder {
            radius,
            half_height,
        } if positive(*radius) && positive(half_height * 2.) => {
            Collider::cylinder(*radius, half_height * 2.)
        }
        ResolvedShape::TriMesh(mesh) => {
            // Renzora forwards the mesh's indices as-is. Parry indexes the
            // vertices while building the BVH and forbids nested composites.
            if mesh
                .indices
                .iter()
                .flatten()
                .any(|&i| i as usize >= mesh.vertices.len())
            {
                return None;
            }
            let mut vertices = mesh.vertices.clone();
            if moved {
                for point in &mut vertices {
                    *point = rotation * *point + offset;
                }
            }
            if !vertices.iter().all(|v| v.is_finite()) {
                return None;
            }
            return Collider::try_trimesh(vertices, mesh.indices.clone())
                .ok()
                .map(|c| (c, None));
        }
        ResolvedShape::Heightfield(field) => {
            let (shape, center) = heightfield(field)?;
            let pose =
                Transform::from_translation(offset + rotation * center).with_rotation(rotation);
            return pose.translation.is_finite().then_some((shape, Some(pose)));
        }
        _ => return None, // Invalid dimensions or a 2D shape.
    };
    let collider = if moved {
        Collider::compound(vec![(offset, rotation, collider)])
    } else {
        collider
    };
    Some((collider, None))
}

pub(super) fn collider_for(shape: &ResolvedShape) -> Option<Collider> {
    let (shape, child) = placed_collider(shape, Vec3::ZERO, Quat::IDENTITY)?;
    Some(match child {
        Some(pose) => Collider::compound(vec![(pose.translation, pose.rotation, shape)]),
        None => shape,
    })
}

pub(super) fn sync_colliders(
    mut commands: Commands,
    colliders: Query<
        (Entity, &ResolvedCollider, Option<&HeightfieldChild>),
        (
            Scene3d,
            Or<(Added<RuntimePhysics>, Changed<ResolvedCollider>)>,
        ),
    >,
) {
    for (entity, resolved, child) in &colliders {
        let Some((collider, pose)) =
            placed_collider(&resolved.shape, resolved.offset, resolved.rotation)
        else {
            // Invalid replacements must not leave stale collision behind.
            warn!("Invalid 3D collider for {entity}");
            commands
                .entity(entity)
                .try_remove::<ColliderParts>()
                .queue_silenced(drop_heightfield_child);
            continue;
        };
        let target = if let Some(pose) = pose {
            commands.entity(entity).try_remove::<ColliderParts>();
            if let Some(child) = child
                && let Ok(mut child) = commands.get_entity(child.0)
            {
                child.try_insert(pose);
                child.id()
            } else {
                let id = commands
                    .spawn((
                        pose,
                        HeightfieldPart(entity),
                        renzora_scene_api::HideInHierarchy,
                        ChildOf(entity),
                    ))
                    .id();
                commands.entity(entity).try_insert(HeightfieldChild(id));
                id
            }
        } else {
            if child.is_some() {
                commands
                    .entity(entity)
                    .queue_silenced(drop_heightfield_child);
            }
            entity
        };
        // Leave Avian's existing ColliderTransform intact on shape edits.
        let mut e = commands.entity(target);
        e.try_insert((
            collider,
            Friction::new(resolved.friction).with_combine_rule(combine(resolved.friction_combine)),
            Restitution::new(resolved.restitution)
                .with_combine_rule(combine(resolved.restitution_combine)),
            ColliderDensity(resolved.density),
            CollisionLayers::from_bits(resolved.layers.memberships, resolved.layers.filters),
        ));
        if resolved.sensor {
            e.try_insert(SceneSensor);
        } else {
            e.try_remove::<(SceneSensor, Sensor)>();
        }
    }
}
