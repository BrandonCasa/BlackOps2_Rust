use super::*;
use renzora_bsn::{
    DynamicSceneBuilder,
    bsn::{BsnSerializer, SceneSerializer},
};

#[test]
fn brush_scales_and_rotates_around_its_local_pivot() {
    let bounds = Aabb::from_min_max(Vec3::new(200., 800., 10.), Vec3::new(220., 820., 40.));
    let draw = Draw::surface(Entity::PLACEHOLDER, &bounds);
    let origin = Vec3::from(bounds.center);
    let pose = Transform::from_xyz(-7., 4., 86.)
        .with_rotation(Quat::from_rotation_y(1.5))
        .with_scale(Vec3::new(1., 2., 3.));
    let native = draw.native_pose(pose);
    for delta in [Vec3::ZERO, Vec3::X * 8., Vec3::Y * 3., Vec3::Z * 2.] {
        let expected = pose.transform_point(source_frame().transform_vector3(delta));
        assert!(
            native
                .transform_point(origin + delta)
                .abs_diff_eq(expected, 0.0001)
        );
    }
}

#[test]
fn scaled_groups_keep_model_and_bsp_draws_aligned_with_picking() {
    use crate::rendering::world::{WorldSurfaceLighting, apply_scaled_parents};

    let mut app = App::new();
    app.add_plugins(TransformPlugin).add_systems(
        PostUpdate,
        (
            update_draws.before(TransformSystems::Propagate),
            apply_scaled_parents.after(TransformSystems::Propagate),
        ),
    );
    let world = app.world_mut();
    let parent = world
        .spawn(Transform::from_xyz(2., 3., 4.).with_scale(Vec3::new(2., 1., 0.5)))
        .id();
    let pose = Transform::from_xyz(3., 1., -2.).with_rotation(Quat::from_rotation_y(0.7));
    let frame = Transform::from_matrix(source_frame());
    let model = world
        .spawn((Transform::IDENTITY, Visibility::Inherited))
        .id();
    let material = world
        .spawn((ChildOf(model), frame, WorldSurfaceLighting(default())))
        .id();
    let bsp = world.spawn((frame, Visibility::Inherited)).id();
    let center = Vec3::new(200., 800., 10.);
    let bounds = Aabb::from_min_max(center - Vec3::ONE, center + Vec3::ONE);
    let mut proxy = |draw: Draw| {
        world
            .spawn((
                ChildOf(parent),
                pose,
                Visibility::Inherited,
                Bound {
                    source: draw.entity,
                    draw,
                },
            ))
            .id()
    };
    let prop = proxy(Draw::model(model, Transform::IDENTITY));
    let brush = proxy(Draw::surface(bsp, &bounds));
    app.update();
    let global = |entity| *app.world().get::<GlobalTransform>(entity).unwrap();
    for delta in [Vec3::ZERO, Vec3::X * 8., Vec3::Y * 3., Vec3::Z * 2.] {
        let point = source_frame().transform_vector3(delta);
        for (draw, picked) in [
            (
                global(material).transform_point(delta),
                global(prop).transform_point(point),
            ),
            (
                global(bsp).transform_point(center + delta),
                global(brush).transform_point(point),
            ),
        ] {
            assert!(draw.abs_diff_eq(picked, 0.0001), "{draw:?} != {picked:?}");
        }
    }
    app.world_mut()
        .entity_mut(prop)
        .insert(pose.with_scale(Vec3::new(1., 0., 1.)));
    app.update();
    assert_eq!(
        app.world().get::<Visibility>(model),
        Some(&Visibility::Hidden)
    );
    assert!(app.world().get::<ScaledParent>(model).is_none());
    assert!(
        app.world()
            .get::<GlobalTransform>(material)
            .unwrap()
            .to_matrix()
            .is_finite()
    );
    app.world_mut()
        .entity_mut(prop)
        .remove::<ChildOf>()
        .insert(Transform::IDENTITY);
    app.update();
    assert_eq!(
        app.world().get::<Visibility>(model),
        Some(&Visibility::Inherited)
    );
    assert!(app.world().get::<EditedPlacement>(model).is_none());
    assert_eq!(
        app.world().get::<GlobalTransform>(material),
        Some(&GlobalTransform::from(frame))
    );
}

#[test]
fn editing_a_generated_mesh_promotes_its_branch_and_undo_restores_its_draw() {
    let mut app = App::new();
    register(&mut app);
    app.add_observer(removed_placement)
        .add_observer(restored_placement)
        .add_systems(Update, (bind_items, update_draws).chain());
    let w = app.world_mut();
    let key = SourceMesh::Model(15);
    let target = w.spawn((Transform::IDENTITY, Visibility::Inherited)).id();
    let mut catalog = Catalog::default();
    catalog.items.insert(
        key,
        Item {
            draw: Draw::model(target, Transform::IDENTITY),
            bounds: default(),
            picking: default(),
        },
    );
    let root = w
        .spawn((
            LevelPreview,
            catalog,
            DeletedMeshes::default(),
            Visibility::Inherited,
        ))
        .id();
    let folder = w
        .spawn((
            MapGroup {
                models: true,
                block: None,
            },
            Generated::under(root, Name::new("props")),
            Transform::IDENTITY,
            Visibility::Inherited,
        ))
        .id();
    let item = w
        .spawn((
            key,
            Generated::under(folder, Name::new("bench")),
            Transform::IDENTITY,
            Visibility::Inherited,
        ))
        .id();
    app.update();
    let save = |app: &App| {
        let mut ids = vec![root, folder, item];
        retain_authored(app.world(), &mut ids);
        ids
    };
    assert_eq!(save(&app), vec![root]);
    let moved = Transform::from_xyz(2., 3., -4.);
    app.world_mut().entity_mut(item).insert(moved);
    assert_eq!(save(&app), vec![root, folder, item]);
    app.update();
    assert_eq!(app.world().get::<Transform>(target), Some(&moved));
    assert!(app.world().get::<EditedPlacement>(target).is_some());
    app.world_mut()
        .entity_mut(item)
        .insert((Transform::IDENTITY, Visibility::Hidden));
    app.update();
    assert_eq!(
        app.world().get::<Visibility>(target),
        Some(&Visibility::Hidden)
    );
    app.world_mut()
        .entity_mut(item)
        .insert(Visibility::Inherited);
    assert_eq!(save(&app), vec![root]);
    app.world_mut()
        .entity_mut(folder)
        .insert(Name::new("props_renamed"));
    assert_eq!(save(&app), vec![root, folder]);
    app.world_mut().despawn(item);
    assert_eq!(app.world().get::<DeletedMeshes>(root).unwrap().0, vec![key]);
    app.world_mut().spawn((
        key,
        ChildOf(folder),
        Name::new("bench"),
        Transform::IDENTITY,
        Visibility::Inherited,
    ));
    app.update();
    assert!(app.world().get::<DeletedMeshes>(root).unwrap().0.is_empty());
    assert!(app.world().get::<EditedPlacement>(target).is_none());
    assert_eq!(
        app.world().get::<Visibility>(target),
        Some(&Visibility::Inherited)
    );
}

#[test]
fn restore_deleted_source_recovers_the_original_and_survives_immediate_undo() {
    let mut app = App::new();
    register(&mut app);
    app.add_observer(removed_placement)
        .add_observer(restored_placement)
        .add_systems(Update, (bind_items, update_draws).chain());
    let source = Transform::from_xyz(2., -9., 8.);
    let key = SourceMesh::Model(152);
    let world = app.world_mut();
    let draw = world
        .spawn((
            Name::new("steel"),
            source,
            Visibility::Hidden,
            EditedPlacement,
        ))
        .id();
    let mut catalog = Catalog::default();
    catalog.items.insert(
        key,
        Item {
            draw: Draw::model(draw, source),
            picking: default(),
            bounds: default(),
        },
    );
    let root = world
        .spawn((LevelPreview, catalog, DeletedMeshes(vec![key])))
        .id();
    assert_eq!(key.source_name(world, root), Some("steel"));
    assert!(key.copy().restore(world, root).is_none());
    let first = key.restore(world, root).unwrap();
    assert!(key.restore(world, root).is_none());
    assert!(SourceMesh::deleted(world, root).is_empty());
    world.despawn(first); // Undo before the next bind_items.
    assert_eq!(SourceMesh::deleted(world, root), &[key]);
    let second = key.restore(world, root).unwrap();
    assert_eq!(world.get::<Name>(second).unwrap().as_str(), "steel_00152");
    let block = world.get::<ChildOf>(second).unwrap().parent();
    assert_eq!(world.get::<MapGroup>(block).unwrap().block, Some(128));
    assert_eq!(world.query::<&MapGroup>().iter(world).count(), 2);
    app.update();
    let world = app.world();
    assert_eq!(SourceMesh::original_pose(world, second), Some(source));
    assert_eq!(world.get::<Transform>(draw), Some(&source));
    assert_eq!(world.get::<Visibility>(draw), Some(&Visibility::Inherited));
    assert!(!world.entity(draw).contains::<EditedPlacement>());
    let mut ids = vec![root, block, second];
    retain_authored(world, &mut ids);
    assert_eq!(ids, vec![root]);
}

#[test]
fn copies_keep_their_source_even_when_cloned_again() {
    let mut world = World::new();
    for (source, expected) in [
        (SourceMesh::Model(4), SourceMesh::ModelCopy(4)),
        (SourceMesh::Surface(13), SourceMesh::SurfaceCopy(13)),
    ] {
        let original = world.spawn(source).id();
        let copy = world.entity_mut(original).clone_and_spawn();
        let another = world.entity_mut(copy).clone_and_spawn();
        assert_eq!(world.get::<SourceMesh>(original), Some(&source));
        assert_eq!(world.get::<SourceMesh>(copy), Some(&expected));
        assert_eq!(world.get::<SourceMesh>(another), Some(&expected));
        assert_eq!(expected.source(), source);
    }
    let start = world.spawn(PlayerStart).id();
    let clone = world.entity_mut(start).clone_and_spawn();
    assert!(world.get::<PlayerStart>(clone).is_none());
}

#[test]
fn physics_only_edits_and_authored_children_keep_the_branch_at_save_time() {
    use renzora_physics_api::physics::CollisionShapeData;
    let mut app = App::new();
    register(&mut app);
    app.register_type::<CollisionShapeData>();
    let world = app.world_mut();
    let root = world.spawn(LevelPreview).id();
    let mesh = world
        .spawn((
            Generated::under(root, Name::new("step")),
            Transform::IDENTITY,
            Visibility::Inherited,
            SourceMesh::Model(27),
        ))
        .id();
    let save = |world: &World| {
        let mut ids = vec![root, mesh];
        retain_authored(world, &mut ids);
        ids
    };
    assert_eq!(save(world), vec![root]);
    world.entity_mut(mesh).insert(CollisionShapeData::default());
    assert_eq!(save(world), vec![root, mesh]);
    world.entity_mut(mesh).remove::<CollisionShapeData>();
    assert_eq!(save(world), vec![root]);
    // Saving with a disabled plugin must preserve its opaque fields
    // even if the mesh it decorated is otherwise untouched.
    let blob = renzora_bsn::RawComponent {
        type_path: "example::LightSwitch".into(),
        bytes: vec![17, 5],
    };
    world
        .entity_mut(mesh)
        .insert(renzora_bsn::OrphanedRawComponents(vec![blob]));
    assert_eq!(save(world), vec![root, mesh]);
    let snapshot = DynamicSceneBuilder::from_world(world)
        .extract_entity(mesh)
        .build();
    assert_eq!(snapshot.entities[0].raw[0].bytes, vec![17, 5]);
    world
        .entity_mut(mesh)
        .remove::<renzora_bsn::OrphanedRawComponents>();
    assert_eq!(save(world), vec![root]);
    let child = world.spawn((ChildOf(mesh), Name::new("tool"))).id();
    let mut ids = vec![child, root, mesh];
    retain_authored(world, &mut ids);
    assert_eq!(ids, vec![child, root, mesh]);
}

#[test]
fn reparented_mesh_rebinds_after_the_old_level_is_removed_and_restored() {
    let mut app = App::new();
    app.add_systems(Update, (bind_items, update_draws).chain());
    let key = SourceMesh::Model(4);
    let catalog = |source| {
        let mut catalog = Catalog::default();
        catalog.items.insert(
            key,
            Item {
                draw: Draw::model(source, Transform::IDENTITY),
                picking: default(),
                bounds: default(),
            },
        );
        catalog
    };
    let world = app.world_mut();
    let old = world
        .spawn((Transform::IDENTITY, Visibility::Inherited))
        .id();
    let level = world
        .spawn((LevelPreview, catalog(old), DeletedMeshes::default()))
        .id();
    let custom = world.spawn(Name::new("custom")).id();
    let place = Transform::from_xyz(3., 4., 2.);
    let object = world
        .spawn((ChildOf(custom), key, place, Visibility::Inherited))
        .id();
    app.update();
    let world = app.world_mut();
    assert_eq!(world.get::<Bound>(object).unwrap().source, old);
    assert!(world.get::<SimplifiedMesh>(object).is_some());
    world.despawn(level);
    world.despawn(old);
    release_bindings(&mut world.commands());
    world.flush();
    assert!(world.get::<Bound>(object).is_none());
    assert!(world.get::<SimplifiedMesh>(object).is_none());
    assert!(world.get::<Aabb>(object).is_none());
    assert_eq!(world.get::<SourceMesh>(object), Some(&key));
    assert_eq!(world.get::<ChildOf>(object).unwrap().parent(), custom);
    let replacement = world
        .spawn((Transform::IDENTITY, Visibility::Inherited))
        .id();
    let restored = world
        .spawn((LevelPreview, catalog(replacement), DeletedMeshes::default()))
        .id();
    app.update();
    let world = app.world_mut();
    assert_eq!(world.get::<Bound>(object).unwrap().source, replacement);
    assert_eq!(world.get::<Transform>(replacement), Some(&place));
    release_bindings(&mut world.commands());
    world.flush();
    assert!(world.get::<Catalog>(restored).is_none());
    assert!(world.get::<DeletedMeshes>(restored).is_some());
}

#[test]
fn saved_deletions_hide_draws_without_a_proxy() {
    let mut world = World::new();
    let target = world
        .spawn((Transform::IDENTITY, Visibility::Inherited))
        .id();
    let key = SourceMesh::Surface(7);
    let mut catalog = Catalog::default();
    catalog.items.insert(
        key,
        Item {
            draw: Draw::surface(target, &Aabb::default()),
            bounds: default(),
            picking: default(),
        },
    );
    catalog.hide_deleted(&mut world.commands(), &DeletedMeshes(vec![key]));
    world.flush();
    assert_eq!(world.get::<Visibility>(target), Some(&Visibility::Hidden));
    assert!(world.get::<EditedPlacement>(target).is_some());
}

#[test]
fn hierarchy_eyes_follow_editor_and_game_policy_without_changing_authored_visibility() {
    use renzora_project_api::{CurrentProject, EditorSession};
    use renzora_scene_api::EditorHidden;

    let mut app = App::new();
    app.insert_resource(EditorSession(true))
        .insert_resource(CurrentProject {
            path: default(),
            config: default(),
        })
        .add_systems(Update, update_draws);
    let world = app.world_mut();
    let folder = world.spawn(Transform::IDENTITY).id();
    let target = world
        .spawn((Transform::IDENTITY, Visibility::Inherited))
        .id();
    let item = world
        .spawn((
            ChildOf(folder),
            Transform::IDENTITY,
            Visibility::Visible,
            Bound {
                source: target,
                draw: Draw::model(target, Transform::IDENTITY),
            },
        ))
        .id();
    let check = |app: &mut App, expected| {
        app.update();
        assert_eq!(app.world().get::<Visibility>(target), Some(&expected));
        assert_eq!(
            app.world().get::<Visibility>(item),
            Some(&Visibility::Visible)
        );
    };
    check(&mut app, Visibility::Inherited);
    app.world_mut().entity_mut(folder).insert(EditorHidden);
    check(&mut app, Visibility::Hidden);
    app.world_mut().entity_mut(folder).remove::<EditorHidden>();
    check(&mut app, Visibility::Inherited);
    app.world_mut().entity_mut(item).insert(EditorHidden);
    check(&mut app, Visibility::Hidden);
    app.world_mut().entity_mut(item).remove::<EditorHidden>();
    check(&mut app, Visibility::Inherited);

    app.insert_resource(EditorSession(false));
    app.world_mut().entity_mut(folder).insert(EditorHidden);
    check(&mut app, Visibility::Inherited);
    app.world_mut()
        .resource_mut::<CurrentProject>()
        .config
        .editor_hidden_in_game = true;
    check(&mut app, Visibility::Hidden);
    app.world_mut()
        .resource_mut::<CurrentProject>()
        .config
        .editor_hidden_in_game = false;
    check(&mut app, Visibility::Inherited);
}

#[test]
fn ordinary_ancestor_edits_reach_draws_on_the_first_frame_after_idle() {
    let mut app = App::new();
    app.add_plugins(TransformPlugin)
        .add_systems(PostUpdate, update_draws.before(TransformSystems::Propagate));
    let world = app.world_mut();
    let first = world
        .spawn((Transform::IDENTITY, Visibility::Inherited))
        .id();
    let second = world.spawn(Transform::from_xyz(12., 0., 0.)).id();
    let folder = world.spawn((ChildOf(first), Transform::IDENTITY)).id();
    // Leave a sibling behind when the edited branch moves away.
    world.spawn((ChildOf(first), Transform::IDENTITY));
    let target = world
        .spawn((Transform::IDENTITY, Visibility::Inherited))
        .id();
    // Game-side holders need only a binding, not an editor SourceMesh.
    world.spawn((
        ChildOf(folder),
        Transform::from_xyz(1., 0., 0.),
        Visibility::Inherited,
        Bound {
            source: target,
            draw: Draw::model(target, Transform::IDENTITY),
        },
    ));
    let position = |app: &App| {
        app.world()
            .get::<GlobalTransform>(target)
            .unwrap()
            .translation()
    };
    let last_write = |app: &App| {
        app.world()
            .entity(target)
            .get_ref::<Transform>()
            .unwrap()
            .last_changed()
    };
    for _ in 0..3 {
        app.update();
    }
    app.world_mut()
        .entity_mut(first)
        .insert(Transform::from_xyz(5., 0., 0.));
    app.update();
    assert_eq!(position(&app), Vec3::X * 6.);
    let written = last_write(&app);
    app.update();
    app.update();
    assert_eq!(last_write(&app), written);
    app.world_mut().entity_mut(first).insert(Visibility::Hidden);
    app.update();
    assert_eq!(
        app.world().get::<Visibility>(target),
        Some(&Visibility::Hidden)
    );
    app.update();
    app.world_mut().entity_mut(folder).insert(ChildOf(second));
    app.update();
    assert_eq!(position(&app), Vec3::X * 13.);
    assert_eq!(
        app.world().get::<Visibility>(target),
        Some(&Visibility::Inherited)
    );
    let written = last_write(&app);
    app.update();
    app.world_mut()
        .entity_mut(first)
        .insert(Transform::IDENTITY);
    app.update();
    assert_eq!(last_write(&app), written);
    app.world_mut().entity_mut(folder).remove::<ChildOf>();
    app.update();
    assert_eq!(position(&app), Vec3::X);
}

#[test]
fn removed_overrides_restore_the_original_draw_and_parent_visibility() {
    let mut app = App::new();
    app.add_systems(Update, update_draws);
    let world = app.world_mut();
    let original = Transform::from_xyz(7., 1., 3.);
    let source = world.spawn((original, Visibility::Inherited)).id();
    let parent = world.spawn(Visibility::Hidden).id();
    let moved = Transform::from_xyz(4., 3., 2.);
    let mesh = world
        .spawn((
            ChildOf(parent),
            Bound {
                source,
                draw: Draw::model(source, original),
            },
            moved,
            Visibility::Visible,
        ))
        .id();
    app.update();
    assert_eq!(app.world().get::<Transform>(source), Some(&moved));
    assert_eq!(
        app.world().get::<Visibility>(source),
        Some(&Visibility::Inherited)
    );

    app.world_mut().entity_mut(mesh).remove::<Visibility>();
    app.update();
    assert_eq!(
        app.world().get::<Visibility>(source),
        Some(&Visibility::Hidden)
    );
    app.world_mut().entity_mut(mesh).remove::<Transform>();
    app.world_mut().entity_mut(parent).remove::<Visibility>();
    app.update();
    assert_eq!(app.world().get::<Transform>(source), Some(&original));
    assert_eq!(
        app.world().get::<Visibility>(source),
        Some(&Visibility::Inherited)
    );
    assert!(app.world().get::<EditedPlacement>(source).is_none());
}

#[test]
fn ordinary_parents_drive_placement_and_visibility_even_after_detaching() {
    let mut app = App::new();
    app.add_systems(Update, (bind_items, update_draws).chain());
    let world = app.world_mut();
    let key = SourceMesh::Model(4);
    let target = world
        .spawn((Transform::IDENTITY, Visibility::Inherited))
        .id();
    let mut catalog = Catalog::default();
    catalog.items.insert(
        key,
        Item {
            draw: Draw::model(target, Transform::IDENTITY),
            bounds: default(),
            picking: default(),
        },
    );
    world.spawn((
        LevelPreview,
        catalog,
        DeletedMeshes::default(),
        Visibility::Inherited,
    ));
    let outer = world
        .spawn((Transform::from_xyz(4., 0., 1.), Visibility::Hidden))
        .id();
    let parent = world
        .spawn((
            Transform::from_scale(Vec3::splat(2.)),
            Visibility::Inherited,
            ChildOf(outer),
        ))
        .id();
    let local = Transform::from_xyz(1., 3., -2.);
    let item = world
        .spawn((
            key,
            Name::new("lamp"),
            local,
            Visibility::Inherited,
            ChildOf(parent),
        ))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<Transform>(target).unwrap().translation,
        Vec3::new(6., 6., -3.)
    );
    assert_eq!(
        app.world().get::<Visibility>(target),
        Some(&Visibility::Hidden)
    );
    app.world_mut()
        .entity_mut(item)
        .remove::<ChildOf>()
        .insert(local);
    app.update();
    assert_eq!(app.world().get::<Transform>(target), Some(&local));
    assert_eq!(
        app.world().get::<Visibility>(target),
        Some(&Visibility::Inherited)
    );
}

#[test]
fn map_component_ids_round_trip_through_the_alpha8_scene_format() {
    let mut app = App::new();
    register(&mut app);
    let world = app.world_mut();
    let entity = world
        .spawn((
            SourceMesh::Surface(132),
            DeletedMeshes(vec![SourceMesh::Model(132)]),
            MapGroup {
                models: false,
                block: Some(128),
            },
            PlayerStart,
        ))
        .id();
    let registry = world.resource::<AppTypeRegistry>().clone();
    let scene = DynamicSceneBuilder::from_world(world)
        .extract_entity(entity)
        .build();
    let body = BsnSerializer.serialize(&scene, &registry.read()).unwrap();
    world.despawn(entity);
    let saved = BsnSerializer.deserialize(&body, &registry.read()).unwrap();
    saved
        .write_to_world(world, &mut Default::default())
        .unwrap();
    let (part, deleted, group) = world
        .query_filtered::<(&SourceMesh, &DeletedMeshes, &MapGroup), With<PlayerStart>>()
        .single(world)
        .unwrap();
    assert_eq!(*part, SourceMesh::Surface(132));
    assert_eq!(deleted.0, vec![SourceMesh::Model(132)]);
    assert_eq!(group.block, Some(128));
}
