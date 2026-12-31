use super::*;

#[test]
fn accelerated_runs_keep_fixed_tick_size_and_restore_launch_speed() {
    for value in [0, 51, u32::MAX] {
        assert!(Command::Speed { value }.validate().is_err());
    }
    let mut world = World::new();
    world.insert_resource(Controller::new(0, default(), 20, 6));
    world.init_resource::<Time<Virtual>>();
    world.init_resource::<avian3d::prelude::SubstepCount>();
    let fixed = Time::<Fixed>::from_hz(60.);
    let step = fixed.timestep();
    world.insert_resource(fixed);
    for (request, expected) in [(Some(50), 50), (Some(1), 1), (None, 20)] {
        Command::Speed { value: expected }.validate().unwrap();
        set_speed(&mut world, request);
        assert_eq!(
            world.resource::<Time<Virtual>>().relative_speed_f64(),
            f64::from(expected)
        );
        assert_eq!(world.resource::<Time<Fixed>>().timestep(), step);
        assert_eq!(
            world.resource::<avian3d::prelude::SubstepCount>().0,
            6 * expected
        );
    }
}

#[cfg(not(feature = "renzora"))]
#[test]
fn accelerated_frames_respect_input_boundaries_and_size_the_solver_to_elapsed_time() {
    use avian3d::prelude::{
        PhysicsSchedulePlugin, SolverSchedulePlugin, SubstepCount, SubstepSchedule,
    };
    use bevy::time::{TimePlugin, TimeSystems, TimeUpdateStrategy};

    #[derive(Resource, Default)]
    struct Solves(u32);

    for speed in [20, 50] {
        let mut app = App::new();
        let mut controller = Controller::new(0, default(), speed, 6);
        controller.session = Some(1);
        let mut fixed = Time::<Fixed>::from_hz(60.);
        let step = fixed.timestep();
        let overstep = step - Duration::from_nanos(1);
        let frame_time = Duration::from_millis(40);
        fixed.accumulate_overstep(overstep);
        app.add_plugins((
            TimePlugin,
            PhysicsSchedulePlugin::new(PostUpdate),
            SolverSchedulePlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(frame_time))
        .insert_resource(fixed)
        .insert_resource(Time::<Virtual>::from_max_delta(step * 3))
        .insert_resource(controller)
        .insert_resource(SessionId(1))
        .insert_resource(State::new(GameState::Playing))
        .init_resource::<NextState<GameState>>()
        .init_resource::<crate::session::SessionClock>()
        .init_resource::<crate::input::Actions>()
        .init_resource::<crate::input::GameInput>()
        .init_resource::<Solves>()
        .add_systems(
            First,
            (control, input_time_limit).chain().before(TimeSystems),
        )
        .add_systems(FixedPreUpdate, tick_input)
        .add_systems(Last, finish_frame)
        .add_systems(SubstepSchedule, |mut solves: ResMut<Solves>| solves.0 += 1);
        crate::enemies::ragdoll::install_client_clock(&mut app);
        set_speed(app.world_mut(), None);
        app.update(); // The real clock starts at delta zero.
        assert_eq!(app.world().resource::<SubstepCount>().0, 6);
        let batch = json!([
            {"session":1,"id":1,"action":{"op":"input","ticks":2 * speed}},
            {"session":1,"id":2,"action":{"op":"input","ticks":speed + 3}},
            {"session":1,"id":3,"action":{"op":"input","ticks":speed}},
            {"session":1,"id":4,"action":{"op":"input","ticks":3}},
            {"session":1,"id":5,"action":{"op":"input","ticks":speed,
                "arrival_point":[1,0,0],"arrival_radius":0.1}},
        ]);
        remote_input_batch(In(Some(batch)), app.world_mut()).unwrap();
        let frame = |app: &mut App, ticks: u32| {
            let before = app.world().resource::<Controller>().tick;
            app.world_mut().resource_mut::<Solves>().0 = 0;
            app.update();
            let world = app.world();
            assert_eq!(
                world.resource::<Controller>().tick - before,
                u64::from(ticks)
            );
            assert_eq!(world.resource::<Time<Fixed>>().overstep(), overstep);
            assert_eq!(world.resource::<Time<Virtual>>().max_delta(), step * ticks);
            assert_eq!(world.resource::<Solves>().0, 6 * ticks);
        };
        frame(&mut app, speed);
        frame(&mut app, speed);
        let c = app.world().resource::<Controller>();
        assert_eq!(
            c.receipts[&(1, 1)].executed_tick,
            Some(u64::from(2 * speed))
        );
        assert_eq!(c.queue.front().unwrap().id, 2);
        frame(&mut app, speed);
        frame(&mut app, 3); // A long command behind a short tail must wait.
        frame(&mut app, speed);
        frame(&mut app, 3); // Short command.
        frame(&mut app, 3); // Arrival can end early.
        let c = app.world().resource::<Controller>();
        assert_eq!(c.active.as_ref().unwrap().1, speed - 3);

        // A partially elapsed tick still gets all its native solver steps.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(1)));
        app.update();
        let groups = if speed == 20 { 2 } else { 3 };
        assert_eq!(app.world().resource::<SubstepCount>().0, 6 * groups);
    }
}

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
fn batch_receipts_require_the_owned_process_and_a_complete_bounded_span() {
    let mut world = session();
    let input = |id| json!({"session":1,"id":id,"action":{"op":"input","ticks":1}});
    remote_input_batch(In(Some(json!([input(2), input(3)]))), &mut world).unwrap();
    let pid = std::process::id();
    let query = |id: u64, count: u64| json!({"process_id":pid,"session":1,"id":id,"count":count});
    let rows = remote_receipt(In(Some(query(2, 2))), &mut world).unwrap();
    assert_eq!(rows[0]["request"]["id"], 2);
    assert_eq!(rows[1]["request"]["id"], 3);
    let single = remote_receipt(In(Some(json!({"session":1, "id":3}))), &mut world).unwrap();
    assert_eq!(single, rows[1]);
    let mut stale = query(2, 2);
    stale["process_id"] = json!(pid.wrapping_add(1));
    for invalid in [
        stale,
        query(1, 2),
        query(2, 3),
        query(2, 0),
        query(2, 65),
        query(u64::MAX, 2),
    ] {
        assert!(remote_receipt(In(Some(invalid)), &mut world).is_err());
    }
}

#[test]
fn weapon_probe_preserves_every_input_boundary_in_one_accelerated_frame() {
    use crate::{
        life::{PlayerLethalPolicy, Vitality},
        movement::SprintState,
        test_support::{armed_game, standing_player},
        weapons::WeaponInventory,
    };
    let mut app = App::new();
    state::install_weapon_trace(&mut app);
    let world = app.world_mut();
    let mut controller = Controller::new(0, default(), 50, 1);
    controller.session = Some(1);
    world.insert_resource(controller);
    world.insert_resource(SessionId(1));
    world.insert_resource(State::new(GameState::Playing));
    world.insert_resource(armed_game());
    world.init_resource::<Session>();
    world.init_resource::<crate::input::Actions>();
    world.init_resource::<crate::input::GameInput>();
    world.spawn((
        standing_player(1.8, 1.6),
        Transform::from_xyz(1., 0.9, 3.),
        SprintState::new(4.),
        Vitality::human(100, 100, 1, PlayerLethalPolicy::SoloOrLastEligiblePlayer).unwrap(),
        WeaponInventory::default(),
    ));
    let grant: Request = serde_json::from_value(json!({
        "session":1, "id":1, "action":{"op":"loadout", "active":"weapon.m14_zm"}
    }))
    .unwrap();
    actions::execute(world, &grant).unwrap();
    let inputs = json!([
        {"session":1, "id":2, "action":{"op":"input", "ticks":1, "held":["fire"]}},
        {"session":1, "id":3, "action":{"op":"input", "ticks":3}},
        {"session":1, "id":4, "action":{"op":"input", "ticks":1, "held":["fire"]}},
    ]);
    remote_input_batch(In(Some(inputs)), world).unwrap();
    for shots in [1, 1, 1, 1, 2] {
        tick_input(world);
        world.resource_mut::<Session>().shots = shots;
        world.run_schedule(FixedLast);
    }
    assert_eq!(
        world.resource::<Controller>().receipts[&(1, 2)].phase,
        Phase::Accepted
    );
    finish_frame(world);
    let c = world.resource::<Controller>();
    for (id, tick, shots) in [(2, 1, 1), (3, 4, 1), (4, 5, 2)] {
        let r = &c.receipts[&(1, id)];
        assert_eq!(r.executed_tick, Some(5));
        assert_eq!(r.after["tick"], tick);
        assert_eq!(r.after["firing"]["weapon"], "weapon.m14_zm");
        assert_eq!(r.after["firing"]["shots"], shots);
        assert_eq!(r.after["player"]["max_health"], 100);
        assert_eq!(r.after["player"]["feet"], json!([1., 0., 3.]));
        assert_eq!(r.after["player"]["crouched"], false);
        assert_eq!(r.after["player"]["prone"], false);
        assert_eq!(r.after["player"]["goo_contact"], false);
        assert_eq!(r.after["player"]["muddy"], false);
        assert_eq!(r.after["player"]["slick"], false);
        assert_eq!(r.after["player"]["terrain_scale"], json!(1.0));
        assert_eq!(r.after["player"]["platform"], json!(null));
    }
}

#[test]
fn accelerated_time_limit_is_released_for_transitions_and_interrupted_runs() {
    let mut world = session();
    let fixed = Time::<Fixed>::from_hz(60.);
    let full_frame = fixed.timestep() * 50;
    world.insert_resource(fixed);
    world.init_resource::<NextState<GameState>>();
    world.init_resource::<Time<Virtual>>();
    world.init_resource::<avian3d::prelude::SubstepCount>();
    let baseline = world.resource::<Time<Virtual>>().max_delta();
    let mut input = command(1, "input");
    input["action"]["ticks"] = json!(50);
    remote_command(In(Some(input)), &mut world).unwrap();
    let limit = |world: &mut World| {
        world.run_system_cached(input_time_limit).unwrap();
        world.resource::<Time<Virtual>>().max_delta()
    };
    set_speed(&mut world, Some(19));
    assert_eq!(limit(&mut world), baseline);
    set_speed(&mut world, Some(50));
    for state in [
        GameState::StartingSession,
        GameState::Paused,
        GameState::Ending,
    ] {
        assert_eq!(limit(&mut world), full_frame);
        world.insert_resource(State::new(state));
        assert_eq!(limit(&mut world), baseline);
        world.insert_resource(State::new(GameState::Playing));
    }
    world
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Ending);
    assert_eq!(limit(&mut world), baseline);
    world.resource_mut::<NextState<GameState>>().reset();
    world.resource_mut::<Controller>().step = Some((1, 2));
    assert_eq!(limit(&mut world), baseline);
    world.resource_mut::<Controller>().step = None;
    assert_eq!(limit(&mut world), full_frame);
    world.resource_mut::<Controller>().failure = Some("interrupted".into());
    assert_eq!(limit(&mut world), baseline);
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
fn transition_capture_starts_with_the_step_and_orders_late_gpu_completions() {
    use bevy::diagnostic::FrameCount;
    use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};

    let folder = tempfile::tempdir().unwrap();
    let mut world = session();
    world.insert_resource(State::new(GameState::Paused));
    {
        let mut c = world.resource_mut::<Controller>();
        c.report = folder.path().to_owned();
        c.inspect_frame = true;
        c.paused = true;
    }
    let arm = json!({"session":1,"id":5,"action":{"op":"capture","name":"pan","after_command":6}});
    remote_command(In(Some(arm)), &mut world).unwrap();
    control(&mut world);
    capture::next_frame(&mut world);
    assert!(capture::armed_for(&world, (1, 6)));
    assert!(!capture::armed_for(&world, (1, 7)));
    assert_eq!(world.query::<&Screenshot>().iter(&world).count(), 0);

    // Supply the completed step receipt that finish_frame publishes before extraction.
    remote_command(In(Some(command(6, "step"))), &mut world).unwrap();
    capture::next_frame(&mut world);
    assert!(capture::armed_for(&world, (1, 6)));
    world.resource_mut::<Controller>().tick = 1;
    executed(&mut world, (1, 6));
    let mut shots = Vec::new();
    for frame in 90..94 {
        world.insert_resource(FrameCount(frame));
        capture::next_frame(&mut world);
        let mut pending = world.query_filtered::<Entity, With<Screenshot>>();
        let fresh: Vec<_> = pending
            .iter(&world)
            .filter(|id| !shots.contains(id))
            .collect();
        assert_eq!(fresh.len(), 1);
        shots.push(fresh[0]);
    }
    assert!(!world.contains_resource::<capture::Burst>());
    world.insert_resource(FrameCount(111));
    for entity in shots.into_iter().rev() {
        assert_eq!(
            world.resource::<Controller>().receipts[&(1, 5)].phase,
            Phase::Accepted
        );
        world.trigger(ScreenshotCaptured {
            entity,
            image: Image::default(),
        });
        world.flush();
    }
    let receipt = &world.resource::<Controller>().receipts[&(1, 5)];
    assert_eq!(receipt.executed_tick, Some(1));
    for i in 0..4 {
        let image = &receipt.after["frames"][i];
        assert_eq!(image["frame"], 90 + i);
        assert_eq!(image["tick"], 1);
        assert!(folder.path().join(format!("pan-{i:02}.png")).exists());
    }
}

#[test]
fn transition_capture_cannot_arm_the_wrong_request_or_a_live_match() {
    let mut world = session();
    assert!(capture::request(&mut world, (1, 5), "pan", Some(6)).is_err());
    world.resource_mut::<Controller>().paused = true;
    assert!(capture::request(&mut world, (1, 5), "pan", Some(6)).is_err());
    world.resource_mut::<Controller>().inspect_frame = true;
    assert!(capture::request(&mut world, (1, 5), "pan", Some(7)).is_err());
    assert!(!world.contains_resource::<capture::Burst>());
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
