use super::*;
use renzora_editor_api::ToolbarRegistry;
use renzora_project_api::PlayModeState;
use renzora_scene_api::SceneEntityId;
use renzora_shell_api::DocumentTabState;
use renzora_shell_api::undo::{UndoStacks, redo_once, undo_once};

#[test]
fn route_tools_stay_hidden_until_the_user_opens_a_loaded_map() {
    let mut app = App::new();
    install(&mut app);
    app.update();
    let world = app.world();
    assert!(
        world
            .resource::<renzora_editor_api::NativeInspectorRegistry>()
            .get("origins.zombie_paths")
            .is_some()
    );
    let tools = world.resource::<ToolbarRegistry>();
    let paths = tools
        .entries()
        .iter()
        .filter(|entry| entry.id.starts_with("origins."))
        .collect::<Vec<_>>();
    assert!(paths.iter().any(|entry| entry.id == "origins.zombie_paths"));
    assert!(paths.iter().all(|entry| !(entry.visible)(world)));
}

#[test]
fn framing_prefers_a_clear_side_and_keeps_the_camera_inside_narrow_rooms() {
    let node = Vec3::new(68.2752, -8.232648, -136.5504);
    let eye = frame_eye(node, |ray, _| (ray.direction.z > 0.).then_some(0.5));
    assert!(eye.x > node.x && eye.y > node.y);
    assert_eq!(eye.z, node.z);
    let eye = frame_eye(node, |ray, _| {
        Some(if ray.direction.x < 0. { 1.5 } else { 0.5 })
    });
    assert!(eye.x < node.x && eye.distance(node) < 1.5);
}

#[test]
fn finder_text_lives_only_in_the_native_widget() {
    use renzora_ui::{font::EmberFonts, widgets::EmberTextInput};
    let mut app = App::new();
    install(&mut app);
    app.init_resource::<UndoStacks>()
        .insert_resource(EmberFonts {
            ui: default(),
            phosphor: default(),
            mono: default(),
            default_ui: default(),
            default_mono: default(),
        });
    let world = app.world_mut();
    let map = world.spawn(LevelPreview).id();
    let drawer = world
        .resource::<renzora_editor_api::NativeInspectorRegistry>()
        .get("origins.zombie_paths")
        .unwrap();
    let ui = drawer(world, map);
    let input = world
        .query_filtered::<Entity, With<EmberTextInput>>()
        .single(world)
        .unwrap();
    world.get_mut::<EmberTextInput>(input).unwrap().value = "2206".into();
    assert!(world.get::<ZombiePaths>(map).is_none());
    assert!(!undo_once(world));
    world.despawn(ui);
    assert!(world.get::<EmberTextInput>(input).is_none());
    assert!(world.get::<LevelPreview>(map).is_some());
}

#[test]
fn the_finder_accepts_stable_ids_without_guessing_between_native_and_custom_nodes() {
    let ids = [
        "node.native.2206",
        "node.native.1",
        "node.editor.000001",
        "node.editor.000500",
    ];
    let lookup = |s: &str| inspector::resolve(s, ids.into_iter());
    assert_eq!(lookup(" 2206 ").unwrap(), "node.native.2206");
    assert_eq!(lookup("node.native.1").unwrap(), "node.native.1");
    assert_eq!(lookup("node.editor.000001").unwrap(), "node.editor.000001");
    assert_eq!(lookup("500").unwrap(), "node.editor.000500");
    let error = lookup("1").unwrap_err();
    assert!(error.contains("node.native.1") && error.contains("node.editor.000001"));
    for missing in [
        "",
        "  ",
        "0",
        "220",
        "node.native.2",
        "node.editor.1",
        "-1",
        "22.06",
    ] {
        assert!(lookup(missing).is_err());
    }
}

#[test]
fn restoring_paths_is_a_single_undoable_scene_action_even_if_collision_is_unavailable() {
    let mut world = World::new();
    world.init_resource::<UndoStacks>();
    let level = world.spawn((LevelPreview, ZombiePaths::default())).id();
    let another = world.spawn((LevelPreview, ZombiePaths::default())).id();
    restore(&mut world, level);
    assert!(world.get::<ZombiePaths>(level).is_none());
    assert!(world.get::<ZombiePaths>(another).is_some());
    assert!(undo_once(&mut world));
    assert!(world.get::<ZombiePaths>(level).is_some());
    assert!(!undo_once(&mut world));
    assert!(redo_once(&mut world));
    assert!(world.get::<ZombiePaths>(level).is_none());
    assert!(world.get::<LevelPreview>(level).is_some());
}

#[test]
fn native_delete_undo_then_path_undo_and_redo_follow_the_restored_map_only() {
    let mut app = App::new();
    app.init_resource::<UndoStacks>()
        .init_resource::<DocumentTabState>()
        .init_resource::<EditorSelection>()
        .register_type::<Name>()
        .register_type::<SceneEntityId>()
        .register_type::<LevelPreview>()
        .register_type::<ZombiePaths>();
    let world = app.world_mut();
    let level = world
        .spawn((
            Name::new("origins_level"),
            LevelPreview,
            ZombiePaths::default(),
        ))
        .id();
    history::record::<ZombiePaths>(world, level, None, "Edit zombie paths");
    let map = *world.get::<SceneEntityId>(level).unwrap();
    renzora_undo::delete_entities_with_undo(world, &[level]);
    assert!(world.get_entity(level).is_err());
    assert!(undo_once(world));
    let restored = world
        .query_filtered::<Entity, With<LevelPreview>>()
        .single(world)
        .unwrap();
    assert_ne!(restored, level);
    assert_eq!(world.get::<SceneEntityId>(restored), Some(&map));
    assert!(world.get::<ZombiePaths>(restored).is_some());
    assert!(undo_once(world));
    assert!(world.get::<ZombiePaths>(restored).is_none());
    assert!(redo_once(world));
    assert!(world.get::<ZombiePaths>(restored).is_some());
    assert!(redo_once(world));
    assert!(world.get_entity(restored).is_err());
    assert!(undo_once(world));

    // The reopened copy may have both the same SceneEntityId and the
    // same paths. A different tab must never inherit the old command.
    let again = world
        .query_filtered::<Entity, With<LevelPreview>>()
        .single(world)
        .unwrap();
    world.despawn(again);
    let copy = world
        .spawn((LevelPreview, map, ZombiePaths::default()))
        .id();
    let mut tabs = world.resource_mut::<DocumentTabState>();
    let index = tabs.add_tab("Copy".into(), Some("scenes/copy.bsn".into()));
    tabs.active_tab = index;
    assert!(undo_once(world));
    assert!(world.get::<ZombiePaths>(copy).is_some());
}

#[test]
fn a_map_restored_in_the_same_tab_must_still_match_the_document_and_saved_paths() {
    for changed_file in [true, false] {
        let mut world = World::new();
        world.init_resource::<UndoStacks>();
        world.init_resource::<DocumentTabState>();
        let level = world.spawn((LevelPreview, ZombiePaths::default())).id();
        restore(&mut world, level);
        let id = *world.get::<SceneEntityId>(level).unwrap();
        world.despawn(level);
        let restored = world.spawn((LevelPreview, id)).id();
        if changed_file {
            world.resource_mut::<DocumentTabState>().tabs[0].scene_path =
                Some("scenes/copy.bsn".into());
            assert!(undo_once(&mut world));
            assert!(world.get::<ZombiePaths>(restored).is_none());
        } else {
            world.entity_mut(restored).insert(ZombiePaths::default());
            world.remove_resource::<Toasts>();
            assert!(undo_once(&mut world));
            assert!(world.contains_resource::<Toasts>());
            assert!(world.get::<ZombiePaths>(restored).is_some());
        }
    }
}

#[test]
fn play_or_simulate_cannot_modify_saved_routes() {
    let mut world = World::new();
    world.init_resource::<UndoStacks>();
    let level = world.spawn((LevelPreview, ZombiePaths::default())).id();
    let mut play = PlayModeState::default();
    play.request_simulate = true;
    world.insert_resource(play);
    restore(&mut world, level);
    assert!(world.get::<ZombiePaths>(level).is_some());
    {
        let mut play = world.resource_mut::<PlayModeState>();
        play.request_simulate = false;
        play.game_launched = true;
    }
    restore(&mut world, level);
    assert!(world.get::<ZombiePaths>(level).is_some());
}
