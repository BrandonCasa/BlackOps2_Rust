use super::*;
use avian3d::collider_tree::ColliderTrees;
use bevy::ecs::system::RunSystemOnce;

fn game() -> GameDefinition {
    crate::test_support::GAME.clone()
}

pub(super) fn station() -> GameDefinition {
    let mut game = crate::test_support::armed_game();
    game.content.enemies = crate::test_support::ACTORS.enemies.clone();
    crate::maps::dead_air::configure(&mut game);
    game
}

#[test]
fn dead_air_starts_a_four_seat_wave_without_donor_collision() {
    let game = station();
    let mut app = crate::test_support::fixed_physics_app();
    collision::install(&mut app, std::path::Path::new(""), &game).unwrap();
    assert_eq!(game.spawn_points.len(), 4);
    for slot in 0..4 {
        app.world_mut()
            .spawn(Survivor::spawn(slot, format!("Crew{slot}"), &game));
    }
    app.insert_resource(game)
        .init_resource::<Session>()
        .init_resource::<Survival>();
    app.update();
    app.update();
    let world = app.world_mut();
    world
        .resource_mut::<Time<Fixed>>()
        .advance_by(std::time::Duration::from_secs(60));
    world.run_system_once(encounters::rounds).unwrap();
    let round = world.resource::<Survival>();
    assert_eq!(round.round, 1);
    assert!(round.remaining > world.resource::<GameDefinition>().rounds.population(1));
    let mut walkers = world.query_filtered::<&Transform, With<Walker>>();
    let feet = walkers.single(world).unwrap().translation;
    assert!(feet.y > -3. && feet.y < 4.);
    let mut players = world.query_filtered::<&Transform, With<Survivor>>();
    assert!(
        players
            .iter(world)
            .all(|p| p.translation.distance(feet) > 2.9)
    );
}

#[test]
fn dead_air_host_and_three_peers_share_positions_doors_and_custom_weapons() {
    use crate::multiplayer::network::{
        Lobby, NetworkPlugin,
        tests::{connect, loopback, wait_until},
    };
    fn tick(app: &mut App) {
        app.world_mut().run_schedule(PreUpdate);
        app.world_mut().run_schedule(FixedUpdate);
    }
    fn channel(app: &mut App, game: &GameDefinition) {
        app.add_plugins(NetworkPlugin)
            .insert_resource(game.clone())
            .init_resource::<Time<Fixed>>()
            .init_resource::<Survival>()
            .insert_resource(LevelReady)
            .configure_sets(
                FixedUpdate,
                (SurvivalStep::Receive, SurvivalStep::Publish).chain(),
            );
        replication::install(app);
    }
    let game = station();
    let lobby = Lobby {
        name: "Station 09".into(),
        map: "deadair".into(),
        mode: "survival".into(),
        zombies: true,
        capacity: 4,
        bots: 0,
        public: false,
    };
    let mut server = Server::bind(loopback(), lobby, String::new()).unwrap();
    server.reserve_host();
    let mut clients = [1, 2, 3].map(|id| {
        let client = connect(&mut server, &format!("Crew{id}"), "");
        assert_eq!(client.slot(), Some(id));
        assert_eq!(client.lobby().unwrap().map, "deadair");
        let mut app = App::new();
        app.insert_resource(client);
        channel(&mut app, &game);
        app
    });
    let mut host = App::new();
    host.insert_resource(server);
    channel(&mut host, &game);
    let mut captain = Survivor::new(0, "Captain".into(), &game);
    let gun = game
        .content
        .weapon_named(crate::weapons::dead_air::RELAY)
        .unwrap();
    captain.inventory.equip_from_menu(gun);
    host.world_mut().spawn(captain.into_bundle(&game));
    let mut team = salvage::Team::default();
    team.effects
        .take(crate::maps::dead_air::salvage::Salvage::Headline);
    host.world_mut().resource_mut::<Survival>().salvage = Some(team);
    let door = game.access.doors[0].connection.clone();
    host.world_mut()
        .resource_mut::<crate::access::ZoneAccess>()
        .open
        .insert(door.clone());
    wait_until(|| {
        tick(&mut host);
        for app in &mut clients {
            tick(app);
        }
        clients.iter_mut().all(|app| {
            let mut survivors = app.world_mut().query::<&Survivor>();
            survivors.iter(app.world()).count() == 4
        })
    });
    for app in &mut clients {
        let world = app.world_mut();
        let team = world.resource::<Survival>().salvage.as_ref().unwrap();
        assert!(
            team.effects
                .active(crate::maps::dead_air::salvage::Salvage::Headline)
        );
        assert!(world.resource::<crate::access::ZoneAccess>().opened(&door));
        let mut occupants = world.query::<(&Survivor, &Transform)>();
        for (player, pose) in occupants.iter(world) {
            let feet = pose.translation - Vec3::Y * (player.player.height * 0.5);
            assert!(feet.abs_diff_eq(
                Vec3::from_array(game.spawn_points[player.id as usize]),
                0.001
            ));
            if player.id == 0 {
                assert_eq!(player.inventory.active().unwrap().definition, gun.id);
            }
        }
    }
}

#[test]
fn dead_air_pack_replaces_the_buyers_active_slot_only_once() {
    let game = station();
    let mut world = World::new();
    let mut survivor = Survivor::new(1, "Guest".into(), &game);
    let gun = game
        .content
        .weapon_named(crate::weapons::dead_air::RELAY)
        .unwrap();
    let expected = gun.upgraded.clone().unwrap();
    survivor.inventory.equip_from_menu(gun);
    survivor.inventory.cancel_action();
    survivor.points = 5500;
    let entity = world.spawn(survivor.into_bundle(&game)).id();
    let pack = Vec3::from_array(game.stations.as_ref().unwrap().pack.position);
    world.get_mut::<Transform>(entity).unwrap().translation = pack + Vec3::Y - Vec3::Z;
    world.get_mut::<Input>(entity).unwrap().0.interact = true;
    world.init_resource::<Survival>();
    world.insert_resource(collision::initial_access(&game));
    world.insert_resource(game);
    world.run_system_once(survivors::interact).unwrap();
    let player = world.get::<Survivor>(entity).unwrap();
    assert_eq!(player.points, 500);
    assert_eq!(
        player.inventory.active().unwrap().definition,
        expected
    );
}

#[test]
fn admission_waits_for_a_loaded_client_before_starting_survival() {
    use crate::multiplayer::network::{
        Lobby, MAX_ZOMBIES_PLAYERS, NetworkPlugin,
        tests::{connect, loopback, wait_until},
    };

    fn tick(app: &mut App) {
        app.world_mut().run_schedule(PreUpdate);
        app.world_mut().run_schedule(FixedUpdate);
    }

    let lobby = Lobby {
        name: "Survival".into(),
        map: "origins".into(),
        mode: "survival".into(),
        zombies: true,
        capacity: MAX_ZOMBIES_PLAYERS,
        bots: 0,
        public: false,
    };
    let mut server = Server::bind(loopback(), lobby, String::new()).unwrap();
    let client = connect(&mut server, "Guest", "");
    assert_eq!(client.slot(), Some(0));
    let mut host = App::new();
    host.insert_resource(server)
        .init_resource::<ColliderTrees>()
        .init_resource::<Session>()
        .add_systems(
            FixedUpdate,
            encounters::rounds.in_set(SurvivalStep::Simulate),
        );
    let mut guest = App::new();
    guest.insert_resource(client);
    for app in [&mut host, &mut guest] {
        app.add_plugins(NetworkPlugin)
            .insert_resource(game())
            .init_resource::<Time<Fixed>>()
            .init_resource::<Survival>()
            .configure_sets(
                FixedUpdate,
                (
                    SurvivalStep::Receive,
                    SurvivalStep::Simulate,
                    SurvivalStep::Publish,
                )
                    .chain(),
            );
        replication::install(app);
    }
    let mut players = host.world_mut().query::<(&Survivor, &Input)>();
    for _ in 0..6 {
        tick(&mut guest);
        tick(&mut host);
    }
    assert_eq!(host.world().resource::<Server>().players(), 1);
    assert!(players.iter(host.world()).next().is_none());
    assert_eq!(host.world().resource::<Survival>().round, 0);

    guest.insert_resource(LevelReady);
    let mut controls = guest.world_mut().query::<&mut Input>();
    wait_until(|| {
        tick(&mut guest);
        tick(&mut host);
        controls.single(guest.world()).is_ok()
    });
    assert_eq!(host.world().resource::<Survival>().round, 1);
    assert_eq!(players.single(host.world()).unwrap().0.name, "Guest");
    controls.single_mut(guest.world_mut()).unwrap().0.fire = true;
    wait_until(|| {
        tick(&mut guest);
        tick(&mut host);
        players.single(host.world()).unwrap().1.0.fire
    });
    drop(guest);
    wait_until(|| {
        tick(&mut host);
        players.iter(host.world()).next().is_none()
    });
    assert_eq!(host.world().resource::<Survival>().round, 0);
}

#[test]
fn round_respawn_keeps_kills_until_the_match_restarts() {
    let game = game();
    let mut world = World::new();
    let [standing, dead] =
        [0, 1].map(|id| world.spawn(Survivor::spawn(id, id.to_string(), &game)).id());
    world.get_mut::<Survivor>(standing).unwrap().kills = 2;
    world.get_mut::<Survivor>(dead).unwrap().kills = 7;
    world
        .get_mut::<Vitality>(dead)
        .unwrap()
        .kill_human()
        .unwrap();
    world.insert_resource(game);
    world.init_resource::<ColliderTrees>();
    world.init_resource::<Session>();
    world.init_resource::<crate::access::ZoneAccess>();
    let mut clock = Time::<Fixed>::default();
    clock.advance_by(std::time::Duration::from_millis(16));
    world.insert_resource(clock);
    world.insert_resource(Survival {
        round: 1,
        intermission: 0.01,
        ..default()
    });

    world.run_system_once(encounters::rounds).unwrap();
    assert_eq!(world.resource::<Survival>().round, 2);
    assert_eq!(
        world.get::<Vitality>(dead).unwrap().state(),
        crate::life::LifeState::Standing
    );
    assert_eq!(world.get::<Survivor>(dead).unwrap().kills, 7);
    assert_eq!(world.get::<Survivor>(standing).unwrap().kills, 2);

    world.resource_mut::<Survival>().over = true;
    world.run_system_once(encounters::rounds).unwrap();
    assert_eq!(world.resource::<Survival>().round, 0);
    for id in [standing, dead] {
        assert_eq!(world.get::<Survivor>(id).unwrap().kills, 0);
    }
}

#[test]
fn a_survivor_out_of_spawn_range_does_not_stall_the_wave() {
    let mut game = game();
    game.content.navigation_nodes.clear();
    game.spawn_points = vec![[0., 0., 10.]];
    let mut app = App::new();
    app.add_message::<AssetEvent<Mesh>>()
        .init_resource::<Assets<Mesh>>()
        .add_plugins((
            MinimalPlugins,
            TransformPlugin,
            PhysicsPlugins::new(FixedPostUpdate),
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1. / 60.),
        ))
        .init_resource::<Session>()
        .init_resource::<crate::access::ZoneAccess>()
        .insert_resource(Survival {
            round: 1,
            remaining: 2,
            ..default()
        });
    app.finish();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(40., 1., 40.),
        Transform::from_xyz(0., -0.5, 0.),
    ));
    for (id, x) in [(0, -64.), (1, 0.)] {
        game.spawn = [x, 0., 0.];
        app.world_mut()
            .spawn(Survivor::spawn(id, id.to_string(), &game));
    }
    app.insert_resource(game);
    for _ in 0..3 {
        app.update();
    }
    let world = app.world_mut();
    world.run_system_once(encounters::rounds).unwrap();
    let spawn = world
        .query_filtered::<&Transform, With<Walker>>()
        .single(world)
        .unwrap();
    assert!(spawn.translation.distance(Vec3::new(0., 0., 10.)) < 0.1);
}

#[test]
fn two_survivors_at_the_same_exit_pay_once_and_lose_the_door_prompt() {
    use crate::access::{DoorBlocker, ZoneAccess};
    use crate::origins::InteractionAction;

    let mut game = game();
    let (site, door) = game
        .content
        .interactions
        .iter()
        .find_map(|site| {
            let InteractionAction::Door {
                connection,
                price: 500,
            } = &site.action
            else {
                return None;
            };
            connection
                .0
                .contains(".zone_start_")
                .then_some((site, connection.clone()))
        })
        .unwrap();
    game.spawn = game.content.placement(&site.placement).unwrap().position;
    let mut world = World::new();
    let blocker = world.spawn(DoorBlocker(door.clone())).id();
    let players = [0, 1].map(|id| world.spawn(Survivor::spawn(id, id.to_string(), &game)).id());
    world.init_resource::<Survival>();
    world.insert_resource(collision::initial_access(&game));
    world.insert_resource(game);
    let mut schedule = Schedule::default();
    schedule.add_systems(survivors::interact);
    schedule.run(&mut world);
    for player in players {
        assert_eq!(
            world.get::<Survivor>(player).unwrap().prompt,
            "Open door  [500]"
        );
        world.get_mut::<Input>(player).unwrap().0.interact = true;
    }
    schedule.run(&mut world);
    assert!(world.get_entity(blocker).is_err());
    let access = world.resource::<ZoneAccess>();
    assert!(access.opened(&door));
    assert_eq!(access.purchases, 1);
    let total: u32 = players
        .iter()
        .map(|&id| world.get::<Survivor>(id).unwrap().points)
        .sum();
    assert_eq!(total, 500);
    schedule.run(&mut world);
    for player in players {
        assert!(
            !world
                .get::<Survivor>(player)
                .unwrap()
                .prompt
                .starts_with("Open door")
        );
    }
}

#[test]
fn wall_buys_sell_guns_and_reserve_ammo_without_equipping_mines_or_grenades() {
    use crate::origins::InteractionAction;

    let mut game = game();
    let weapons = crate::test_support::weapons();
    game.content.weapons = weapons.to_vec();
    let mut world = World::new();
    world.init_resource::<Survival>();
    world.insert_resource(collision::initial_access(&game));
    let mut schedule = Schedule::default();
    schedule.add_systems(survivors::interact);

    let mut player = world.spawn(Survivor::spawn(0, "Guest".into(), &game));
    player.get_mut::<Input>().unwrap().0.interact = true;
    let mut survivor = player.get_mut::<Survivor>().unwrap();
    survivor.inventory.cancel_action();
    survivor.points = 1000;
    let id = player.id();
    let position = |name| {
        let site = game.content.interactions.iter().find(|site| {
            matches!(&site.action, InteractionAction::Weapon {weapon, ..} if weapon.0 == name)
        }).unwrap();
        let placement = game.content.placement(&site.placement).unwrap();
        Vec3::from_array(placement.position) + Vec3::Y * (game.tuning.standing_height * 0.5)
    };
    let [semtex, mine, rifle] = [
        "weapon.sticky_grenade_zm",
        "weapon.claymore_zm",
        "weapon.m14_zm",
    ]
    .map(position);
    world.insert_resource(game);
    for point in [semtex, mine] {
        world.get_mut::<Transform>(id).unwrap().translation = point;
        schedule.run(&mut world);
        let player = world.get::<Survivor>(id).unwrap();
        assert!(player.prompt.is_empty(), "{}", player.prompt);
        assert_eq!(
            player.inventory.active().unwrap().definition.0,
            "weapon.c96_zm"
        );
        assert_eq!(player.points, 1000);
    }
    world.get_mut::<Transform>(id).unwrap().translation = rifle;
    schedule.run(&mut world);
    let gun = weapons.iter().find(|w| w.id.0 == "weapon.m14_zm").unwrap();
    let mut player = world.get_mut::<Survivor>(id).unwrap();
    assert_eq!(player.inventory.active().unwrap().definition, gun.id);
    assert_eq!(player.points, 500);
    player.inventory.set_ammo(gun, 3, None, 0).unwrap();
    schedule.run(&mut world);
    schedule.run(&mut world);
    let player = world.get::<Survivor>(id).unwrap();
    assert_eq!(player.points, 250);
    assert_eq!(player.inventory.reserve(gun), gun.reserve);
    assert_eq!(player.inventory.active().unwrap().magazine, 3);
}

#[test]
fn survival_alternate_switches_the_scope_once_per_press_and_replicates_the_blend() {
    let game = crate::test_support::armed_game();
    let rifle = crate::test_support::weapon("weapon.dsr50_upgraded_zm");
    let mut world = World::new();
    world.init_resource::<ColliderTrees>();
    let mut clock = Time::<Fixed>::default();
    clock.advance_by(std::time::Duration::from_secs_f32(0.0625));
    world.insert_resource(clock);
    world.init_resource::<Survival>();
    let mut player = world.spawn(Survivor::spawn(0, "Guest".into(), &game));
    let mut gun = WeaponInventory::default();
    gun.grant(rifle).unwrap();
    gun.set_attachment(&rifle.id, Some("vzoom".into()));
    gun.ads = 1.;
    let mut guest = gun.clone();
    player.get_mut::<Survivor>().unwrap().inventory = gun;
    player.get_mut::<Input>().unwrap().0.ads = true;
    player.get_mut::<Input>().unwrap().0.alternate = true;
    let id = player.id();
    world.insert_resource(game);
    for angle in [25., 15., 15.] {
        world.run_system_once(survivors::shoot).unwrap();
        let inventory = &world.get::<Survivor>(id).unwrap().inventory;
        guest.apply_playback(inventory.playback());
        let fov = guest.ads_fov(55., rifle);
        assert_eq!(fov, inventory.ads_fov(55., rifle));
        assert!(((fov * 0.5).tan().atan2(0.75).to_degrees() * 2. - angle).abs() < 1e-4);
    }
}

#[test]
fn survival_aim_button_fires_the_left_pistol_without_spending_right_ammo() {
    use crate::weapons::WeaponSignal;

    let game = crate::test_support::armed_game();
    let gun = crate::test_support::weapon("weapon.fivesevendw_zm");
    let mut world = World::new();
    world.init_resource::<ColliderTrees>();
    world.init_resource::<Time<Fixed>>();
    world.init_resource::<Survival>();
    let mut player = world.spawn(Survivor::spawn(0, "Guest".into(), &game));
    player.get_mut::<Input>().unwrap().0.ads = true;
    player.get_mut::<Survivor>().unwrap().inventory = WeaponInventory::temporary(gun, 2);
    let id = player.id();
    world.insert_resource(game);
    world.run_system_once(survivors::shoot).unwrap();
    let inventory = &world.get::<Survivor>(id).unwrap().inventory;
    let held = inventory.active().unwrap();
    assert_eq!(held.left_magazine, Some(gun.magazine - 1));
    assert_eq!(held.magazine, gun.magazine);
    assert_eq!(inventory.hand_signal(true), WeaponSignal::Fire);
    assert_eq!(inventory.hand_signal(false), WeaponSignal::Idle);
    assert_eq!(inventory.ads, 0.);
}

#[test]
fn one_shell_can_hit_a_walker_four_times_but_only_kill_it_once() {
    let gun = crate::test_support::weapons()
        .iter()
        .find(|w| w.id.0 == "weapon.870mcs_zm")
        .unwrap();
    let damage = gun.damage * gun.mechanics.pellets;
    for (health, torso_bonus) in [(damage + 1, 10), (gun.damage, 10), (gun.damage, 37)] {
        let mut game = game();
        game.tuning.combat_points[3] = torso_bonus;
        game.spawn = [0.; 3];
        game.yaw = 0.;
        game.content.weapons.push(gun.clone());
        let mut world = World::new();
        world.init_resource::<ColliderTrees>();
        world.init_resource::<Time<Fixed>>();
        world.insert_resource(Survival {
            remaining: 1,
            ..default()
        });
        let mut player = world.spawn(Survivor::spawn(0, "Guest".into(), &game));
        player.get_mut::<Input>().unwrap().0.fire = true;
        let mut shooter = player.get_mut::<Survivor>().unwrap();
        shooter.inventory.grant(gun).unwrap();
        let points = shooter.points;
        let player = player.id();
        // Center the torso one metre from the muzzle so all pellets land.
        let target = world
            .spawn((
                Walker::new(1),
                Transform::from_xyz(0., game.tuning.eye_height - 0.9, -1.),
                crate::hit_regions::Hitboxes::humanoid(1.8, 0.31),
                Vitality::ordinary_actor(health, health).unwrap(),
            ))
            .id();
        let hit_points = game.tuning.combat_points[0];
        world.insert_resource(game);
        world.run_system_once(survivors::shoot).unwrap();

        let shooter = world.get::<Survivor>(player).unwrap();
        assert_eq!(
            shooter.inventory.active().unwrap().magazine,
            gun.magazine - 1
        );
        if health > damage {
            assert_eq!(world.get::<Vitality>(target).unwrap().current(), Some(1));
            assert_eq!(shooter.points - points, hit_points * gun.mechanics.pellets);
            assert_eq!(shooter.kills, 0);
            assert_eq!(world.resource::<Survival>().remaining, 1);
        } else {
            assert!(world.get_entity(target).is_err());
            assert_eq!(shooter.points - points, 50 + torso_bonus);
            assert_eq!(shooter.kills, 1);
            assert_eq!(world.resource::<Survival>().remaining, 0);
        }
    }
}

#[test]
fn changing_helpers_resets_progress_and_bleedout_resumes_when_released() {
    use crate::life::{LifeState, ResolvedDamage};
    let game = game();
    let mut world = World::new();
    let [target, first, second] = [0, 1, crate::multiplayer::network::MAX_ZOMBIES_PLAYERS - 1]
        .map(|id| world.spawn(Survivor::spawn(id, id.to_string(), &game)).id());
    world
        .get_mut::<Vitality>(target)
        .unwrap()
        .apply(ResolvedDamage::new(game.player_health.maximum).unwrap())
        .unwrap();
    world.insert_resource(game);
    world.init_resource::<Survival>();
    let mut clock = Time::<Fixed>::default();
    clock.advance_by(std::time::Duration::from_secs(1));
    world.insert_resource(clock);
    let mut tick = Schedule::default();
    tick.add_systems(survivors::revive);
    world.get_mut::<Input>(first).unwrap().0.interact = true;
    tick.run(&mut world);
    tick.run(&mut world);
    assert_eq!(world.get::<Survivor>(target).unwrap().revive, 2.);
    world.get_mut::<Input>(first).unwrap().0.interact = false;
    world.get_mut::<Input>(second).unwrap().0.interact = true;
    tick.run(&mut world);
    assert_eq!(world.get::<Survivor>(target).unwrap().revive, 1.);
    world.get_mut::<Input>(second).unwrap().0.interact = false;
    tick.run(&mut world);
    let survivor = world.get::<Survivor>(target).unwrap();
    assert_eq!((survivor.revive, survivor.downed), (0., 1.));
    world.get_mut::<Input>(first).unwrap().0.interact = true;
    for _ in 0..3 {
        tick.run(&mut world);
    }
    let life = world.get::<Vitality>(target).unwrap();
    assert_eq!(life.state(), LifeState::Standing);
    assert_eq!(life.current(), Some(life.maximum()));
    assert!(life.teammate_revive().is_none());
    assert_eq!(world.get::<Recovery>(target).unwrap().immunity, 1.);
}
