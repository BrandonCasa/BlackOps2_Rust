//! Extend Gizmos > Physics > Simulated shapes for the selected map mesh.
//! Alpha8 already draws all resolved authored shapes, including trimeshes.
use bevy::{camera::visibility::RenderLayers, prelude::*, transform::TransformSystems};
use renzora_editor_api::{EditorSelection, FieldDef, FieldType, FieldValue};
use renzora_origins::{SourceMesh, preview::collision::BakedCollision};
use renzora_viewport_api::PhysicsDebugView;

#[derive(Default, Reflect, GizmoConfigGroup)]
#[reflect(Default)]
struct BakeGuide;

#[derive(Resource, Default, PartialEq)]
struct Nearby(Option<(Entity, usize, bool)>);

pub(crate) fn install(app: &mut App) {
    if app.world().contains_resource::<GizmoConfigStore>() {
        app.init_resource::<Nearby>()
            .insert_gizmo_config(
                BakeGuide,
                GizmoConfig {
                    depth_bias: -1.0,
                    render_layers: RenderLayers::layer(1),
                    ..default()
                },
            )
            .add_systems(PostUpdate, draw.after(TransformSystems::Propagate));
    }
}

fn draw(
    mut lines: Gizmos<BakeGuide>,
    debug: Option<Res<PhysicsDebugView>>,
    selected: Option<Res<EditorSelection>>,
    mut bake: BakedCollision,
    mut status: ResMut<Nearby>,
) {
    let selected = selected
        .filter(|_| debug.is_some_and(|v| v.simulated_shapes))
        .and_then(|s| s.get());
    let Some((entity, comparison)) = selected.zip(bake.compare(selected)) else {
        status.set_if_neq(Nearby::default());
        return;
    };
    let blue = Color::srgb(0.28, 0.65, 1.);
    let amber = Color::srgb(1., 0.64, 0.12);
    lines.cube(comparison.export_box, blue);
    let source = comparison.export_box.translation;
    if source != comparison.current_center {
        lines.line(source, comparison.current_center, blue);
    }
    for &[a, b, c] in &comparison.triangles {
        lines.linestrip([a, b, c, a], amber);
    }
    status.set_if_neq(Nearby(Some((
        entity,
        comparison.triangles.len(),
        comparison.limited,
    ))));
}

fn active(world: &World, entity: Entity) -> Option<bool> {
    if world.get_resource::<EditorSelection>()?.get() != Some(entity)
        || world.get::<SourceMesh>(entity).is_none()
    {
        return None;
    }
    Some(world.get_resource::<PhysicsDebugView>()?.simulated_shapes)
}

// A button writes directly to the native session-only switch. A regular
// boolean field would also put a viewport preference into scene history.
pub(super) fn button<const ON: bool>() -> FieldDef {
    FieldDef {
        name: if ON {
            "Show simulated shapes"
        } else {
            "Hide simulated shapes"
        },
        field_type: FieldType::Button {
            icon: if ON { "eye" } else { "eye-slash" },
        },
        get_fn: |w, e| {
            Some(FieldValue::Bool(
                active(w, e) == Some(!ON) && SourceMesh::original_pose(w, e).is_some(),
            ))
        },
        set_fn: |w, e, _| {
            if active(w, e) == Some(!ON) {
                w.resource_mut::<PhysicsDebugView>().simulated_shapes = ON;
            }
        },
    }
}

pub(super) fn legend() -> FieldDef {
    FieldDef {
        name: "Shape colors",
        field_type: FieldType::ReadOnly,
        get_fn: |w, e| {
            active(w, e)?.then(|| FieldValue::ReadOnly("Blue export · White simulated".into()))
        },
        set_fn: |_, _, _| {},
    }
}

pub(super) fn nearby() -> FieldDef {
    FieldDef {
        name: "Amber bake",
        field_type: FieldType::ReadOnly,
        get_fn: |w, e| {
            active(w, e)?.then(|| {
                let text = match w
                    .get_resource::<Nearby>()
                    .and_then(|s| s.0)
                    .filter(|v| v.0 == e)
                {
                    Some((_, _, true)) => "Nearby triangles (limited)".to_owned(),
                    Some((_, 1, false)) => "1 nearby triangle".to_owned(),
                    Some((_, count, false)) => format!("{count} nearby triangles"),
                    None => "Waiting for map".to_owned(),
                };
                FieldValue::ReadOnly(text)
            })
        },
        set_fn: |_, _, _| {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renzora_shell_api::undo::UndoStacks;

    #[test]
    fn toggles_only_native_shape_view_and_ignores_stale_selection() {
        let mut world = World::new();
        world.init_resource::<EditorSelection>();
        world.init_resource::<UndoStacks>();
        world.insert_resource(PhysicsDebugView {
            contacts: true,
            ..default()
        });
        let entity = world.spawn(SourceMesh::ModelCopy(7)).id();
        world.resource::<EditorSelection>().set(Some(entity));
        (button::<true>().set_fn)(&mut world, entity, FieldValue::Bool(true));
        assert!(world.resource::<PhysicsDebugView>().simulated_shapes);
        world.resource::<EditorSelection>().clear();
        (button::<false>().set_fn)(&mut world, entity, FieldValue::Bool(true));
        assert!(world.resource::<PhysicsDebugView>().simulated_shapes);
        assert!(world.resource::<PhysicsDebugView>().contacts);
        assert!(!world.resource::<UndoStacks>().scene_edited);
    }
}
