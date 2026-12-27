use super::*;
use crate::{access::ZoneAccess, navigation::Navigation};
use bevy::ecs::system::RunSystemOnce;
use renzora_bsn::{
    DynamicSceneBuilder,
    bsn::{BsnSerializer, SceneSerializer},
};

pub(super) fn graph() -> Graph {
    let mut graph = Graph::default();
    for i in 0..3 {
        graph
            .push(Point {
                id: format!("node.native.{i}"),
                zone: ZoneId("zone.start".into()),
                position: Vec3::new(2. * i as f32 - 2., 0., 0.),
                fixed: None,
                custom: false,
                anchor: i,
            })
            .unwrap();
    }
    for (a, b) in [(0, 1), (1, 0), (1, 2), (2, 1)] {
        graph.outgoing[a].push(Link {
            to: b,
            kind: LinkKind::Walk,
        });
    }
    graph
}

#[test]
fn moving_a_node_checks_one_way_steps_in_the_direction_zombies_walk() {
    // A twelve-inch step is within the eighteen-inch climb limit but
    // exceeds the nine-inch snap down. A bilateral edit must reject it.
    let ground = Ground::ledge(12. * 0.0254);
    let mut base = graph();
    base.points[1].position.y = 12. * 0.0254;
    let at = base.points[0].position + 0.2 * Vec3::Z;
    assert!(ground.check_walk(at, base.points[1].position, None).is_ok());
    assert!(
        ground
            .check_walk(base.points[1].position, at, None)
            .is_err()
    );
    assert!(
        base.propose(&base, &default(), &ground, 0, Edit::Move(at))
            .is_err()
    );
    base.outgoing[1].retain(|edge| edge.to != 0);
    assert!(
        base.propose(&base, &default(), &ground, 0, Edit::Move(at))
            .is_ok()
    );
}

#[test]
fn transactions_prevent_dead_ends_and_preserve_direction() {
    let ground = Ground::fixture("zone.start");
    let base = graph();
    let edits = ZombiePaths::default();
    assert!(
        base.propose(&base, &edits, &ground, 0, Edit::Disconnect(1))
            .is_err()
    );
    let (edits, g, waypoint) = base
        .propose(
            &base,
            &edits,
            &ground,
            0,
            Edit::Extend(Vec3::new(-1., 1., 1.)),
        )
        .unwrap();
    assert!(g.points[waypoint].position.y.abs() < 0.01);
    assert!(
        base.propose(&g, &edits, &ground, waypoint, Edit::Disconnect(0))
            .is_err()
    );
    let (edits, g, _) = base
        .propose(&g, &edits, &ground, waypoint, Edit::Connect(1))
        .unwrap();
    let (edits, g, _) = base
        .propose(&g, &edits, &ground, 0, Edit::Disconnect(1))
        .unwrap();
    assert_eq!(g.outgoing[0][0].to, waypoint);
    assert_eq!(g.outgoing[1][0].to, 0);
    assert!(
        base.propose(&g, &edits, &ground, waypoint, Edit::Remove)
            .is_err()
    );
    let (edits, g, _) = base
        .propose(&g, &edits, &ground, 0, Edit::Connect(1))
        .unwrap();
    let (edits, g, _) = base
        .propose(&g, &edits, &ground, waypoint, Edit::Remove)
        .unwrap();
    assert!(edits.is_empty());
    assert_eq!(g.points.len(), 3);
}

#[test]
fn a_one_way_detour_can_replace_a_native_link_without_unlocking_the_reverse() {
    let ground = Ground::fixture("zone.start");
    let mut base = graph();
    // Native walks run 0 → 1 → 2, plus the direct 0 → 2.
    base.outgoing[1].retain(|link| link.to == 2);
    base.outgoing[2].clear();
    base.outgoing[0].push(Link {
        to: 2,
        kind: LinkKind::Walk,
    });
    let (cut, shown, _) = base
        .propose(&base, &default(), &ground, 0, Edit::Disconnect(2))
        .unwrap();
    assert!(base.edited(&cut, &ground).is_ok());
    assert!(
        base.propose(&shown, &cut, &ground, 2, Edit::Connect(0))
            .is_err()
    );
    let (restored, _, _) = base
        .propose(&shown, &cut, &ground, 0, Edit::Connect(2))
        .unwrap();
    assert!(restored.is_empty());

    let mut contradictory = cut;
    contradictory
        .linked
        .insert((base.points[0].id.clone(), base.points[2].id.clone()));
    assert!(base.edited(&contradictory, &ground).is_err());
}

#[test]
fn editor_and_loaded_scenes_reject_impossible_positions_and_links() {
    let ground = Ground::fixture("zone.start");
    let mut base = graph();
    let edits = ZombiePaths::default();
    for at in [
        Vec3::NAN,
        Vec3::Y * 8.,
        Vec3::X * 11.,
        Vec3::X * 200.,
        Vec3::X * 4.,
        Vec3::X * 6.,
        Vec3::X * 2.05,
    ] {
        assert!(
            base.propose(&base, &edits, &ground, 1, Edit::Move(at))
                .is_err(),
            "{at}"
        );
    }
    assert!(
        base.propose(&base, &edits, &ground, 0, Edit::Connect(0))
            .is_err()
    );
    assert!(
        base.propose(&base, &edits, &ground, 0, Edit::Connect(1))
            .is_err()
    );
    base.outgoing[1][1].kind = LinkKind::Gated;
    assert!(
        base.propose(&base, &edits, &ground, 0, Edit::Connect(2))
            .is_err()
    );
    let mut bad = ZombiePaths::default();
    bad.moved
        .insert(base.points[0].id.clone(), Vec3::new(1., 3., 0.));
    assert!(base.edited(&bad, &ground).is_err());
    bad.moved.clear();
    bad.unlinked
        .insert((base.points[1].id.clone(), base.points[2].id.clone()));
    assert!(base.edited(&bad, &ground).is_err());
    base.points[1].fixed = Some("Spawn entrance");
    assert!(
        base.propose(&base, &edits, &ground, 1, Edit::Move(Vec3::Z))
            .is_err()
    );
    bad.unlinked.clear();
    bad.moved.insert(base.points[1].id.clone(), Vec3::Z);
    assert!(base.edited(&bad, &ground).is_err());
}

#[test]
fn sparse_paths_round_trip_through_the_alpha8_scene_serializer() {
    let ground = Ground::fixture("zone.start");
    let source = graph();
    let (edit, g, _) = source
        .propose(&source, &default(), &ground, 1, Edit::Move(Vec3::Z))
        .unwrap();
    let (edit, _, _) = source
        .propose(&g, &edit, &ground, 1, Edit::Extend(Vec3::Z * 2.))
        .unwrap();
    let mut app = App::new();
    register(&mut app);
    app.register_type::<LevelPreview>();
    let world = app.world_mut();
    let id = world.spawn((LevelPreview, edit.clone())).id();
    let copy = world.entity_mut(id).clone_and_spawn();
    assert!(world.get::<LevelPreview>(copy).is_none());
    assert!(world.get::<ZombiePaths>(copy).is_none());
    let registry = world.resource::<AppTypeRegistry>().clone();
    let scene = DynamicSceneBuilder::from_world(world)
        .extract_entity(id)
        .build();
    let body = BsnSerializer.serialize(&scene, &registry.read()).unwrap();
    assert!(body.contains("origins::ZombiePaths"));
    assert!(!body.contains("node.native.0"));
    // Play loads into a different process with its own registrations.
    let mut play = App::new();
    register(&mut play);
    play.register_type::<LevelPreview>();
    let world = play.world_mut();
    let registry = world.resource::<AppTypeRegistry>().clone();
    let restored = BsnSerializer.deserialize(&body, &registry.read()).unwrap();
    restored
        .write_to_world(world, &mut Default::default())
        .unwrap();
    let loaded = world
        .query_filtered::<&ZombiePaths, With<LevelPreview>>()
        .single(world)
        .unwrap();
    assert_eq!(loaded, &edit);
    assert_eq!(source.edited(loaded, &ground).unwrap().points.len(), 4);
}

#[test]
fn loaded_edits_are_atomic_across_bad_ids_zones_and_orphan_custom_nodes() {
    let ground = Ground::fixture("zone.start");
    let mut base = graph();
    let good = base
        .propose(&base, &default(), &ground, 0, Edit::Extend(Vec3::Z))
        .unwrap()
        .0;
    let current = base.edited(&good, &ground).unwrap();
    assert_eq!(current.points.len(), 4);
    let mut bad = good.clone();
    bad.linked
        .insert(("node.native.0".into(), "node.native.999".into()));
    assert!(base.edited(&bad, &ground).is_err());
    bad = good.clone();
    bad.linked.clear();
    assert!(base.edited(&bad, &ground).is_err());
    bad = good.clone();
    bad.added.values_mut().next().unwrap().anchor = "node.editor.000001".into();
    assert!(base.edited(&bad, &ground).is_err());
    bad = good.clone();
    bad.moved
        .insert("node.native.1".into(), Vec3::splat(f32::NAN));
    assert!(base.edited(&bad, &ground).is_err());
    assert_eq!(base.points.len(), 3);
    assert_eq!(
        base.edited(&good, &ground).unwrap().points[3].id,
        current.points[3].id
    );
    base.points[2].zone = ZoneId("zone.church".into());
    assert!(
        base.propose(&base, &default(), &ground, 0, Edit::Connect(2))
            .is_err()
    );
}

#[test]
fn invalid_routes_can_be_inspected_without_trusting_unbounded_scene_coordinates() {
    let base = graph();
    let ground = Ground::fixture("zone.start");
    let (mut paths, shown, i) = base
        .propose(&base, &default(), &ground, 1, Edit::Extend(Vec3::Z))
        .unwrap();
    let id = &shown.points[i].id;
    paths
        .moved
        .insert(base.points[1].id.clone(), shown.points[i].position);
    let error = base.edited(&paths, &ground).unwrap_err();
    assert!(error.contains(id) && error.contains(&base.points[1].id));
    for target in [id, &base.points[1].id] {
        assert_eq!(
            base.inspection_point(&paths, target, &ground),
            Some(shown.points[i].position)
        );
    }
    assert_eq!(base.inspection_point(&paths, "node.missing", &ground), None);
    for invalid in [Vec3::NAN, Vec3::INFINITY, Vec3::splat(1e25)] {
        paths.added.get_mut(id).unwrap().position = invalid;
        assert_eq!(base.inspection_point(&paths, id, &ground), None);
    }
}

#[test]
fn targeted_repair_preserves_sibling_routes_and_never_bypasses_validation() {
    let base = graph();
    let ground = Ground::fixture("zone.start");
    let (one, g, first) = base
        .propose(&base, &default(), &ground, 1, Edit::Extend(Vec3::Z))
        .unwrap();
    let (good, g, second) = base
        .propose(&g, &one, &ground, 1, Edit::Extend(Vec3::NEG_Z))
        .unwrap();
    let id = &g.points[first].id;
    let other = &g.points[second].id;
    let mut bad = good.clone();
    // Simulate reopening a point inside the closed purchase door.
    bad.added.get_mut(id).unwrap().position = ground.snap(Vec3::X * 4.).unwrap();
    assert!(base.edited(&bad, &ground).unwrap_err().contains(id));
    let review = base.repair_view(&bad, &ground, id).unwrap();
    assert_eq!(review.repair_target(), Some(first));
    assert!(
        base.propose(&review, &bad, &ground, second, Edit::Remove)
            .is_err()
    );
    for action in [
        Edit::Connect(0),
        Edit::Extend(Vec3::Z * 2.),
        Edit::Disconnect(1),
    ] {
        assert!(base.propose(&review, &bad, &ground, first, action).is_err());
    }
    let (repaired, checked, selected) = base
        .propose(&review, &bad, &ground, first, Edit::Move(Vec3::Z))
        .unwrap();
    assert_eq!(repaired, good);
    assert_eq!(selected, first);
    assert_eq!(checked.repair_target(), None);
    assert!(base.edited(&repaired, &ground).is_ok());
    let (trimmed, _, _) = base
        .propose(&review, &bad, &ground, first, Edit::Remove)
        .unwrap();
    assert_eq!(trimmed.added.len(), 1);
    assert_eq!(trimmed.added[other], good.added[other]);
    assert_eq!(trimmed.linked.len(), 2);

    // Neither a move nor a removal is allowed to attest to a second bad
    // waypoint. The error should name it and leave both originals intact.
    bad.added.get_mut(other).unwrap().position = ground.snap(Vec3::new(4., 0., 0.7)).unwrap();
    let review = base.repair_view(&bad, &ground, id).unwrap();
    for action in [Edit::Move(Vec3::Z), Edit::Remove] {
        let error = base
            .propose(&review, &bad, &ground, first, action)
            .unwrap_err();
        assert!(error.contains(other), "{error}");
        assert_eq!(review.edits(), &bad);
    }
}

#[test]
fn recovery_can_reset_a_native_movement_or_cut_only_a_custom_link() {
    let mut base = graph();
    let ground = Ground::fixture("zone.start");
    let mut saved = ZombiePaths::default();
    let id = base.points[0].id.clone();
    saved
        .moved
        .insert(id.clone(), ground.snap(Vec3::X * 4.).unwrap());
    assert!(base.edited(&saved, &ground).is_err());
    let review = base.repair_view(&saved, &ground, &id).unwrap();
    let (reset, _, _) = base
        .propose(&review, &saved, &ground, 0, Edit::ResetPosition)
        .unwrap();
    assert!(reset.is_empty());
    // An added direct walk now intersects a door. Its native neighbours
    // remain protected while the author is repairing this route.
    base.points[2].position = Vec3::X * 6.;
    saved.moved.clear();
    saved.linked.insert((id.clone(), base.points[2].id.clone()));
    assert!(base.edited(&saved, &ground).is_err());
    let review = base.repair_view(&saved, &ground, &id).unwrap();
    let error = base
        .propose(&review, &saved, &ground, 0, Edit::Disconnect(1))
        .unwrap_err();
    assert!(error.contains("custom outgoing"));
    let (reset, _, _) = base
        .propose(&review, &saved, &ground, 0, Edit::Disconnect(2))
        .unwrap();
    assert!(reset.is_empty());
    base.outgoing[1][1].kind = LinkKind::Gated;
    assert!(base.repair_view(&saved, &ground, &id).is_err());
}

#[test]
fn the_repair_view_rejects_unsafe_coordinates_or_corrupted_topology() {
    let mut base = graph();
    let ground = Ground::fixture("zone.start");
    let (saved, g, i) = base
        .propose(&base, &default(), &ground, 0, Edit::Extend(Vec3::Z))
        .unwrap();
    let node = &g.points[i].id;
    for value in [Vec3::NAN, Vec3::splat(1e25)] {
        let mut bad = saved.clone();
        bad.added.get_mut(node).unwrap().position = value;
        assert!(base.repair_view(&bad, &ground, node).is_err());
    }
    let mut bad = saved.clone();
    bad.linked.clear();
    assert!(base.repair_view(&bad, &ground, node).is_err());
    let mut bad = saved.clone();
    bad.added.get_mut(node).unwrap().anchor = "node.native.999".into();
    assert!(base.repair_view(&bad, &ground, node).is_err());
    base.points[0].fixed = Some("Spawn entrance");
    assert!(base.repair_view(&saved, &ground, node).is_err());
}

#[test]
fn deleting_an_unneeded_branch_keeps_the_other_branch_identity() {
    let base = graph();
    let ground = Ground::fixture("zone.start");
    let (one, g, first) = base
        .propose(&base, &default(), &ground, 1, Edit::Extend(Vec3::Z))
        .unwrap();
    let (two, g, second) = base
        .propose(&g, &one, &ground, 1, Edit::Extend(Vec3::NEG_Z))
        .unwrap();
    let retained = g.points[second].id.clone();
    let removed = g.points[first].id.clone();
    let (remaining, g, _) = base
        .propose(&g, &two, &ground, first, Edit::Remove)
        .unwrap();
    assert!(g.find(&removed).is_none());
    let i = g.find(&retained).unwrap();
    assert!(g.outgoing[1].iter().any(|e| e.to == i));
    assert_eq!(g.outgoing[i][0].to, 1);
    let (_, g, added) = base
        .propose(&g, &remaining, &ground, 1, Edit::Extend(Vec3::Z * 2.))
        .unwrap();
    assert_ne!(g.points[added].id, retained);
    assert!(g.find(&retained).is_some());
}

#[test]
fn a_500_waypoint_chain_only_rechecks_the_four_directed_walks_touching_a_drag() {
    use std::sync::atomic::Ordering::Relaxed;
    let base = graph();
    let ground = Ground::fixture("zone.start");
    let mut saved = ZombiePaths::default();
    let anchor = base.points[1].id.clone();
    let mut previous = anchor.clone();
    for i in 0..500 {
        let row = i / 25;
        let col = if row % 2 == 0 { i % 25 } else { 24 - i % 25 };
        let position = ground
            .snap(Vec3::new(-0.4 * col as f32, 0., 0.4 * (1 + row) as f32))
            .unwrap();
        let name = format!("node.editor.{:06}", i + 1);
        saved.added.insert(
            name.clone(),
            Waypoint {
                position,
                anchor: anchor.clone(),
            },
        );
        saved.linked.insert((previous.clone(), name.clone()));
        saved.linked.insert((name.clone(), previous));
        previous = name;
    }
    let opened = base.edited(&saved, &ground).unwrap();
    assert_eq!(ground.walks_checked.swap(0, Relaxed), 1000);
    let i = opened.find("node.editor.000250").unwrap();
    let action = Edit::Move(opened.points[i].position + 0.05 * Vec3::Z);
    let (next, changed, _) = base.propose(&opened, &saved, &ground, i, action).unwrap();
    assert_eq!(ground.walks_checked.swap(0, Relaxed), 4);
    let reopened = base.edited(&next, &ground).unwrap();
    assert_eq!(ground.walks_checked.swap(0, Relaxed), 1000);
    assert_eq!(changed.points[i].position, reopened.points[i].position);
    // The last branch may be removed. The middle one would orphan the tail.
    assert!(
        base.propose(&changed, &next, &ground, i, Edit::Remove)
            .is_err()
    );
    let end = changed.find("node.editor.000500").unwrap();
    assert!(
        base.propose(&changed, &next, &ground, end, Edit::Remove)
            .is_ok()
    );
    assert_eq!(ground.walks_checked.load(Relaxed), 0);
    // Replacing scene collision invalidates the proof even for a pure cut.
    let other_zone = Ground::fixture("zone.church");
    assert!(
        base.propose(&changed, &next, &other_zone, end, Edit::Remove)
            .is_err()
    );
}

#[test]
fn resetting_a_node_rejects_conflicts_with_new_waypoints() {
    let base = graph();
    let ground = Ground::fixture("zone.start");
    let (edits, shown, _) = base
        .propose(&base, &default(), &ground, 1, Edit::Move(Vec3::Z))
        .unwrap();
    let (edits, shown, _) = base
        .propose(&shown, &edits, &ground, 1, Edit::Extend(Vec3::ZERO))
        .unwrap();
    assert!(
        base.propose(&shown, &edits, &ground, 1, Edit::ResetPosition)
            .is_err()
    );
    assert!(
        base.propose(&shown, &default(), &ground, 1, Edit::Move(Vec3::X))
            .is_err()
    );
    let mut conflict = edits.clone();
    conflict.moved.clear();
    assert!(base.edited(&conflict, &ground).is_err());
    assert!(base.edited(&edits, &ground).is_ok());
}

#[test]
fn walk_groups_match_directed_search_even_with_one_way_gates() {
    let mut base = graph();
    let candidates = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)];
    for mask in 0..64 {
        for edges in &mut base.outgoing {
            edges.clear();
        }
        for (bit, (from, to)) in candidates.into_iter().enumerate() {
            let kind = if mask & (1 << bit) == 0 {
                LinkKind::Gated
            } else if from < to {
                LinkKind::Walk
            } else {
                LinkKind::Authored
            };
            base.outgoing[from].push(Link { to, kind });
        }
        let groups = base.walk_components();
        for (from, to) in candidates {
            assert_eq!(
                groups[from] == groups[to],
                base.walk_reaches(from, to) && base.walk_reaches(to, from)
            );
        }
    }
}

fn spawn_room_play(mut game: GameDefinition, floor: Vec3) -> App {
    use crate::{
        access::{SpawnDefinition, ZoneVolumeDefinition},
        assets::{WorldCollider, WorldContents},
        environment::VolumeDefinition,
        session::SessionSetup,
    };
    use avian3d::prelude::Collider;
    // In the game these fields come from the exported actor, zone and
    // collision assets. Use a level test floor with a single walkable zone.
    game.access.doors.clear();
    game.content.enemies = serde_json::from_value(serde_json::json!([{
        "id": "enemy.zombie", "health": 100, "damage": 50, "presentation": null,
        "physics": { "radius": 0.381, "height": 1.8288, "crawler_height": 0.75 }
    }]))
    .unwrap();
    let mut vertices = Vec::new();
    for x in [-10., 10.] {
        for y in [-2., 2.] {
            for z in [-10., 10.] {
                vertices.push([x, y, z]);
            }
        }
    }
    let zone = ZoneId("zone.start".into());
    game.access.volumes = vec![ZoneVolumeDefinition {
        zone: zone.clone(),
        volume: VolumeDefinition {
            id: "start".into(),
            position: floor.into(),
            vertices,
            contents: 0,
            surface_flags: Vec::new(),
        },
    }];
    game.access.spawns = vec![SpawnDefinition {
        id: "test.spawn".into(),
        zone,
        position: floor.into(),
        rising: false,
        falling: false,
        find_flesh: false,
        yaw: 0.,
        desired_origin: None,
    }];
    let mut app = App::new();
    app.insert_resource(game)
        .add_plugins(super::super::NavigationPlugin)
        .configure_sets(
            OnEnter(GameState::StartingSession),
            (SessionSetup::Initialize, SessionSetup::World).chain(),
        );
    install_game(&mut app);
    app.world_mut().spawn((
        WorldCollider,
        WorldContents(1),
        GlobalTransform::from_translation(floor - 0.5 * Vec3::Y),
        Collider::cuboid(24., 1., 24.),
    ));
    app
}

#[test]
fn origins_spawn_room_accepts_edits_and_routes_zombies_through_the_detour() {
    // Full exported graph and production solver. A local flat test floor
    // stands in for the proprietary collision GLB during clean-checkout CI.
    let mut game: GameDefinition =
        crate::origins::read(std::path::Path::new("gameplay/origins/game.json"));
    let base = Graph::from_game(&game).unwrap();
    assert_eq!(base.points.len(), game.content.navigation_nodes.len());
    assert_eq!(
        base.outgoing.iter().map(Vec::len).sum::<usize>(),
        game.content.navigation_links.len()
    );
    let middle = Vec3::new(69.9, -9.011, -136.55);
    let ground = Ground::fixture_at("zone.start", middle);
    let from = base.find("node.native.2206").unwrap();
    let to = base.find("node.native.2210").unwrap();
    for index in [1940, 1941, 2162] {
        assert!(base.points[index].fixed.is_some());
        assert!(
            base.propose(&base, &default(), &ground, index, Edit::Move(middle))
                .is_err()
        );
    }
    for index in [2204, from, to, 2529] {
        let point = base.points[index].position;
        let (edit, moved, _) = base
            .propose(
                &base,
                &default(),
                &ground,
                index,
                Edit::Move(point + 0.15 * Vec3::X),
            )
            .unwrap();
        assert_eq!(edit.moved.len(), 1);
        assert_eq!(moved.points[index].id, base.points[index].id);
        assert_eq!(moved.points[index].position.x, point.x + 0.15);
        let (reset, _, _) = base
            .propose(&moved, &edit, &ground, index, Edit::ResetPosition)
            .unwrap();
        assert!(reset.is_empty());
    }

    let (e, g, i) = base
        .propose(&base, &default(), &ground, from, Edit::Extend(middle))
        .unwrap();
    let (e, g, _) = base.propose(&g, &e, &ground, i, Edit::Connect(to)).unwrap();
    let (e, g, _) = base
        .propose(&g, &e, &ground, from, Edit::Disconnect(to))
        .unwrap();
    let waypoint = g.points[i].position;
    // On bound maps the runtime expects native path metadata for the perk
    // machine's dynamic path disconnection.
    game.content.navigation_nodes[from].native = Some(NativePathNode {
        r#type: 1,
        spawn_flags: 0,
        on_elevator: false,
    });
    let mut play = spawn_room_play(game, middle);
    let world = play.world_mut();
    let probe = move |collision: MapCollision, game: Res<GameDefinition>| {
        collision.validate_player_start(&game, middle + Vec3::Y * 0.35)
    };
    let clip = world
        .spawn((
            crate::assets::WorldCollider,
            crate::assets::WorldContents(0x20000),
            GlobalTransform::from_translation(middle + Vec3::Y),
            avian3d::prelude::Collider::cuboid(1., 2., 1.),
        ))
        .id();
    assert_eq!(
        world.run_system_once(probe).unwrap().unwrap(),
        middle + Vec3::Y * 0.35
    );
    world
        .entity_mut(clip)
        .insert(crate::assets::WorldContents(0x10000));
    assert!(world.run_system_once(probe).unwrap().is_err());
    // Keep the player-only blocker in place while validating the zombie route.
    let level = world.spawn(LevelPreview).id();
    world.clear_trackers();
    world.run_system_once(apply_paths).unwrap();
    assert!(!world.is_resource_changed::<GameDefinition>());
    // A single forbidden endpoint rejects the entire transaction, including
    // the otherwise valid detour. Do not leave a partially updated definition.
    let mut invalid = e.clone();
    invalid.moved.insert(base.points[1941].id.clone(), middle);
    world.entity_mut(level).insert(invalid);
    world.run_system_once(apply_paths).unwrap();
    assert!(!world.is_resource_changed::<GameDefinition>());
    world.entity_mut(level).insert(e);
    let mut access = ZoneAccess::default();
    access.reachable.insert(ZoneId("zone.start".into()));
    access.active.insert(ZoneId("zone.start".into()));
    world.insert_resource(access);
    let perk = world.spawn_empty().id();
    let a = base.points[from].position;
    let b = base.points[to].position;
    for _ in 0..2 {
        // Both the first launch and a match restart run the real systems.
        world.run_schedule(OnEnter(GameState::StartingSession));
        assert_eq!(
            world
                .resource::<GameDefinition>()
                .content
                .navigation_nodes
                .len(),
            base.points.len() + 1
        );
        assert!(world.resource::<Navigation>().admissions.is_empty());
        world.resource_mut::<ZoneAccess>().set_changed();
        world.run_system_once(super::super::refresh).unwrap();
        world.resource_scope(|world, mut nav: Mut<Navigation>| {
            let access = world.resource::<ZoneAccess>();
            assert_eq!(nav.admissions, vec![0]);
            assert_eq!(nav.spawns[0].source, "test.spawn");
            assert_eq!(nav.destination(a, b, access), waypoint);
            assert_eq!(nav.destination(b, a, access), a);
            assert!(!nav.direct_allowed(a, b, access));
            assert!(nav.direct_allowed(b, a, access));
            assert!(nav.nodes[i].native.is_some());
            assert_eq!(nav.nodes.len(), base.points.len() + 1);
            // The cut shifts native slots. Both blocker state and cached
            // routes must now point at the final authored adjacency lists.
            let slot = nav.edges[from]
                .iter()
                .position(|edge| edge.to == i)
                .unwrap();
            assert!(nav.edges[from][slot].same_zone);
            assert!(nav.nodes[i].disconnectable(waypoint, 1.));
            assert!(nav.blocked_paths.is_empty());
            assert!(nav.direct_allowed(a, waypoint, access));
            assert_eq!(
                nav.direct_allowed(a, waypoint, &ZoneAccess::default()),
                nav.nodes[from].exterior && nav.nodes[i].exterior
            );
            nav.replace_blocked_paths(perk, Some(vec![(from, slot)]));
            assert!(!nav.direct_allowed(a, waypoint, access));
            assert!(nav.direct_allowed(waypoint, a, access));
            assert!(nav.cache.is_empty());
            nav.connect_paths(perk);
            assert_eq!(nav.destination(a, b, access), waypoint);
            nav.replace_blocked_paths(perk, Some(vec![(from, slot)]));
            // The original climb is still present at its original index.
            assert!(
                nav.edges[1941]
                    .iter()
                    .any(|e| e.to == 1940 && e.traversal != Traversal::Walk)
            );
            let mut reachable = ZoneAccess::default();
            reachable
                .reachable
                .extend(nav.nodes.iter().map(|node| node.zone.clone()));
            let feet = nav.nodes[624].point.with_y(7.2644);
            let landing = nav.nodes[625].point;
            assert_eq!(
                nav.traversal(feet, landing, &reachable).unwrap().alias,
                "zm_scaffold_72"
            );
            nav.edges[624]
                .iter_mut()
                .find(|edge| edge.to == 625)
                .unwrap()
                .chamber_blocked = true;
            assert!(nav.traversal(feet, landing, &reachable).is_none());
        });
    }
}
