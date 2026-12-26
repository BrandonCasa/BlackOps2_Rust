//! Exercise the same commands and BSN snapshots as the editor, without a window.
use crate::{OriginsEditorPlugin, find_start, start_map};
use bevy::prelude::*;
use renzora_editor_api::EditorSelection;
use renzora_engine::scene_io;
use renzora_origins::{LevelPreview, MapGroup, PlayerStart, SourceMesh};
use renzora_project_api::CameraViewRequest;
use renzora_scene_api::{DefaultCamera, SceneCamera, SceneEntityId, SiblingIndex};
use renzora_shell_api::{
    DocumentTabState,
    undo::{UndoContext, UndoStacks, redo_once, undo_once},
};
use renzora_undo::duplicate_entities_with_undo;

fn editor() -> App {
    let mut app = App::new();
    app.init_resource::<EditorSelection>()
        .init_resource::<UndoStacks>()
        .init_resource::<DocumentTabState>()
        .register_type::<Name>()
        .register_type::<Transform>()
        .register_type::<ChildOf>()
        .register_type::<Visibility>()
        .register_type::<SceneEntityId>()
        .register_type::<SiblingIndex>()
        .register_type::<LevelPreview>()
        .register_type::<MapGroup>()
        .register_type::<SourceMesh>()
        .register_type::<PlayerStart>()
        .register_type::<SceneCamera>()
        .register_type::<DefaultCamera>()
        .add_plugins((TransformPlugin, OriginsEditorPlugin));
    app
}

fn single<T: Component>(world: &mut World) -> Entity {
    world
        .query_filtered::<Entity, With<T>>()
        .single(world)
        .unwrap()
}

fn assert_copy(world: &World, level: Entity, copy: Entity) {
    assert_eq!(world.get::<ChildOf>(copy).unwrap().parent(), level);
    assert!(world.get::<Children>(level).unwrap().contains(&copy));
    // A duplicated folder must not claim the original export block.
    assert!(world.get::<MapGroup>(copy).is_none());
    let children = world.get::<Children>(copy).unwrap();
    assert_eq!(children.len(), 2);
    for (key, position) in [
        (SourceMesh::ModelCopy(7), Vec3::X),
        (SourceMesh::SurfaceCopy(31), Vec3::Z),
    ] {
        let item = children
            .iter()
            .find(|&e| world.get::<SourceMesh>(e) == Some(&key))
            .unwrap();
        assert_eq!(world.get::<ChildOf>(item).unwrap().parent(), copy);
        assert_eq!(world.get::<Transform>(item).unwrap().translation, position);
    }
}

#[test]
fn duplicate_cannot_clone_the_export_or_a_second_start_even_via_a_parent() {
    let mut app = editor();
    let world = app.world_mut();
    let parent = world.spawn(Name::new("user_folder")).id();
    let level = world.spawn((LevelPreview, ChildOf(parent))).id();
    let flag = world.spawn((PlayerStart, ChildOf(level))).id();
    let mesh = world.spawn((SourceMesh::Surface(8), ChildOf(level))).id();
    world.resource::<EditorSelection>().set(Some(flag));
    for selection in [&[level][..], &[flag], &[parent], &[mesh, flag]] {
        assert!(duplicate_entities_with_undo(world, selection).is_empty());
        assert_eq!(world.resource::<EditorSelection>().get(), Some(flag));
    }
    assert!(!world.resource::<UndoStacks>().scene_edited);
    assert!(!undo_once(world));
    start_map(world);
    assert_eq!(single::<LevelPreview>(world), level);
    assert_eq!(single::<SourceMesh>(world), mesh);
}

#[test]
fn duplicate_snapshots_the_copy_roles_and_restores_both_sides_of_the_hierarchy() {
    let mut app = editor();
    let world = app.world_mut();
    // Start with an authored map group from disk. Its private export identity
    // must survive on the original alone when Duplicate deep-clones it.
    scene_io::load_scene_from_string(
        world,
        r#"// renzora interim bsn v1
entity 4294923546 {
    bevy_ecs::name::Name: "static_models_00000_00127",
    origins::MapGroup: (models:true,block:Some(0)),
}
"#,
    );
    let group = single::<MapGroup>(world);
    let level = world
        .spawn((
            Name::new("origins_level"),
            LevelPreview,
            Transform::IDENTITY,
        ))
        .id();
    world
        .entity_mut(group)
        .insert((ChildOf(level), Transform::IDENTITY));
    let model = world
        .spawn((
            Name::new("hook"),
            SourceMesh::Model(7),
            Transform::from_translation(Vec3::X),
            ChildOf(group),
        ))
        .id();
    world.spawn((
        Name::new("wall"),
        SourceMesh::Surface(31),
        Transform::from_translation(Vec3::Z),
        ChildOf(group),
    ));
    let originals = scene_io::saveable_entities(world);
    scene_io::assign_scene_entity_ids(world, &originals);

    let copies = duplicate_entities_with_undo(world, &[group]);
    assert_eq!(world.resource::<EditorSelection>().get_all(), copies);
    assert!(std::mem::take(
        &mut world.resource_mut::<UndoStacks>().scene_edited
    ));
    let copy = copies[0];
    assert_copy(world, level, copy);
    let snapshot = scene_io::snapshot_entity_subtrees(world, &[copy]).unwrap();
    assert!(snapshot.contains("origins::SourceMesh: ModelCopy(7)"));
    assert!(snapshot.contains("origins::SourceMesh: SurfaceCopy(31)"));
    assert!(!snapshot.contains("origins::MapGroup:"));

    assert!(undo_once(world));
    assert!(std::mem::take(
        &mut world.resource_mut::<UndoStacks>().scene_edited
    ));
    assert!(world.get_entity(copy).is_err());
    assert!(world.resource::<EditorSelection>().get_all().is_empty());
    assert_eq!(world.get::<SourceMesh>(model), Some(&SourceMesh::Model(7)));
    assert_eq!(scene_io::saveable_entities(world).len(), originals.len());
    assert!(redo_once(world));
    assert!(world.resource::<UndoStacks>().scene_edited);
    let restored = world.resource::<EditorSelection>().get().unwrap();
    assert_ne!(restored, copy);
    assert_copy(world, level, restored);

    // The on-disk save path resolves cloned scene IDs. The tab snapshot
    // must also preserve the restored children and their copy identities.
    assert_eq!(world.resource::<scene_io::SceneSaveFilters>().0.len(), 1);
    let saved = scene_io::saveable_entities(world);
    scene_io::assign_scene_entity_ids(world, &saved);
    assert_ne!(
        world.get::<SceneEntityId>(group),
        world.get::<SceneEntityId>(restored)
    );
    let bsn = scene_io::serialize_scene_to_string(world).unwrap();
    let mut reopened = editor();
    let world = reopened.world_mut();
    scene_io::load_scene_from_string(world, &bsn);
    let level = single::<LevelPreview>(world);
    let original = single::<MapGroup>(world);
    let copy = world
        .get::<Children>(level)
        .unwrap()
        .iter()
        .find(|&e| e != original)
        .unwrap();
    assert_copy(world, level, copy);
}

#[test]
fn starter_history_restores_the_camera_and_the_saved_flag_still_navigates() {
    let mut app = editor();
    let world = app.world_mut();
    start_map(world);
    let level = single::<LevelPreview>(world);
    let camera = single::<DefaultCamera>(world);
    let pose = *world.get::<Transform>(camera).unwrap();
    // The map populates this child after the starter has recorded its roots.
    let feet = Vec3::new(5., 1., -2.);
    let start = world
        .spawn((
            Name::new("player_start"),
            PlayerStart,
            Transform::from_translation(feet),
            ChildOf(level),
        ))
        .id();
    let bsn = scene_io::serialize_scene_to_string(world).unwrap();
    assert!(undo_once(world));
    for entity in [camera, level, start] {
        assert!(world.get_entity(entity).is_err());
    }
    assert!(redo_once(world));
    let camera = single::<DefaultCamera>(world);
    assert_eq!(single::<SceneCamera>(world), camera);
    assert_eq!(world.get::<Transform>(camera), Some(&pose));
    assert_ne!(single::<LevelPreview>(world), level);

    let mut reopened = editor();
    scene_io::load_scene_from_string(reopened.world_mut(), &bsn);
    reopened.update();
    let world = reopened.world_mut();
    let start = single::<PlayerStart>(world);
    let level = single::<LevelPreview>(world);
    assert_eq!(world.get::<ChildOf>(start).unwrap().parent(), level);
    find_start(world);
    assert_eq!(world.resource::<EditorSelection>().get(), Some(start));
    assert!(matches!(world.resource::<CameraViewRequest>(),
        CameraViewRequest::LookAt { target, .. } if *target == feet));
}

#[test]
fn redo_restores_the_edited_copy_without_moving_its_source() {
    for saved in [false, true] {
        let mut app = editor();
        let world = app.world_mut();
        let moved = Transform::from_xyz(3., 2., 1.);
        let source = world
            .spawn((Name::new("bench"), SourceMesh::ModelCopy(4), moved))
            .id();
        if saved {
            scene_io::assign_scene_entity_ids(world, &[source]);
        }
        let copy = duplicate_entities_with_undo(world, &[source])[0];
        let id = *world.get::<SceneEntityId>(copy).unwrap();
        assert_ne!(world.get::<SceneEntityId>(source), Some(&id));
        crate::placements::set_pose(world, copy, Transform::IDENTITY);
        assert!(undo_once(world));
        assert_eq!(world.get::<Transform>(copy), Some(&moved));
        assert!(undo_once(world));
        assert!(world.get_entity(copy).is_err());
        assert!(redo_once(world));
        let restored = world.resource::<EditorSelection>().get().unwrap();
        assert_ne!(restored, copy);
        assert_eq!(world.get::<SceneEntityId>(restored), Some(&id));
        assert!(redo_once(world));
        assert_eq!(world.get::<Transform>(restored), Some(&Transform::IDENTITY));
        assert_eq!(world.get::<Transform>(source), Some(&moved));
    }
}

#[test]
fn undoing_a_delete_then_a_reset_rebinds_to_the_restored_mesh() {
    let mut app = editor();
    let world = app.world_mut();
    let before = Transform::from_xyz(7., 8., 9.);
    let entity = world
        .spawn((Name::new("wall"), SourceMesh::Surface(17), before))
        .id();
    crate::placements::set_pose(world, entity, Transform::IDENTITY);
    renzora_undo::delete_entities_with_undo(world, &[entity]);
    assert!(undo_once(world));
    let restored = single::<SourceMesh>(world);
    assert_ne!(restored, entity);
    assert!(undo_once(world));
    assert_eq!(world.get::<Transform>(restored), Some(&before));
    assert!(redo_once(world));
    assert_eq!(world.get::<Transform>(restored), Some(&Transform::IDENTITY));
    assert!(redo_once(world));
    assert!(world.get_entity(restored).is_err());
}

#[test]
fn a_queued_map_edit_cannot_write_an_asset_tabs_history() {
    let mut app = editor();
    let world = app.world_mut();
    let entity = world
        .spawn((SourceMesh::Model(4), Transform::IDENTITY))
        .id();
    world.resource_mut::<UndoStacks>().active = UndoContext::MaterialGraph("stone".into());
    crate::placements::set_pose(world, entity, Transform::from_xyz(1., 0., 2.));
    start_map(world);
    assert_eq!(world.get::<Transform>(entity), Some(&Transform::IDENTITY));
    assert!(world.query::<&LevelPreview>().iter(world).next().is_none());
    assert!(!undo_once(world));
    assert!(!world.resource::<UndoStacks>().can_undo(&UndoContext::Scene));

    world.resource_mut::<UndoStacks>().active = UndoContext::Scene;
    world.resource_mut::<DocumentTabState>().tabs[0].kind = renzora_shell_api::DocTabKind::Material;
    crate::placements::set_pose(world, entity, Transform::from_xyz(1., 0., 2.));
    assert_eq!(world.get::<Transform>(entity), Some(&Transform::IDENTITY));
    assert!(!undo_once(world));
}

#[test]
fn an_invalid_player_start_is_selectable_without_poisoning_the_camera() {
    let mut app = editor();
    let world = app.world_mut();
    let flag = world
        .spawn((
            PlayerStart,
            GlobalTransform::from(Transform::from_scale(Vec3::ZERO)),
        ))
        .id();
    find_start(world);
    assert!(
        matches!(world.remove_resource::<CameraViewRequest>(), Some(CameraViewRequest::LookAt {eye, ..}) if eye.is_finite())
    );
    world
        .entity_mut(flag)
        .insert(GlobalTransform::from_translation(Vec3::splat(f32::NAN)));
    world.resource::<EditorSelection>().clear();
    find_start(world);
    assert_eq!(world.resource::<EditorSelection>().get(), Some(flag));
    assert!(!world.contains_resource::<CameraViewRequest>());
}

#[test]
fn resetting_a_moved_mesh_is_one_undo_step_and_preserves_customization() {
    let mut app = editor();
    let world = app.world_mut();
    let parent = world
        .spawn((Name::new("new_room"), Transform::from_xyz(7., 0., 1.)))
        .id();
    let moved = Transform::from_xyz(1., 3., 4.).with_scale(Vec3::splat(1.5));
    let entity = world
        .spawn((
            Name::new("custom_bench"),
            ChildOf(parent),
            SourceMesh::ModelCopy(3),
            moved,
            Visibility::Hidden,
        ))
        .id();
    let original = Transform::from_xyz(10., 0., 12.);
    crate::placements::set_pose(world, entity, original);
    crate::placements::set_pose(world, entity, original);
    assert_eq!(world.get::<Transform>(entity), Some(&original));
    assert!(undo_once(world));
    assert_eq!(world.get::<Transform>(entity), Some(&moved));
    assert!(redo_once(world));
    assert_eq!(world.get::<Transform>(entity), Some(&original));
    assert_eq!(world.get::<Name>(entity).unwrap().as_str(), "custom_bench");
    assert_eq!(world.get::<ChildOf>(entity).unwrap().parent(), parent);
    assert_eq!(world.get::<Visibility>(entity), Some(&Visibility::Hidden));
    assert_eq!(
        world.get::<SourceMesh>(entity),
        Some(&SourceMesh::ModelCopy(3))
    );
}

#[test]
fn deleting_in_an_untitled_scene_can_be_undone_after_its_first_save() {
    let mut app = editor();
    let world = app.world_mut();
    let source = world
        .spawn((Name::new("wall"), SourceMesh::Surface(17)))
        .id();
    renzora_undo::delete_entities_with_undo(world, &[source]);
    world.resource_mut::<DocumentTabState>().tabs[0].scene_path = Some("scenes/new.bsn".into());
    assert!(undo_once(world));
    let restored = single::<SourceMesh>(world);
    assert_eq!(
        world.get::<SourceMesh>(restored),
        Some(&SourceMesh::Surface(17))
    );
    assert!(redo_once(world));
    assert!(world.get_entity(restored).is_err());
}

#[test]
fn one_gizmo_drag_survives_delete_and_restore_of_part_of_the_selection() {
    let mut app = editor();
    let world = app.world_mut();
    let moved = Transform::from_xyz(2., 1., 3.);
    let a = world.spawn((Name::new("a"), moved)).id();
    let b = world.spawn((Name::new("b"), moved)).id();
    renzora_undo::record_transforms(
        world,
        "Transform",
        vec![
            (a, Transform::IDENTITY, moved),
            (b, Transform::IDENTITY, moved),
        ],
    );
    renzora_undo::delete_entities_with_undo(world, &[b]);
    assert!(undo_once(world));
    let restored = world.resource::<EditorSelection>().get().unwrap();
    assert_ne!(restored, b);
    assert!(undo_once(world));
    for entity in [a, restored] {
        assert_eq!(world.get::<Transform>(entity), Some(&Transform::IDENTITY));
    }
    assert!(redo_once(world));
    for entity in [a, restored] {
        assert_eq!(world.get::<Transform>(entity), Some(&moved));
    }
    assert!(redo_once(world));
    assert!(world.get_entity(restored).is_err());
}

#[test]
fn duplicate_then_delete_tracks_the_restored_copy_through_both_commands() {
    let mut app = editor();
    let world = app.world_mut();
    let source = world.spawn((Name::new("bench"), SourceMesh::Model(4))).id();
    let copy = duplicate_entities_with_undo(world, &[source])[0];
    let id = *world.get::<SceneEntityId>(copy).unwrap();
    renzora_undo::delete_entities_with_undo(world, &[copy]);

    assert!(undo_once(world));
    let restored = world.resource::<EditorSelection>().get().unwrap();
    assert_ne!(restored, copy);
    assert_eq!(world.get::<SceneEntityId>(restored), Some(&id));
    assert!(undo_once(world));
    assert_eq!(single::<SourceMesh>(world), source);
    assert!(world.resource::<EditorSelection>().get_all().is_empty());

    assert!(redo_once(world));
    let recreated = world.resource::<EditorSelection>().get().unwrap();
    assert_ne!(recreated, restored);
    assert_eq!(world.get::<SceneEntityId>(recreated), Some(&id));
    assert!(redo_once(world));
    assert_eq!(single::<SourceMesh>(world), source);
    assert!(world.resource::<EditorSelection>().get_all().is_empty());
}
