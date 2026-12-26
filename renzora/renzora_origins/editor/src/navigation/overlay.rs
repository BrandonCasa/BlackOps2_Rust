//! Focused 3D viewport. Project in render-target pixels so the interaction
//! tracks the viewport at half resolution and on high-DPI screens too.
use super::*;
use bevy::window::PrimaryWindow;
use renzora_origins::navigation::authoring::PreparePathCollision;
use renzora_project_api::InputFocusState;
use renzora_scene_api::EditorCamera;
use renzora_viewport_api::ViewportState;

#[derive(Default, Reflect, GizmoConfigGroup)]
#[reflect(Default)]
struct PathOverlay;

// The MCP server installs its pointer in First and restores the user's
// pointer in PostUpdate. Sample alongside the gizmo, before either order
// of the restore and collision systems can change the point we pick.
#[derive(Resource, Default)]
struct FrameCursor(Option<Vec2>);

fn sample_cursor(windows: Query<&Window, With<PrimaryWindow>>, mut cursor: ResMut<FrameCursor>) {
    cursor.0 = windows.single().ok().and_then(Window::cursor_position);
}

pub(super) fn install(app: &mut App) {
    // Headless scene starter tests do not install a render app.
    if !app.world().contains_resource::<GizmoConfigStore>() {
        return;
    }
    app.insert_gizmo_config(
        PathOverlay,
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
    .init_resource::<FrameCursor>()
    .add_systems(Update, sample_cursor.run_if(resource_exists::<Editing>))
    .add_systems(
        PostUpdate,
        (sync, interact)
            .chain()
            .after(PreparePathCollision)
            .run_if(resource_exists::<Editing>),
    );
}

const NEARBY: f32 = 18.;
const HIT_RADIUS: f32 = 11.;
const WALK: Color = Color::srgb(0.38, 0.96, 0.59);
const AUTHORED: Color = Color::srgb(0.04, 0.86, 1.0);
const PROTECTED: Color = Color::srgb(0.98, 0.66, 0.2);
const SELECTED: Color = Color::srgb(1., 0.94, 0.34);
const CUT: Color = Color::srgb(1., 0.27, 0.3);

fn local_cursor(cursor: Option<Vec2>, viewport: &ViewportState) -> Option<Vec2> {
    if !viewport.hovered || !viewport.docked {
        return None;
    }
    let p = cursor? - viewport.screen_position;
    (p.cmpge(Vec2::ZERO).all() && p.cmplt(viewport.screen_size).all()).then_some(p)
}

#[derive(Default)]
struct OverlayState {
    visible: Vec<usize>,
    previous: Option<Vec3>,
    focused_on_grab: bool,
    landing: Option<(Ray3d, Result<(Vec3, bool), String>)>,
}

// Test eligibility *before* choosing the nearest point. In a dense group a
// protected node or the link's own source can sit over the intended target.
fn pickable(state: &Editing, candidate: usize) -> bool {
    let graph = state.graph();
    match state.mode {
        Mode::Move => graph
            .repair_target()
            .is_none_or(|target| target == candidate),
        Mode::Extend => false,
        Mode::Connect | Mode::Disconnect => {
            state.selected != Some(candidate)
                && graph.points[candidate].fixed.is_none()
                && graph.repair_target().is_none_or(|target| {
                    graph.outgoing[target]
                        .iter()
                        .any(|e| e.to == candidate && e.kind == LinkKind::Authored)
                })
        }
    }
}

// Project each nearby node once. Reuse the same list for rendering and
// selection so off-screen rooms cost neither circles nor path arrows.
fn project(
    state: &Editing,
    cursor: Option<Vec2>,
    camera: &Camera,
    at: &GlobalTransform,
    viewport: &ViewportState,
    visible: &mut Vec<usize>,
) -> Option<usize> {
    visible.clear();
    let eye = at.translation();
    let scale = viewport.screen_size / viewport.current_size.as_vec2();
    let mut distance = HIT_RADIUS * HIT_RADIUS;
    let mut best = None;
    for (i, point) in state.graph().points.iter().enumerate() {
        let selected = Some(i) == state.selected;
        if !selected && point.position.distance_squared(eye) > NEARBY * NEARBY {
            continue;
        }
        let Ok(projected) = camera.world_to_viewport(at, point.position) else {
            continue;
        };
        let pixel = projected * scale;
        if !selected
            && (pixel.min_element() < -HIT_RADIUS
                || (pixel - viewport.screen_size).max_element() > HIT_RADIUS)
        {
            continue;
        }
        visible.push(i);
        if let Some(cursor) = cursor {
            let squared = cursor.distance_squared(pixel);
            if squared < distance && pickable(state, i) {
                best = Some(i);
                distance = squared;
            }
        }
    }
    best
}

// Shape and a dark halo keep protected nodes distinguishable even on the
// snow, and leave the centre open for the transform gizmo.
fn marker(
    lines: &mut Gizmos<PathOverlay>,
    at: Vec3,
    facing: Quat,
    radius: f32,
    color: Color,
    locked: bool,
) {
    let iso = Isometry3d::new(at, facing);
    let resolution = if locked { 4 } else { 12 };
    lines
        .circle(iso, radius * 1.35, Color::BLACK.with_alpha(0.55))
        .resolution(resolution);
    lines.circle(iso, radius, color).resolution(resolution);
}

fn draw_nodes(
    lines: &mut Gizmos<PathOverlay>,
    state: &Editing,
    cam: &GlobalTransform,
    projection: &Projection,
    height: f32,
    drag: Vec3,
    visible: &[usize],
) {
    let eye = cam.translation();
    let forward = *cam.forward();
    let facing = cam.rotation();
    let (slope, constant) = match projection {
        Projection::Perspective(p) => (2.0 * (p.fov * 0.5).tan() / height, 0.),
        Projection::Orthographic(p) => (0., p.area.height() / height),
        _ => return,
    };
    let graph = state.graph();
    for &i in visible {
        let node = &graph.points[i];
        let selected = state.selected == Some(i);
        let position = if selected {
            node.position + drag
        } else {
            node.position
        };
        let depth = (position - eye).dot(forward);
        if depth <= 0. {
            continue;
        }
        let per_pixel = depth * slope + constant;
        let hovered = state.hover == Some(i);
        let color = if selected && graph.repair_target().is_some() {
            CUT
        } else if hovered {
            Color::WHITE
        } else if selected {
            SELECTED
        } else if node.fixed.is_some() {
            PROTECTED
        } else if node.custom {
            AUTHORED
        } else {
            WALK
        };
        let radius = if selected || hovered { 8. } else { 5. };
        marker(
            lines,
            position,
            facing,
            radius * per_pixel,
            color,
            node.fixed.is_some(),
        );
        for link in &graph.outgoing[i] {
            // Only authored branches and one local fan of arrows are visible.
            if !selected && link.kind != LinkKind::Authored {
                continue;
            }
            let next = &graph.points[link.to];
            let end = if Some(link.to) == state.selected {
                next.position + drag
            } else {
                next.position
            };
            if !selected {
                lines.line(position, end, AUTHORED.with_alpha(0.5));
                continue;
            }
            let tint = match link.kind {
                LinkKind::Walk => WALK,
                LinkKind::Authored => AUTHORED,
                LinkKind::Gated | LinkKind::Traversal | LinkKind::ZoneBoundary => PROTECTED,
            };
            let delta = end - position;
            if delta.length_squared() > 0.0001 {
                lines.arrow(position, position + 0.8 * delta, tint);
                lines.line(position + 0.8 * delta, end, tint);
            }
        }
    }
}

// PostUpdate sees the native gizmo's press, drag delta and release before
// Renzora clears the one-frame flags in Last. Only a release can write data.
fn interact(
    mut commands: Commands,
    state: Option<ResMut<Editing>>,
    viewport: Res<ViewportState>,
    cameras: Query<(&GlobalTransform, &Camera, &Projection), With<EditorCamera>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    frame_cursor: Res<FrameCursor>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    input: Res<InputFocusState>,
    mut target: ResMut<GizmoTarget>,
    collision: Query<&Collision>,
    mut lines: Gizmos<PathOverlay>,
    mut redraw: ResMut<ViewportOverlayChanged>,
    mut overlay: Local<OverlayState>,
) {
    let Some(mut state) = state else { return };
    if !input.ui_wants_keyboard && keys.just_pressed(KeyCode::Escape) {
        if state.mode == Mode::Move {
            commands.queue(finish);
        } else {
            commands.queue(|w: &mut World| set_mode(w, Mode::Move));
        }
        return;
    }
    if !state.ready
        || !viewport.docked
        || viewport.screen_size.min_element() <= 0.
        || viewport.current_size.min_element() == 0
    {
        return;
    }
    let (Ok((cam, camera, projection)), Ok(window)) = (cameras.single(), windows.single()) else {
        return;
    };
    // The official MCP pointer is usable in an unfocused editor. Only
    // cancel on a loss of focus during a local user's drag.
    if target.drag_started {
        overlay.focused_on_grab = window.focused;
    }
    let scale = viewport.current_size.as_vec2() / viewport.screen_size;
    let cursor = local_cursor(frame_cursor.0, &viewport).filter(|_| {
        !input.pointer_over_ui
            && !mouse.pressed(MouseButton::Right)
            && !mouse.pressed(MouseButton::Middle)
            && !target.dragging
    });
    let repair = state.graph().repair_target();
    let hovered = project(&state, cursor, camera, cam, &viewport, &mut overlay.visible);
    if state.is_changed() {
        // Includes scene changes, undo, edited geometry and selection.
        overlay.landing = None;
    }
    if state.hover != hovered {
        state.hover = hovered;
        redraw.set_changed();
    }
    let click = cursor.is_some() && mouse.just_pressed(MouseButton::Left) && !target.drag_started;
    let mut preview = None;
    if let Some(i) = state.selected {
        let node = &state.graph().points[i];
        let surface = collision
            .get(state.collision)
            .ok()
            .and_then(|c| c.0.as_ref().ok());
        match state.mode {
            Mode::Move => {
                if target.dragging
                    && let Some(surface) = surface
                {
                    let desired = node.position + target.translation;
                    let (point, color) = match surface.landing(node, desired) {
                        Ok(ground) => (ground, AUTHORED),
                        Err(_) => (desired, CUT),
                    };
                    preview = Some(point);
                    lines.circle(
                        Isometry3d::new(point, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                        surface.radius(),
                        color,
                    );
                }
                if target.drag_ended {
                    redraw.set_changed();
                    if target.translation.length_squared() > 1e-8
                        && (!overlay.focused_on_grab || window.focused)
                    {
                        let at = node.position + target.translation;
                        commands.queue(move |w: &mut World| apply(w, Edit::Move(at)));
                    }
                }
            }
            Mode::Extend => {
                if let Some(ray) =
                    cursor.and_then(|p| camera.viewport_to_world(cam, p * scale).ok())
                    && let Some(surface) = surface
                {
                    // A stationary cursor and camera should not query all
                    // the map colliders again on every frame.
                    if overlay.landing.as_ref().is_none_or(|(last, _)| {
                        last.origin != ray.origin || last.direction != ray.direction
                    }) {
                        let result = surface
                            .placement(ray)
                            .map(|point| (point, surface.landing(node, point).is_ok()));
                        overlay.landing = Some((ray, result));
                    }
                    match overlay.landing.as_ref().map(|(_, result)| result.as_ref()) {
                        Some(Ok(&(point, valid))) => {
                            preview = Some(point);
                            let color = if valid { AUTHORED } else { CUT };
                            lines.arrow(node.position, point, color);
                            lines.circle(
                                Isometry3d::new(
                                    point,
                                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                                ),
                                surface.radius(),
                                color,
                            );
                            if click {
                                commands.queue(move |w: &mut World| apply(w, Edit::Extend(point)));
                            }
                        }
                        Some(Err(why)) if click => {
                            let why = why.clone();
                            commands.queue(move |w: &mut World| warn_user(w, why));
                        }
                        _ => {}
                    }
                }
            }
            Mode::Connect | Mode::Disconnect => {
                if let Some(to) = hovered {
                    let end = state.graph().points[to].position;
                    let add = state.mode == Mode::Connect;
                    lines.arrow(node.position, end, if add { SELECTED } else { CUT });
                    if click {
                        let action = if add {
                            Edit::Connect(to)
                        } else {
                            Edit::Disconnect(to)
                        };
                        commands.queue(move |w: &mut World| apply(w, action));
                    }
                } else if click {
                    commands.queue(|w: &mut World| {
                        warn_user(w, "Pick a different, editable destination node")
                    });
                }
            }
        }
    }
    if overlay.previous != preview {
        overlay.previous = preview;
        redraw.set_changed();
    }
    if click && repair.is_none() && state.mode == Mode::Move && state.selected != hovered {
        state.select(hovered);
        redraw.set_changed();
    }
    if state.mode == Mode::Move
        && let Some(node) = state
            .selected
            .map(|i| &state.graph().points[i])
            .filter(|point| point.fixed.is_none())
    {
        target.engage(GizmoMode::Translate, node.position, Quat::IDENTITY);
    } else if target.engaged() {
        target.release();
    }
    let drag = if target.dragging {
        target.translation
    } else {
        Vec3::ZERO
    };
    draw_nodes(
        &mut lines,
        &state,
        cam,
        projection,
        viewport.screen_size.y,
        drag,
        &overlay.visible,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restored_pointer_does_not_retarget_a_path_click_or_linger_next_frame() {
        let mut app = App::new();
        app.init_resource::<FrameCursor>()
            .add_systems(Update, sample_cursor)
            .add_systems(
                PostUpdate,
                |mut windows: Query<&mut Window, With<PrimaryWindow>>| {
                    windows
                        .single_mut()
                        .unwrap()
                        .set_physical_cursor_position(None);
                },
            );
        let mut window = Window::default();
        let click = Vec2::new(140., 90.);
        window.set_physical_cursor_position(Some(click.as_dvec2()));
        app.world_mut().spawn((window, PrimaryWindow));
        app.update();
        assert_eq!(app.world().resource::<FrameCursor>().0, Some(click));
        app.update();
        assert_eq!(app.world().resource::<FrameCursor>().0, None);
    }
}
