use super::*;
use crate::test_support;
use bevy::ecs::system::RunSystemOnce;

#[test]
fn collecting_out_of_order_never_spends_parts_on_the_other_machine() {
    let mut app = App::new();
    app.add_message::<Activated>().add_systems(Update, assemble);
    let world = app.world_mut();
    world.run_system_once(setup).unwrap();
    let benches = [Kind::Shaker, Kind::Lifeline].map(|kind| {
        world
            .query::<(Entity, &Bench)>()
            .iter(world)
            .find(|(_, b)| b.kind == kind)
            .unwrap()
            .0
    });
    let parts = benches.map(|bench| {
        [0, 1, 2].map(|i| {
            world
                .query::<(Entity, &Part)>()
                .iter(world)
                .find(|(_, p)| p.bench == bench && p.index == i)
                .unwrap()
                .0
        })
    });
    let activate = |app: &mut App, ids: &[Entity]| {
        for &id in ids {
            app.world_mut().write_message(Activated(id));
        }
        app.update();
    };
    activate(
        &mut app,
        &[
            benches[0],
            parts[0][2],
            parts[0][2],
            parts[1][0],
            parts[0][0],
            benches[0],
        ],
    );
    let a = app.world().get::<Bench>(benches[0]).unwrap();
    assert_eq!(a.parts.count_ones(), 2);
    assert!(!a.built);
    assert!(
        app.world()
            .get::<UseSite>(benches[0])
            .unwrap()
            .prompt
            .contains("hammer")
    );
    assert!(app.world().get::<Part>(parts[0][2]).is_none());
    activate(&mut app, &[parts[0][1]]);
    let ready = app.world().get::<UseSite>(benches[0]).unwrap();
    assert!(ready.enabled && !ready.hint && ready.seconds > 0.);
    activate(&mut app, &benches);
    assert!(app.world().get::<Bench>(benches[0]).unwrap().built);
    let b = app.world().get::<Bench>(benches[1]).unwrap();
    assert!(!b.built && b.parts.count_ones() == 1);
    activate(&mut app, &[parts[1][1], parts[1][2], benches[1]]);
    assert!(app.world().get::<Bench>(benches[1]).unwrap().built);
}

#[test]
fn all_six_pickups_and_both_worktops_can_be_reached_from_open_floor() {
    let mut app = test_support::fixed_physics_app();
    app.world_mut()
        .run_system_once(|mut commands: Commands| {
            crate::maps::dead_air::collision(&mut commands);
        })
        .unwrap();
    app.world_mut().run_system_once(setup).unwrap();
    app.update();
    app.update();
    app.world_mut()
        .run_system_once(
            |query: SpatialQuery, sites: Query<(&UseSite, &Transform)>| {
                let mut search = crate::interactions::InteractionSearch::default();
                assert_eq!(sites.iter().count(), 8);
                for (site, pose) in &sites {
                    let target = pose.translation;
                    let stand = target + *pose.back() * 1.1;
                    search.eye = stand.with_y(wings::floor(stand.x) + 1.53);
                    search.forward = (target - search.eye).normalize();
                    assert!(
                        search
                            .visible(&query, target, site.reach, 0.53, 0.22)
                            .is_some(),
                        "{target:?}"
                    );
                    let ground = query
                        .cast_ray(search.eye, Dir3::NEG_Y, 2., true, &environment::solids([]))
                        .unwrap();
                    assert!((ground.distance - 1.53).abs() < 0.01, "{stand:?}");
                }
            },
        )
        .unwrap();
}

#[test]
fn deployment_checks_support_sight_effects_expiry_and_round_recharge() {
    let mut app = test_support::fixed_physics_app();
    app.init_resource::<Session>()
        .init_resource::<GameInput>()
        .add_message::<crate::actions::Rumble>()
        .init_resource::<DamageQueue>();
    let world = app.world_mut();
    world.run_system_once(setup).unwrap();
    for mut b in world.query::<&mut Bench>().iter_mut(world) {
        b.built = true;
        b.parts = 7;
    }
    let [shaker, lifeline] = [Kind::Shaker, Kind::Lifeline].map(|kind| {
        world
            .query::<(Entity, &Device)>()
            .iter(world)
            .find(|(_, d)| d.0 == kind)
            .unwrap()
            .0
    });
    // The forward machine lands at (0, 0, -1.35). The barrier is between
    // its driver and the second zombie, but clear of the player.
    for (size, position) in [
        (Vec3::new(20., 1., 20.), Vec3::new(0., -0.5, 0.)),
        (Vec3::new(0.24, 2., 3.), Vec3::new(1.65, 1., -1.35)),
    ] {
        world.spawn((
            avian3d::prelude::RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(position),
        ));
    }
    let player = world
        .spawn((
            test_support::standing_player(1.8, 1.6),
            Vitality::human(
                72,
                100,
                50,
                crate::life::PlayerLethalPolicy::SoloOrLastEligiblePlayer,
            )
            .unwrap(),
            Transform::from_xyz(0., 0.9, -8.5),
        ))
        .id();
    let [near, covered, far] = [
        Vec3::new(-1.3, 0., -1.35),
        Vec3::new(2.7, 0., -1.35),
        Vec3::new(-6.8, 0., -1.35),
    ]
    .map(|start| {
        world
            .spawn((
                Zombie::new(
                    start,
                    crate::origins::ContentId("enemy.zombie".into()),
                    crate::rounds::Gait::Walk,
                ),
                Transform::from_translation(start),
                Vitality::ordinary_actor(600, 600).unwrap(),
            ))
            .id()
    });
    app.update();
    app.update();
    let world = app.world_mut();
    world.resource_mut::<GameInput>().buildable = true;
    world.run_system_once(deploy).unwrap();
    assert!(
        world.get::<Running>(shaker).is_none(),
        "partly over an edge"
    );
    world.get_mut::<Transform>(player).unwrap().translation.z = 0.;
    world.run_system_once(deploy).unwrap();
    assert!(
        world.get::<Running>(shaker).is_some(),
        "failed placement retained its charge"
    );
    world.resource_mut::<GameInput>().buildable = false;
    world.resource_mut::<GameInput>().drone = true;
    world.run_system_once(deploy).unwrap();
    assert!(
        world.get::<Running>(lifeline).is_none(),
        "cannot stack both machines"
    );
    world.get_mut::<Player>(player).unwrap().yaw = std::f32::consts::PI;
    world.run_system_once(deploy).unwrap();
    assert!(world.get::<Running>(lifeline).is_some());
    world
        .resource_mut::<Time<Fixed>>()
        .advance_by(std::time::Duration::from_millis(500));
    world.run_system_once(pulse).unwrap();
    let damage = &world.resource::<DamageQueue>().0;
    assert_eq!(damage.len(), 1);
    assert_eq!(damage[0].target, near);
    assert_eq!(damage[0].attacker, player);
    assert!(world.get::<Zombie>(near).unwrap().stunned > 0.);
    for e in [covered, far] {
        assert_eq!(world.get::<Zombie>(e).unwrap().stunned, 0.);
    }
    assert_eq!(world.get::<Vitality>(player).unwrap().current(), Some(90));
    world.run_system_once(pulse).unwrap();
    assert_eq!(world.get::<Vitality>(player).unwrap().current(), Some(100));
    assert_eq!(world.get::<Running>(lifeline).unwrap().healed, 28);
    for _ in 2..36 {
        world.run_system_once(pulse).unwrap();
    }
    assert_eq!(world.get::<Running>(shaker).unwrap().pulses, 9);
    assert_eq!(world.get::<Running>(lifeline).unwrap().pulses, 36);
    world.run_system_once(pulse).unwrap();
    world.run_system_once(deploy).unwrap();
    for e in [shaker, lifeline] {
        assert!(world.get::<Running>(e).is_none());
        assert_eq!(world.get::<Visibility>(e), Some(&Visibility::Hidden));
    }
    world.resource_mut::<Session>().round += 1;
    world.run_system_once(deploy).unwrap();
    assert!(world.get::<Running>(lifeline).is_some());
}
