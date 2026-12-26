//! Map proxies have picking geometry before they have a Mesh3d. Let the
//! normal Collision Shape inspector take over as soon as a shape exists.
mod overlay;
pub(super) use overlay::install;

use bevy::{picking::mesh_picking::ray_cast::SimplifiedMesh, prelude::*};
use renzora_editor_api::{FieldDef, FieldType, FieldValue};
use renzora_origins::SourceMesh;
use renzora_physics_api::physics::{
    CollisionShapeData, CollisionShapeType, HeightfieldSource, Physics2d, PhysicsBodyData,
    PhysicsBodyType, ResolvedCollider, RuntimePhysics2d,
};

pub(super) fn fields() -> Vec<FieldDef> {
    vec![
        FieldDef {
            name: "Baked collision",
            field_type: FieldType::ReadOnly,
            get_fn: |world, entity| {
                (!is_copy(world.get::<SourceMesh>(entity)?))
                    .then(|| FieldValue::ReadOnly("Stays at source".into()))
            },
            set_fn: |_, _, _| {},
        },
        FieldDef {
            name: "Collider",
            field_type: FieldType::ReadOnly,
            get_fn: |world, entity| {
                let Some(shape) = world.get::<CollisionShapeData>(entity) else {
                    return Some(FieldValue::ReadOnly("No authored collision".into()));
                };
                let sensor = if shape.is_sensor { " sensor" } else { "" };
                let state = if world.get::<ResolvedCollider>(entity).is_some() {
                    "Resolved"
                } else {
                    "Pending"
                };
                Some(FieldValue::ReadOnly(format!(
                    "{:?}{sensor} · {state}",
                    shape.shape_type
                )))
            },
            set_fn: |_, _, _| {},
        },
        FieldDef {
            name: "Collision tip",
            field_type: FieldType::ReadOnly,
            get_fn: |world, entity| Some(FieldValue::ReadOnly(tip(world, entity)?.into())),
            set_fn: |_, _, _| {},
        },
        overlay::button::<true>(),
        overlay::button::<false>(),
        overlay::legend(),
        overlay::nearby(),
        FieldDef {
            name: "Add mesh collider",
            field_type: FieldType::Button {
                icon: "bounding-box",
            },
            get_fn: |world, entity| (!can_add(world, entity)).then_some(FieldValue::Bool(false)),
            set_fn: |world, entity, _| {
                // Button clicks are queued. Recheck after any intervening edit.
                if !can_add(world, entity) {
                    return;
                }
                // A shape without a body already behaves as static. A child
                // shape belongs to its ancestor's body, including after redo.
                world.entity_mut(entity).insert(CollisionShapeData::mesh());
                renzora_undo::record_component_change::<CollisionShapeData>(
                    world,
                    entity,
                    None,
                    "Add mesh collider",
                    None,
                );
            },
        },
    ]
}

fn is_copy(key: &SourceMesh) -> bool {
    matches!(key, SourceMesh::ModelCopy(_) | SourceMesh::SurfaceCopy(_))
}

fn tip(world: &World, entity: Entity) -> Option<&'static str> {
    let shape = world.get::<CollisionShapeData>(entity)?;
    if shape.shape_type == CollisionShapeType::Mesh {
        // A shape can acquire a body after creation, including by reparenting.
        let mut cursor = Some(entity);
        while let Some(current) = cursor {
            if let Some(body) = world.get::<PhysicsBodyData>(current) {
                if body.body_type == PhysicsBodyType::RigidBody {
                    return Some("Use a primitive for dynamic bodies");
                }
                break;
            }
            cursor = world.get::<ChildOf>(current).map(ChildOf::parent);
        }
    }
    if world
        .get::<InheritedVisibility>(entity)
        .is_some_and(|v| !v.get())
    {
        return Some("Hiding keeps the collider active");
    }
    if !shape.is_sensor
        && !is_copy(world.get::<SourceMesh>(entity)?)
        && GlobalTransform::from(SourceMesh::original_pose(world, entity)?)
            == *world.get::<GlobalTransform>(entity)?
    {
        return Some("May overlap baked collision");
    }
    None
}

fn can_add(world: &World, entity: Entity) -> bool {
    if !super::placements::editing(world) {
        return false;
    }
    let Some(key) = world.get::<SourceMesh>(entity) else {
        return false;
    };
    if world.get::<CollisionShapeData>(entity).is_some()
        || world.get::<ResolvedCollider>(entity).is_some()
        || world.get::<HeightfieldSource>(entity).is_some()
        || world.get::<Mesh3d>(entity).is_some()
    {
        return false;
    }
    // Model and BSP picking meshes are indexed triangle lists. Wait for
    // rebinding after a reload or undo, and skip empty exports.
    let Some(mesh) = world.get::<SimplifiedMesh>(entity) else {
        return false;
    };
    if !world
        .get_resource::<Assets<Mesh>>()
        .and_then(|assets| assets.get(&mesh.0))
        .and_then(Mesh::indices)
        .is_some_and(|indices| indices.len() >= 3)
    {
        return false;
    }
    // Match alpha8's ancestor-based 2D routing and account for edits to a
    // whole folder, even if transform propagation has not run yet.
    let mut cursor = Some(entity);
    let mut pose = GlobalTransform::IDENTITY;
    while let Some(current) = cursor {
        if world.get::<Physics2d>(current).is_some()
            || world.get::<RuntimePhysics2d>(current).is_some()
            || world.get::<Sprite>(current).is_some()
            || world.get::<renzora_scene_api::Node2d>(current).is_some()
            || world
                .get::<PhysicsBodyData>(current)
                .is_some_and(|body| body.body_type != PhysicsBodyType::StaticBody)
        {
            return false;
        }
        if let Some(transform) = world.get::<Transform>(current) {
            pose = GlobalTransform::from(*transform) * pose;
        }
        cursor = world.get::<ChildOf>(current).map(ChildOf::parent);
    }
    is_copy(key)
        || SourceMesh::original_pose(world, entity)
            .is_some_and(|original| pose != GlobalTransform::from(original))
}

#[cfg(test)]
mod tests {
    use super::*;
    use renzora_shell_api::undo::{UndoStacks, redo_once, undo_once};

    fn proxy(world: &mut World) -> Entity {
        world.init_resource::<UndoStacks>();
        world.init_resource::<Assets<Mesh>>();
        let mesh = world.resource_mut::<Assets<Mesh>>().add(Cuboid::default());
        world
            .spawn((
                SourceMesh::ModelCopy(7),
                Transform::IDENTITY,
                SimplifiedMesh(mesh),
            ))
            .id()
    }

    #[test]
    fn copy_gets_one_undoable_shape_and_no_extra_body() {
        let mut world = World::new();
        let entity = proxy(&mut world);
        let fields = fields();
        let [baked, status, .., add] = fields.as_slice() else {
            unreachable!()
        };
        assert!((baked.get_fn)(&world, entity).is_none());
        assert_eq!(
            (status.get_fn)(&world, entity),
            Some(FieldValue::ReadOnly("No authored collision".into()))
        );
        assert!((add.get_fn)(&world, entity).is_none());
        (add.set_fn)(&mut world, entity, FieldValue::Bool(true));
        (add.set_fn)(&mut world, entity, FieldValue::Bool(true));
        assert_eq!(
            world.get::<CollisionShapeData>(entity),
            Some(&CollisionShapeData::mesh())
        );
        assert!(world.get::<PhysicsBodyData>(entity).is_none());
        assert!(!can_add(&world, entity));
        assert!(undo_once(&mut world));
        assert!(world.get::<CollisionShapeData>(entity).is_none());
        assert!(redo_once(&mut world));
        assert_eq!(
            world.get::<CollisionShapeData>(entity),
            Some(&CollisionShapeData::mesh())
        );
    }

    #[test]
    fn inspector_flags_hidden_colliders_and_meshes_reparented_to_dynamic_bodies() {
        let mut world = World::new();
        let entity = proxy(&mut world);
        world
            .entity_mut(entity)
            .insert((CollisionShapeData::mesh(), InheritedVisibility::HIDDEN));
        assert_eq!(
            tip(&world, entity),
            Some("Hiding keeps the collider active")
        );
        world
            .entity_mut(entity)
            .insert(InheritedVisibility::VISIBLE);
        let actor = world.spawn(PhysicsBodyData::default()).id();
        world.entity_mut(entity).insert(ChildOf(actor));
        assert_eq!(
            tip(&world, entity),
            Some("Use a primitive for dynamic bodies")
        );
        world
            .entity_mut(actor)
            .insert(PhysicsBodyData::static_body());
        assert_eq!(tip(&world, entity), None);
    }

    #[test]
    fn queued_mesh_edits_do_not_run_during_play_or_simulation() {
        use renzora_project_api::{PlayModeState, PlayState};

        let mut world = World::new();
        let entity = proxy(&mut world);
        let add = fields().pop().unwrap();
        for play in [
            PlayModeState {
                game_launched: true,
                ..default()
            },
            PlayModeState {
                request_play: true,
                ..default()
            },
            PlayModeState {
                request_simulate: true,
                ..default()
            },
            PlayModeState {
                state: PlayState::Simulating,
                ..default()
            },
            PlayModeState {
                state: PlayState::Paused,
                ..default()
            },
        ] {
            world.insert_resource(play);
            (add.set_fn)(&mut world, entity, FieldValue::Bool(true));
            crate::placements::set_pose(&mut world, entity, Transform::from_xyz(2., 3., 4.));
            assert!(world.get::<CollisionShapeData>(entity).is_none());
            assert_eq!(world.get::<Transform>(entity), Some(&Transform::IDENTITY));
            assert!(!world.resource::<UndoStacks>().scene_edited);
        }
    }

    #[test]
    fn queued_action_respects_existing_shapes_and_parent_bodies() {
        let mut world = World::new();
        let entity = proxy(&mut world);
        let parent = world.spawn(PhysicsBodyData::default()).id();
        world.entity_mut(entity).insert(ChildOf(parent));
        let add = fields().pop().unwrap();
        (add.set_fn)(&mut world, entity, FieldValue::Bool(true));
        assert!(world.get::<CollisionShapeData>(entity).is_none());
        world
            .entity_mut(parent)
            .insert(PhysicsBodyData::static_body());
        assert!(can_add(&world, entity));
        world
            .entity_mut(entity)
            .insert(CollisionShapeData::default());
        (add.set_fn)(&mut world, entity, FieldValue::Bool(true));
        assert_eq!(
            world.get::<CollisionShapeData>(entity),
            Some(&CollisionShapeData::default())
        );
    }
}
