//! Reversible actions use the same history as the gizmo and hierarchy.
//! Pose reset keeps authored components. Restoring a removed source starts
//! from the export; regular Undo is how to recover a whole edited subtree.
use bevy::prelude::*;
use renzora_editor_api::{
    AppEditorExt, EditorSelection, FieldDef, FieldType, FieldValue, InspectorEntry,
};
use renzora_origins::{LevelPreview, SourceMesh};

#[derive(Resource, Default)]
struct Choice(Option<(Entity, SourceMesh)>);

pub(super) fn install(app: &mut App) {
    app.init_resource::<Choice>();
    app.register_inspector(InspectorEntry {
        type_id: "origins.source_mesh",
        display_name: "Map Mesh",
        icon: "cube",
        category: "Origins",
        has_fn: |world, entity| world.get::<SourceMesh>(entity).is_some(),
        add_fn: None,
        remove_fn: None,
        is_enabled_fn: None,
        set_enabled_fn: None,
        fields: vec![
            FieldDef {
                name: "Source",
                field_type: FieldType::ReadOnly,
                get_fn: |world, entity| {
                    Some(FieldValue::ReadOnly(label(
                        *world.get::<SourceMesh>(entity)?,
                    )))
                },
                set_fn: |_, _, _| {},
            },
            FieldDef {
                name: "Reset local pose",
                field_type: FieldType::Button {
                    icon: "arrow-counter-clockwise",
                },
                get_fn: |world, entity| {
                    let original = SourceMesh::original_pose(world, entity);
                    (original.is_none() || original.as_ref() == world.get::<Transform>(entity))
                        .then_some(FieldValue::Bool(false))
                },
                set_fn: |world, entity, _| {
                    if let Some(pose) = SourceMesh::original_pose(world, entity) {
                        set_pose(world, entity, pose);
                    }
                },
            },
        ],
    });
    app.register_inspector(InspectorEntry {
        type_id: "origins.restore_source",
        display_name: "Deleted Meshes",
        icon: "trash",
        category: "Origins",
        has_fn: |world, entity| {
            world.get::<LevelPreview>(entity).is_some()
                && !SourceMesh::deleted(world, entity).is_empty()
        },
        add_fn: None,
        remove_fn: None,
        is_enabled_fn: None,
        set_enabled_fn: None,
        fields: vec![
            FieldDef {
                name: "Deleted",
                field_type: FieldType::ReadOnly,
                get_fn: |world, entity| {
                    Some(FieldValue::ReadOnly(
                        SourceMesh::deleted(world, entity).len().to_string(),
                    ))
                },
                set_fn: |_, _, _| {},
            },
            FieldDef {
                name: "Source",
                field_type: FieldType::DynamicEnum {
                    options: |world, entity| {
                        SourceMesh::deleted(world, entity)
                            .iter()
                            .rev()
                            .map(|&key| {
                                let name = key
                                    .source_name(world, entity)
                                    .unwrap_or("Missing from export");
                                format!("{} · {name}", label(key))
                            })
                            .collect()
                    },
                },
                get_fn: |world, entity| {
                    let (index, _) = selected(world, entity)?;
                    Some(FieldValue::Float(index as f32))
                },
                set_fn: |world, entity, value| {
                    if let FieldValue::Float(index) = value
                        && let Some(&key) = SourceMesh::deleted(world, entity)
                            .iter()
                            .rev()
                            .nth(index as usize)
                    {
                        world.resource_mut::<Choice>().0 = Some((entity, key));
                    }
                },
            },
            FieldDef {
                name: "Restore from export",
                field_type: FieldType::Button {
                    icon: "arrow-counter-clockwise",
                },
                get_fn: |world, entity| {
                    selected(world, entity)
                        .and_then(|(_, key)| key.source_name(world, entity))
                        .is_none()
                        .then_some(FieldValue::Bool(false))
                },
                set_fn: |world, level, _| {
                    if let Some((_, key)) = selected(world, level)
                        && let Some(entity) = key.restore(world, level)
                    {
                        renzora_undo::record_spawned(world, &[entity], "Restore deleted map mesh");
                        world.resource_mut::<Choice>().0 = None;
                        world.resource::<EditorSelection>().set(Some(entity));
                    }
                },
            },
        ],
    });
}

fn label(key: SourceMesh) -> String {
    match key {
        SourceMesh::Model(index) => format!("Static prop {index}"),
        SourceMesh::Surface(index) => format!("World surface {index}"),
        SourceMesh::ModelCopy(index) => format!("Prop {index} copy"),
        SourceMesh::SurfaceCopy(index) => format!("Surface {index} copy"),
    }
}

fn selected(world: &World, level: Entity) -> Option<(usize, SourceMesh)> {
    let deleted = SourceMesh::deleted(world, level);
    if let Some((owner, key)) = world.resource::<Choice>().0
        && owner == level
        && let Some(index) = deleted.iter().rev().position(|&item| item == key)
    {
        return Some((index, key));
    }
    Some((0, *deleted.last()?))
}

pub(super) fn set_pose(world: &mut World, entity: Entity, pose: Transform) {
    let Some(&before) = world.get::<Transform>(entity) else {
        return;
    };
    if before != pose {
        world.entity_mut(entity).insert(pose);
        renzora_undo::record_component_change(
            world,
            entity,
            Some(before),
            "Reset local pose",
            None,
        );
    }
}
