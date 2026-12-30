use super::*;

fn session() -> World {
    let mut world = World::new();
    world.insert_resource(State::new(GameState::Playing));
    world.insert_resource(SessionId(1));
    let mut controller = Controller::new(0, default(), 1, 1);
    controller.session = Some(1);
    world.insert_resource(controller);
    world
}

fn command(id: u64, op: &str) -> Value {
    json!({"session":1, "id":id, "action":{"op":op}})
}

#[test]
fn a_reused_port_cannot_receive_another_games_quit_or_input_batch() {
    let mut world = session();
    let mut quit = command(1, "quit");
    let pid = std::process::id();
    let input =
        |id| json!({"process_id":pid, "session":1, "id":id, "action":{"op":"input","ticks":1}});
    for stale in [json!(pid.wrapping_add(1)), json!(null), json!("unknown")] {
        quit["process_id"] = stale.clone();
        assert!(remote_command(In(Some(quit.clone())), &mut world).is_err());
        let mut batch = json!([input(2), input(3)]);
        batch[1]["process_id"] = stale;
        assert!(remote_input_batch(In(Some(batch)), &mut world).is_err());
        let c = world.resource::<Controller>();
        assert!(c.controls.is_empty() && c.queue.is_empty() && c.receipts.is_empty());
    }
    remote_input_batch(In(Some(json!([input(2), input(3)]))), &mut world).unwrap();
    quit["process_id"] = json!(pid);
    remote_command(In(Some(quit)), &mut world).unwrap();
    let c = world.resource::<Controller>();
    assert_eq!(c.queue.len(), 2);
    assert_eq!(c.controls.len(), 1);
}

#[test]
fn an_invalid_batch_never_queues_a_prefix_and_retries_keep_their_receipts() {
    let mut world = session();
    let input =
        |id: u64, ticks: u32| json!({"session":1, "id":id, "action":{"op":"input","ticks":ticks}});
    let first = input(1, 1);
    let second = input(2, 2);
    for invalid in [input(2, 0), input(1, 2), command(2, "step")] {
        let batch = json!([first, invalid]);
        assert!(remote_input_batch(In(Some(batch)), &mut world).is_err());
        let c = world.resource::<Controller>();
        assert!(c.queue.is_empty() && c.receipts.is_empty());
    }
    let batch = json!([first, second]);
    let accepted = remote_input_batch(In(Some(batch.clone())), &mut world).unwrap();
    assert_eq!(accepted[0]["phase"], "accepted");
    world.resource_mut::<Controller>().queue.pop_front();
    executed(&mut world, (1, 1));
    let retry = remote_input_batch(In(Some(batch)), &mut world).unwrap();
    assert_eq!(retry[0]["phase"], "executed");
    assert_eq!(retry[1], accepted[1]);
    let conflict = json!([input(3, 3), input(2, 4)]);
    assert!(remote_input_batch(In(Some(conflict)), &mut world).is_err());
    let c = world.resource::<Controller>();
    assert_eq!(c.queue.len(), 1);
    assert_eq!(c.receipts.len(), 2);
}

#[test]
fn outstanding_controls_cannot_overwrite_each_others_receipts() {
    for mut request in [
        command(1, "start"),
        command(1, "step"),
        command(1, "capture"),
    ] {
        let mut world = session();
        if request["action"]["op"] == "capture" {
            request["action"]["name"] = json!("snapshot");
        }
        let send =
            |world: &mut World, value: &Value| remote_command(In(Some(value.clone())), world);
        let receipt = send(&mut world, &request).unwrap();
        assert_eq!(send(&mut world, &request).unwrap(), receipt);
        request["id"] = json!(2);
        assert!(send(&mut world, &request).is_err(), "{request}");
        assert_eq!(world.resource::<Controller>().controls.len(), 1);
    }
}

#[test]
fn starting_a_new_session_completes_the_original_receipt_when_playable() {
    let mut world = session();
    let start = command(7, "start");
    remote_command(In(Some(start.clone())), &mut world).unwrap();
    world.insert_resource(SessionId(2));
    world.insert_resource(State::new(GameState::StartingSession));
    initialize(&mut world, &mut Session::default());
    finish_frame(&mut world);
    assert_eq!(
        world.resource::<Controller>().receipts[&(1, 7)].phase,
        Phase::Accepted
    );
    world.insert_resource(State::new(GameState::Playing));
    finish_frame(&mut world);
    let replay = remote_command(In(Some(start)), &mut world).unwrap();
    assert_eq!(replay["phase"], "executed");
    assert_eq!(replay["resulting_session"], 2);
}

#[test]
fn capture_acknowledges_only_an_installed_png_and_never_overwrites_a_file() {
    use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
    let folder = tempfile::tempdir().unwrap();
    for (name, phase) in [
        ("ok", Phase::Executed),
        ("taken", Phase::Failed),
        ("stale", Phase::Cancelled),
    ] {
        let mut world = session();
        world.resource_mut::<Controller>().report = folder.path().to_owned();
        let mut request = command(5, "capture");
        request["action"]["name"] = json!(name);
        remote_command(In(Some(request)), &mut world).unwrap();
        control(&mut world);
        let shot = world
            .query_filtered::<Entity, With<Screenshot>>()
            .single(&world)
            .unwrap();
        let file = folder.path().join(format!("{name}.png"));
        if phase == Phase::Failed {
            std::fs::write(&file, b"previous").unwrap();
        } else if phase == Phase::Cancelled {
            world.insert_resource(SessionId(2));
            initialize(&mut world, &mut Session::default());
        }
        world.trigger(ScreenshotCaptured {
            entity: shot,
            image: Image::default(),
        });
        world.flush();
        let receipt = &world.resource::<Controller>().receipts[&(1, 5)];
        assert_eq!(receipt.phase, phase, "{name}");
        match phase {
            Phase::Executed => {
                let png = std::fs::read(file).unwrap();
                assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
                assert!(png.ends_with(b"IEND\xaeB\x60\x82"));
                assert_eq!(receipt.after["width"], 1);
                assert_eq!(receipt.after["height"], 1);
            }
            Phase::Failed => {
                assert_eq!(std::fs::read(file).unwrap(), b"previous");
                assert!(receipt.error.is_some());
                assert!(receipt.after.is_null());
            }
            _ => assert!(!file.exists()),
        }
    }
}

#[test]
fn late_movie_controls_are_ignored_after_the_runner_releases_input() {
    let mut controller = Controller::new(0, default(), 1, 1);
    controller.request_pause_toggle();
    assert!(controller.controls.is_empty());
    controller.session = Some(5);
    controller.request_pause_toggle();
    assert_eq!(controller.controls[0].session, 5);
}

#[test]
fn validation_window_keeps_its_size_and_only_hides_on_request() {
    let mut world = World::new();
    let primary = world
        .spawn((
            bevy::window::PrimaryWindow,
            Window {
                mode: bevy::window::WindowMode::BorderlessFullscreen(
                    bevy::window::MonitorSelection::Primary,
                ),
                focused: true,
                visible: true,
                resolution: bevy::window::WindowResolution::new(1920, 1080),
                ..default()
            },
        ))
        .id();
    let other = world.spawn(Window::default()).id();
    for visible in [false, true] {
        configure_window(&mut world, visible);
        let window = world.get::<Window>(primary).unwrap();
        assert_eq!(window.mode, bevy::window::WindowMode::Windowed);
        assert!(!window.focused);
        assert_eq!(window.visible, visible);
        assert_eq!(window.decorations, visible);
        assert_eq!(window.resolution.scale_factor_override(), Some(1.));
        assert_eq!(window.physical_size(), UVec2::new(1920, 1080));
        assert!(world.get::<Window>(other).unwrap().visible);
    }
}

#[test]
fn completed_inputs_survive_cancel_and_session_changes() {
    let mut world = session();
    for id in 1..=2 {
        remote_command(
            In(Some(json!({
                "session":1, "id":id, "action":{"op":"input", "ticks":1}
            }))),
            &mut world,
        )
        .unwrap();
    }
    world.resource_mut::<Controller>().queue.pop_front();
    executed(&mut world, (1, 1));
    let cancel = Request {
        session: 1,
        id: 3,
        action: Command::Cancel { command: 1 },
        label: default(),
    };
    assert!(actions::execute(&mut world, &cancel).unwrap());
    world.insert_resource(SessionId(2));
    initialize(&mut world, &mut Session::default());
    let receipts = &world.resource::<Controller>().receipts;
    assert_eq!(receipts[&(1, 1)].phase, Phase::Executed);
    assert_eq!(receipts[&(1, 2)].phase, Phase::Cancelled);
}

#[test]
fn slow_load_does_not_use_up_the_gameplay_heartbeat_timeout() {
    let mut controller = Controller::new(0, PathBuf::new(), 1, 1);
    controller.session = Some(1);
    let initial = controller.heartbeat;
    let ready = initial + Duration::from_secs(15);
    assert!(!controller.runner_expired(GameState::Loading, initial + Duration::from_secs(6)));
    assert!(!controller.runner_expired(GameState::StartingSession, ready));
    assert!(!controller.runner_expired(GameState::Playing, ready + Duration::from_secs(4)));
    assert!(controller.runner_expired(GameState::Playing, ready + Duration::from_secs(5)));
    assert!(controller.runner_expired(GameState::Paused, ready + Duration::from_secs(5)));
}

#[test]
fn finishing_does_not_strand_a_step_or_accept_late_input() {
    for (first, next) in [("start", "finish"), ("step", "finish"), ("finish", "step")] {
        let mut world = session();
        remote_command(In(Some(command(1, first))), &mut world).unwrap();
        assert!(remote_command(In(Some(command(2, next))), &mut world).is_err());
        assert_eq!(world.resource::<Controller>().receipts.len(), 1);
    }

    let mut world = session();
    world.resource_mut::<Controller>().session = None;
    assert!(remote_command(In(Some(command(1, "step"))), &mut world).is_err());
}
