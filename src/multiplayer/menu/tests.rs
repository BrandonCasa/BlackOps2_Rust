use super::super::Connection;
use super::*;
use std::fs;

fn menu() -> Menu {
    let mut menu = Menu::new(PathBuf::new(), false, false, None);
    menu.refresh(&ControlSettings::default());
    menu
}

fn press(menu: &mut Menu, command: MenuCommand) -> Option<Launch> {
    let mut controls = ControlSettings::default();
    menu.run_command(&command, &mut controls).unwrap()
}

fn choose(menu: &mut Menu, label: &str) -> Option<Launch> {
    let index = menu
        .rows
        .iter()
        .position(|r| r.label == label)
        .unwrap_or_else(|| panic!("{} missing {label}", menu.page.title()));
    press(menu, MenuCommand::Focus(index));
    press(menu, MenuCommand::Select)
}

#[test]
fn gamepad_navigation_respects_focus_editors_and_gameplay() {
    use GamepadButton::*;

    let mut app = App::new();
    settings::install(&mut app, None);
    app.insert_resource(menu())
        .init_resource::<InputBlocked>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .add_message::<KeyboardInput>()
        .add_message::<MouseWheel>()
        .add_message::<MenuCommand>()
        .add_message::<Launch>()
        .add_systems(Update, (input, apply).chain());
    let window = app
        .world_mut()
        .spawn((
            Window {
                focused: false,
                ..default()
            },
            PrimaryWindow,
        ))
        .id();
    let pad = app.world_mut().spawn(Gamepad::default()).id();
    let tap = |app: &mut App, button| {
        let mut pad = app.world_mut().get_mut::<Gamepad>(pad).unwrap();
        pad.digital_mut().reset_all();
        pad.digital_mut().press(button);
        app.update();
    };
    tap(&mut app, DPadDown);
    assert_eq!(app.world().resource::<Menu>().selected, 0);
    app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
    tap(&mut app, DPadDown);
    tap(&mut app, South);
    assert_eq!(app.world().resource::<Menu>().page, Page::Zombies);
    tap(&mut app, East);
    assert_eq!(app.world().resource::<Menu>().page, Page::Home);

    app.world_mut().resource_mut::<Menu>().capture = Some(Action::Fire);
    tap(&mut app, South);
    assert_eq!(app.world().resource::<Menu>().capture, Some(Action::Fire));
    tap(&mut app, East);
    assert!(app.world().resource::<Menu>().capture.is_none());
    app.world_mut()
        .resource_mut::<Menu>()
        .start_edit(Field::Name);
    tap(&mut app, DPadUp);
    assert!(app.world().resource::<Menu>().edit.is_some());
    tap(&mut app, East);
    assert!(app.world().resource::<Menu>().edit.is_none());

    app.insert_resource(Menu::new(PathBuf::new(), true, false, None));
    tap(&mut app, East);
    assert!(!app.world().resource::<InputBlocked>().0);
    tap(&mut app, Start);
    assert!(app.world().resource::<InputBlocked>().0);
    tap(&mut app, Start);
    assert!(!app.world().resource::<InputBlocked>().0);
    assert!(app.world().resource::<Messages<Launch>>().is_empty());
}

#[test]
fn a_paused_client_never_waits_for_a_fixed_tick_to_disconnect() {
    use crate::multiplayer::{
        LevelReady,
        network::tests::{listen_with_guest, wait_until},
    };
    use bevy::ecs::system::RunSystemOnce;

    let (mut server, mut client) = listen_with_guest();
    assert!(server.broadcast(&42));
    drop(server);
    wait_until(|| {
        client.poll();
        client.error().is_some()
    });
    let mut world = World::new();
    world.init_resource::<Messages<Launch>>();
    world.init_resource::<Time<Virtual>>();
    world.insert_resource(rules::MatchRules::new(rules::Mode::TeamDeathmatch, &[]));
    world.insert_resource(client);
    let leaves = |world: &mut World| {
        world.run_system_once(disconnect).unwrap();
        matches!(
            world.resource_mut::<Messages<Launch>>().drain().next(),
            Some(Launch::Disconnected(_))
        )
    };
    assert!(leaves(&mut world)); // Still loading.
    world.insert_resource(LevelReady);
    assert!(!leaves(&mut world)); // Waiting for the next simulation tick.
    world.resource_mut::<Time<Virtual>>().pause();
    assert!(leaves(&mut world));
    world.resource_mut::<Time<Virtual>>().unpause();
    assert!(
        world
            .resource_mut::<network::Client>()
            .take_disconnected_snapshot::<String>()
            .is_none()
    );
    assert!(leaves(&mut world)); // Invalid packet during an active match.
    world.resource_mut::<rules::MatchRules>().phase = rules::Phase::Finished;
    assert!(leaves(&mut world)); // No local player to show on the scoreboard.
}

#[test]
fn a_search_can_become_an_advertised_lobby_with_the_same_mode() {
    let mut menu = menu();
    for choice in [
        "Multiplayer",
        "Public Match",
        "Game Mode",
        "Domination",
        "Find Match",
        "Host LAN Match",
    ] {
        choose(&mut menu, choice);
    }
    assert_eq!(menu.page, Page::Private);
    assert_eq!(menu.lobby.mode, rules::Mode::Domination);
    assert_eq!(menu.status().values[4], "LAN");
    press(&mut menu, MenuCommand::Back);
    assert_eq!(menu.page, Page::FindMatch);
}

#[test]
fn browser_keeps_the_selected_host_in_view_as_pings_and_listings_change() {
    let mut menu = menu();
    choose(&mut menu, "Multiplayer");
    choose(&mut menu, "Server Browser");
    assert!(menu.lobby.searching());
    let hosts = |menu: &Menu| {
        let mut rows = menu.lobby_rows();
        for port in 4000..4020 {
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
            rows.push(Row::new(
                addr.to_string(),
                Choice::Match(MatchOption::Join(addr)),
            ));
        }
        rows
    };
    let first_host = menu.rows.len();
    menu.set_rows(hosts(&menu));
    press(&mut menu, MenuCommand::Focus(first_host));
    press(&mut menu, MenuCommand::Down);
    assert_eq!(menu.rows[menu.selected].label, "127.0.0.1:4001");
    press(&mut menu, MenuCommand::Up);
    assert_eq!(menu.selected, first_host);
    let last = menu.rows.len() - 1;
    let mut rows = hosts(&menu);
    rows.swap(first_host, last);
    menu.set_rows(rows);
    assert_eq!(menu.selected, last);
    assert_eq!(menu.first_row + view::PAGE_SIZE, last + 1);

    menu.refresh(&ControlSettings::default());
    assert_eq!(menu.rows[menu.selected].label, "Refresh");
    assert_eq!(menu.first_row, 0);
    press(&mut menu, MenuCommand::Back);
    assert!(!menu.lobby.searching());
}

#[test]
fn multiplayer_exposes_the_shared_alternate_weapon_binding() {
    let mut menu = menu();
    choose(&mut menu, "Options");
    choose(&mut menu, "Key Bindings");
    choose(&mut menu, "Fire mode / zoom");
    assert_eq!(menu.capture, Some(Action::StaffSecondary));
}

#[test]
fn weapon_previews_use_current_modifiers_without_mutating_the_draft() {
    let gun = arsenal::Gun::new("an94_mp");
    let class = arsenal::Loadout {
        primary: Some(gun),
        ..arsenal::Loadout::empty()
    };
    let original = class.clone();
    let base = Slot::Weapon(true)
        .weapon_details(&class, "an94_mp")
        .unwrap();
    let modified = Slot::Attachments(true)
        .weapon_details(&class, "dualclip")
        .unwrap();
    assert_ne!(base, modified);
    assert_eq!(class, original);
}

#[test]
fn hovered_rows_stay_put_until_navigation_leaves_the_view() {
    let mut menu = menu();
    for choice in ["Multiplayer", "Private Match", "Map"] {
        choose(&mut menu, choice);
    }
    press(&mut menu, MenuCommand::Focus(view::PAGE_SIZE - 1));
    assert_eq!(menu.first_row, 0);
    press(&mut menu, MenuCommand::Down);
    assert_eq!(menu.first_row, 1);
    press(&mut menu, MenuCommand::Focus(1));
    assert_eq!(menu.first_row, 1);
    press(&mut menu, MenuCommand::Up);
    assert_eq!(menu.first_row, 0);
    press(&mut menu, MenuCommand::Up);
    assert_eq!(menu.first_row + view::PAGE_SIZE, menu.rows.len());
    press(&mut menu, MenuCommand::Back);
    assert_eq!(menu.first_row, 0);
}

#[test]
fn gun_game_sets_are_specific_to_gun_game_and_reset_with_the_mode() {
    let mut menu = menu();
    for choice in [
        "Multiplayer",
        "Private Match",
        "Game Mode",
        "Gun Game",
        "Edit Game Rules",
    ] {
        choose(&mut menu, choice);
    }
    for index in [1, 2, 3, 0, 1] {
        choose(&mut menu, "Weapon set");
        assert_eq!(menu.lobby.settings.gun_selection, index);
    }
    press(&mut menu, MenuCommand::Back);
    for choice in ["Game Mode", "Team Deathmatch", "Edit Game Rules"] {
        choose(&mut menu, choice);
    }
    assert_eq!(menu.lobby.settings.gun_selection, 0);
    assert!(!menu.status().rows.contains(&"Weapon set"));
}

#[test]
fn private_match_uses_the_selected_map_rules_and_bots() {
    let mut menu = menu();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    let level = root.join("levels/mp_raid");
    fs::create_dir_all(&level).unwrap();
    for file in ["match.json", "world.json", "collision.bin"] {
        fs::write(level.join(file), []).unwrap();
    }
    menu.lobby.root = root;
    for choice in [
        "Multiplayer",
        "Private Match",
        "Map",
        "Raid",
        "Game Mode",
        "Hardpoint",
        "Bots",
        "Edit Game Rules",
        "Teams",
    ] {
        choose(&mut menu, choice);
    }
    press(&mut menu, MenuCommand::Back);
    let Some(Launch::Multiplayer(config)) = choose(&mut menu, "Start Match") else {
        panic!()
    };
    assert_eq!(config.map, "mp_raid");
    assert_eq!(config.mode, rules::Mode::Hardpoint);
    assert_eq!(config.settings.team_count, 3);
    assert_eq!(config.bots, 6);
    assert!(matches!(config.connection, Connection::Offline));
    choose(&mut menu, "Lobby");
    let Some(Launch::Multiplayer(config)) = choose(&mut menu, "Start Match") else {
        panic!()
    };
    assert!(!config.host_lobby(false).unwrap().1.public);
    choose(&mut menu, "Lobby");
    let Some(Launch::Multiplayer(config)) = choose(&mut menu, "Start Match") else {
        panic!()
    };
    assert!(config.host_lobby(false).unwrap().1.public);
    fs::remove_file(level.join("collision.bin")).unwrap();
    assert!(
        menu.run_command(&MenuCommand::Select, &mut ControlSettings::default())
            .is_err()
    );
}

#[test]
fn every_map_and_mode_can_be_selected_and_settings_follow_the_mode() {
    let mut menu = menu();
    choose(&mut menu, "Multiplayer");
    choose(&mut menu, "Private Match");
    for entry in maps() {
        choose(&mut menu, "Map");
        choose(&mut menu, entry.name);
        assert_eq!(menu.status().map, entry.id);
    }
    for mode in rules::Mode::ALL {
        choose(&mut menu, "Game Mode");
        choose(&mut menu, mode.title());
        assert_eq!(menu.status().mode, mode.id());
        assert_eq!(menu.lobby.settings, mode.defaults());
    }
}

#[test]
fn direct_join_ignores_invalid_rules_from_an_unstarted_private_match() {
    let mut menu = menu();
    for choice in ["Multiplayer", "Server Browser", "Direct Connect"] {
        choose(&mut menu, choice);
    }
    menu.lobby.settings.time_limit = 0;
    menu.lobby.settings.score_limit = 0;
    assert!(menu.lobby.settings.validate(menu.lobby.mode).is_err());
    let Some(Launch::Multiplayer(config)) = choose(&mut menu, "Join Server") else {
        panic!()
    };
    assert_eq!(config.settings, config.mode.defaults());
    assert!(
        matches!(config.connection, Connection::Join(address) if address.port() == network::DEFAULT_PORT)
    );
    assert_eq!(menu.lobby.settings.score_limit, 0);
}

#[test]
fn private_credentials_survive_join_but_never_enter_menu_state_or_save() {
    for family in ["Multiplayer", "Zombies"] {
        let mut menu = menu();
        for choice in [family, "Server Browser", "Direct Connect", "Password"] {
            choose(&mut menu, choice);
        }
        press(&mut menu, MenuCommand::Text("test-secret".into()));
        press(&mut menu, MenuCommand::Select);
        assert!(
            !serde_json::to_string(&menu.status())
                .unwrap()
                .contains("test-secret")
        );
        assert!(
            !serde_json::to_string(&menu.player)
                .unwrap()
                .contains("test-secret")
        );
        let Some(Launch::Multiplayer(config)) = choose(&mut menu, "Join Server") else {
            panic!()
        };
        assert!(
            matches!(config.connection, Connection::Join(address) if address.port() == network::DEFAULT_PORT)
        );
        assert_eq!(config.password, "test-secret");
        assert_eq!(config.map, menu.lobby.map_id());
        assert_eq!(config.bots, 0);
        press(&mut menu, MenuCommand::Back);
        assert!(menu.lobby.password.is_empty());
        press(&mut menu, MenuCommand::Back);
        assert!(menu.lobby.password.is_empty());
    }
}

#[test]
fn changing_the_direct_address_discards_private_credentials() {
    let mut menu = menu();
    for choice in [
        "Multiplayer",
        "Server Browser",
        "Direct Connect",
        "Password",
    ] {
        choose(&mut menu, choice);
    }
    press(&mut menu, MenuCommand::Text("test-secret".into()));
    press(&mut menu, MenuCommand::Select);
    choose(&mut menu, "Server Address");
    press(&mut menu, MenuCommand::Clear);
    press(&mut menu, MenuCommand::Text("[::1]:18412".into()));
    press(&mut menu, MenuCommand::Select);
    let Some(Launch::Multiplayer(config)) = choose(&mut menu, "Join Server") else {
        panic!()
    };
    assert!(config.password.is_empty());
    assert!(matches!(config.connection, Connection::Join(address) if address.port() == 18412));
}

#[test]
fn class_name_is_part_of_the_uncommitted_draft() {
    let mut menu = menu();
    for choice in ["Multiplayer", "Create a Class", "Custom 1", "Rename class"] {
        choose(&mut menu, choice);
    }
    press(&mut menu, MenuCommand::Clear);
    press(&mut menu, MenuCommand::Text("Anchor".into()));
    press(&mut menu, MenuCommand::Select);
    press(&mut menu, MenuCommand::Back);
    assert_eq!(menu.status().rows[0], "Custom 1");
    choose(&mut menu, "Custom 1");
    choose(&mut menu, "Rename class");
    press(&mut menu, MenuCommand::Clear);
    press(&mut menu, MenuCommand::Text("Custom 2".into()));
    assert!(
        menu.run_command(&MenuCommand::Select, &mut ControlSettings::default())
            .is_err()
    );
    press(&mut menu, MenuCommand::Clear);
    press(&mut menu, MenuCommand::Text("Anchor".into()));
    press(&mut menu, MenuCommand::Select);
    choose(&mut menu, "Save and equip");
    assert_eq!(menu.status().rows[0], "Anchor");
}

#[test]
fn class_changes_only_apply_after_validation() {
    let mut menu = menu();
    let original = menu.player.current().clone();
    for choice in [
        "Multiplayer",
        "Create a Class",
        "Custom 1",
        "Clear class",
        "Primary",
    ] {
        choose(&mut menu, choice);
    }
    let name = arsenal::catalog().label("mp7_mp");
    choose(&mut menu, name);
    assert_eq!(menu.status().points, 1);
    assert_eq!(menu.player.current(), &original);
    menu.draft.wildcards.push("invalid".to_string());
    press(&mut menu, MenuCommand::Focus(0));
    assert!(
        menu.run_command(&MenuCommand::Select, &mut ControlSettings::default())
            .is_err()
    );
    assert_eq!(menu.player.current(), &original);
    press(&mut menu, MenuCommand::Back);
    assert_eq!(menu.player.current(), &original);
}

#[test]
fn match_releases_and_recaptures_the_cursor_without_a_menu_command() {
    use bevy::window::CursorGrabMode;
    let mut app = App::new();
    app.init_resource::<InputBlocked>()
        .insert_resource(Menu::new(PathBuf::new(), true, false, None))
        .add_systems(Update, cursor);
    let id = app
        .world_mut()
        .spawn((PrimaryWindow, Window::default()))
        .id();
    for (focused, visible, blocked) in [
        (true, true, false),
        (false, true, false),
        (true, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        window.focused = focused;
        window.visible = visible;
        if blocked {
            app.world_mut().resource_mut::<InputBlocked>().0 = true;
        }
        app.update();
        let options = app.world().get::<CursorOptions>(id).unwrap();
        let grabbed = focused && visible && !blocked;
        assert_eq!(options.visible, !grabbed);
        assert_eq!(options.grab_mode == CursorGrabMode::Locked, grabbed);
    }
}

#[test]
fn pause_commands_apply_the_field_of_view_and_class_to_the_match() {
    fn command(app: &mut App, command: MenuCommand) {
        app.world_mut().write_message(command);
        app.update();
    }
    fn select(app: &mut App, label: &str) {
        let index = app
            .world()
            .resource::<Menu>()
            .rows
            .iter()
            .position(|r| r.label == label)
            .unwrap();
        command(app, MenuCommand::Focus(index));
        command(app, MenuCommand::Select);
    }
    let mut app = App::new();
    settings::install(&mut app, None);
    app.add_message::<MenuCommand>()
        .add_message::<Launch>()
        .init_resource::<InputBlocked>()
        .init_resource::<MatchConfig>()
        .insert_resource(Menu::new(PathBuf::new(), true, false, None))
        .add_systems(Update, apply);
    command(&mut app, MenuCommand::Back);
    assert!(app.world().resource::<InputBlocked>().0);
    select(&mut app, "Options");
    select(&mut app, "Multiplayer field of view");
    assert_eq!(app.world().resource::<MatchConfig>().fov, 95.);
    command(&mut app, MenuCommand::Back);
    select(&mut app, "Choose Class");
    select(&mut app, "Custom 2");
    assert!(!app.world().resource::<InputBlocked>().0);
    assert_eq!(
        app.world().resource::<MatchConfig>().loadout,
        Loadout::presets()[1]
    );
}

#[test]
fn pause_returns_to_play_without_changing_live_inventory() {
    let mut menu = Menu::new(PathBuf::new(), true, false, None);
    press(&mut menu, MenuCommand::Back);
    assert_eq!(menu.page, Page::Pause);
    choose(&mut menu, "Choose Class");
    choose(&mut menu, "Custom 2");
    assert_eq!(menu.page, Page::Playing);
    assert!(menu.apply_class);
    assert_eq!(menu.player.selected, 1);
}

#[test]
fn navigation_wraps_and_escape_cancels_captured_text() {
    let mut menu = menu();
    press(&mut menu, MenuCommand::Up);
    assert_eq!(menu.selected, 4);
    press(&mut menu, MenuCommand::Down);
    assert_eq!(menu.selected, 0);
    choose(&mut menu, "Options");
    choose(&mut menu, "Player name");
    press(&mut menu, MenuCommand::Clear);
    press(&mut menu, MenuCommand::Text("Not saved".into()));
    press(&mut menu, MenuCommand::Back);
    assert_eq!(menu.player.name, "Player");
    assert_eq!(menu.page, Page::Options);
}

#[test]
fn pasted_text_respects_the_character_and_utf8_byte_limits() {
    let mut menu = menu();
    menu.start_edit(Field::Name);
    press(&mut menu, MenuCommand::Clear);
    press(&mut menu, MenuCommand::Text("é\t".repeat(200)));
    press(&mut menu, MenuCommand::Select);
    assert_eq!(menu.player.name, "é".repeat(network::MAX_NAME));
    menu.start_edit(Field::Password);
    press(&mut menu, MenuCommand::Text("鍵".repeat(200)));
    press(&mut menu, MenuCommand::Text("ab".into()));
    press(&mut menu, MenuCommand::Select);
    assert_eq!(menu.lobby.password, "鍵".repeat(42) + "ab");
}

#[test]
fn dead_air_launches_solo_and_four_player_survival_from_the_origins_library() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("world.json"), "{}").unwrap();
    let mut menu = menu();
    menu.lobby.root = dir.path().to_owned();
    for choice in ["Zombies", "Map", "Dead Air"] {
        choose(&mut menu, choice);
    }
    assert!(matches!(choose(&mut menu, "Play Solo"), Some(Launch::Zombies(id)) if id == "deadair"));
    choose(&mut menu, "Host Zombies");
    choose(&mut menu, "Map");
    choose(&mut menu, "Dead Air");
    let Some(Launch::Multiplayer(config)) = choose(&mut menu, "Start Server") else {
        panic!("Dead Air unavailable in the host lobby");
    };
    assert_eq!(config.map, "deadair");
    assert_eq!(config.bots, 0);
    assert!(matches!(
        config.connection,
        Connection::Host { capacity: 4, .. }
    ));
}
