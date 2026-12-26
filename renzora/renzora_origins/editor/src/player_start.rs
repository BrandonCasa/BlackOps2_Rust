//! The game reads world-space feet and yaw. Renzora's Transform editor
//! operates in local space, so report the result next to those controls.
use crate::{
    editing_scene, history,
    inspector::{read_only, section},
};
use bevy::prelude::*;
use renzora_editor_api::{AppEditorExt, EditorSelection, FieldDef, FieldType, FieldValue};
use renzora_origins::{
    PlayerStart,
    assets::GameDefinition,
    navigation::authoring::{MapCollision, PlayerStartWatch},
    spawn::{heading as yaw, validate},
};

pub(super) fn install(app: &mut App) {
    app.init_resource::<StartCheck>().add_systems(
        PostUpdate,
        check_selected.after(TransformSystems::Propagate),
    );
    app.register_inspector(section(
        "origins.player_start",
        "Player Start",
        "flag",
        |w, e| w.get::<PlayerStart>(e).is_some(),
        vec![
            read_only("Feet (world)", |w, e| {
                let p = w.get::<GlobalTransform>(e)?.translation();
                Some(FieldValue::ReadOnly(format!(
                    "{:.2}, {:.2}, {:.2}",
                    p.x, p.y, p.z
                )))
            }),
            read_only("Heading", |w, e| {
                let text = match yaw(w.get::<GlobalTransform>(e)?) {
                    Some(angle) => format!("{:.1}° around Y", angle.to_degrees()),
                    None => "Check rotation and scale".into(),
                };
                Some(FieldValue::ReadOnly(text))
            }),
            read_only("Play start", |w, e| {
                let check = w.get_resource::<StartCheck>()?;
                let status = if check.marker != Some(e) {
                    "Using export · keep one start".into()
                } else {
                    match &check.result {
                        None => "Checking…".into(),
                        Some(Err(reason)) => format!("Using export · {reason}"),
                        Some(Ok(feet)) => {
                            let y = w.get::<GlobalTransform>(e)?.translation().y;
                            if (feet.y - y).abs() > 1e-3 {
                                format!("Ready at Y {:.3}", feet.y)
                            } else {
                                "Ready".into()
                            }
                        }
                    }
                };
                Some(FieldValue::ReadOnly(status))
            }),
            read_only("Controls", |_, _| {
                Some(FieldValue::ReadOnly("W moves feet · E turns Y".into()))
            }),
            FieldDef {
                name: "Reset from export",
                field_type: FieldType::Button {
                    icon: "arrow-counter-clockwise",
                },
                get_fn: |w, e| {
                    (w.get_resource::<StartCheck>()
                        .is_none_or(|c| c.marker != Some(e))
                        || reset_pose(w, e).is_none())
                    .then_some(FieldValue::Bool(false))
                },
                set_fn: |w, e, _| {
                    // The queued command may run after another marker was added.
                    if unique(w, e)
                        && let Some(pose) = reset_pose(w, e)
                    {
                        apply_reset(w, e, pose);
                    }
                },
            },
        ],
    ));
    if app.world().contains_resource::<GizmoConfigStore>() {
        app.insert_gizmo_config(
            SpawnGuide,
            GizmoConfig {
                depth_bias: -1.0,
                line: GizmoLineConfig {
                    width: 2.0,
                    ..default()
                },
                render_layers: bevy::camera::visibility::RenderLayers::layer(1),
                ..default()
            },
        )
        .add_systems(PostUpdate, draw.after(check_selected));
    }
}

/// Transient feedback for the selected marker. Keep validation out of scene
/// serialization, native transform history, and the inspector's field getters.
#[derive(Resource, Default, PartialEq)]
struct StartCheck {
    marker: Option<Entity>,
    result: Option<Result<Vec3, String>>,
}

fn check_selected(
    selected: Option<Res<EditorSelection>>,
    starts: Query<(Entity, Option<Ref<GlobalTransform>>), With<PlayerStart>>,
    game: Option<Res<GameDefinition>>,
    collision: MapCollision,
    mut watch: Local<PlayerStartWatch>,
    mut check: ResMut<StartCheck>,
) {
    // Count malformed markers too, just as Play does. Reuse this query's
    // cached archetypes for both inspector fields instead of rebuilding twice.
    let Ok((entity, Some(at))) = starts.single() else {
        check.set_if_neq(StartCheck::default());
        return;
    };
    let marker = Some(entity);
    let Some(game) = game.filter(|_| selected.as_ref().and_then(|s| s.get()) == marker) else {
        check.set_if_neq(StartCheck {
            marker,
            result: None,
        });
        return;
    };
    if collision.player_start_changed(&mut watch)
        || check.marker != marker
        || check.result.is_none()
        || at.is_changed()
        || game.is_changed()
    {
        check.marker = marker;
        check.result = Some(validate(&at, &game, &collision).map(|(feet, _)| feet));
    }
}

fn unique(world: &World, entity: Entity) -> bool {
    world
        .try_query_filtered::<Entity, With<PlayerStart>>()
        .is_some_and(|mut q| q.single(world).ok() == Some(entity))
}

// Decomposing a singular or sheared affine can yield an invalid quaternion.
fn rotation(at: &GlobalTransform) -> Option<Quat> {
    let m = at.affine().matrix3;
    let x = m.x_axis.try_normalize()?;
    let y = m.y_axis.try_normalize()?;
    let z = m.z_axis.try_normalize()?;
    if x.dot(y).abs() > 1e-4 || !x.cross(y).abs_diff_eq(z, 1e-4) {
        return None;
    }
    Some(at.rotation())
}

fn reset_pose(world: &World, entity: Entity) -> Option<Transform> {
    let game = world.get_resource::<GameDefinition>()?;
    if !editing_scene(world) {
        return None;
    }
    let parent = match world.get::<ChildOf>(entity) {
        Some(child) => *world.get::<GlobalTransform>(child.parent())?,
        None => GlobalTransform::IDENTITY,
    };
    let before = *world.get::<Transform>(entity)?;
    let pose = local_pose(parent, before.scale, Vec3::from_array(game.spawn), game.yaw)?;
    (pose != before).then_some(pose)
}

fn local_pose(parent: GlobalTransform, scale: Vec3, feet: Vec3, heading: f32) -> Option<Transform> {
    if !feet.is_finite()
        || !heading.is_finite()
        || !scale.is_finite()
        || !scale.cmpgt(Vec3::ZERO).all()
    {
        return None;
    }
    let target = Quat::from_rotation_y(heading);
    let pose = Transform {
        rotation: rotation(&parent)?.inverse() * target,
        translation: parent.affine().inverse().transform_point3(feet),
        scale,
    };
    // A nonuniformly scaled parent can make a requested world rotation
    // impossible with a local Transform. Never silently approximate it.
    let actual = parent.mul_transform(pose);
    (actual.translation().abs_diff_eq(feet, 1e-3)
        && rotation(&actual)?.dot(target).abs() > 1.0 - 1e-5)
        .then_some(pose)
}

fn apply_reset(world: &mut World, entity: Entity, pose: Transform) {
    let mut local = world.get_mut::<Transform>(entity).unwrap();
    let before = std::mem::replace(&mut *local, pose);
    history::record(world, entity, Some(before), "Reset player start");
}

#[derive(Default, Reflect, GizmoConfigGroup)]
#[reflect(Default)]
struct SpawnGuide;

fn draw(
    mut lines: Gizmos<SpawnGuide>,
    selected: Res<EditorSelection>,
    check: Res<StartCheck>,
    starts: Query<(Entity, &GlobalTransform, &InheritedVisibility), With<PlayerStart>>,
) {
    let Ok((entity, at, visible)) = starts.single() else {
        return;
    };
    if check.marker != Some(entity) || selected.get() != Some(entity) || !visible.get() {
        return;
    }
    let Some(heading) = yaw(at) else { return };
    let feet = at.translation();
    if !feet.is_finite() {
        return;
    }
    let color = match &check.result {
        Some(Ok(_)) => Color::srgb(0.46, 0.94, 0.60),
        Some(Err(_)) => Color::srgb(1., 0.32, 0.24),
        None => Color::srgb(1., 0.78, 0.28),
    };
    let floor = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    lines.circle(Isometry3d::new(feet, floor), 0.25, color);
    let forward = Quat::from_rotation_y(heading) * Vec3::NEG_Z;
    lines
        .arrow(feet, feet + forward, color)
        .with_tip_length(0.18);
}

#[cfg(test)]
mod tests {
    use super::*;
    use renzora_shell_api::undo::{UndoStacks, redo_once, undo_once};

    #[test]
    fn export_reset_respects_parent_and_native_history() {
        let mut world = World::new();
        world.init_resource::<UndoStacks>();
        let parent = GlobalTransform::from(
            Transform::from_xyz(8., 2., -1.)
                .with_rotation(Quat::from_rotation_y(0.8))
                .with_scale(Vec3::splat(2.)),
        );
        let level = world.spawn(parent).id();
        let before = Transform::from_xyz(1., 7., -3.).with_scale(Vec3::new(1., 2., 1.));
        let entity = world.spawn((PlayerStart, before, ChildOf(level))).id();
        let feet = Vec3::new(3., 4., 5.);
        let reset = local_pose(parent, before.scale, feet, -0.4).unwrap();
        apply_reset(&mut world, entity, reset);
        let at = parent.mul_transform(*world.get::<Transform>(entity).unwrap());
        assert!(at.translation().abs_diff_eq(feet, 1e-4));
        assert!((yaw(&at).unwrap() + 0.4).abs() < 1e-5);
        assert_eq!(reset.scale, before.scale);
        assert!(undo_once(&mut world));
        assert_eq!(world.get::<Transform>(entity), Some(&before));
        assert!(redo_once(&mut world));
        assert_eq!(world.get::<Transform>(entity), Some(&reset));
    }

    #[test]
    fn a_second_marker_without_a_transform_also_blocks_the_inspector() {
        let mut app = App::new();
        install(&mut app);
        let first = app
            .world_mut()
            .spawn((PlayerStart, GlobalTransform::IDENTITY))
            .id();
        app.update();
        assert_eq!(app.world().resource::<StartCheck>().marker, Some(first));
        let extra = app.world_mut().spawn(PlayerStart).id();
        app.update();
        assert!(app.world().resource::<StartCheck>().marker.is_none());
        app.world_mut().despawn(extra);
        app.update();
        assert_eq!(app.world().resource::<StartCheck>().marker, Some(first));
    }

    #[test]
    fn rejects_ambiguous_starts_and_unrepresentable_parent_scales() {
        let mut world = World::new();
        let first = world.spawn(PlayerStart).id();
        assert!(unique(&world, first));
        world.spawn(PlayerStart);
        assert!(!unique(&world, first));
        for scale in [Vec3::ZERO, Vec3::new(2., 1., 1.)] {
            let parent = GlobalTransform::from(Transform::from_scale(scale));
            assert!(local_pose(parent, Vec3::ONE, Vec3::ZERO, 0.5).is_none());
        }
    }
}
