use super::*;
use crate::{origins::WeaponDelivery, test_support};
use bevy::ecs::system::RunSystemOnce;

fn game() -> GameDefinition {
    let mut game = test_support::armed_game();
    let mut gun = test_support::weapon("weapon.c96_zm").clone();
    gun.id = WeaponId("weapon.slipgun_zm".into());
    gun.mechanics.delivery = WeaponDelivery::Projectile;
    gun.mechanics.projectile_speed = 162.56;
    gun.mechanics.projectile_up_speed = 0.;
    gun.mechanics.projectile_lifetime = 10.;
    game.content.weapons.push(gun);
    game
}

#[test]
fn snapshots_project_the_same_growing_pool_without_replaying_a_kill() {
    let game = game();
    let gun = game.content.weapon_named("weapon.slipgun_zm").unwrap();
    let mut host = Ordnance::default();
    let source = host.fire(1, gun, Vec3::Y, Vec3::ZERO, None);
    host.bolts.clear();
    host.impact(&source, None, Vec3::ZERO, Vec3::Y, 0);
    host.pools.push(Pool {
        source: source.clone(),
        origin: Vec3::ZERO,
        normal: Vec3::Y,
        age: 0.25,
        life: 24.,
    });
    host.kill(&source, 12, BODY, 0);
    let bytes = serde_json::to_vec(&host).unwrap();
    let mut copy: Ordnance = serde_json::from_slice(&bytes).unwrap();
    assert!(copy.valid(&game));
    assert!(copy.bursts.is_empty());
    assert_eq!(copy.kills, 1);
    let (mut first, mut second) = (Goo::default(), Goo::default());
    host.project(&mut first);
    copy.project(&mut second);
    assert_eq!(
        first.pools().next().unwrap().radius,
        second.pools().next().unwrap().radius
    );
    assert!(second.wet_at(Vec3::ZERO));
    assert!(!second.wet_at(Vec3::Y));
    copy.pools[0].normal = Vec3::ZERO;
    assert!(!copy.valid(&game));
}

#[test]
fn slide_coasts_recovers_then_waits_for_dry_ground() {
    let game = game();
    let mut walker = Walker::new(1);
    walker.speed = game.tuning.zombie_speed;
    let step = |w: &mut Walker, wet| Slide::step(w, Vec3::X, wet, &game, 1. / 60.);
    let entry = step(&mut walker, true).unwrap();
    assert!(entry.x > 0.);
    assert!(step(&mut walker, true).unwrap().x < entry.x);
    let mut recovery = false;
    for _ in 0..300 {
        let motion = step(&mut walker, true);
        if walker.slide.and_then(Slide::phase) == Some(SlidePose::Recover) {
            assert_eq!(motion, Some(Vec3::ZERO));
            recovery = true;
        }
    }
    assert!(recovery);
    assert!(step(&mut walker, true).is_none());
    assert!(step(&mut walker, false).is_none());
    assert_eq!(step(&mut walker, true), Some(entry));
}

fn arena(wall: Option<(Vec3, Vec3)>) -> (App, Entity, Entity, Entity) {
    let game = game();
    let mut app = test_support::fixed_physics_app();
    let world = app.world_mut();
    world.init_resource::<Session>();
    world.init_resource::<Goo>();
    let mut status = Survival {
        round: 1,
        remaining: 2,
        ..default()
    };
    let gun = game.content.weapon_named("weapon.slipgun_zm").unwrap();
    status
        .ordnance
        .fire(1, gun, BODY, BODY + Vec3::X * 10., None);
    world.insert_resource(status);
    world.spawn((
        RigidBody::Static,
        Collider::cuboid(20., 1., 20.),
        Transform::from_xyz(0., -0.5, 0.),
    ));
    if let Some((position, size)) = wall {
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(position),
        ));
    }
    let shooter = world.spawn(Survivor::spawn(1, "Guest".into(), &game)).id();
    let [front, next] = [(1, 0.), (2, 1.75)].map(|(id, z)| {
        world
            .spawn((
                Walker::new(id),
                Transform::from_xyz(4., 0., z),
                Hitboxes::humanoid(1.8, 0.31),
                Vitality::ordinary_actor(100, 100).unwrap(),
            ))
            .id()
    });
    world.insert_resource(game);
    for _ in 0..3 {
        app.update();
    }
    (app, shooter, front, next)
}

fn steps(world: &mut World, count: usize) {
    for _ in 0..count {
        world.run_system_once(advance).unwrap();
    }
}

#[test]
fn direct_hit_then_delayed_chain_credit_the_remote_shooter_once() {
    let (mut app, shooter, front, next) = arena(None);
    let world = app.world_mut();
    steps(world, 1);
    let state = &world.resource::<Survival>().ordnance;
    assert_eq!(state.bolts.len(), 1);
    assert!((state.bolts[0].position.x - 2.54).abs() < 0.001);
    steps(world, 1);
    assert!(world.get_entity(front).is_err());
    assert!(world.get_entity(next).is_ok());
    let state = world.resource::<Survival>();
    assert_eq!(state.remaining, 1);
    assert_eq!(state.ordnance.impacts, 1);
    assert_eq!(state.ordnance.pools.len(), 1);
    assert_eq!(state.ordnance.pools[0].source.owner, 1);
    assert_eq!(world.resource::<Goo>().pools().len(), 1);
    steps(world, 10);
    let state = &world.resource::<Survival>().ordnance;
    assert_eq!(state.marks.len(), 1);
    assert_eq!(state.marks[0].target, 2);
    assert_eq!(state.marks[0].source.shot, 1);
    assert!(world.get_entity(next).is_ok());
    steps(world, 105);
    assert!(world.get_entity(next).is_err());
    assert_eq!(world.get::<Survivor>(shooter).unwrap().kills, 2);
    assert_eq!(world.resource::<Survival>().remaining, 0);
    assert_eq!(world.resource::<Survival>().ordnance.kills, 2);
}

#[test]
fn game_over_retires_both_host_and_published_wet_fields() {
    let (mut app, _, _, _) = arena(None);
    let world = app.world_mut();
    steps(world, 12);
    assert_eq!(world.resource::<Survival>().ordnance.marks.len(), 1);
    assert_eq!(world.resource::<Goo>().pools().len(), 1);
    world.resource_mut::<Survival>().over = true;
    steps(world, 1);
    let ord = &world.resource::<Survival>().ordnance;
    assert!(
        ord.pools.is_empty()
            && ord.bolts.is_empty()
            && ord.marks.is_empty()
            && ord.bursts.is_empty()
    );
    assert_eq!(ord.kills, 1);
    assert_eq!(world.resource::<Goo>().pools().len(), 0);
}

#[test]
fn swept_bolt_stops_at_a_thin_wall_and_lands_on_its_near_side() {
    let (mut app, shooter, front, _) =
        arena(Some((Vec3::new(1., 1., 0.), Vec3::new(0.01, 2., 2.))));
    let world = app.world_mut();
    steps(world, 3);
    assert!(world.get_entity(front).is_ok());
    let ord = &world.resource::<Survival>().ordnance;
    assert_eq!(ord.impacts, 1);
    assert!(ord.bolts.is_empty());
    assert_eq!(ord.pools.len(), 1);
    assert!((0.7..0.9).contains(&ord.pools[0].origin.x));
    assert_eq!(world.get::<Survivor>(shooter).unwrap().kills, 0);
}

#[test]
fn chains_cannot_cross_walls_or_transfer_to_a_new_occupant_of_the_slot() {
    for wall in [
        Some((Vec3::new(4., 1., 0.85), Vec3::new(1.5, 2., 0.05))),
        None,
    ] {
        let (mut app, shooter, _, next) = arena(wall);
        let world = app.world_mut();
        steps(world, 12);
        let mut state = world.resource_mut::<Survival>();
        assert_eq!(state.ordnance.marks.len(), usize::from(wall.is_none()));
        state.ordnance.disconnect(1);
        steps(world, 110);
        assert!(world.get_entity(next).is_ok());
        assert_eq!(world.get::<Survivor>(shooter).unwrap().kills, 1);
    }
}

#[test]
fn ordinary_pistol_forwards_the_hit_without_turning_it_into_an_explosion() {
    use crate::multiplayer::zombies::{Input, survivors};
    use avian3d::collider_tree::ColliderTrees;
    let mut game = game();
    game.spawn = [0.; 3];
    game.yaw = 0.;
    let gun = test_support::weapon("weapon.c96_zm");
    let mut world = World::new();
    world.init_resource::<ColliderTrees>();
    world.init_resource::<Time<Fixed>>();
    world.insert_resource(Survival {
        round: 1,
        remaining: 1,
        ..default()
    });
    let mut actor = world.spawn(Survivor::spawn(0, "Host".into(), &game));
    actor.get_mut::<Input>().unwrap().0.fire = true;
    actor.get_mut::<Survivor>().unwrap().inventory =
        crate::weapons::WeaponInventory::temporary(gun, 2);
    let player = actor.id();
    let target = world
        .spawn((
            Walker::new(5),
            Transform::from_xyz(0., game.tuning.eye_height - 0.9, -1.),
            Hitboxes::humanoid(1.8, 0.31),
            Vitality::ordinary_actor(2000, 2000).unwrap(),
        ))
        .id();
    world.insert_resource(game);
    world.run_system_once(survivors::shoot).unwrap();
    let ord = &world.resource::<Survival>().ordnance;
    assert_eq!((ord.shots, ord.impacts, ord.kills), (1, 1, 0));
    let event = ord.events.back().unwrap();
    assert!(event.kind == Kind::Impact);
    assert_eq!(event.target, Some(5));
    assert_eq!(event.source.owner, 0);
    assert_eq!(event.source.weapon, gun.id);
    assert_eq!(event.surface, 7);
    assert!(ord.bolts.is_empty() && ord.pools.is_empty() && ord.bursts.is_empty());
    assert!(world.get::<Vitality>(target).unwrap().current().unwrap() < 2000);
    assert_eq!(
        world
            .get::<Survivor>(player)
            .unwrap()
            .inventory
            .active()
            .unwrap()
            .magazine,
        gun.magazine - 1
    );
}

fn workshop_range(weapon: &str, upgrade: bool, offsets: &[f32]) -> (App, Entity, Vec<Entity>) {
    use crate::multiplayer::zombies::{Input, survivors};
    let mut game = test_support::armed_game();
    crate::weapons::dead_air::install_test_profiles(&mut game);
    game.map = crate::maps::MapId::DeadAir;
    game.spawn = [0.; 3];
    game.spawn_points = vec![game.spawn; 4];
    game.yaw = 0.;
    let base = game.content.weapon_named(weapon).unwrap();
    let id = if upgrade {
        base.upgraded.as_ref().unwrap()
    } else {
        &base.id
    }
    .clone();
    let gun = game
        .content
        .weapons
        .iter_mut()
        .find(|w| w.id == id)
        .unwrap();
    gun.mechanics.spread = [0.; 4];
    gun.mechanics.hip_spread = None;
    let inventory = crate::weapons::WeaponInventory::temporary(gun, 2);
    let mut app = test_support::fixed_physics_app();
    let world = app.world_mut();
    world.insert_resource(Survival {
        round: 1,
        remaining: offsets.len() as u32,
        ..default()
    });
    let mut guest = world.spawn(Survivor::spawn(3, "Fourth".into(), &game));
    guest.get_mut::<Input>().unwrap().0.fire = true;
    guest.get_mut::<Survivor>().unwrap().inventory = inventory;
    let owner = guest.id();
    world.spawn((
        RigidBody::Static,
        Collider::cuboid(0.08, 4., 6.),
        Transform::from_xyz(-0.6, 1., -1.),
    ));
    let targets = offsets
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            let health = if i == 0 { 100 } else { 4000 };
            world
                .spawn((
                    Walker::new(i as u32 + 1),
                    Transform::from_xyz(x, game.tuning.eye_height - BODY.y, -1.),
                    Hitboxes::humanoid(1.8, 0.31),
                    Vitality::ordinary_actor(health, health).unwrap(),
                ))
                .id()
        })
        .collect();
    world.insert_resource(game);
    app.update();
    app.update();
    app.world_mut().run_system_once(survivors::shoot).unwrap();
    (app, owner, targets)
}

#[test]
fn guest_corona_hits_once_with_falloff_occlusion_and_a_replayable_flash() {
    use crate::weapons::dead_air::CORONA;
    for upgrade in [false, true] {
        let (app, owner, targets) = workshop_range(CORONA, upgrade, &[0., 0.9, 2., 2.8, -1.]);
        let world = app.world();
        let state = world.resource::<Survival>();
        assert_eq!(world.get::<Survivor>(owner).unwrap().kills, 1);
        assert_eq!(state.remaining, 4);
        assert!(world.get_entity(targets[0]).is_err());
        let health = |index: usize| {
            world
                .get::<Vitality>(targets[index])
                .unwrap()
                .current()
                .unwrap()
        };
        assert!(health(1) < health(2) && health(2) < 4000);
        assert_eq!(health(3) < 4000, upgrade);
        assert_eq!(health(4), 4000);
        let snapshot: Ordnance =
            serde_json::from_slice(&serde_json::to_vec(&state.ordnance).unwrap()).unwrap();
        assert!(snapshot.valid(world.resource::<GameDefinition>()));
        assert_eq!(
            (snapshot.shots, snapshot.impacts, snapshot.kills),
            (1, 1, 1)
        );
        let flashes: Vec<_> = snapshot
            .events
            .iter()
            .filter(|e| e.kind == Kind::Corona)
            .collect();
        assert_eq!(flashes.len(), 1);
        assert_eq!(flashes[0].source.owner, 3);
        assert!(flashes[0].vector.is_normalized());
    }
}

#[test]
fn relay_jumps_once_per_exposed_walker_and_records_each_endpoint() {
    use crate::weapons::dead_air::RELAY;
    for upgrade in [false, true] {
        let (app, _, targets) =
            workshop_range(RELAY, upgrade, &[0., 2.7, 5.4, 8.1, 10.8, 13.5, -1.]);
        let world = app.world();
        let ord = &world.resource::<Survival>().ordnance;
        assert!(ord.valid(world.resource::<GameDefinition>()));
        let arcs: Vec<_> = ord.events.iter().filter(|e| e.kind == Kind::Arc).collect();
        let count = if upgrade { 5 } else { 4 };
        assert_eq!(arcs.len(), count);
        for (i, arc) in arcs.iter().enumerate() {
            assert_eq!(arc.target, Some(i as u32 + 2));
            assert_eq!(arc.source.owner, 3);
            assert_eq!(
                world.get::<Vitality>(targets[i + 1]).unwrap().current(),
                Some(if upgrade { 2250 } else { 3250 })
            );
            if i > 0 {
                assert_eq!(arcs[i - 1].vector, arc.point);
            }
        }
        assert_eq!(
            world.get::<Vitality>(targets[6]).unwrap().current(),
            Some(4000)
        );
    }
}
