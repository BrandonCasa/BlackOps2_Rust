//! Focused 3D viewport. Project in render-target pixels so the interaction
//! tracks the viewport at half resolution and on high-DPI screens too.
use super::*;
use bevy::window::PrimaryWindow;
use renzora_origins::navigation::authoring::{LinkKind, Point};
use renzora_project_api::InputFocusState;
use renzora_scene_api::EditorCamera;
use renzora_viewport_api::ViewportState;

#[derive(Default, Reflect, GizmoConfigGroup)]
#[reflect(Default)]
struct PathOverlay;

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
    .add_systems(
        PostUpdate,
        (sync, interact).chain().run_if(resource_exists::<Editing>),
    );
}

const NEARBY: f32 = 18.;
const HIT_RADIUS: f32 = 11.;
const WALK: Color = Color::srgb(0.38, 0.96, 0.59);
const AUTHORED: Color = Color::srgb(0.04, 0.86, 1.0);
const PROTECTED: Color = Color::srgb(0.98, 0.66, 0.2);
const SELECTED: Color = Color::srgb(1., 0.94, 0.34);
const CUT: Color = Color::srgb(1., 0.27, 0.3);

fn nearby(node: &Point, eye: Vec3, selected: bool) -> bool {
    selected || node.position.distance_squared(eye) <= NEARBY * NEARBY
}

fn local_cursor(window: &Window, viewport: &ViewportState) -> Option<Vec2> {
    if !viewport.hovered || !viewport.docked {
        return None;
    }
    let p = window.cursor_position()? - viewport.screen_position;
    (p.cmpge(Vec2::ZERO).all() && p.cmplt(viewport.screen_size).all()).then_some(p)
}

fn pick(
    graph: &Graph,
    cursor: Vec2,
    camera: &Camera,
    at: &GlobalTransform,
    scale: Vec2,
    selected: Option<usize>,
) -> Option<usize> {
    let mut distance = HIT_RADIUS * HIT_RADIUS;
    let mut best = None;
    for (i, point) in graph.points.iter().enumerate() {
        if !nearby(point, at.translation(), Some(i) == selected) {
            continue;
        }
        let Ok(projected) = camera.world_to_viewport(at, point.position) else {
            continue;
        };
        let squared = cursor.distance_squared(projected / scale);
        if squared < distance {
            best = Some(i);
            distance = squared;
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
) {
    let eye = cam.translation();
    let graph = state.graph();
    for (i, node) in graph.points.iter().enumerate() {
        let selected = state.selected == Some(i);
        if !nearby(node, eye, selected) {
            continue;
        }
        let position = if selected {
            node.position + drag
        } else {
            node.position
        };
        let depth = (position - eye).dot(*cam.forward());
        if depth <= 0. {
            continue;
        }
        let per_pixel = match projection {
            Projection::Perspective(p) => 2.0 * depth * (p.fov * 0.5).tan() / height,
            Projection::Orthographic(p) => p.area.height() / height,
            _ => return,
        };
        let hovered = state.hover == Some(i);
        let color = if hovered {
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
            cam.rotation(),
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
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    input: Res<InputFocusState>,
    mut target: ResMut<GizmoTarget>,
    collision: Query<&Collision>,
    mut lines: Gizmos<PathOverlay>,
    mut redraw: ResMut<ViewportOverlayChanged>,
    mut previous_preview: Local<Option<Vec3>>,
    mut focused_on_grab: Local<bool>,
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
        *focused_on_grab = window.focused;
    }
    let scale = viewport.current_size.as_vec2() / viewport.screen_size;
    let cursor = local_cursor(window, &viewport).filter(|_| {
        !input.pointer_over_ui
            && !mouse.pressed(MouseButton::Right)
            && !mouse.pressed(MouseButton::Middle)
            && !target.dragging
    });
    let hovered = cursor
        .and_then(|position| pick(state.graph(), position, camera, cam, scale, state.selected));
    if state.hover != hovered {
        state.hover = hovered;
        redraw.set_changed();
    }
    let click = cursor.is_some() && mouse.just_pressed(MouseButton::Left) && !target.drag_started;
    let mut preview = None;
    if let Some(i) = state.selected {
        let node = &state.graph().points[i];
        let surface = collision.get(state.collision).ok().and_then(|c| c.0.as_ref().ok());
        match state.mode {
            Mode::Move => {
                if target.dragging && let Some(surface) = surface {
                    let desired = node.position + target.translation;
                    let (point, color) = match surface.landing(node, desired) {
                        Ok(ground) => (ground, AUTHORED),
                        Err(_) => (desired, CUT),
                    };
                    preview = Some(point);
                    lines.circle(
                        Isometry3d::new(point, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                        surface.radius(), color,
                    );
                }
                if target.drag_ended {
                    redraw.set_changed();
                    if target.translation.length_squared() > 1e-8 && (!*focused_on_grab || window.focused) {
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
                    match surface.placement(ray) {
                        Ok(point) => {
                            preview = Some(point);
                            let color = if surface.landing(node, point).is_ok() { AUTHORED } else { CUT };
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
                        Err(why) if click => commands.queue(move |w: &mut World| warn_user(w, why)),
                        Err(_) => {}
                    }
                }
            }
            Mode::Connect | Mode::Disconnect => {
                if let Some(to) = hovered.filter(|&to| to != i) {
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
                    commands
                        .queue(|w: &mut World| warn_user(w, "Pick a different destination node"));
                }
            }
        }
    }
    if *previous_preview != preview {
        *previous_preview = preview;
        redraw.set_changed();
    }
    if click && state.mode == Mode::Move {
        state.select(hovered);
        redraw.set_changed();
    }
    if state.mode == Mode::Move
        && let Some(index) = state.selected
        && let node = &state.graph().points[index]
        && node.fixed.is_none()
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
    );
}
