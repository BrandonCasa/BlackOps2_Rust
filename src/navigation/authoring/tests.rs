use super::*;
use crate::{access::ZoneAccess, navigation::Navigation};
use bevy::ecs::system::RunSystemOnce;
use renzora_bsn::{
    DynamicSceneBuilder,
    bsn::{BsnSerializer, SceneSerializer},
};

fn graph() -> Graph {
    let mut graph = Graph {
        points: Vec::new(),
        outgoing: Vec::new(),
        indices: HashMap::new(),
    };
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
    assert!(ground.check_walk(at, base.points[1].position).is_ok());
    assert!(ground.check_walk(base.points[1].position, at).is_err());
    assert!(base.propose(&base, &default(), &ground, 0, Edit::Move(at)).is_err());
    base.outgoing[1].retain(|edge| edge.to != 0);
    assert!(base.propose(&base, &default(), &ground, 0, Edit::Move(at)).is_ok());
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
    let world = app.world_mut();
    let id = world.spawn(edit.clone()).id();
    let registry = world.resource::<AppTypeRegistry>().clone();
    let scene = DynamicSceneBuilder::from_world(world)
        .extract_entity(id)
        .build();
    let body = BsnSerializer.serialize(&scene, &registry.read()).unwrap();
    assert!(body.contains("origins::ZombiePaths"));
    assert!(!body.contains("node.native.0"));
    world.despawn(id);
    let restored = BsnSerializer.deserialize(&body, &registry.read()).unwrap();
    restored
        .write_to_world(world, &mut Default::default())
        .unwrap();
    let loaded = world.query::<&ZombiePaths>().single(world).unwrap();
    assert_eq!(loaded, &edit);
    assert_eq!(source.edited(loaded, &ground).unwrap().points.len(), 4);
}

#[test]
fn loaded_edits_are_atomic_across_bad_ids_zones_and_orphan_custom_nodes() {
    let ground = Ground::fixture("zone.start");
    let mut base = graph();
    let good = base.propose(&base, &default(), &ground, 0, Edit::Extend(Vec3::Z)).unwrap().0;
    let current = base.edited(&good, &ground).unwrap();
    assert_eq!(current.points.len(), 4);
    let mut bad = good.clone();
    bad.linked.insert(("node.native.0".into(), "node.native.999".into()));
    assert!(base.edited(&bad, &ground).is_err());
    bad = good.clone();
    bad.linked.clear();
    assert!(base.edited(&bad, &ground).is_err());
    bad = good.clone();
    bad.added.values_mut().next().unwrap().anchor = "node.editor.000001".into();
    assert!(base.edited(&bad, &ground).is_err());
    bad = good.clone();
    bad.moved.insert("node.native.1".into(), Vec3::splat(f32::NAN));
    assert!(base.edited(&bad, &ground).is_err());
    assert_eq!(base.points.len(), 3);
    assert_eq!(base.edited(&good, &ground).unwrap().points[3].id, current.points[3].id);
    base.points[2].zone = ZoneId("zone.church".into());
    assert!(base.propose(&base, &default(), &ground, 0, Edit::Connect(2)).is_err());
}

#[test]
fn deleting_an_unneeded_branch_keeps_the_other_branch_identity() {
    let base = graph();
    let ground = Ground::fixture("zone.start");
    let (one, g, first) = base.propose(&base, &default(), &ground, 1, Edit::Extend(Vec3::Z)).unwrap();
    let (two, g, second) = base.propose(&g, &one, &ground, 1, Edit::Extend(Vec3::NEG_Z)).unwrap();
    let retained = g.points[second].id.clone();
    let removed = g.points[first].id.clone();
    let (remaining, g, _) = base.propose(&g, &two, &ground, first, Edit::Remove).unwrap();
    assert!(g.find(&removed).is_none());
    let i = g.find(&retained).unwrap();
    assert!(g.outgoing[1].iter().any(|e| e.to == i));
    assert_eq!(g.outgoing[i][0].to, 1);
    let (_, g, added) = base.propose(&g, &remaining, &ground, 1, Edit::Extend(Vec3::Z * 2.)).unwrap();
    assert_ne!(g.points[added].id, retained);
    assert!(g.find(&retained).is_some());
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
        assert!(base.propose(&base, &default(), &ground, index, Edit::Move(middle)).is_err());
    }
    for index in [2204, from, to, 2529] {
        let point = base.points[index].position;
        let (edit, moved, _) = base.propose(
            &base, &default(), &ground, index, Edit::Move(point + 0.15 * Vec3::X),
        ).unwrap();
        assert_eq!(edit.moved.len(), 1);
        assert_eq!(moved.points[index].id, base.points[index].id);
        assert_eq!(moved.points[index].position.x, point.x + 0.15);
        let (reset, _, _) = base.propose(&moved, &edit, &ground, index, Edit::ResetPosition).unwrap();
        assert!(reset.is_empty());
    }

    let (e, g, i) = base.propose(&base, &default(), &ground, from, Edit::Extend(middle)).unwrap();
    let (e, g, _) = base.propose(&g, &e, &ground, i, Edit::Connect(to)).unwrap();
    let (e, g, _) = base.propose(&g, &e, &ground, from, Edit::Disconnect(to)).unwrap();
    let waypoint = g.points[i].position;
    // On bound maps the runtime expects native path metadata for the perk
    // machine's dynamic path disconnection.
    game.content.navigation_nodes[from].native = Some(NativePathNode { r#type: 1, spawn_flags: 0 });
    g.commit(&e, &mut game);
    let mut world = World::new();
    world.insert_resource(game);
    world.init_resource::<Navigation>();
    world.run_system_once(super::super::reset).unwrap();
    let mut access = ZoneAccess::default();
    access.reachable.insert(ZoneId("zone.start".into()));
    let a = base.points[from].position;
    let b = base.points[to].position;
    for _ in 0..2 {
        {
            let mut nav = world.resource_mut::<Navigation>();
            assert_eq!(nav.destination(a, b, &access), waypoint);
            assert_eq!(nav.destination(b, a, &access), a);
            assert!(!nav.direct_allowed(a, b, &access));
            assert!(nav.direct_allowed(b, a, &access));
            assert!(nav.nodes[i].native.is_some());
            assert_eq!(nav.nodes.len(), base.points.len() + 1);
            // The original climb is still present at its original index.
            assert!(nav.edges[1941].iter().any(|e| e.to == 1940 && e.traversal != Traversal::Walk));
        }
        world.run_system_once(super::super::reset).unwrap();
    }
}
