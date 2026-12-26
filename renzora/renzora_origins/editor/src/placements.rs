//! Reversible actions use the same history as the gizmo and hierarchy.
//! Pose reset keeps authored components. Restoring a removed source starts
//! from the export; regular Undo is how to recover a whole edited subtree.
mod deleted;

use bevy::prelude::*;
use renzora_editor_api::{AppEditorExt, FieldDef, FieldType, FieldValue, InspectorEntry};
use renzora_origins::SourceMesh;
use renzora_project_api::PlayModeState;

pub(super) fn editing(world: &World) -> bool {
    world.get_resource::<PlayModeState>().is_none_or(|play| {
        play.is_editing()
            && !play.game_launched
            && !play.request_play
            && !play.request_simulate
            && !play.request_stop
            && !play.request_pause
    })
}

pub(super) fn install(app: &mut App) {
    deleted::install(app);
    super::collision::install(app);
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
                    (!editing(world)
                        || original.is_none()
                        || original.as_ref() == world.get::<Transform>(entity))
                    .then_some(FieldValue::Bool(false))
                },
                set_fn: |world, entity, _| {
                    if let Some(pose) = SourceMesh::original_pose(world, entity) {
                        set_pose(world, entity, pose);
                    }
                },
            },
        ]
        .into_iter()
        .chain(super::collision::fields())
        .collect(),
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

pub(super) fn set_pose(world: &mut World, entity: Entity, pose: Transform) {
    if !editing(world) {
        return;
    }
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
