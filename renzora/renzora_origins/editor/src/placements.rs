//! Reversible actions use the same history as the gizmo and hierarchy.
//! Pose reset keeps authored components. Restoring a removed source starts
//! from the export; regular Undo is how to recover a whole edited subtree.
mod deleted;

use crate::{
    editing_scene, history,
    inspector::{read_only, section},
};
use bevy::prelude::*;
use renzora_editor_api::{AppEditorExt, FieldDef, FieldType, FieldValue};
use renzora_origins::SourceMesh;

pub(super) fn install(app: &mut App) {
    deleted::install(app);
    super::collision::install(app);
    let mut fields = vec![
        read_only("Source", |world, entity| {
            Some(FieldValue::ReadOnly(label(
                *world.get::<SourceMesh>(entity)?,
            )))
        }),
        FieldDef {
            name: "Reset local pose",
            field_type: FieldType::Button {
                icon: "arrow-counter-clockwise",
            },
            get_fn: |world, entity| {
                let original = SourceMesh::original_pose(world, entity);
                (!editing_scene(world)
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
    ];
    fields.extend(super::collision::fields());
    app.register_inspector(section(
        "origins.source_mesh",
        "Map Mesh",
        "cube",
        |world, entity| world.get::<SourceMesh>(entity).is_some(),
        fields,
    ));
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
    if !editing_scene(world) || world.get::<SourceMesh>(entity).is_none() {
        return;
    }
    let Some(&before) = world.get::<Transform>(entity) else {
        return;
    };
    if before != pose {
        world.entity_mut(entity).insert(pose);
        history::record(world, entity, Some(before), "Reset local pose");
    }
}
