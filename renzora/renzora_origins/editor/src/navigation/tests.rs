use super::*;
use renzora_editor_api::ToolbarRegistry;
use renzora_shell_api::undo::{UndoStacks, redo_once, undo_once};

#[test]
fn route_tools_stay_hidden_until_the_user_opens_a_loaded_map() {
    let mut app = App::new();
    install(&mut app);
    app.update();
    let world = app.world();
    let tools = world.resource::<ToolbarRegistry>();
    let paths = tools.entries().iter().filter(|entry| entry.id.starts_with("origins.")).collect::<Vec<_>>();
    assert!(paths.iter().any(|entry| entry.id == "origins.zombie_paths"));
    assert!(paths.iter().all(|entry| !(entry.visible)(world)));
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
fn play_or_simulate_cannot_modify_saved_routes() {
    let mut world = World::new();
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
