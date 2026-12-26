//! A native sub-object tool, like mesh vertex editing. The map owns one
//! sparse component. Selecting a node never selects (or deletes) the map.
mod history;
mod inspector;
mod overlay;
#[cfg(test)]
mod tests;

use bevy::prelude::*;
use renzora_editor_api::{
    ActiveTool, AppEditorExt, EditorSelection, GizmoMode, GizmoTarget, ToolEntry, ToolSection,
};
use renzora_origins::{
    LevelPreview,
    assets::GameDefinition,
    navigation::authoring::{Collision, Edit, Graph, Ground, LinkKind, ZombiePaths},
};
use renzora_project_api::{CameraViewRequest, PlayModeState};
use renzora_shell_api::{
    RenzoraShellExt, ShellStatusAlign, ShellStatusItem, ShellStatusSegment, Toasts,
};
use renzora_viewport_api::{ViewportOverlayChanged, ViewportSettings, ViewportView};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    #[default]
    Move,
    Extend,
    Connect,
    Disconnect,
}

#[derive(Resource)]
struct Editing {
    level: Entity,
    collision: Entity,
    previous: (ActiveTool, GizmoMode, Vec<Entity>),
    base: Graph,
    // None means the original graph. Do not clone the graph until the
    // first edit, or the collision is loaded for existing custom paths.
    shown: Option<Graph>,
    requested: Option<String>,
    ready: bool,
    mode: Mode,
    selected: Option<usize>,
    hover: Option<usize>,
}

impl Editing {
    fn graph(&self) -> &Graph {
        self.shown.as_ref().unwrap_or(&self.base)
    }

    fn select(&mut self, selected: Option<usize>) {
        self.selected = selected;
        self.mode = Mode::Move;
        self.hover = None;
    }

    fn allows(&self, mode: Mode) -> bool {
        if !self.ready {
            return false;
        }
        let graph = self.graph();
        let Some(target) = graph.repair_target() else {
            return true;
        };
        match mode {
            Mode::Move => true,
            Mode::Disconnect => graph.outgoing[target]
                .iter()
                .any(|e| e.kind == LinkKind::Authored),
            Mode::Extend | Mode::Connect => false,
        }
    }

    fn status(&self) -> String {
        if !self.ready {
            return "Loading zombie collision…".into();
        }
        let graph = self.graph();
        let Some(index) = self.selected else {
            return "Pick a zombie node • green walks, amber locked • Esc exits".into();
        };
        let node = &graph.points[index];
        let hint = match self.mode {
            Mode::Move => node.fixed.unwrap_or("Drag to move"),
            Mode::Extend => "Click floor to extend",
            Mode::Connect => "Click destination to link",
            Mode::Disconnect => "Click destination to cut",
        };
        if graph.repair_target().is_some() {
            return format!("Repair {} • {hint} • Esc exits", node.id);
        }
        format!(
            "{hint} • {} • {} • {} outgoing",
            node.id,
            node.zone.0,
            graph.outgoing[index].len()
        )
    }
}

pub(super) fn install(app: &mut App) {
    app.register_tool(
        ToolEntry::new(
            "origins.zombie_paths",
            "path",
            "Edit zombie paths (Esc to exit)",
            ToolSection::Custom("origins.paths"),
        )
        .visible_if(|w| w.contains_resource::<GameDefinition>() && available(w))
        .active_if(|w| w.contains_resource::<Editing>())
        .on_activate(toggle),
    );
    let section = ToolSection::Custom("origins.paths");
    for (order, (id, icon, tooltip, mode)) in [
        (
            "origins.path_move",
            "arrows-out-cardinal",
            "Select or move a zombie node",
            Mode::Move,
        ),
        (
            "origins.path_extend",
            "plus-circle",
            "Extend both ways. Click the floor to add a waypoint",
            Mode::Extend,
        ),
        (
            "origins.path_connect",
            "link",
            "Add a one-way walk. Click the destination node",
            Mode::Connect,
        ),
        (
            "origins.path_cut",
            "link-break",
            "Cut an outgoing walk. Click the destination node",
            Mode::Disconnect,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        app.register_tool(
            ToolEntry::new(id, icon, tooltip, section)
                .order(order as i32 + 1)
                .visible_if(move |w| w.get_resource::<Editing>().is_some_and(|s| s.allows(mode)))
                .active_if(move |w| w.get_resource::<Editing>().is_some_and(|s| s.mode == mode))
                .on_activate(move |world| set_mode(world, mode)),
        );
    }
    app.register_tool(
        ToolEntry::new(
            "origins.path_frame",
            "crosshair",
            "Frame the selected zombie node",
            section,
        )
        .order(5)
        .visible_if(|w| {
            w.get_resource::<Editing>()
                .is_some_and(|s| s.selected.is_some())
        })
        .on_activate(frame),
    );
    for (id, icon, label, action) in [
        (
            "origins.path_remove",
            "minus-circle",
            "Remove custom waypoint and its links",
            Edit::Remove,
        ),
        (
            "origins.path_reset",
            "arrow-counter-clockwise",
            "Restore original position",
            Edit::ResetPosition,
        ),
    ] {
        app.register_tool(
            ToolEntry::new(id, icon, label, section)
                .order(6)
                .visible_if(move |w| {
                    let Some(s) = w.get_resource::<Editing>() else {
                        return false;
                    };
                    let Some(i) = s.selected else { return false };
                    let node = &s.graph().points[i];
                    if matches!(action, Edit::Remove) {
                        node.custom
                    } else {
                        !node.custom && node.position != s.base.points[i].position
                    }
                })
                .on_activate(move |w| apply(w, action)),
        );
    }
    app.register_shell_status_item(ShellStatusItem {
        id: "origins.zombie_paths",
        align: ShellStatusAlign::Ready,
        order: 40,
        render: |w| {
            let Some(state) = w.get_resource::<Editing>() else {
                return Vec::new();
            };
            vec![ShellStatusSegment::new(
                "path",
                state.status(),
                [140, 224, 194],
            )]
        },
    });
    inspector::install(app);
    overlay::install(app);
}

// Also available if geometry changes made old routes invalid. The user can
// recover the exact old component with the editor's regular Undo command.
fn restore(world: &mut World, level: Entity) {
    if !available(world) || world.get::<LevelPreview>(level).is_none() {
        return;
    }
    let Some(before) = world.entity_mut(level).take::<ZombiePaths>() else {
        return;
    };
    history::record(world, level, Some(before), "Restore original zombie paths");
    world
        .get_resource_or_insert_with(Toasts::default)
        .info("Restored original zombie paths. Undo to recover your edits.");
}

fn available(world: &World) -> bool {
    world.get_resource::<PlayModeState>().is_none_or(|p| {
        p.is_editing() && !p.game_launched && !p.request_play && !p.request_simulate
    }) && world
        .get_resource::<ViewportSettings>()
        .is_none_or(|s| s.viewport_view == ViewportView::Three)
}

fn warn_user(world: &mut World, why: impl Into<String>) {
    let reason = why.into();
    renzora_log_api::console_warn("Zombie paths", reason.clone());
    world
        .get_resource_or_insert_with(Toasts::default)
        .warning(reason);
}

fn toggle(world: &mut World) {
    if world.contains_resource::<Editing>() {
        finish(world);
    } else if let Err(why) = begin(world, None) {
        warn_user(world, why);
    }
}

fn begin(world: &mut World, search: Option<&str>) -> Result<(), String> {
    if !available(world) {
        return Err("Stop Play and switch to a 3D view to edit paths".into());
    }
    let tool = *world.resource::<ActiveTool>();
    if tool.gizmo_mode().is_none() || world.resource::<GizmoTarget>().engaged() {
        return Err("Switch to Select before editing zombie paths".into());
    }
    let level = world
        .query_filtered::<Entity, With<LevelPreview>>()
        .single(world)
        .map_err(|_| "Open a scene with one Zombies Map")?;
    let base = Graph::from_game(
        world
            .get_resource::<GameDefinition>()
            .ok_or("Wait for the map to load")?,
    )?;
    let requested = search
        .map(|query| {
            let originals = base.points.iter().map(|p| p.id.as_str());
            let added = world
                .get::<ZombiePaths>(level)
                .into_iter()
                .flat_map(ZombiePaths::custom_ids);
            inspector::resolve(query, originals.chain(added))
        })
        .transpose()?;
    let collision = Collision::request(world)?;
    let previous = (
        tool,
        *world.resource::<GizmoMode>(),
        world.resource::<EditorSelection>().get_all(),
    );
    world.insert_resource(ActiveTool::None);
    world.insert_resource(GizmoMode::None);
    world.resource::<EditorSelection>().clear();
    world.insert_resource(Editing {
        level,
        collision,
        base,
        previous,
        requested,
        shown: None,
        mode: Mode::Move,
        selected: None,
        hover: None,
        ready: false,
    });
    if search.is_none() {
        world
            .get_resource_or_insert_with(Toasts::default)
            .info("Pick a green node to move or extend. Amber nodes are protected. Esc exits.");
    }
    Ok(())
}

fn finish(world: &mut World) {
    let Some(state) = world.remove_resource::<Editing>() else {
        return;
    };
    Collision::release(world, state.collision);
    world.resource_mut::<GizmoTarget>().release();
    world.resource_mut::<ViewportOverlayChanged>().set_changed();
    if *world.resource::<ActiveTool>() == ActiveTool::None {
        let (tool, mode, selections) = state.previous;
        world.insert_resource(tool);
        world.insert_resource(mode);
        let current = world.resource::<EditorSelection>();
        if current.get().is_none() && world.get::<LevelPreview>(state.level).is_some() {
            current.set_multiple(
                selections
                    .into_iter()
                    .filter(|&e| world.get_entity(e).is_ok())
                    .collect(),
            );
        }
    }
}

fn frame(world: &mut World) {
    let Some(state) = world.get_resource::<Editing>() else {
        return;
    };
    let Some(index) = state.selected else { return };
    let target = state.graph().points[index].position;
    let Ok(surface) = ground(world, state.collision) else {
        return;
    };
    let view = view_for(surface, target);
    world.insert_resource(view);
}

fn view_for(surface: &Ground, target: Vec3) -> CameraViewRequest {
    let eye = frame_eye(target, |ray, distance| {
        surface
            .hit(ray, distance)
            .map(|(point, _)| point.distance(ray.origin))
    });
    CameraViewRequest::LookAt { eye, target }
}

// A fixed camera offset often lands behind the wall of a trench. Try the
// surrounding sides first, then use the longest clear line inside the room.
fn frame_eye(target: Vec3, mut obstacle: impl FnMut(Ray3d, f32) -> Option<f32>) -> Vec3 {
    let origin = target + 0.05 * Vec3::Y;
    let mut best = (0., target + Vec3::new(0., 1.65, 2.5));
    for side in [Vec3::Z, Vec3::X, Vec3::NEG_X, Vec3::NEG_Z] {
        let offset = 2.5 * side + 1.6 * Vec3::Y;
        let ray = Ray3d::new(origin, Dir3::new(offset).expect("nonzero camera offset"));
        let Some(distance) = obstacle(ray, offset.length()) else {
            return origin + offset;
        };
        let clearance = distance - 0.2;
        if clearance > best.0 {
            best = (clearance, ray.get_point(clearance));
        }
    }
    best.1
}

fn set_mode(world: &mut World, mode: Mode) {
    let Some(mut state) = world.get_resource_mut::<Editing>() else {
        return;
    };
    if !state.allows(mode) {
        return warn_user(
            world,
            "Finish checking the current paths before editing other routes.",
        );
    }
    if mode != Mode::Move {
        let Some(i) = state.selected else {
            return warn_user(world, "Pick a green walking node first");
        };
        if let Some(reason) = state.graph().points[i].fixed {
            return warn_user(world, format!("{reason}. Choose a green walking node."));
        }
    }
    state.mode = mode;
    world.resource_mut::<GizmoTarget>().release();
    world.resource_mut::<ViewportOverlayChanged>().set_changed();
}

fn ground(world: &World, root: Entity) -> Result<&Ground, String> {
    world
        .get::<Collision>(root)
        .ok_or("Waiting for map collision")?
        .0
        .as_ref()
        .map_err(Clone::clone)
}

// Undo, redo, an external scene change or a completed collision load. Read the
// component again instead of relying on a separate editor-side command stack.
fn sync(world: &mut World) {
    let state = world.resource::<Editing>();
    if !available(world)
        || world.get::<LevelPreview>(state.level).is_none()
        || world.get_entity(state.collision).is_err()
        || world.resource::<EditorSelection>().get().is_some()
        || *world.resource::<ActiveTool>() != ActiveTool::None
    {
        return finish(world);
    }
    let Some(changed) = world
        .entity(state.collision)
        .get_ref::<Collision>()
        .map(|c| c.is_changed())
    else {
        if state.ready {
            let mut state = world.resource_mut::<Editing>();
            state.ready = false;
            state.mode = Mode::Move;
            world.resource_mut::<GizmoTarget>().release();
            world.resource_mut::<ViewportOverlayChanged>().set_changed();
        }
        return;
    };
    let level = world.entity(state.level);
    let current = level.get_ref::<ZombiePaths>();
    let saved = state.graph().edits();
    // Renzora can restore the whole component during undo. Most frames
    // need only a change tick, even in scenes with hundreds of waypoints.
    if state.ready
        && !changed
        && current
            .as_ref()
            .map_or_else(|| saved.is_empty(), |v| !v.is_changed() || &**v == saved)
    {
        return;
    }
    let paths = current.as_deref();
    // Recovery is opt-in through a node lookup. Keep that same target
    // across geometry refreshes, but never open an unsafe graph by default.
    let repair_id = state.requested.as_deref().or_else(|| {
        state
            .graph()
            .repair_target()
            .map(|i| state.graph().points[i].id.as_str())
    });
    let mut notice = None;
    let shown = ground(world, state.collision).and_then(|g| {
        let Some(paths) = paths.filter(|p| !p.is_empty()) else {
            return Ok(None);
        };
        match state.base.edited(paths, g) {
            Ok(graph) => Ok(Some(graph)),
            Err(reason) => {
                let Some(id) = repair_id else {
                    return Err(reason);
                };
                let graph = state.base.repair_view(paths, g, id).map_err(|why| {
                    if reason == why {
                        reason.clone()
                    } else {
                        format!("{reason} {why}")
                    }
                })?;
                if state.requested.is_some() {
                    notice = Some(format!(
                        "Repair {id}. {reason} Changes apply only when all paths pass."
                    ));
                }
                Ok(Some(graph))
            }
        }
    });
    let shown = match shown {
        Ok(shown) => shown,
        Err(reason) => {
            let level = state.level;
            let needs_repair = paths.is_some_and(|paths| !paths.is_empty());
            let inspect = state.requested.as_deref().and_then(|id| {
                let surface = ground(world, state.collision).ok()?;
                let target = state.base.inspection_point(paths?, id, surface)?;
                Some(view_for(surface, target))
            });
            finish(world);
            if needs_repair {
                // Keep the map inspector and recovery controls available.
                // A lookup can show the obstruction even when the graph
                // cannot safely be edited or used in Play.
                world.resource::<EditorSelection>().set(Some(level));
                if let Some(view) = inspect {
                    world.insert_resource(view);
                }
                return warn_user(
                    world,
                    format!(
                        "{reason} Find an edited node by ID to repair it, or correct the map geometry."
                    ),
                );
            }
            return warn_user(world, reason);
        }
    };
    let selected = state
        .requested
        .as_deref()
        .or_else(|| state.selected.map(|i| state.graph().points[i].id.as_str()))
        .and_then(|id| shown.as_ref().unwrap_or(&state.base).find(id));
    if state.requested.is_some() && selected.is_none() {
        finish(world);
        return warn_user(world, "That node disappeared while the scene was loading");
    }
    let mut state = world.resource_mut::<Editing>();
    state.shown = shown;
    if !state.ready && state.graph().repair_target().is_none() {
        renzora_log_api::console_info("Zombie paths", "Ready to edit zombie paths");
    }
    state.ready = true;
    state.select(selected);
    let requested = state.requested.take().is_some();
    world.resource_mut::<GizmoTarget>().release();
    world.resource_mut::<ViewportOverlayChanged>().set_changed();
    if requested {
        frame(world);
    }
    if let Some(message) = notice {
        warn_user(world, message);
    }
}

fn apply(world: &mut World, action: Edit) {
    let Some(state) = world.get_resource::<Editing>() else {
        return;
    };
    if !available(world) || !state.ready || world.get::<LevelPreview>(state.level).is_none() {
        return;
    }
    let Some(from) = state.selected else { return };
    let level = state.level;
    let before = world.get::<ZombiePaths>(level);
    let previous = state.graph().edits();
    let repairing = state.graph().repair_target().is_some();
    if before.map_or_else(|| !previous.is_empty(), |v| v != previous) {
        return warn_user(world, "Paths changed. Select the node again.");
    }
    let result = ground(world, state.collision)
        .and_then(|g| state.base.propose(state.graph(), previous, g, from, action));
    let (edits, shown, selected) = match result {
        Ok(change) => change,
        Err(reason) if repairing => {
            return warn_user(world, format!("Repair left paths unchanged. {reason}"));
        }
        Err(reason) => return warn_user(world, reason),
    };
    if &edits == previous {
        return;
    }
    let label = match action {
        _ if repairing => "Repair zombie path",
        Edit::Move(_) => "Move zombie node",
        Edit::Extend(_) => "Extend zombie path",
        Edit::Connect(_) => "Connect zombie nodes",
        Edit::Disconnect(_) => "Disconnect zombie nodes",
        Edit::Remove => "Delete zombie waypoint",
        Edit::ResetPosition => "Reset zombie node",
    };
    let before = before.cloned();
    if edits.is_empty() {
        world.entity_mut(level).remove::<ZombiePaths>();
    } else {
        world.entity_mut(level).insert(edits);
    }
    history::record(world, level, before, label);
    let mut state = world.resource_mut::<Editing>();
    state.shown = (!shown.edits().is_empty()).then_some(shown);
    state.select(Some(selected));
    renzora_log_api::console_info(
        "Zombie paths",
        format!("{label} • {}", state.graph().points[selected].id),
    );
    if matches!(action, Edit::Extend(_)) {
        // Let an author lay out a whole path with consecutive floor clicks.
        state.mode = Mode::Extend;
    }
    if repairing {
        world
            .get_resource_or_insert_with(Toasts::default)
            .info("All zombie paths passed validation. Undo to restore the previous edits.");
    }
    world.resource_mut::<ViewportOverlayChanged>().set_changed();
}
