//! Editor-only registrations for the Origins distribution.
mod collision;
mod history;
mod inspector;
mod navigation;
mod placements;
mod player_start;
mod preview;

use bevy::prelude::*;
use renzora_editor_api::{
    AppEditorExt, ComponentIconEntry, EditorSelection, HierarchyFooterButton, SceneStarter,
    SceneStarterRegistry,
};
use renzora_origins::{
    LevelPreview, MapGroup, PlayerStart, SourceMesh, assets::GameDefinition, is_origins_project,
};
use renzora_project_api::{CameraViewRequest, CurrentProject, PlayModeState};
use renzora_scene_api::{DefaultCamera, SceneCamera};
use renzora_shell_api::{
    DocTabKind, DocumentTabState,
    undo::{UndoContext, UndoStacks},
};
use renzora_ui::{
    dock::DockTree,
    workspace::{PendingWorkspaces, WorkspaceRequest, WorkspaceSwitch},
};
use std::any::TypeId;

#[derive(Default)]
pub struct OriginsEditorPlugin;

fn idle(play: &PlayModeState) -> bool {
    play.is_editing()
        && !play.game_launched
        && !play.request_play
        && !play.request_simulate
        && !play.request_stop
        && !play.request_pause
}

// Inspector actions run from a deferred queue. A document or Play transition
// between drawing and clicking must not put a map edit on another tab's stack.
fn editing_scene(world: &World) -> bool {
    world.get_resource::<PlayModeState>().is_none_or(idle)
        && world
            .get_resource::<UndoStacks>()
            .is_some_and(|s| s.active == UndoContext::Scene)
        // A focused viewport can keep the Scene stack active in an asset tab.
        && world.get_resource::<DocumentTabState>().is_none_or(|tabs| {
            tabs.active_tab().is_some_and(|tab| tab.kind == DocTabKind::Scene)
        })
}

impl Plugin for OriginsEditorPlugin {
    fn build(&self, app: &mut App) {
        navigation::install(app);
        placements::install(app);
        player_start::install(app);
        preview::install(app);
        app.init_resource::<renzora_undo::duplicate::DuplicateGuards>()
            .world_mut()
            .resource_mut::<renzora_undo::duplicate::DuplicateGuards>()
            .0
            .push(allow_duplicate);
        app.world_mut()
            .get_resource_or_insert_with(renzora_engine::scene_io::SceneSaveFilters::default)
            .0
            .push(renzora_origins::retain_authored);
        for (type_id, name, icon, color) in [
            (
                TypeId::of::<LevelPreview>(),
                "Zombies Map",
                "map-trifold",
                [138, 201, 255],
            ),
            (
                TypeId::of::<MapGroup>(),
                "Map Group",
                "folder",
                [234, 190, 114],
            ),
            (
                TypeId::of::<SourceMesh>(),
                "Map Mesh",
                "cube",
                [114, 200, 218],
            ),
            (
                TypeId::of::<PlayerStart>(),
                "Player Start",
                "flag",
                [118, 217, 137],
            ),
        ] {
            app.register_component_icon(ComponentIconEntry {
                type_id,
                name,
                icon,
                color,
                priority: 30,
                dynamic_icon_fn: None,
            });
        }
        app.register_hierarchy_footer_button(
            HierarchyFooterButton::new("origins.player_start", "flag", "Find player start")
                .order(50)
                .visible_if(|world| world.contains_resource::<GameDefinition>())
                .on_activate(find_start),
        );
        // The project can load after the editor plugin bundle.
        app.init_resource::<SceneStarterRegistry>()
            .add_systems(Update, register_starter)
            .add_systems(
                PostUpdate,
                open_map_workspace.run_if(any_with_component::<LevelPreview>),
            );
    }
}

// Wait for the shell to publish its saved layouts before registering ours.
// A plugin workspace replaces a saved workspace of the same name in alpha8.
fn open_map_workspace(
    switch: Option<ResMut<WorkspaceSwitch>>,
    pending: Option<ResMut<PendingWorkspaces>>,
    mut opened: Local<bool>,
) {
    const NAME: &str = "Origins";
    let (Some(mut switch), Some(mut pending)) = (switch, pending) else {
        return;
    };
    if *opened || switch.names.is_empty() {
        return;
    }
    if !switch.names.iter().any(|name| name == NAME) {
        if !pending.0.iter().any(|request| request.name == NAME) {
            pending.0.push(WorkspaceRequest {
                name: NAME.into(),
                hidden: false,
                tree: DockTree::horizontal(
                    DockTree::tabs(&["hierarchy", "assets"]),
                    DockTree::horizontal(
                        DockTree::tabs(&["viewport", "game"]),
                        DockTree::tabs(&["inspector", "history", "console"]),
                        0.72,
                    ),
                    0.18,
                ),
            });
        }
        return;
    }
    // Only take over the default scene view. Honor a manual switch thereafter.
    *opened = true;
    if switch.active.as_deref() == Some("Scene") && switch.requested.is_none() {
        switch.requested = Some(NAME.into());
    }
}

/// A level owns one native catalog and one player start. Do not let a
/// deep clone manufacture 20,000 mesh copies under a second, inert root.
fn allow_duplicate(world: &mut World, sources: &[Entity]) -> bool {
    let mut pending = sources.to_vec();
    while let Some(entity) = pending.pop() {
        let message = if world.get::<LevelPreview>(entity).is_some() {
            "Use Save As to make a copy of the Zombies map."
        } else if world.get::<PlayerStart>(entity).is_some() {
            "A Zombies map has one player start. Move the existing flag."
        } else if world
            .get::<MapGroup>(entity)
            .is_some_and(MapGroup::is_collection_root)
        {
            "Choose a numbered group or individual meshes to duplicate."
        } else {
            if let Some(children) = world.get::<Children>(entity) {
                pending.extend(children.iter());
            }
            continue;
        };
        world
            .get_resource_or_insert_with(renzora_shell_api::Toasts::default)
            .warning(message);
        return false;
    }
    true
}

fn register_starter(
    project: Option<Res<CurrentProject>>,
    mut registry: ResMut<SceneStarterRegistry>,
    notices: Option<ResMut<renzora_shell_api::Toasts>>,
) {
    let Some(project) = project else { return };
    if project.is_changed() && is_origins_project(&project) {
        if project.is_added()
            && !renzora_origins::has_export(&project.path)
            && let Some(mut notices) = notices
        {
            notices.warning("Missing Origins assets. Export the game, then open target/assets with cargo origins editor.");
        }
        registry.register(SceneStarter {
            id: "origins_zombies",
            title: "Origins Zombies",
            description: "Start a map variant with the exported level and player start",
            icon: "map-trifold",
            produces: &[],
            spawn_fn: start_map,
        });
    }
}

/// Give the author a clear view of the feet and the forward direction.
/// Selection and navigation are editor state and never move the player.
fn find_start(world: &mut World) {
    let Ok((entity, start)) = world
        .query_filtered::<(Entity, &GlobalTransform), With<PlayerStart>>()
        .single(world)
    else {
        return;
    };
    let target = start.translation();
    world.resource::<EditorSelection>().set(Some(entity));
    if !target.is_finite() {
        return;
    }
    // A singular or sheared parent cannot be decomposed reliably. Match the
    // game's forward axis and still let an invalid marker be selected for repair.
    let yaw = renzora_origins::spawn::heading(start).unwrap_or_default();
    let offset = Quat::from_rotation_y(yaw) * Vec3::new(0., 1.5, 2.);
    world.insert_resource(CameraViewRequest::LookAt {
        eye: target + offset,
        target,
    });
}

fn start_map(world: &mut World) {
    if !editing_scene(world) {
        return;
    }
    if world
        .get_resource::<CurrentProject>()
        .is_some_and(|project| !is_origins_project(project))
    {
        world
            .get_resource_or_insert_with(renzora_shell_api::Toasts::default)
            .warning("Open an exported Zombies project before starting a map.");
        return;
    }
    if world
        .query_filtered::<Entity, With<LevelPreview>>()
        .iter(world)
        .next()
        .is_some()
    {
        return;
    }
    let level = world
        .spawn((
            Name::new("origins_level"),
            LevelPreview,
            Transform::IDENTITY,
            Visibility::Inherited,
        ))
        .id();
    let eye = Vec3::new(69.9008, -7.72087, -140.8016);
    let camera = world
        .spawn((
            Name::new("origins_camera"),
            SceneCamera,
            DefaultCamera,
            Camera3d::default(),
            Camera {
                is_active: false,
                ..default()
            },
            Transform::from_translation(eye).looking_to(Vec3::Z, Vec3::Y),
        ))
        .id();
    renzora_undo::record_spawned(world, &[level, camera], "Create Origins map");
    world.insert_resource(CameraViewRequest::LookAt {
        eye: eye + Vec3::Z,
        target: eye + 4.0 * Vec3::Z,
    });
}

#[cfg(test)]
mod tests {
    mod history;

    use super::*;

    #[test]
    fn map_workspace_waits_for_the_shell_and_switches_only_once() {
        let mut app = App::new();
        app.init_resource::<PendingWorkspaces>()
            .init_resource::<WorkspaceSwitch>()
            .add_systems(Update, open_map_workspace);
        app.update();
        assert!(app.world().resource::<PendingWorkspaces>().0.is_empty());
        let mut ribbon = app.world_mut().resource_mut::<WorkspaceSwitch>();
        ribbon.names.push("Scene".into());
        ribbon.active = Some("Scene".into());
        app.update();
        let layouts = app.world_mut().resource_mut::<PendingWorkspaces>().drain();
        assert_eq!(layouts.len(), 1);
        let mut visible = std::collections::HashSet::new();
        layouts[0].tree.active_tab_ids(&mut visible);
        assert_eq!(
            visible,
            ["hierarchy", "viewport", "inspector"]
                .map(String::from)
                .into()
        );
        app.world_mut()
            .resource_mut::<WorkspaceSwitch>()
            .names
            .push(layouts[0].name.clone());
        app.update();
        let mut ribbon = app.world_mut().resource_mut::<WorkspaceSwitch>();
        assert_eq!(ribbon.take_request().as_deref(), Some("Origins"));
        app.update();
        assert!(
            app.world()
                .resource::<WorkspaceSwitch>()
                .requested
                .is_none()
        );
    }

    #[test]
    fn starter_builds_a_map_and_flag_navigates_without_moving_the_player() {
        let mut app = App::new();
        app.init_resource::<EditorSelection>()
            .init_resource::<UndoStacks>()
            .add_plugins(OriginsEditorPlugin);
        app.update();
        let starter = |app: &App| {
            app.world()
                .resource::<SceneStarterRegistry>()
                .get("origins_zombies")
                .map(|s| s.spawn_fn)
        };
        assert!(starter(&app).is_none());
        let manifest =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../project/project.toml");
        app.insert_resource(renzora_project_api::open_project(&manifest).unwrap());
        app.update();
        let spawn = starter(&app).unwrap();
        let world = app.world_mut();
        spawn(world);
        assert!(world.query::<&LevelPreview>().single(world).is_ok());
        let camera = world
            .query_filtered::<&Camera, (With<DefaultCamera>, With<SceneCamera>)>()
            .single(world)
            .unwrap();
        assert!(!camera.is_active);
        let position = Vec3::new(10., 2., 6.);
        let player = world
            .spawn((PlayerStart, GlobalTransform::from_translation(position)))
            .id();
        find_start(world);
        assert_eq!(world.resource::<EditorSelection>().get(), Some(player));
        assert!(
            matches!(world.resource::<CameraViewRequest>(), CameraViewRequest::LookAt {target, ..} if *target == position)
        );
        assert_eq!(
            world.get::<GlobalTransform>(player).unwrap().translation(),
            position
        );
    }
}
