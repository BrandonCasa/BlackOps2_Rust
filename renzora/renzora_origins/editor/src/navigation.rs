//! A native sub-object tool, like mesh vertex editing. The map owns one
//! sparse component. Selecting a node never selects (or deletes) the map.
mod overlay;
#[cfg(test)]
mod tests;

use bevy::prelude::*;
use renzora_editor_api::{
    ActiveTool, AppEditorExt, EditorSelection, FieldDef, FieldType, FieldValue, GizmoMode,
    GizmoTarget, InspectorEntry, ToolEntry, ToolSection,
};
use renzora_origins::{
    LevelPreview,
    assets::GameDefinition,
    navigation::authoring::{Collision, Edit, Graph, Ground, ZombiePaths},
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
    edits: ZombiePaths,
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
                .visible_if(|w| w.contains_resource::<Editing>())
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
    app.register_inspector(InspectorEntry {
        type_id: "origins.zombie_paths",
        display_name: "Zombie Paths",
        icon: "path",
        category: "Origins",
        has_fn: |world, entity| world.get::<LevelPreview>(entity).is_some(),
        add_fn: None,
        remove_fn: None,
        is_enabled_fn: None,
        set_enabled_fn: None,
        fields: vec![
            FieldDef {
                name: "Edits",
                field_type: FieldType::ReadOnly,
                get_fn: |world, entity| {
                    Some(FieldValue::ReadOnly(
                        world
                            .get::<ZombiePaths>(entity)
                            .map_or_else(|| "Original routes".into(), ZombiePaths::summary),
                    ))
                },
                set_fn: |_, _, _| {},
            },
            FieldDef {
                name: "Edit zombie paths",
                field_type: FieldType::Button { icon: "path" },
                get_fn: |w, _| (!available(w)).then_some(FieldValue::Bool(false)),
                set_fn: |w, _, _| toggle(w),
            },
            FieldDef {
                name: "Restore original paths",
                field_type: FieldType::Button { icon: "arrow-counter-clockwise" },
                get_fn: |w, e| (!available(w) || w.get::<ZombiePaths>(e).is_none())
                    .then_some(FieldValue::Bool(false)),
                set_fn: |w, e, _| restore(w, e),
            },
        ],
    });
    overlay::install(app);
}

// Also available if geometry changes made old routes invalid. The user can
// recover the exact old component with the editor's regular Undo command.
fn restore(world: &mut World, level: Entity) {
    if !available(world) || world.get::<LevelPreview>(level).is_none() {
        return;
    }
    let Some(before) = world.entity_mut(level).take::<ZombiePaths>() else { return };
    renzora_undo::record_component_change(world, level, Some(before), "Restore original zombie paths", None);
    world.get_resource_or_insert_with(Toasts::default).info("Restored original zombie paths. Undo to recover your edits.");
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
    } else if let Err(why) = begin(world) {
        warn_user(world, why);
    }
}

fn begin(world: &mut World) -> Result<(), String> {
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
        shown: None,
        edits: ZombiePaths::default(),
        mode: Mode::Move,
        selected: None,
        hover: None,
        ready: false,
    });
    world
        .get_resource_or_insert_with(Toasts::default)
        .info("Pick a green node to move or extend. Amber nodes are protected. Esc exits.");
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
    world.insert_resource(CameraViewRequest::LookAt {
        eye: target + Vec3::new(0., 2.0, 2.5),
        target,
    });
}

fn set_mode(world: &mut World, mode: Mode) {
    let Some(mut state) = world.get_resource_mut::<Editing>() else {
        return;
    };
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
    let Some(changed) = world.entity(state.collision).get_ref::<Collision>().map(|c| c.is_changed()) else { return };
    let paths = world.get::<ZombiePaths>(state.level);
    if state.ready && !changed && paths.map_or_else(|| state.edits.is_empty(), |v| v == &state.edits) {
        return;
    }
    let shown = ground(world, state.collision).and_then(|g| {
        paths
            .filter(|p| !p.is_empty())
            .map(|p| state.base.edited(p, g))
            .transpose()
    });
    let shown = match shown {
        Ok(shown) => shown,
        Err(reason) => {
            finish(world);
            return warn_user(world, reason);
        }
    };
    let selected = state.selected.and_then(|i| {
        shown
            .as_ref()
            .unwrap_or(&state.base)
            .find(&state.graph().points[i].id)
    });
    let edits = paths.cloned().unwrap_or_default();
    let mut state = world.resource_mut::<Editing>();
    state.edits = edits;
    state.shown = shown;
    if !state.ready {
        renzora_log_api::console_info("Zombie paths", "Ready to edit zombie paths");
    }
    state.ready = true;
    state.select(selected);
    world.resource_mut::<GizmoTarget>().release();
    world.resource_mut::<ViewportOverlayChanged>().set_changed();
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
    if before.map_or_else(|| !state.edits.is_empty(), |v| v != &state.edits) {
        return warn_user(world, "Paths changed. Select the node again.");
    }
    let result = ground(world, state.collision).and_then(|g| {
        state
            .base
            .propose(state.graph(), &state.edits, g, from, action)
    });
    let (edits, shown, selected) = match result {
        Ok(change) => change,
        Err(reason) => return warn_user(world, reason),
    };
    if edits == state.edits {
        return;
    }
    let label = match action {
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
        world.entity_mut(level).insert(edits.clone());
    }
    renzora_undo::record_component_change(world, level, before, label, None);
    let mut state = world.resource_mut::<Editing>();
    state.edits = edits;
    state.shown = (!state.edits.is_empty()).then_some(shown);
    state.select(Some(selected));
    renzora_log_api::console_info("Zombie paths", format!("{label} • {}", state.graph().points[selected].id));
    if matches!(action, Edit::Extend(_)) {
        // Let an author lay out a whole path with consecutive floor clicks.
        state.mode = Mode::Extend;
    }
    world.resource_mut::<ViewportOverlayChanged>().set_changed();
}
