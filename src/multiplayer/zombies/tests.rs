use super::*;
use avian3d::collider_tree::ColliderTrees;
use bevy::ecs::system::RunSystemOnce;

fn game() -> GameDefinition {
    crate::origins::read(std::path::Path::new("gameplay/origins/game.json"))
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
    game.spawn = game
        .content
        .placements
        .iter()
        .find(|p| p.id == site.placement)
        .unwrap()
        .position;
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
fn one_shell_can_hit_a_walker_four_times_but_only_kill_it_once() {
    let gun = crate::weapons::test_weapons()
        .iter()
        .find(|w| w.id.0 == "weapon.870mcs_zm")
        .unwrap();
    let damage = gun.damage * gun.mechanics.pellets;
    for health in [damage + 1, gun.damage] {
        let mut game = game();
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
            assert_eq!(shooter.points - points, 60);
            assert_eq!(shooter.kills, 1);
            assert_eq!(world.resource::<Survival>().remaining, 0);
        }
    }
}
