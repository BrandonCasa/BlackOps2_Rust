use super::{
    Battle, CombatPlugin, CommandsForTick, Soldier, health,
    players::{Pawn, Selection},
};
use crate::{
    life::Vitality,
    multiplayer::{
        Level, LevelReady, MatchConfig,
        arsenal::{Gun, Loadout},
        rules::{MatchRules, Mode, default_streaks},
    },
    player::Player,
    weapons::WeaponInventory,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::time::Duration;

#[test]
#[ignore = "requires exported multiplayer maps in target/assets"]
fn mantle_across_installed_multiplayer_ledge_collisions() {
    use crate::{
        assets::{Tuning, WorldCollider, WorldContents},
        environment::player_solids,
        movement::Mantle,
        player::player_bounds,
    };
    use bevy::ecs::system::RunSystemOnce;
    use std::f32::consts::FRAC_PI_2;
    let mut failures = Vec::new();
    for (map, position, yaw, climb) in [
        (
            "mp_nuketown_2020",
            [41.43406, -0.66915, -34.5],
            FRAC_PI_2,
            true,
        ),
        (
            "mp_carrier",
            [-128.00286, 0.66435, 32.13106],
            -FRAC_PI_2,
            true,
        ),
        ("mp_raid", [62.78893, -0.09765, -111.44342], 0., true),
        ("mp_raid", [16.06483, 3.76316, -68.19913], FRAC_PI_2, false),
        ("mp_raid", [22.34005, 5.18556, -59.95148], -FRAC_PI_2, false),
        ("mp_raid", [17.99523, 5.18556, -38.15722], FRAC_PI_2, false),
    ] {
        let mut app = App::new();
        app.add_message::<AssetEvent<Mesh>>()
            .init_resource::<Assets<Mesh>>()
            .add_plugins((
                MinimalPlugins,
                TransformPlugin,
                PhysicsPlugins::new(FixedPostUpdate),
            ))
            .insert_resource(Time::<Fixed>::from_hz(60.))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(17),
            ));
        let config = MatchConfig {
            asset_root: "target/assets".into(),
            map: map.into(),
            mode: Mode::TeamDeathmatch,
            bots: 0,
            ..default()
        };
        Level::install(&mut app, &config, true).unwrap();
        app.finish();
        for _ in 0..3 {
            app.update();
        }
        let found = app
            .world_mut()
            .run_system_once(
                move |query: SpatialQuery, surfaces: Query<&WorldContents, With<WorldCollider>>| {
                    let tuning = Tuning::default();
                    let player = Player::standing(&tuning, yaw);
                    let volume = player_bounds(tuning.radius, player.height);
                    let filter = player_solids([]);
                    Mantle::find(
                        &player,
                        Vec3::from(position),
                        &tuning,
                        &volume,
                        &query,
                        &filter,
                        &surfaces,
                    )
                    .is_some()
                },
            )
            .unwrap();
        if climb != found {
            failures.push((map, position, found));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

fn level() -> Level {
    serde_json::from_value(serde_json::json!({
        "map":"test", "objectives":[],
        "spawns":[{"kind":"mp_tdm_spawn","position":[5.,0.05,0.],"yaw":0.}]
    }))
    .unwrap()
}

pub(in crate::multiplayer) fn fixture() -> (App, [Entity; 2]) {
    let mut app = App::new();
    app.add_message::<AssetEvent<Mesh>>()
        .init_resource::<Assets<Mesh>>()
        .add_plugins((
            MinimalPlugins,
            TransformPlugin,
            bevy::state::app::StatesPlugin,
            PhysicsPlugins::new(FixedPostUpdate),
            CombatPlugin { headless: true },
        ))
        .insert_resource(Time::<Fixed>::from_hz(60.))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f64(1. / 60.),
        ))
        .insert_resource(MatchConfig {
            bots: 0,
            ..default()
        })
        .insert_resource(MatchRules::new(Mode::TeamDeathmatch, &[]))
        .insert_resource(level())
        .insert_resource(LevelReady);
    app.finish();
    let world = app.world_mut();
    world.spawn((
        RigidBody::Static,
        Collider::cuboid(40., 1., 40.),
        Transform::from_xyz(0., -0.5, 0.),
    ));
    let ids = [0, 1].map(|id| {
        world.resource_mut::<MatchRules>().join(id, id as u8);
        let pawn = Pawn::new(
            world.resource::<Battle>(),
            id,
            format!("P{id}"),
            id as u8,
            Vec3::new(0., 0.05, -3. * id as f32),
            0.,
            Loadout::default(),
            false,
        );
        let selection = Selection {
            loadout: Loadout::default(),
            streaks: default_streaks(),
        };
        world.spawn((pawn, selection)).id()
    });
    for _ in 0..90 {
        app.update();
    }
    (app, ids)
}

#[test]
fn forward_jump_climbs_a_supported_ledge_and_honors_full_body_clearance() {
    use super::{Control, Effect, MovementCue};
    use crate::{
        assets::{WorldCollider, WorldContents, world_collision_layers},
        movement::Mobility,
    };
    let ledge = |height, width, mask, ceiling| {
        let (mut app, [_, player]) = fixture();
        let add_box = |app: &mut App, size: Vec3, pos: Vec3, contents| {
            app.world_mut().spawn((
                RigidBody::Static,
                Collider::cuboid(size.x, size.y, size.z),
                Transform::from_translation(pos),
                WorldCollider,
                WorldContents(contents),
                world_collision_layers(contents),
            ));
        };
        add_box(
            &mut app,
            Vec3::new(width, height, 2.),
            Vec3::new(0., height * 0.5, -4.5),
            mask,
        );
        if ceiling {
            add_box(
                &mut app,
                Vec3::new(2., 0.2, 2.),
                Vec3::new(0., 2.65, -4.5),
                1,
            );
        }
        for _ in 0..3 {
            app.update();
        }
        let mut cursor = app
            .world()
            .resource::<Messages<Effect>>()
            .get_cursor_current();
        app.world_mut()
            .get_mut::<CommandsForTick>(player)
            .unwrap()
            .current = Control {
            movement: [0., 1.],
            jump: true,
            ..default()
        };
        app.update();
        let movement = cursor
            .read(app.world().resource::<Messages<Effect>>())
            .filter_map(|effect| match effect {
                Effect::Movement { owner: 1, kind, .. } => Some(*kind),
                _ => None,
            })
            .collect::<Vec<_>>();
        (app, player, movement)
    };
    let climbing = |app: &App, id| app.world().get::<Mobility>(id).unwrap().mantle.is_some();
    for (height, width, mask, ceiling) in [
        (0.9, 2., 1, false),
        (1.6, 2., 1, false),
        (1.2, 0.3, 1, false),
        (1.2, 2., 0x10000, false),
        (1.2, 2., 1, true),
    ] {
        let (app, id, movement) = ledge(height, width, mask, ceiling);
        assert!(!climbing(&app, id), "{height} {width} {mask} {ceiling}");
        assert_eq!(movement, [MovementCue::Jump]);
        assert!(app.world().get::<Player>(id).unwrap().velocity.y > 0.);
    }
    let (mut app, id, movement) = ledge(1.2, 2., 1, false);
    assert!(climbing(&app, id));
    assert_eq!(movement, [MovementCue::Mantle]);
    let rounds = |app: &App| {
        app.world()
            .get::<WeaponInventory>(id)
            .unwrap()
            .active()
            .unwrap()
            .magazine
    };
    let magazine = rounds(&app);
    let mut last = app.world().get::<Transform>(id).unwrap().translation;
    for _ in 0..45 {
        app.world_mut()
            .get_mut::<CommandsForTick>(id)
            .unwrap()
            .current = Control {
            fire: true,
            ..default()
        };
        app.update();
        let here = app.world().get::<Transform>(id).unwrap().translation;
        assert!(here.distance(last) < 0.12 && here.y >= last.y - 1e-5);
        last = here;
    }
    assert_eq!(rounds(&app), magazine);
    app.world_mut()
        .get_mut::<CommandsForTick>(id)
        .unwrap()
        .current = default();
    for _ in 0..20 {
        app.update();
    }
    assert!(!climbing(&app, id));
    assert!(app.world().get::<Player>(id).unwrap().grounded);
    let here = app.world().get::<Transform>(id).unwrap().translation;
    assert!(here.z < -3.85 && (here.y - 2.1).abs() < 0.02, "{here:?}");
}

#[test]
fn an_ordinary_jump_replicates_one_takeoff_and_one_landing() {
    use super::{Effect, MovementCue};
    let (mut app, [_, runner]) = fixture();
    let mut cursor = app
        .world()
        .resource::<Messages<Effect>>()
        .get_cursor_current();
    let mut movement = Vec::new();
    for tick in 0..90 {
        app.world_mut()
            .get_mut::<CommandsForTick>(runner)
            .unwrap()
            .current
            .jump = tick == 0;
        app.update();
        for event in cursor.read(app.world().resource::<Messages<Effect>>()) {
            let frame = serde_json::to_vec(event).unwrap();
            if let Effect::Movement {
                owner: 1,
                kind,
                position,
            } = serde_json::from_slice(&frame).unwrap()
            {
                assert!(position.is_finite());
                movement.push(kind);
            }
        }
    }
    assert_eq!(movement, [MovementCue::Jump, MovementCue::Land]);
}

#[test]
fn one_tick_sprint_tap_reaches_a_dive_and_a_repress_can_leave_prone() {
    use super::{Control, Effect, MovementCue};
    use crate::movement::{Mobility, SprintState};
    let (mut app, [_, runner]) = fixture();
    let mut cursor = app
        .world()
        .resource::<Messages<Effect>>()
        .get_cursor_current();
    let mut movement = Vec::new();
    let mut advance = |app: &mut App, control: Control, ticks: u32| {
        for _ in 0..ticks {
            app.world_mut()
                .get_mut::<CommandsForTick>(runner)
                .unwrap()
                .current = control;
            app.update();
            for effect in cursor.read(app.world().resource::<Messages<Effect>>()) {
                if let Effect::Movement { owner: 1, kind, .. } = effect {
                    movement.push(*kind);
                }
            }
        }
    };
    let forward = Control {
        movement: [0., 1.],
        sprint_toggle: true,
        ..default()
    };
    let tap = Control {
        sprint: true,
        sprint_pressed: true,
        ..forward
    };
    advance(&mut app, tap, 1);
    advance(&mut app, forward, 23);
    let sprint = app.world().get::<SprintState>(runner).unwrap();
    assert!(sprint.sprinting && sprint.continuous_seconds() > 0.3);
    advance(
        &mut app,
        Control {
            prone: true,
            ..forward
        },
        1,
    );
    let world = app.world();
    assert!(world.get::<Mobility>(runner).unwrap().dive.is_some());
    let player = world.get::<Player>(runner).unwrap();
    // The hull descends in two stages. The launch begins at crouch height.
    assert!(player.crouched && !player.grounded && player.velocity.y > 0.);
    assert_eq!(
        world.get::<Mobility>(runner).unwrap().stance,
        crate::movement::Stance::Prone
    );
    let held = Control {
        sprint: true,
        ..forward
    };
    advance(&mut app, held, 80);
    let world = app.world();
    assert!(world.get::<Player>(runner).unwrap().prone);
    assert!(!world.get::<Mobility>(runner).unwrap().busy());
    // A release and fresh press can both land between two server steps.
    advance(&mut app, tap, 1);
    assert!(!app.world().get::<Player>(runner).unwrap().prone);
    assert_eq!(
        app.world().get::<Mobility>(runner).unwrap().stance,
        crate::movement::Stance::Standing
    );
    advance(&mut app, held, 28);
    assert!(app.world().get::<SprintState>(runner).unwrap().sprinting);
    advance(
        &mut app,
        Control {
            fire: true,
            ..forward
        },
        1,
    );
    advance(&mut app, forward, 20);
    assert!(!app.world().get::<SprintState>(runner).unwrap().sprinting);
    assert_eq!(movement, [MovementCue::DiveLaunch, MovementCue::DiveLand]);
}

#[test]
fn a_loading_client_replaces_the_last_bot_only_when_ready() {
    use super::{
        damage::Wounds,
        equipment::{Device, Item},
        players::roster,
        replication::{Peer, Peers},
    };
    use crate::multiplayer::{Connection, rules::Phase};
    use bevy::ecs::system::RunSystemOnce;

    let mode = Mode::OneInTheChamber;
    let config = MatchConfig {
        mode,
        settings: mode.defaults(),
        bots: 1,
        connection: Connection::Host {
            bind: None,
            capacity: 2,
            public: false,
        },
        ..default()
    };
    let choice = Selection::from(&config);
    let mut world = World::new();
    world.insert_resource(level());
    world.init_resource::<super::KillFeed>();
    world.insert_resource(config);
    world.insert_resource(MatchRules::new(mode, &[]));
    world.insert_resource(Battle {
        tuning: default(),
        headless: false,
        tick: 1,
    });
    let mut peers = Peers::default();
    let mut peer = Peer::default();
    peer.name = "Guest".into();
    peers.slots[1] = Some(peer);
    world.insert_resource(peers);
    world.run_system_once(roster).unwrap();
    assert_eq!(world.query::<&super::bots::Bot>().iter(&world).count(), 1);

    world.resource_mut::<Battle>().tick += 1;
    let mut peers = world.resource_mut::<Peers>();
    peers.slots[1].as_mut().unwrap().initial = Some(choice.clone());
    peers.changed = true;
    world.run_system_once(roster).unwrap();
    assert_eq!(world.query::<&super::bots::Bot>().iter(&world).count(), 0);
    let rules = world.resource::<MatchRules>();
    assert_eq!(rules.phase, Phase::Playing);
    assert_eq!(rules.players.len(), 2);
    assert!(rules.alive(0) && rules.alive(1));

    let host = world
        .query_filtered::<Entity, With<super::LocalPlayer>>()
        .single(&world)
        .unwrap();
    world.get_mut::<Soldier>(host).unwrap().killer = Some(1);
    world
        .get_mut::<Wounds>(host)
        .unwrap()
        .attackers
        .push((1, 40));
    let [own, old] = [0, 1].map(|owner| {
        world
            .spawn(Device::new(Item::C4, owner, Vec3::ZERO, Vec3::Z, 60.))
            .id()
    });
    let mut peers = world.resource_mut::<Peers>();
    let previous = peers.slots[1].as_ref().unwrap().entity.unwrap();
    let mut replacement = Peer::default();
    replacement.name = "Replacement".into();
    replacement.initial = Some(choice);
    peers.slots[1] = Some(replacement);
    peers.changed = true;
    world.run_system_once(roster).unwrap();

    assert!(world.resource::<MatchRules>().alive(1));
    assert!(world.get::<Soldier>(previous).is_none());
    assert!(world.get::<Device>(own).is_some());
    assert!(world.get::<Device>(old).is_none());
    assert_eq!(world.get::<Soldier>(host).unwrap().killer, None);
    assert!(world.get::<Wounds>(host).unwrap().attackers.is_empty());
}

#[test]
fn a_world_death_uses_the_normal_respawn_points() {
    use crate::multiplayer::Spawn;
    let (mut app, [player, _]) = fixture();
    let world = app.world_mut();
    world.resource_mut::<Level>().spawns.push(Spawn {
        kind: "mp_tdm_spawn_allies_start".into(),
        position: Vec3::new(-10., 0.05, 0.),
        yaw: 0.,
    });
    world.write_message(super::damage::Impact::world(player, 100));
    app.update();
    assert_eq!(health(app.world().get::<Vitality>(player).unwrap()), 0);
    for _ in 0..100 {
        app.update();
    }
    let world = app.world();
    assert_eq!(health(world.get::<Vitality>(player).unwrap()), 100);
    assert_eq!(world.get::<Transform>(player).unwrap().translation.x, 5.);
}

#[test]
fn world_damage_waits_for_opponents_before_affecting_health_or_lives() {
    use super::damage::Impact;

    let (mut app, [player, other]) = fixture();
    let world = app.world_mut();
    world.despawn(other);
    let mut rules = MatchRules::new(Mode::OneInTheChamber, &[]);
    assert!(rules.join(0, 0));
    world.insert_resource(rules);
    world.write_message(Impact::world(player, 100));
    app.update();
    let world = app.world_mut();
    assert_eq!(health(world.get::<Vitality>(player).unwrap()), 100);
    assert!(world.resource::<MatchRules>().alive(0));

    assert!(world.resource_mut::<MatchRules>().join(1, 0));
    world.write_message(Impact::world(player, 100));
    app.update();
    let world = app.world();
    assert_eq!(health(world.get::<Vitality>(player).unwrap()), 0);
    assert_eq!(world.resource::<MatchRules>().players[&0].deaths, 1);
}

#[test]
fn killing_a_player_cooking_a_frag_drops_it_with_the_remaining_fuse() {
    use super::{
        damage::Impact,
        equipment::{Projectile, Throw},
    };
    use crate::multiplayer::rules::KillCause;

    let (mut app, [holder, opponent]) = fixture();
    app.world_mut()
        .get_mut::<CommandsForTick>(holder)
        .unwrap()
        .current
        .lethal = true;
    // The frag takes 0.55 s to prime and has a 3.5 s fuse.
    for _ in 0..180 {
        app.update();
    }
    app.world_mut()
        .write_message(Impact::hit(holder, 1, Vec3::ZERO, 100, KillCause::Gun));
    app.update();
    let world = app.world_mut();
    assert!(!world.get::<Throw>(holder).unwrap().busy());
    assert_eq!(world.get::<Soldier>(holder).unwrap().grenades, 0);
    let mut shots = world.query::<(Entity, &Projectile)>();
    let (id, shot) = shots.single(world).unwrap();
    let start = shot.prop(id).position;
    assert_eq!(shot.owner, 0);
    for _ in 0..30 {
        app.update();
    }
    let world = app.world();
    assert!(world.get::<Projectile>(id).unwrap().prop(id).position.y < start.y);
    assert_eq!(health(world.get::<Vitality>(opponent).unwrap()), 100);
    for _ in 0..45 {
        app.update();
    }
    let world = app.world();
    assert!(world.get::<Projectile>(id).is_none());
    assert_eq!(health(world.get::<Vitality>(opponent).unwrap()), 0);
    assert_eq!(world.resource::<MatchRules>().players[&0].kills, 1);
}

#[test]
fn headless_match_applies_hits_then_respawns_selected_class() {
    let (mut app, [attacker, victim]) = fixture();
    let prior = app
        .world()
        .get::<WeaponInventory>(attacker)
        .unwrap()
        .active()
        .unwrap()
        .magazine;
    {
        let world = app.world_mut();
        assert!(world.get::<Player>(attacker).unwrap().grounded);
        world.get_mut::<Selection>(victim).unwrap().loadout.primary = Some(Gun::new("an94_mp"));
        let mut control = world.get_mut::<CommandsForTick>(attacker).unwrap();
        control.current.pitch = -0.19;
        control.current.ads = true;
    }
    for _ in 0..30 {
        app.update();
    }
    app.world_mut()
        .get_mut::<CommandsForTick>(attacker)
        .unwrap()
        .current
        .fire = true;
    app.update();
    let world = app.world();
    let inventory = world.get::<WeaponInventory>(attacker).unwrap();
    assert_eq!(inventory.active().unwrap().magazine, prior - 1);
    assert!((1..100).contains(&health(world.get::<Vitality>(victim).unwrap())));
    assert_eq!(world.get::<Soldier>(attacker).unwrap().hit_marker, 1.);
    for _ in 0..28 {
        app.update();
    }
    let world = app.world();
    assert_eq!(health(world.get::<Vitality>(victim).unwrap()), 0);
    assert_eq!(world.resource::<MatchRules>().scores[0], 1);
    assert_eq!(world.get::<Soldier>(victim).unwrap().killer, Some(0));
    assert!(world.get::<ColliderDisabled>(victim).is_some());
    app.world_mut()
        .get_mut::<CommandsForTick>(attacker)
        .unwrap()
        .current
        .fire = false;
    for _ in 0..100 {
        app.update();
    }
    let world = app.world();
    assert_eq!(health(world.get::<Vitality>(victim).unwrap()), 100);
    assert_eq!(world.resource::<MatchRules>().player(1).unwrap().deaths, 1);
    assert!(world.get::<ColliderDisabled>(victim).is_none());
    let weapon = world
        .get::<WeaponInventory>(victim)
        .unwrap()
        .active()
        .unwrap();
    assert_eq!(weapon.definition.0, "weapon.an94_mp");
    assert_eq!(world.get::<Transform>(victim).unwrap().translation.x, 5.);
}

#[test]
fn a_miss_emits_one_muzzle_event_even_across_several_fixed_ticks() {
    use super::presentation::Effect;

    let (mut app, [owner, target]) = fixture();
    let mut cursor = app
        .world()
        .resource::<Messages<Effect>>()
        .get_cursor_current();
    let mut input = app.world_mut().get_mut::<CommandsForTick>(owner).unwrap();
    input.current.pitch = 0.8;
    input.current.fire = true;
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::from_millis(50),
    ));
    app.update();
    let world = app.world();
    assert_eq!(health(world.get::<Vitality>(target).unwrap()), 100);
    let shots = cursor
        .read(world.resource::<Messages<Effect>>())
        .filter(|event| {
            matches!(
                event,
                Effect::Shot {
                    owner: 0,
                    flash: true,
                    ..
                }
            )
        });
    assert_eq!(shots.count(), 1);
}

#[test]
fn headless_hitscan_is_occluded_by_world_collision() {
    let (mut app, [attacker, victim]) = fixture();
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(20., 4., 0.75),
        Transform::from_xyz(0., 2., -1.5),
    ));
    app.update();
    app.world_mut()
        .get_mut::<CommandsForTick>(attacker)
        .unwrap()
        .current
        .fire = true;
    for _ in 0..40 {
        app.update();
    }
    let world = app.world();
    assert_eq!(health(world.get::<Vitality>(victim).unwrap()), 100);
    assert_eq!(world.resource::<MatchRules>().scores, [0; 6]);
}

#[cfg(feature = "dev-tools")]
#[test]
fn grenade_button_held_through_death_needs_a_fresh_press_on_respawn() {
    let (mut app, [owner, _]) = fixture();
    app.world_mut()
        .entity_mut(owner)
        .insert(super::ScriptedControl(super::Control {
            lethal: true,
            ..default()
        }));
    for _ in 0..400 {
        app.update();
    }
    let world = app.world();
    assert_eq!(world.resource::<MatchRules>().player(0).unwrap().deaths, 1);
    assert_eq!(health(world.get::<Vitality>(owner).unwrap()), 100);
    assert_eq!(world.get::<Soldier>(owner).unwrap().grenades, 1);
    assert!(!world.get::<super::Throw>(owner).unwrap().busy());
}

#[test]
fn alternate_fire_and_scorestreak_snapshots_preserve_both_class_slots() {
    let battle = Battle {
        tuning: default(),
        headless: true,
        tick: 0,
    };
    for secondary in [None, Some(Gun::new("fiveseven_mp"))] {
        let mut rifle = Gun::new("an94_mp");
        rifle.attachments.push("gl".into());
        let class = Loadout {
            primary: Some(rifle),
            secondary,
            ..Loadout::empty()
        };
        let mut pawn = Pawn::new(
            &battle,
            0,
            "Player".into(),
            0,
            Vec3::ZERO,
            0.,
            class.clone(),
            false,
        );
        let soldier = &mut pawn.soldier;
        let held = &mut pawn.inventory;
        for (weapon, slot) in [
            ("weapon.gl_an94_mp", 0),
            ("weapon.minigun_mp", 2),
            ("weapon.an94_mp", 0),
            ("weapon.m32_mp", 2),
            ("weapon.gl_an94_mp", 0),
            ("weapon.an94_mp", 0),
        ] {
            soldier.replica_weapon(held, weapon).unwrap();
            assert_eq!(held.active().unwrap().definition.0, weapon);
            assert_eq!(held.active_slot(), slot);
            assert_eq!(soldier.loadout, class);
        }
        let owned = |slot| {
            held.owned()
                .find(|(s, _)| *s == slot)
                .map(|(_, w)| w.definition.0.as_str())
        };
        assert_eq!(owned(0), Some("weapon.an94_mp"));
        assert_eq!(
            owned(1),
            class.secondary.as_ref().map(|_| "weapon.fiveseven_mp")
        );
        assert_eq!(owned(2), Some("weapon.m32_mp"));
        assert!(soldier.replica_weapon(held, "weapon.missing").is_none());
    }
}
