//! Drive the real game at 60 simulation ticks/s. See tools/hybrid_bench.py.
#![forbid(unsafe_code)]

use bevy::{
    anti_alias::dlss::{Dlss, DlssPerfQualityMode, DlssRayReconstructionFeature},
    camera::MainPassResolutionOverride,
    diagnostic::FrameCount,
    input::InputSystems,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        view::screenshot::{Screenshot, save_to_disk},
    },
    window::{PresentMode, WindowMode, WindowResolution},
};
use origins::{
    GameState,
    assets::GameDefinition,
    environment::weather::{Weather, WeatherKind},
    gameplay::{GameStep, Session},
    input::GameInput,
    player::Player,
    rendering::GameCamera,
    robots::Robots,
    rounds::Population,
};
use std::{
    path::PathBuf,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Resource)]
struct Run {
    output: PathBuf,
    tick: u32,
    stress: bool,
    next_event: usize,
}

fn main() -> AppExit {
    let output =
        PathBuf::from(std::env::var_os("ORIGINS_BENCH_DIR").expect("Run tools/hybrid_bench.py"));
    let mut app = origins::app(std::env::args_os().skip(1));
    // Sample after the render graph submits its work. Keep I/O out of the
    // measured interval, including when the render world runs on another thread.
    let (send, frames) = std::sync::mpsc::channel();
    let clock = Instant::now();
    let submitted = move |frame: Res<FrameCount>, views: Query<&MainPassResolutionOverride>| {
        if let Ok(size) = views.single() {
            send.send((
                frame.0,
                clock.elapsed().as_nanos() as u64,
                size.0.x,
                size.0.y,
            ))
            .unwrap();
        }
    };
    app.sub_app_mut(RenderApp)
        .add_systems(Render, submitted.in_set(RenderSystems::Cleanup));
    let world = app.world_mut();
    let mut window = world.query::<&mut Window>().single_mut(world).unwrap();
    window.mode = WindowMode::Windowed;
    window.resolution = WindowResolution::new(2560, 1440).with_scale_factor_override(1.);
    window.present_mode = PresentMode::AutoNoVsync;
    let result = app
        .insert_resource(Run {
            output: output.clone(),
            tick: 0,
            stress: std::env::var_os("ORIGINS_BENCH_STRESS").is_some(),
            next_event: 0,
        })
        .add_systems(PostStartup, quality)
        .add_systems(
            PreUpdate,
            skip_intro
                .after(InputSystems)
                .run_if(in_state(GameState::StartingSession)),
        )
        .add_systems(OnEnter(GameState::Playing), initialize)
        .add_systems(
            FixedUpdate,
            drive
                .before(GameStep::Movement)
                .run_if(in_state(GameState::Playing)),
        )
        .add_systems(Last, record.run_if(in_state(GameState::Playing)))
        .add_systems(OnEnter(GameState::Paused), interrupted)
        .add_systems(OnEnter(GameState::GameOver), interrupted)
        .run();
    let frames: Vec<_> = frames.try_iter().collect();
    std::fs::write(
        output.join("submitted.json"),
        serde_json::to_vec(&frames).unwrap(),
    )
    .unwrap();
    result
}

fn quality(
    cameras: Query<(Option<&Dlss>, Option<&Dlss<DlssRayReconstructionFeature>>), With<GameCamera>>,
) {
    let (mode, quality) = match cameras.single().unwrap() {
        (Some(sr), None) => ("Super Resolution", sr.perf_quality_mode),
        (None, Some(rr)) => ("Ray Reconstruction", rr.perf_quality_mode),
        _ => panic!("Expected exactly one DLSS feature"),
    };
    assert!(matches!(quality, DlssPerfQualityMode::Quality));
    eprintln!("DLSS {mode} Quality configured");
}

fn skip_intro(mut keys: ResMut<ButtonInput<KeyCode>>, time: Res<Time<Real>>, mut next: Local<f64>) {
    keys.reset(KeyCode::Space);
    // mpv closes its command pipe before the child process exits. Never
    // submit a second skip during that shutdown at high rendering rates.
    if time.elapsed_secs_f64() >= *next {
        keys.press(KeyCode::Space);
        *next = time.elapsed_secs_f64() + 2.;
    }
}

fn initialize(
    run: Res<Run>,
    mut session: ResMut<Session>,
    mut weather: ResMut<Weather>,
    window: Single<&Window>,
) {
    assert_eq!(window.physical_size(), UVec2::new(2560, 1440));
    session.seed = 2818;
    if run.stress {
        // Set up the end of round 19. The normal round and weather systems
        // handle intermission, full spawn budget, AI, and precipitation.
        session.round = 19;
        session.pending = 0;
        weather.overrides.insert(19, WeatherKind::Rain);
    }
    eprintln!("Gameplay started at {:?}", window.physical_size());
}

fn drive(
    mut run: ResMut<Run>,
    mut input: ResMut<GameInput>,
    game: Res<GameDefinition>,
    mut player: Single<&mut Player>,
) {
    run.tick += 1;
    let tick = run.tick;
    let angle = (tick.saturating_sub(300) as f32 / 900.).clamp(0., 1.) * std::f32::consts::TAU;
    player.yaw = game.yaw + angle;
    player.pitch = 0.14 * angle.sin();
    input.fire = (360..900).contains(&tick) && tick % 30 == 0;
    input.fire_held = input.fire;
    input.reload = tick == 690;
    input.grenade_held = (950..980).contains(&tick);
}

fn interrupted(mut exit: MessageWriter<AppExit>) {
    eprintln!("Benchmark interrupted");
    exit.write(AppExit::error());
}

fn record(
    frame: Res<FrameCount>,
    mut run: ResMut<Run>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
    session: Res<Session>,
    population: Res<Population>,
    weather: Res<Weather>,
    robots: Res<Robots>,
    window: Single<&Window>,
    player: Single<(&Transform, &Player)>,
) {
    let end = if run.stress { 2100 } else { 1200 };
    let events = [
        (120, "spawn"),
        (300, "start"),
        (end, "stop"),
        (end + 20, "final"),
        (end + 120, "exit"),
    ];
    let Some(&(at, event)) = events.get(run.next_event) else {
        return;
    };
    if run.tick < at {
        return;
    }
    run.next_event += 1;
    assert_eq!(window.physical_size(), UVec2::new(2560, 1440));
    let details = serde_json::json!({
        "frame":frame.0,
        "unix_ns":SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as u64,
        "tick":run.tick,"event":event,"round":session.round,"actors":population.total(),
        "shots":session.shots,"weather":weather.presented,"bursts":weather.precipitation_bursts,
        "robot_stomps":robots.stomps,"robot_passes":robots.passes.iter().flatten().count(),
        "position":player.0.translation.to_array(),"yaw":player.1.yaw,"pitch":player.1.pitch,
    });
    eprintln!("{details}");
    std::fs::write(
        run.output.join(format!("{event}.json")),
        details.to_string(),
    )
    .unwrap();
    match event {
        "spawn" | "final" => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(run.output.join(format!("{event}.png"))));
        }
        "exit" => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
