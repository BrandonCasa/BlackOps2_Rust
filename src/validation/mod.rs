mod actions;
mod capture;
pub(crate) mod cinematic;
mod devices;
mod probe;
mod protocol;
mod range;
mod state;
#[cfg(test)]
mod tests;
use crate::{GameState, gameplay::Session, session::SessionId};
use bevy::{
    prelude::*,
    remote::{BrpError, BrpResult, RemotePlugin, http::RemoteHttpPlugin},
};
use protocol::{Command, Phase, Receipt, Request};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    time::{Duration, Instant},
};

type CommandKey = (u64, u64); // Session and request ID.
pub(crate) const MAX_SPEED: u32 = 50;

pub(crate) fn launch_speed() -> u32 {
    match std::env::var("ORIGINS_VALIDATOR_SPEED") {
        Ok(value) => value
            .parse::<u32>()
            .ok()
            .filter(|value| (1..=MAX_SPEED).contains(value))
            .unwrap_or_else(|| panic!("Validator speed must be an integer from 1 to {MAX_SPEED}")),
        Err(_) => 1,
    }
}

#[derive(Resource)]
pub(crate) struct Controller {
    seed: u64,
    report: PathBuf,
    launch_speed: u32,
    pub(crate) base_substeps: u32,
    pub(crate) substeps: u32,
    session: Option<u64>,
    heartbeat: Instant,
    paused: bool,
    inspect_frame: bool,
    aborted: bool,
    failure: Option<String>,
    controls: VecDeque<Request>,
    queue: VecDeque<Request>,
    active: Option<(Request, u32)>,
    completed: Vec<CommandKey>,
    receipts: BTreeMap<CommandKey, Receipt>,
    tick: u64,
    simulation_seconds: f64,
    start: Option<CommandKey>,
    step: Option<CommandKey>,
    suspended: Option<crate::input::SuspendedActions>,
    god: bool,
    label: String,
    evidence: state::Evidence,
}
impl Controller {
    fn new(seed: u64, report: PathBuf, launch_speed: u32, base_substeps: u32) -> Self {
        Self {
            seed,
            report,
            launch_speed,
            base_substeps,
            substeps: base_substeps * launch_speed,
            session: None,
            heartbeat: Instant::now(),
            paused: false,
            inspect_frame: false,
            aborted: false,
            failure: None,
            controls: default(),
            queue: default(),
            active: None,
            completed: default(),
            receipts: default(),
            tick: 0,
            simulation_seconds: 0.,
            start: None,
            step: None,
            suspended: None,
            god: false,
            label: "Waiting for runner".into(),
            evidence: default(),
        }
    }
    pub(crate) fn owns_input(&self) -> bool {
        self.session.is_some()
    }
    /// Single-step comparisons need the rendered frame without the controls
    /// panel or its full-screen dimmer. Keep the menu on failure or handoff.
    pub(crate) fn inspecting_frame(&self) -> bool {
        self.inspect_frame
            && self.owns_input()
            && self.paused
            && !self.aborted
            && self.failure.is_none()
    }
    fn runner_expired(&mut self, state: GameState, now: Instant) -> bool {
        // A new session invalidates the old runner heartbeat. BRP cannot service
        // the new session while the main thread is loading the map and rigs.
        if matches!(state, GameState::Loading | GameState::StartingSession) {
            self.heartbeat = now;
            return false;
        }
        self.owns_input()
            && !self.aborted
            && self.failure.is_none()
            && now.duration_since(self.heartbeat) >= Duration::from_secs(5)
    }
    pub(crate) fn stepping(&self) -> bool {
        self.step.is_some()
    }
    fn clear_pending(&mut self, keep: Option<CommandKey>, phase: Phase, reason: Option<&str>) {
        self.queue.clear();
        self.active = None;
        self.completed.clear();
        self.controls.clear();
        self.step = None;
        self.start = self.start.filter(|key| Some(*key) == keep);
        for (&key, receipt) in &mut self.receipts {
            if receipt.phase == Phase::Accepted && Some(key) != keep {
                receipt.phase = phase;
                receipt.error = reason.map(str::to_owned);
            }
        }
    }

    pub(crate) fn request_pause_toggle(&mut self) {
        if let Some(session) = self.session
            && self.failure.is_none()
            && !self.aborted
        {
            let action = if self.paused {
                Command::Resume
            } else {
                Command::Pause
            };
            self.controls.push_back(Request {
                session,
                id: 0,
                action,
                label: String::new(),
            });
        }
    }
    pub(crate) fn request_abort(&mut self) {
        if let Some(session) = self.session {
            self.controls.push_back(Request {
                session,
                id: 0,
                action: Command::Abort,
                label: String::new(),
            });
        }
    }
}

pub(crate) fn install(app: &mut App) {
    let Some(report) = std::env::var_os("ORIGINS_VALIDATOR_REPORT") else {
        return;
    };
    let report = PathBuf::from(report);
    assert!(
        report.is_absolute(),
        "ORIGINS_VALIDATOR_REPORT must be absolute"
    );
    std::fs::create_dir_all(&report).expect("Create validator report directory");
    let seed = std::env::var("ORIGINS_VALIDATOR_SEED")
        .map(|s| {
            s.parse()
                .expect("Validator seed must be an unsigned integer")
        })
        .unwrap_or(0xB02);
    let port = std::env::var("ORIGINS_VALIDATOR_PORT")
        .map(|s| s.parse().expect("Validator port must be a u16"))
        .unwrap_or(15702);
    let speed = launch_speed();
    let base = app.world().resource::<avian3d::prelude::SubstepCount>().0;
    install_controller(app, Controller::new(seed, report, speed, base));
    set_speed(app.world_mut(), None);
    app.add_plugins((
        RemotePlugin::default()
            .with_method_main("origins/validator/state", remote_state)
            .with_method_main("origins/validator/jump_probes", probe::remote)
            .with_method_main("origins/validator/command", remote_command)
            .with_method_main("origins/validator/input_batch", remote_input_batch)
            .with_method_main("origins/validator/receipt", remote_receipt)
            .with_method_main("origins/validator/heartbeat", remote_heartbeat),
        RemoteHttpPlugin::default()
            .with_address(std::net::Ipv4Addr::LOCALHOST)
            .with_port(port),
    ));
    // BRP inspection is read-only. Gameplay changes require the input owner.
    let old = app
        .world_mut()
        .remove_resource::<bevy::remote::RemoteMethods>()
        .unwrap();
    let mut methods = bevy::remote::RemoteMethods::new();
    for name in old.methods().into_iter().filter(|name| {
        name.starts_with("origins/validator/")
            || matches!(
                name.as_str(),
                "rpc.discover"
                    | "world.query"
                    | "world.get_components"
                    | "world.list_components"
                    | "world.get_resources"
                    | "world.list_resources"
                    | "registry.schema"
            )
    }) {
        methods.insert(name.clone(), *old.get(&name).unwrap());
    }
    app.insert_resource(methods);
}

// Configure the primary window before Winit creates it. Disabling the
// focus-loss pause alone still lets a fullscreen game take the desktop.
pub(crate) fn windowed(window: &mut Window, visible: bool) {
    window.mode = bevy::window::WindowMode::Windowed;
    // Keep capture sizes independent of Windows desktop scaling.
    window.resolution.set_scale_factor_override(Some(1.));
    window.focused = false;
    window.visible = visible;
    window.decorations = visible;
}

fn configure_window(world: &mut World, visible: bool) {
    let mut window = world
        .query_filtered::<&mut Window, With<bevy::window::PrimaryWindow>>()
        .single_mut(world)
        .expect("validator primary window");
    windowed(&mut window, visible);
}

// Keep the 60 Hz fixed tick, the authored action timers and the current
// overstep intact. Only the ratio between virtual and real time changes.
fn set_speed(world: &mut World, requested: Option<u32>) {
    let mut c = world.resource_mut::<Controller>();
    let speed = requested.unwrap_or(c.launch_speed);
    c.substeps = c.base_substeps * speed;
    let count = c.substeps;
    world
        .resource_mut::<Time<Virtual>>()
        .set_relative_speed_f64(f64::from(speed));
    world.resource_mut::<avian3d::prelude::SubstepCount>().0 = count;
}

fn input_time_limit(
    controller: Res<Controller>,
    state: Res<State<GameState>>,
    next: Res<NextState<GameState>>,
    fixed: Res<Time<Fixed>>,
    mut time: ResMut<Time<Virtual>>,
    mut previous: Local<Option<Duration>>,
) {
    // Bevy clamps after scaling. Only widen the frame when a single input
    // covers every extra tick, even if the previous frame left an overstep.
    let speed = time.relative_speed_f64() as u32;
    let input = match &controller.active {
        Some((request, remaining)) => Some((&request.action, Some(*remaining))),
        None => controller.queue.front().map(|r| (&r.action, None)),
    };
    if (20..=MAX_SPEED).contains(&speed)
        && **state == GameState::Playing
        && matches!(*next, NextState::Unchanged)
        && controller.owns_input()
        && !controller.paused
        && !controller.stepping()
        && !controller.aborted
        && controller.failure.is_none()
        && let Some((
            Command::Input {
                ticks,
                arrival_radius: None,
                ..
            },
            remaining,
        )) = input
        && remaining.unwrap_or(*ticks) >= speed
    {
        previous.get_or_insert(time.max_delta());
        time.set_max_delta(fixed.timestep() * speed);
    } else if let Some(limit) = previous.take() {
        time.set_max_delta(limit);
    }
}

fn install_controller(app: &mut App, mut controller: Controller) {
    controller.inspect_frame = std::env::var_os("ORIGINS_VALIDATOR_INSPECT_FRAME").is_some();
    let background = std::env::var_os("ORIGINS_VALIDATOR_BACKGROUND").is_some();
    let windowed = background || std::env::var_os("ORIGINS_VALIDATOR_WINDOWED").is_some();
    if windowed {
        configure_window(app.world_mut(), !background);
        app.insert_resource(crate::audio::SilentOutput);
    }
    if std::env::var_os("ORIGINS_VALIDATOR_WEAPONS").is_some() {
        state::install_weapon_trace(app);
    }
    if std::env::var_os("ORIGINS_VALIDATOR_DEVICES").is_some() {
        devices::install(app);
    }
    app.insert_resource(controller)
        .add_systems(
            First,
            (control, input_time_limit)
                .chain()
                .before(bevy::time::TimeSystems),
        )
        .add_systems(First, step_time.after(bevy::time::TimeSystems))
        .add_systems(
            PreUpdate,
            focus
                .run_if(move || !windowed)
                .after(bevy::input::InputSystems)
                .before(crate::input::collect),
        )
        .add_systems(
            FixedPreUpdate,
            (tick_input, crate::player::look.run_if(scripted_look))
                .chain()
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            actions::protect_player
                .before(crate::damage::resolve)
                .in_set(crate::gameplay::GameStep::Damage),
        )
        .add_systems(
            FixedPostUpdate,
            state::observe.run_if(in_state(GameState::Playing)),
        )
        .add_systems(Last, finish_frame)
        .add_systems(
            Last,
            capture::next_frame
                .after(finish_frame)
                .after(bevy::diagnostic::update_frame_count)
                .run_if(resource_exists::<capture::Burst>),
        )
        .add_systems(Update, state::overlay);
}
pub(crate) fn owns_input(world: &World) -> bool {
    world
        .get_resource::<Controller>()
        .is_some_and(Controller::owns_input)
}
pub(crate) fn physical_look(controller: Option<Res<Controller>>) -> bool {
    !controller.as_ref().is_some_and(|c| c.owns_input())
}
fn scripted_look(controller: Res<Controller>) -> bool {
    controller.owns_input() && (!controller.paused || controller.stepping())
}

pub(crate) fn initialize(world: &mut World, session: &mut Session) {
    world.remove_resource::<cinematic::Playback>();
    let id = world.resource::<SessionId>().0;
    let Some(mut c) = world.get_resource_mut::<Controller>() else {
        return;
    };
    let previous = c.session;
    let start = c.start;
    c.clear_pending(start, Phase::Cancelled, Some("Session changed"));
    c.session = Some(id);
    c.tick = 0;
    c.simulation_seconds = 0.;
    c.evidence = default();
    c.paused = false;
    c.aborted = false;
    c.failure = None;
    c.god = false;
    c.heartbeat = Instant::now();
    session.seed = c.seed;
    if let Some(key) = start
        && let Some(receipt) = c.receipts.get_mut(&key)
    {
        receipt.resulting_session = Some(id);
    }
    info!("Validator session {previous:?} -> {id}, seed {}", c.seed);
    range::initialize(world);
}

fn error(message: impl Into<String>) -> BrpError {
    BrpError {
        code: -32602,
        message: message.into(),
        data: None,
    }
}
fn remote_state(_: In<Option<Value>>, world: &mut World) -> BrpResult {
    Ok(state::snapshot(world))
}
fn remote_receipt(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let params = params.ok_or_else(|| error("Missing command identity"))?;
    let session = params["session"]
        .as_u64()
        .ok_or_else(|| error("Missing session"))?;
    let id = params["id"].as_u64().ok_or_else(|| error("Missing id"))?;
    let controller = world.resource::<Controller>();
    let lookup = |n| {
        controller
            .receipts
            .get(&(session, n))
            .ok_or_else(|| error("Unknown command"))
    };
    if let Some(count) = params.get("count") {
        if params["process_id"].as_u64() != Some(u64::from(std::process::id())) {
            return Err(error("Stale receipt process"));
        }
        let count = count
            .as_u64()
            .filter(|n| (1..=64).contains(n))
            .ok_or_else(|| error("Expected 1 to 64 receipts"))?;
        let last = id
            .checked_add(count - 1)
            .ok_or_else(|| error("Invalid receipt range"))?;
        let rows = (id..=last).map(lookup).collect::<Result<Vec<_>, _>>()?;
        return Ok(json!(rows));
    }
    Ok(json!(lookup(id)?))
}

fn remote_heartbeat(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    if params
        .as_ref()
        .and_then(|p| p.get("process_id"))
        .and_then(Value::as_u64)
        != Some(u64::from(std::process::id()))
    {
        return Err(error("Stale heartbeat process"));
    }
    let session = params
        .as_ref()
        .and_then(|p| p.get("session"))
        .and_then(Value::as_u64)
        .ok_or_else(|| error("Missing session"))?;
    let current = world.resource::<SessionId>().0;
    if current != session {
        return Err(error("Stale heartbeat session"));
    }
    world.resource_mut::<Controller>().heartbeat = Instant::now();
    Ok(json!({"session":current}))
}
fn decode_request(mut params: Value) -> Result<Request, BrpError> {
    // A new process can reuse the BRP port and start at the same session number.
    if let Some(pid) = params.as_object_mut().and_then(|p| p.remove("process_id"))
        && pid.as_u64() != Some(u64::from(std::process::id()))
    {
        return Err(error("Command belongs to a different game process"));
    }
    serde_json::from_value(params).map_err(|e| error(e.to_string()))
}

fn remote_command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let request = decode_request(params.ok_or_else(|| error("Missing command"))?)?;
    validate_request(world, &request).map_err(error)?;
    Ok(world.resource_mut::<Controller>().accept(request))
}

impl Controller {
    /// The runner can retry after losing a response. Return the original
    /// receipt without scheduling the same action twice.
    fn accept(&mut self, request: Request) -> Value {
        let key = (request.session, request.id);
        let receipt = self.receipts.entry(key).or_insert_with(|| {
            if matches!(request.action, Command::Start) {
                self.start = Some(key);
            }
            let queue = if matches!(request.action, Command::Input { .. }) {
                &mut self.queue
            } else {
                &mut self.controls
            };
            queue.push_back(request.clone());
            Receipt {
                request,
                phase: Phase::Accepted,
                accepted_tick: self.tick,
                executed_tick: None,
                resulting_session: None,
                error: None,
                after: Value::Null,
            }
        });
        serde_json::to_value(receipt).unwrap()
    }
}

fn remote_input_batch(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let Some(Value::Array(inputs)) = params else {
        return Err(error("Expected an array of inputs"));
    };
    if !(1..=64).contains(&inputs.len()) {
        return Err(error("Input batch must contain 1..64 commands"));
    }
    let mut requests = Vec::with_capacity(inputs.len());
    let mut ids = BTreeSet::new();
    for input in inputs {
        let request = decode_request(input)?;
        if !matches!(request.action, Command::Input { .. }) || !ids.insert(request.id) {
            return Err(error(
                "Input batches require distinct IDs and ordinary input commands",
            ));
        }
        validate_request(world, &request).map_err(error)?;
        requests.push(request);
    }
    // Commit only after all inputs pass, with no second validation pass.
    let mut controller = world.resource_mut::<Controller>();
    Ok(Value::Array(
        requests.into_iter().map(|r| controller.accept(r)).collect(),
    ))
}

fn validate_request(world: &World, request: &Request) -> Result<(), String> {
    let key = (request.session, request.id);
    if request.id == 0 {
        return Err("Command ID zero is reserved for local controls".into());
    }
    let c = world.resource::<Controller>();
    if let Some(receipt) = c.receipts.get(&key) {
        if receipt.request != *request {
            return Err("Command ID reused with different arguments".into());
        }
        return Ok(());
    }
    if world.resource::<SessionId>().0 != request.session {
        return Err("Stale command session".into());
    }
    request.action.validate()?;
    // Finish releases input before Last would acknowledge a start or step.
    // Queueing more gameplay after it would also strand those receipts.
    if c.controls
        .iter()
        .any(|r| matches!(r.action, Command::Finish))
        && !matches!(request.action, Command::Quit | Command::Abort)
    {
        return Err("A checkpoint is finishing".into());
    }
    if !c.owns_input()
        && matches!(
            request.action,
            Command::Input { .. }
                | Command::Step
                | Command::Finish
                | Command::Speed { .. }
                | Command::StartAt { .. }
                | Command::Loadout { .. }
                | Command::Range { .. }
                | Command::AudioProbe { .. }
                | Command::Assist { .. }
                | Command::Teleport { .. }
                | Command::SpawnChoice { .. }
                | Command::RobotChoice { .. }
                | Command::WeatherChoice { .. }
                | Command::PowerupChoice { .. }
        )
    {
        return Err("Start a validator session before submitting gameplay actions".into());
    }
    // Start and step have one completion slot each. Bevy can capture a
    // window only once per frame and silently drops duplicate requests.
    let busy = match request.action {
        Command::Start => c.start.is_some(),
        Command::Finish => c.start.is_some() || c.stepping() || !c.controls.is_empty(),
        Command::Step => {
            c.stepping() || c.controls.iter().any(|r| matches!(r.action, Command::Step))
        }
        Command::Capture { .. } => c.receipts.values().rev().any(|r| {
            r.phase == Phase::Accepted && matches!(r.request.action, Command::Capture { .. })
        }),
        _ => false,
    };
    if busy {
        return Err("Another command is already in progress".into());
    }
    if (c.failure.is_some() || c.aborted)
        && !matches!(
            request.action,
            Command::Resume | Command::Abort | Command::Quit | Command::Capture { .. }
        )
    {
        return Err("Run has failed or was aborted".into());
    }
    Ok(())
}

fn control(world: &mut World) {
    if !owns_input(world) && world.resource::<Controller>().controls.is_empty() {
        return;
    }
    let state = *world.resource::<State<GameState>>().get();
    if world
        .resource_mut::<Controller>()
        .runner_expired(state, Instant::now())
    {
        fail(world, "Runner heartbeat expired".into());
    }
    while let Some(request) = world.resource_mut::<Controller>().controls.pop_front() {
        if request.session != world.resource::<SessionId>().0 {
            reject(world, &request, "Session changed before execution".into());
            continue;
        }
        if !request.label.is_empty() {
            world.resource_mut::<Controller>().label = request.label.clone();
        }
        let result = actions::execute(world, &request);
        match result {
            Ok(true) => executed(world, (request.session, request.id)),
            Ok(false) => {}
            Err(reason) => {
                reject(world, &request, reason.clone());
                if owns_input(world)
                    && !matches!(
                        request.action,
                        Command::Loadout { .. }
                            | Command::Range { .. }
                            | Command::AudioProbe { .. }
                            | Command::Teleport { .. }
                            | Command::SpawnChoice { .. }
                            | Command::RobotChoice { .. }
                            | Command::WeatherChoice { .. }
                            | Command::PowerupChoice { .. }
                    )
                {
                    fail(world, reason);
                }
            }
        }
    }
}

fn step_time(world: &mut World) {
    if !world.resource::<Controller>().stepping() {
        return;
    }
    let duration = world.resource::<Time<Fixed>>().timestep();
    world.resource_mut::<Time<Virtual>>().advance_by(duration);
    *world.resource_mut::<Time>() = world.resource::<Time<Virtual>>().as_generic();
}

fn focus(world: &mut World) {
    if !owns_input(world)
        || world.resource::<Controller>().paused
        || *world.resource::<State<GameState>>().get() != GameState::Playing
    {
        return;
    }
    let focused = world
        .query_filtered::<&Window, With<bevy::window::PrimaryWindow>>()
        .single(world)
        .is_ok_and(|w| w.focused);
    if !focused {
        pause(world);
        world.resource_mut::<Controller>().label = "Focus lost: paused".into();
    }
}

fn tick_input(world: &mut World) {
    let mut arrival_expired = false;
    world.resource_scope(|world, mut c: Mut<Controller>| {
        if !c.owns_input() || c.paused && !c.stepping() {
            return;
        }
        c.tick += 1;
        c.simulation_seconds += 1. / 60.;
        if c.active.as_ref().is_some_and(|(_, n)| *n == 0) {
            let (request, _) = c.active.take().unwrap();
            c.completed.push((request.session, request.id));
        }
        if c.active.is_none() {
            c.active = c.queue.pop_front().map(|request| {
                let Command::Input { ticks, .. } = request.action else {
                    unreachable!()
                };
                (request, ticks)
            });
            if let Some((request, _)) = &c.active
                && !request.label.is_empty()
            {
                c.label = request.label.clone();
            }
        }
        let Some((request, remaining)) = &mut c.active else {
            crate::input::scripted_tick(world, &[], Vec2::ZERO);
            return;
        };
        let Command::Input {
            held,
            look,
            aim,
            aim_entity,
            aim_offset,
            arrival_point,
            arrival_entity,
            arrival_radius,
            ..
        } = &request.action
        else {
            unreachable!()
        };
        let target = aim.map(Vec3::from_array).or_else(|| {
            aim_entity.and_then(Entity::try_from_bits).and_then(|e| {
                let local = aim_offset
                    .map(Vec3::from_array)
                    .or_else(|| {
                        world
                            .get::<crate::hit_regions::Hitboxes>(e)
                            .and_then(state::aim_point)
                    })
                    .unwrap_or(Vec3::ZERO);
                if world.get::<ChildOf>(e).is_some() {
                    world
                        .run_system_cached_with(target_point, (e, local))
                        .ok()
                        .flatten()
                } else {
                    world.get::<Transform>(e).map(|t| t.transform_point(local))
                }
            })
        });
        if arrival_radius
            .zip(arrival_point.map(Vec3::from_array).or(target))
            .is_some_and(|(radius, target)| {
                let position = if let Some(entity) = arrival_entity {
                    Entity::try_from_bits(*entity)
                        .and_then(|entity| world.get::<Transform>(entity))
                        .map(|pose| pose.translation)
                } else {
                    world
                        .query::<(&Transform, &crate::player::Player)>()
                        .single(world)
                        .ok()
                        .map(|(pose, player)| {
                            let mut position = pose.translation;
                            if held.as_slice() == [crate::input::Action::Forward]
                                && player.grounded
                                && let Some(game) =
                                    world.get_resource::<crate::assets::GameDefinition>()
                            {
                                let dt = world.resource::<Time<Fixed>>().timestep().as_secs_f32();
                                let mut velocity = player.velocity.with_y(0.);
                                for _ in 0..120 {
                                    velocity = game.tuning.physics.velocity(
                                        velocity,
                                        Vec3::ZERO,
                                        Some(Vec3::Y),
                                        player.prone,
                                        player.crouched,
                                        false,
                                        false,
                                        dt,
                                    );
                                    position += velocity * dt;
                                    if velocity.xz().length_squared() < 0.0254_f32.powi(2) {
                                        break;
                                    }
                                }
                            }
                            position
                        })
                };
                position.is_some_and(|position| position.xz().distance(target.xz()) <= radius)
            })
        {
            crate::input::scripted_tick(world, &[], Vec2::ZERO);
            *remaining = 0;
            return;
        }
        if arrival_radius.is_some() && *remaining == 1 {
            arrival_expired = true;
            return;
        }
        let look = target.map_or_else(
            || Vec2::from_array(*look),
            |target| actions::look_delta(world, target),
        );
        crate::input::scripted_tick(world, held, look);
        *remaining -= 1;
    });
    if arrival_expired {
        fail(world, "Input arrival waypoint deadline expired".into());
    }
}

fn target_point(
    In((entity, point)): In<(Entity, Vec3)>,
    transforms: bevy::transform::helper::TransformHelper,
) -> Option<Vec3> {
    transforms
        .compute_global_transform(entity)
        .ok()
        .map(|pose| pose.transform_point(point))
}

pub(super) fn cancel_opportunities(world: &mut World) {
    if let Some(mut navigation) = world.get_resource_mut::<crate::navigation::Navigation>() {
        navigation.selected_spawn = None;
    }
    if let Some(mut weather) = world.get_resource_mut::<crate::environment::weather::Weather>() {
        weather.selection = None;
    }
    if let Some(mut drops) = world.get_resource_mut::<crate::powerups::Drops>() {
        drops.selection = None;
    }
    if let Some(mut robots) = world.get_resource_mut::<crate::robots::Robots>() {
        robots.cancel_selection();
    }
}

fn finish_frame(world: &mut World) {
    if !owns_input(world) {
        return;
    }
    let playing = *world.resource::<State<GameState>>().get() == GameState::Playing;
    let mut controller = world.resource_mut::<Controller>();
    let c = &mut *controller;
    // Acknowledge inputs after PostUpdate physics, including inputs that
    // finished on earlier fixed ticks in this frame.
    if playing
        && (!c.paused || c.stepping())
        && let Some((request, _)) = c.active.take_if(|(_, remaining)| *remaining == 0)
    {
        c.completed.push((request.session, request.id));
    }
    if playing
        && let Some(key) = c.start
        && c.receipts[&key].resulting_session.is_some()
    {
        c.start = None;
        c.completed.push(key);
    }
    for key in c.completed.drain(..) {
        if let Some(receipt) = c.receipts.get_mut(&key) {
            receipt.execute(c.tick);
        }
    }
    if let Some(key) = c.step.take() {
        pause(world);
        executed(world, key);
    }
}

fn executed(world: &mut World, key: CommandKey) {
    let mut c = world.resource_mut::<Controller>();
    let tick = c.tick;
    if let Some(receipt) = c.receipts.get_mut(&key) {
        receipt.execute(tick);
    }
}
fn reject(world: &mut World, request: &Request, reason: String) {
    let key = (request.session, request.id);
    let mut c = world.resource_mut::<Controller>();
    if c.start == Some(key) {
        c.start = None;
    }
    if let Some(receipt) = c.receipts.get_mut(&key) {
        receipt.phase = Phase::Rejected;
        receipt.error = Some(reason);
    }
}
fn pause(world: &mut World) {
    if world.resource::<Controller>().paused {
        return;
    }
    let saved = crate::input::suspend_script(world);
    if let Some(mut movie) = world.get_resource_mut::<cinematic::Playback>() {
        movie.pause(true);
    }
    {
        let mut c = world.resource_mut::<Controller>();
        c.paused = true;
        c.evidence.pauses += 1;
        c.suspended = Some(saved);
    }
    world.resource_mut::<Time<Virtual>>().pause();
    // Pausing after TimeSystems leaves this frame's delta active.
    world
        .resource_mut::<Time<Virtual>>()
        .advance_by(Duration::ZERO);
    *world.resource_mut::<Time>() = world.resource::<Time<Virtual>>().as_generic();
    let overstep = world.resource::<Time<Fixed>>().overstep();
    world
        .resource_mut::<Time<Fixed>>()
        .discard_overstep(overstep);
    if matches!(
        world.resource::<State<GameState>>().get(),
        GameState::Playing
    ) {
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
    }
}
pub(crate) fn fail(world: &mut World, reason: String) {
    if world.resource::<Controller>().failure.is_some() {
        return;
    }
    pause(world);
    set_speed(world, None);
    cancel_opportunities(world);
    {
        let mut c = world.resource_mut::<Controller>();
        c.failure = Some(reason.clone());
        c.label = format!("FAILED: {reason}");
        c.clear_pending(None, Phase::Failed, Some(&reason));
    }
    let snapshot = state::snapshot(world);
    range::close(world);
    let path = world
        .resource::<Controller>()
        .report
        .join("game-failure.json");
    if let Err(error) = std::fs::write(&path, serde_json::to_vec_pretty(&snapshot).unwrap()) {
        error!("Write validator failure {}: {error}", path.display());
    }
    warn!("Validator paused: {reason}");
}
