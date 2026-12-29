use super::*;
use renzora_physics_api::physics::{Cast, CastShape, HeightfieldData, Overlap, PhysicsBackends};
use renzora_physics_api::physics::{
    CoefficientCombine as Combine, CollisionShapeData, JointKind, PhysicsCommand, PhysicsCommands,
    ResolvedShape, TriMeshData,
};

fn scene_app(editor: bool) -> App {
    let mut app = App::new();
    app.insert_resource(EditorSession(editor))
        .init_resource::<PhysicsSettings>()
        .init_resource::<PhysicsCommands>()
        .add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            OriginsPhysicsPlugin::Scene,
        ))
        .configure_sets(Update, (PhysicsSet::Sync, PhysicsSet::Writeback).chain())
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(20),
        ));
    app.finish();
    app
}

#[test]
fn ordinary_scene_runs_without_an_origins_session_clock() {
    let mut app = scene_app(false);
    app.insert_resource(PhysicsSettings {
        loading: false,
        paused: false,
        gravity: Vec3::NEG_Y * 10.,
        ..default()
    });
    let body = app
        .world_mut()
        .spawn((
            Transform::IDENTITY,
            RuntimePhysics,
            PhysicsBodyData {
                body_type: PhysicsBodyType::RigidBody,
                ..default()
            },
            ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 }),
        ))
        .id();
    for _ in 0..5 {
        app.update();
    }
    assert!(app.world().get::<LinearVelocity>(body).unwrap().0.y < 0.);
    app.world_mut().resource_mut::<PhysicsSettings>().paused = true;
    app.update();
    assert!(app.world().resource::<Time<Physics>>().is_paused());
}

#[test]
fn authored_shape_follows_a_reparented_group_and_detaches_as_static() {
    let mut app = scene_app(true);
    app.world_mut().resource_mut::<PhysicsSettings>().gravity = Vec3::ZERO;
    let world = app.world_mut();
    let actor = world
        .spawn((
            RuntimePhysics,
            PhysicsBodyData::default(),
            Transform::from_xyz(8., 0., 0.),
        ))
        .id();
    let group = world.spawn(Transform::IDENTITY).id();
    let shape = world
        .spawn((
            ChildOf(group),
            Transform::from_scale(Vec3::splat(2.)),
            RuntimePhysics,
            CollisionShapeData::sphere(1.),
            ResolvedCollider::new(ResolvedShape::Sphere { radius: 1. }),
        ))
        .id();
    let ray = |app: &App, x| {
        PhysicsBackends::cast_one(
            app.world(),
            Cast::ray(PhysicsDim::D3, Vec3::new(x, 5., 0.), Vec3::NEG_Y, 10.),
        )
    };
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world().get::<RigidBody>(shape),
        Some(&RigidBody::Static)
    );
    assert!((ray(&app, 0.).unwrap().distance - 3.).abs() < 1e-4);
    app.world_mut().entity_mut(group).insert(ChildOf(actor));
    for _ in 0..3 {
        app.update();
    }
    assert!(app.world().get::<RigidBody>(shape).is_none());
    assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, actor);
    assert!(ray(&app, 0.).is_none());
    assert!((ray(&app, 8.).unwrap().distance - 3.).abs() < 1e-4);
    app.world_mut().entity_mut(group).remove::<ChildOf>();
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world().get::<RigidBody>(shape),
        Some(&RigidBody::Static)
    );
    assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, shape);
    assert!(ray(&app, 8.).is_none());
    assert!((ray(&app, 0.).unwrap().distance - 3.).abs() < 1e-4);
}

#[test]
fn adding_and_removing_a_body_on_an_existing_ancestor_rebinds_the_shape() {
    let mut app = scene_app(true);
    let group = app
        .world_mut()
        .spawn((Transform::IDENTITY, RuntimePhysics))
        .id();
    let shape = app
        .world_mut()
        .spawn((
            ChildOf(group),
            Transform::IDENTITY,
            RuntimePhysics,
            CollisionShapeData::sphere(1.),
            ResolvedCollider::new(ResolvedShape::Sphere { radius: 1. }),
        ))
        .id();
    app.update();
    assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, shape);
    app.world_mut()
        .entity_mut(group)
        .insert(PhysicsBodyData::kinematic_body());
    app.update();
    assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, group);
    assert!(app.world().get::<RigidBody>(shape).is_none());
    app.world_mut()
        .entity_mut(group)
        .remove::<PhysicsBodyData>();
    app.update();
    assert_eq!(app.world().get::<ColliderOf>(shape).unwrap().body, shape);
    assert_eq!(
        app.world().get::<RigidBody>(shape),
        Some(&RigidBody::Static)
    );
    // A shape the 3D backend cannot resolve must not keep the old sphere.
    app.world_mut()
        .entity_mut(shape)
        .insert(ResolvedCollider::new(ResolvedShape::Circle { radius: 1. }));
    app.update();
    assert!(app.world().get::<Collider>(shape).is_none());
}

#[test]
fn invalid_primitive_edits_remove_stale_geometry_and_can_be_repaired() {
    let mut app = scene_app(true);
    let entity = app
        .world_mut()
        .spawn((Transform::IDENTITY, RuntimePhysics))
        .id();
    for shape in [
        ResolvedShape::Cylinder {
            radius: -1.,
            half_height: 1.,
        },
        ResolvedShape::Sphere { radius: f32::NAN },
        ResolvedShape::Cuboid {
            half_extents: Vec3::splat(f32::MAX),
        },
        ResolvedShape::Capsule {
            radius: 1.,
            half_height: -1.,
        },
    ] {
        // A capsule with no cylindrical section is still a valid sphere.
        let valid = ResolvedShape::Capsule {
            radius: 1.,
            half_height: 0.,
        };
        app.world_mut()
            .entity_mut(entity)
            .insert(ResolvedCollider::new(valid));
        app.update();
        assert!(app.world().get::<Collider>(entity).is_some());
        app.world_mut()
            .entity_mut(entity)
            .insert(ResolvedCollider::new(shape));
        app.update();
        assert!(app.world().get::<Collider>(entity).is_none());
    }
}

#[test]
fn casts_can_skip_all_origin_overlaps_and_hit_the_endpoint() {
    let mut app = scene_app(true);
    let mut spawn = |y| {
        app.world_mut()
            .spawn((
                Transform::from_xyz(0., y, 0.),
                RigidBody::Static,
                Collider::sphere(1.),
            ))
            .id()
    };
    let first = spawn(3.);
    let second = spawn(3.05);
    let floor = spawn(0.);
    for _ in 0..3 {
        app.update();
    }

    for (shape, distance) in [
        (CastShape::Ray, 2.25),
        (CastShape::Shape(ResolvedShape::Sphere { radius: 0.25 }), 2.),
        (CastShape::Collider(first), 1.25),
    ] {
        let cast = Cast::shape(
            PhysicsDim::D3,
            shape,
            Vec3::Y * 3.25,
            Quat::IDENTITY,
            Vec3::NEG_Y,
            distance,
        );
        let hit = PhysicsBackends::cast_one(app.world(), cast.clone()).unwrap();
        assert!([first, second].contains(&hit.entity));
        assert_eq!(hit.distance, 0.);
        let mut cast = cast.ignoring_origin_penetration(true);
        let hit = PhysicsBackends::cast_one(app.world(), cast.clone()).unwrap();
        assert_eq!(hit.entity, floor);
        assert_eq!(hit.distance, distance);
        cast.max_distance = distance.next_down();
        assert!(PhysicsBackends::cast_one(app.world(), cast).is_none());
    }
}

#[test]
fn editing_a_child_shape_keeps_its_scale_in_physics_queries() {
    let mut app = scene_app(true);
    let parent = app
        .world_mut()
        .spawn((
            Transform::IDENTITY,
            RuntimePhysics,
            PhysicsBodyData::static_body(),
        ))
        .id();
    let child = app
        .world_mut()
        .spawn((
            ChildOf(parent),
            Transform::from_scale(Vec3::splat(2.0)),
            RuntimePhysics,
            ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 }),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    app.world_mut()
        .get_mut::<ResolvedCollider>(child)
        .unwrap()
        .friction = 0.9;
    for _ in 0..2 {
        app.update();
    }
    assert!(app.world().get::<ColliderTransform>(child).is_some());
    let ray = Cast::ray(PhysicsDim::D3, Vec3::Y * 5.0, Vec3::NEG_Y, 10.0);
    let hit = PhysicsBackends::cast_one(app.world(), ray).unwrap();
    assert!((hit.distance - 3.0).abs() < 1e-4, "{hit:?}");
}

#[test]
fn renzora_queries_see_authored_and_game_colliders_in_the_same_world() {
    let mut app = scene_app(true);
    let scene = app
        .world_mut()
        .spawn((
            Transform::from_xyz(0., 3., 0.),
            RuntimePhysics,
            PhysicsBodyData {
                body_type: PhysicsBodyType::StaticBody,
                ..default()
            },
            ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 }),
        ))
        .id();
    let game = app
        .world_mut()
        .spawn((
            Transform::IDENTITY,
            RigidBody::Static,
            Collider::sphere(1.0),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    let mut ray = Cast::ray(PhysicsDim::D3, Vec3::Y * 6.0, Vec3::NEG_Y, 10.0);
    assert_eq!(
        PhysicsBackends::cast_one(app.world(), ray.clone())
            .unwrap()
            .entity,
        scene
    );
    ray.exclude.push(scene);
    assert_eq!(
        PhysicsBackends::cast_one(app.world(), ray).unwrap().entity,
        game
    );
    let mut batch = OverlapBatch {
        queries: vec![Overlap::new(
            PhysicsDim::D3,
            ResolvedShape::Sphere { radius: 1.0 },
            Vec3::Y * 1.5,
        )],
        hits: Vec::new(),
    };
    PhysicsBackends::overlap(app.world(), &mut batch);
    assert_eq!(batch.hits[0].len(), 2);
    assert!(batch.hits[0].contains(&scene));
    assert!(batch.hits[0].contains(&game));
}

#[test]
fn authored_trigger_is_queryable_but_never_a_floor_for_gameplay() {
    use crate::environment::{SceneSensors, actor_solids, player_solids, solids};
    use bevy::ecs::system::RunSystemOnce;

    let mut app = scene_app(true);
    let mut shape = ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 });
    shape.sensor = true;
    let trigger = app
        .world_mut()
        .spawn((
            Transform::from_xyz(0., 3., 0.),
            RuntimePhysics,
            PhysicsBodyData::static_body(),
            shape,
        ))
        .id();
    let floor = app
        .world_mut()
        .spawn((
            Transform::IDENTITY,
            RigidBody::Static,
            Collider::sphere(1.0),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    let from = Vec3::Y * 6.;
    let mut ray = Cast::ray(PhysicsDim::D3, from, Vec3::NEG_Y, 10.);
    ray.include_sensors = true;
    assert_eq!(
        PhysicsBackends::cast_one(app.world(), ray).unwrap().entity,
        trigger
    );
    app.world_mut()
        .run_system_once(move |sensors: SceneSensors, spatial: SpatialQuery| {
            for filter in [
                player_solids(&sensors),
                actor_solids(&sensors),
                solids(&sensors),
            ] {
                let hit = spatial
                    .cast_ray(from, Dir3::NEG_Y, 10., false, &filter)
                    .unwrap();
                assert_eq!(hit.entity, floor);
            }
        })
        .unwrap();
}

#[test]
fn backend_owns_only_the_3d_world_and_its_runtime_components() {
    let mut app = App::new();
    app.add_physics_backend(Avian3dBackend);
    let backends = app.world().resource::<PhysicsBackends>();
    assert!(backends.is_selected(NAME, PhysicsDim::D3));
    assert!(backends.selected(PhysicsDim::D2).is_none());
    assert!(backends.is_runtime_type(std::any::type_name::<RigidBody>()));
    assert!(!backends.is_runtime_type(std::any::type_name::<PhysicsBodyData>()));
}

#[test]
fn simulate_waits_for_baked_collision_even_when_unpaused_early() {
    let mut app = App::new();
    app.init_resource::<Time<Physics>>()
        .init_resource::<SubstepCount>()
        .insert_resource(PhysicsSettings {
            loading: false,
            paused: false,
            ..default()
        })
        .insert_resource(State::new(crate::GameState::Loading))
        .add_systems(PreUpdate, apply_settings);
    app.world_mut().spawn(crate::renzora::LevelPreview);
    app.update();
    assert!(app.world().resource::<Time<Physics>>().is_paused());
    app.insert_resource(State::new(crate::GameState::StartingSession));
    app.update();
    assert!(app.world().resource::<Time<Physics>>().is_paused());
    let floor = app.world_mut().spawn(crate::assets::WorldCollider).id();
    app.update();
    assert!(!app.world().resource::<Time<Physics>>().is_paused());
    app.world_mut().despawn(floor);
    app.update();
    assert!(app.world().resource::<Time<Physics>>().is_paused());
}

#[test]
fn finishing_a_load_respects_editor_pause_and_simulation_settings() {
    let mut app = App::new();
    app.init_resource::<Gravity>()
        .init_resource::<Time<Physics>>()
        .init_resource::<SubstepCount>()
        .insert_resource(PhysicsSettings {
            loading: true,
            gravity: Vec3::NEG_Y * 5.0,
            substeps: 3,
            ..default()
        })
        .add_systems(PreUpdate, (apply_gravity, apply_settings));
    app.update();
    assert!(app.world().resource::<Time<Physics>>().is_paused());
    assert_eq!(app.world().resource::<Gravity>().0, Vec3::NEG_Y * 5.0);
    assert_eq!(app.world().resource::<SubstepCount>().0, 3);
    {
        let mut settings = app.world_mut().resource_mut::<PhysicsSettings>();
        settings.paused = true;
        settings.loading = false;
    }
    app.update();
    assert!(app.world().resource::<Time<Physics>>().is_paused());
    app.world_mut().resource_mut::<PhysicsSettings>().paused = false;
    app.update();
    assert!(!app.world().resource::<Time<Physics>>().is_paused());
    app.world_mut()
        .resource_mut::<Time<Physics>>()
        .advance_by(std::time::Duration::from_millis(16));
    app.world_mut().resource_mut::<PhysicsSettings>().paused = true;
    app.update();
    assert!(app.world().resource::<Time<Physics>>().delta().is_zero());
}

#[test]
fn command_forces_sum_about_world_center_and_leave_game_forces_alone() {
    let mut app = App::new();
    app.add_systems(Update, apply_commands)
        .add_systems(PostUpdate, clear_frame_forces);
    let entity = app
        .world_mut()
        .spawn((
            RuntimePhysics,
            Position(Vec3::X),
            Rotation(Quat::IDENTITY),
            ComputedCenterOfMass(Vec3::X),
        ))
        .id();
    let untouched = app.world_mut().spawn(ConstantForce(Vec3::Y)).id();
    app.insert_resource(PhysicsCommands(vec![
        PhysicsCommand::AddForceAtPoint {
            entity,
            force: Vec3::Y,
            point: Vec3::X * 4.0,
        },
        PhysicsCommand::AddForce {
            entity,
            force: Vec3::Z,
        },
        PhysicsCommand::AddTorque {
            entity,
            torque: Vec3::X,
        },
    ]));
    app.world_mut().run_schedule(Update);
    assert_eq!(
        app.world().get::<ConstantForce>(entity).unwrap().0,
        Vec3::Y + Vec3::Z
    );
    assert_eq!(
        app.world().get::<ConstantTorque>(entity).unwrap().0,
        Vec3::X + Vec3::Z * 2.
    );
    app.world_mut().run_schedule(PostUpdate);
    assert!(app.world().get::<ConstantForce>(entity).is_none());
    assert!(app.world().get::<ConstantTorque>(entity).is_none());
    assert_eq!(
        app.world().get::<ConstantForce>(untouched).unwrap().0,
        Vec3::Y
    );
}

#[test]
fn scene_data_builds_one_world_and_detaches_without_losing_authored_data() {
    let mut app = App::new();
    app.add_systems(Update, (sync_bodies, sync_colliders, sync_joints).chain());
    let mut shape = ResolvedCollider::new(ResolvedShape::Sphere { radius: 1.0 });
    shape.friction_combine = Combine::Multiply;
    let body = app
        .world_mut()
        .spawn((
            RuntimePhysics,
            PhysicsBodyData {
                dominance: 1,
                max_linear_speed: 7.0,
                never_sleep: true,
                ..default()
            },
            shape,
        ))
        .id();
    let other = app.world_mut().spawn_empty().id();
    let joint = app
        .world_mut()
        .spawn(PhysicsJoint::new(body, other, JointKind::Fixed))
        .id();
    let sprite = app
        .world_mut()
        .spawn((RuntimePhysics, RuntimePhysics2d, PhysicsBodyData::default()))
        .id();
    app.update();
    assert!(app.world().get::<RigidBody>(sprite).is_none());
    assert_eq!(app.world().get::<Dominance>(body).unwrap().0, 1);
    assert_eq!(app.world().get::<MaxLinearSpeed>(body).unwrap().0, 7.0);
    assert!(app.world().get::<SleepingDisabled>(body).is_some());
    assert_eq!(
        app.world().get::<Friction>(body).unwrap().combine_rule,
        CoefficientCombine::Multiply
    );
    assert!(app.world().get::<FixedJoint>(joint).is_none());
    app.world_mut()
        .entity_mut(other)
        .insert((RuntimePhysics, PhysicsBodyData::default()));
    app.update();
    assert!(app.world().get::<FixedJoint>(joint).is_some());
    Avian3dBackend.detach(app.world_mut(), PhysicsDim::D3);
    assert!(app.world().get::<FixedJoint>(joint).is_none());
    assert!(app.world().get::<PhysicsJoint>(joint).is_some());
    assert!(app.world().get::<RigidBody>(body).is_none());
    assert!(app.world().get::<Collider>(body).is_none());
    assert!(app.world().get::<PhysicsBodyData>(body).is_some());
    assert!(app.world().get::<ResolvedCollider>(body).is_some());
}

/// A slope rising along X only, so a transposed grid (rows and columns
/// swapped between the engine's layout and avian's) would put the slope
/// along Z and the rays below would land at the wrong heights.
#[test]
fn a_heightfield_rises_the_way_its_grid_does() {
    let (columns, rows) = (9, 4);
    let field = HeightfieldData {
        heights: (0..columns * rows).map(|i| (i % columns) as f32).collect(),
        columns,
        rows,
        size: Vec2::new(16.0, 16.0),
    };
    let collider = colliders::collider_for(&ResolvedShape::Heightfield(field.into()))
        .expect("a rectangular grid builds");
    let ground = |x: f32, z: f32| {
        let (toi, _) = collider
            .cast_ray(
                Vec3::ZERO,
                Quat::IDENTITY,
                Vec3::new(x, 100.0, z),
                Vec3::NEG_Y,
                1000.0,
                true,
            )
            .expect("the ray hits the ground");
        100.0 - toi
    };
    // Sample spacing is 2 m and height is the column index, so 4 m along X
    // is height 2 whatever Z is.
    for (x, z) in [(4., 1.), (4., 13.), (12., 6.)] {
        let y = ground(x, z);
        assert!((y - x * 0.5).abs() < 1e-3, "at {x}, {z} got {y}");
    }
}

#[test]
fn a_stripped_terrain_trigger_stays_out_until_its_shape_returns() {
    use crate::environment::SceneSensors;
    use bevy::ecs::system::RunSystemOnce;

    let mut app = scene_app(true);
    let mut resolved = ResolvedCollider::new(ResolvedShape::Heightfield(
        HeightfieldData {
            columns: 3,
            rows: 2,
            heights: vec![0.; 6],
            size: Vec2::splat(2.),
        }
        .into(),
    ));
    resolved.sensor = true;
    let entity = app
        .world_mut()
        .spawn((
            Transform::IDENTITY,
            RuntimePhysics,
            CollisionShapeData::mesh(),
            resolved.clone(),
        ))
        .id();
    app.update();
    let child = app.world().get::<HeightfieldChild>(entity).unwrap().0;
    app.world_mut()
        .run_system_once(move |sensors: SceneSensors| {
            assert!(sensors.contains(child));
        })
        .unwrap();
    app.update();
    let mut inside = Overlap::new(
        PhysicsDim::D3,
        ResolvedShape::Sphere { radius: 0.5 },
        Vec3::new(1., 0., 1.),
    );
    let mut batch = OverlapBatch::default();
    batch.queries.push(inside.clone());
    inside.include_sensors = true;
    batch.queries.push(inside.clone());
    inside.exclude.push(entity);
    batch.queries.push(inside);
    PhysicsBackends::overlap(app.world(), &mut batch);
    assert_eq!(batch.hits, [vec![], vec![entity], vec![]]);
    app.world_mut()
        .resource_mut::<PhysicsCommands>()
        .push(PhysicsCommand::Strip { entity });
    app.update();
    app.world_mut().resource_mut::<PhysicsCommands>().0.clear();
    app.update();
    assert!(app.world().get_entity(child).is_err());
    assert!(app.world().get::<HeightfieldChild>(entity).is_none());
    assert!(app.world().get::<RigidBody>(entity).is_none());
    app.world_mut().entity_mut(entity).insert(resolved);
    app.update();
    assert_eq!(
        app.world().get::<RigidBody>(entity),
        Some(&RigidBody::Static)
    );
    let replacement = app.world().get::<HeightfieldChild>(entity).unwrap().0;
    assert!(app.world().get::<Collider>(replacement).is_some());
    app.world_mut()
        .get_mut::<ResolvedCollider>(entity)
        .unwrap()
        .sensor = false;
    app.update();
    assert!(app.world().get::<Sensor>(replacement).is_none());
    assert!(
        app.world()
            .get::<crate::environment::SceneSensor>(replacement)
            .is_none()
    );
}

#[test]
fn an_offset_mesh_is_queryable_and_bad_indices_remove_it() {
    let mut app = scene_app(true);
    let mesh = |last| {
        let data = TriMeshData {
            vertices: vec![Vec3::ZERO, Vec3::Z, Vec3::X],
            indices: vec![[0, 1, last]],
        };
        let mut shape = ResolvedCollider::new(ResolvedShape::TriMesh(data.into()));
        shape.offset = Vec3::X * 3.;
        shape
    };
    let entity = app
        .world_mut()
        .spawn((Transform::IDENTITY, RuntimePhysics, mesh(2)))
        .id();
    app.update();
    let collider = app.world().get::<Collider>(entity).unwrap();
    assert!(
        collider
            .cast_ray(
                Vec3::ZERO,
                Quat::IDENTITY,
                Vec3::new(3.25, 1., 0.25),
                Vec3::NEG_Y,
                2.,
                true
            )
            .is_some()
    );
    app.world_mut().entity_mut(entity).insert(mesh(3));
    app.update();
    assert!(app.world().get::<Collider>(entity).is_none());
}

#[test]
fn body_contacts_follow_attached_shapes_and_clear_on_removal() {
    let mut app = scene_app(false);
    app.insert_resource(PhysicsSettings {
        loading: false,
        paused: false,
        gravity: Vec3::NEG_Y * 10.,
        ..default()
    });
    let floor = app
        .world_mut()
        .spawn((
            Transform::from_xyz(0., -0.5, 0.),
            RigidBody::Static,
            Collider::cuboid(20., 1., 20.),
            PhysicsContacts::default(),
        ))
        .id();
    let body = app
        .world_mut()
        .spawn((
            Transform::from_xyz(0., 1., 0.),
            RuntimePhysics,
            PhysicsBodyData::default(),
            PhysicsContacts::default(),
        ))
        .id();
    let shapes = [-2., 2.].map(|x| {
        app.world_mut()
            .spawn((
                Transform::from_xyz(x, 0., 0.),
                RuntimePhysics,
                ResolvedCollider::new(ResolvedShape::Sphere { radius: 1. }),
                ChildOf(body),
            ))
            .id()
    });
    for _ in 0..20 {
        app.update();
    }
    let floor_contacts = &app.world().get::<PhysicsContacts>(floor).unwrap().0;
    assert!(
        shapes
            .iter()
            .all(|id| floor_contacts.iter().any(|c| c.entity == *id)),
        "{floor_contacts:?}"
    );
    let contacts = &app.world().get::<PhysicsContacts>(body).unwrap().0;
    assert_eq!(contacts.len(), 1, "{contacts:?}");
    assert_eq!(contacts[0].entity, floor);
    assert!(contacts[0].normal.y > 0.99);
    let combined: f32 = floor_contacts.iter().map(|c| c.impulse).sum();
    assert!((contacts[0].impulse - combined).abs() < 1e-5);
    for entity in shapes {
        app.world_mut().despawn(entity);
    }
    for _ in 0..3 {
        app.update();
    }
    assert!(
        app.world()
            .get::<PhysicsContacts>(body)
            .unwrap()
            .0
            .is_empty()
    );
}
