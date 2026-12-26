use crate::{
    GameState,
    assets::LaunchOptions,
    audio::{AudioSettings, Channel},
};
use bevy::prelude::*;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    fs::{File, OpenOptions},
    io::Write,
    process::{Child, Command, Stdio},
};

#[cfg(all(windows, feature = "renzora"))]
mod embedded;

#[derive(Resource, Default)]
pub(crate) struct LoadingPlayback {
    pub done: bool,
    pub skippable: bool,
    pub first_frame: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    video: Option<Video>,
}
#[derive(Resource, serde::Deserialize)]
pub(crate) struct Cinematics {
    intro: Option<Sequence>,
    ending: Option<Sequence>,
}
#[derive(serde::Deserialize)]
struct Sequence {
    video: String,
    stems: Vec<Stem>,
}
#[derive(serde::Deserialize)]
struct Stem {
    path: String,
    volume: f32,
    channel: Channel,
}
impl Cinematics {
    pub(crate) fn load(root: &std::path::Path) -> Self {
        let path = root.join("cinematics.json");
        serde_json::from_slice(
            &std::fs::read(&path)
                .unwrap_or_else(|error| panic!("Read {}: {error}", path.display())),
        )
        .unwrap_or_else(|error| panic!("Decode {}: {error}", path.display()))
    }
}
struct Video {
    player: Child,
    pipe: String,
    connection: Option<File>,
    skip_enabled: bool,
    #[cfg(feature = "dev-tools")]
    exit_seen: Option<std::time::Instant>,
}
impl Drop for Video {
    fn drop(&mut self) {
        let _ = self.player.kill();
        let _ = self.player.wait();
    }
}
pub struct CinematicPlugin;

/// Scene previews skip the intro on every restart. Playing resets the
/// playback state so the ending movie can still start normally.
#[cfg(feature = "renzora")]
pub(crate) fn skip_scene_intro(app: &mut App) {
    fn skip(mut playback: ResMut<LoadingPlayback>) {
        playback.done = true;
    }
    app.add_systems(OnEnter(GameState::Loading), skip)
        .add_systems(OnEnter(GameState::StartingSession), skip);
}

impl Plugin for CinematicPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(all(windows, feature = "renzora"))]
        if std::env::args_os().any(|arg| arg == "--embed-parent") {
            // The current-scene path skips mpv but may still take a while
            // to stream the map and warm the native renderer.
            app.add_systems(Startup, embedded::show).add_systems(
                PostUpdate,
                embedded::update
                    .before(bevy::camera::CameraUpdateSystems)
                    .run_if(any_with_component::<embedded::LoadingSurface>),
            );
        }
        app.init_resource::<LoadingPlayback>()
            .add_systems(
                Update,
                (start, advance)
                    .chain()
                    .run_if(|state: Res<State<GameState>>| {
                        matches!(
                            **state,
                            GameState::Loading | GameState::StartingSession | GameState::Ending
                        )
                    }),
            )
            .add_systems(OnEnter(GameState::Playing), close)
            .add_systems(OnEnter(GameState::MainMenu), close)
            .add_systems(OnExit(GameState::Ending), close);
    }
}
fn start(
    mut commands: Commands,
    state: Res<State<GameState>>,
    options: Res<LaunchOptions>,
    sequences: Res<Cinematics>,
    audio: Res<AudioSettings>,
    mut playback: ResMut<LoadingPlayback>,
    mut cameras: Query<&mut Camera, With<crate::rendering::GameCamera>>,
    windows: Query<&bevy::window::RawHandleWrapper, With<bevy::window::PrimaryWindow>>,
    #[cfg(feature = "dev-tools")] controller: Option<Res<crate::validation::Controller>>,
) {
    if playback.video.is_some() || playback.done {
        return;
    }
    #[cfg(feature = "dev-tools")]
    if **state != GameState::Ending && controller.is_some() {
        playback.done = true;
        return;
    }
    // mpv needs the parent window from Winit.
    let Ok(window) = windows.single() else {
        return;
    };
    let parent = match window.get_window_handle() {
        raw_window_handle::RawWindowHandle::Win32(handle) => handle.hwnd.get() as u32 as u64,
        raw_window_handle::RawWindowHandle::Xlib(handle) => handle.window as u64,
        raw_window_handle::RawWindowHandle::Xcb(handle) => handle.window.get() as u64,
        _ => panic!("cinematic embedding requires a Win32 or X11 game window"),
    };
    let ending = **state == GameState::Ending;
    let sequence = if ending {
        &sequences.ending
    } else {
        &sequences.intro
    };
    let Some(sequence) = sequence else {
        playback.done = true;
        return;
    };
    #[cfg(feature = "dev-tools")]
    let observed = ending && controller.as_ref().is_some_and(|c| c.owns_input());
    #[cfg(not(feature = "dev-tools"))]
    let observed = false;
    #[cfg(feature = "dev-tools")]
    if observed {
        commands.insert_resource(crate::validation::cinematic::Playback::new(
            options.asset_root.join(&sequence.video),
            controller.as_ref().unwrap(),
        ));
    }
    playback.skippable = ending && !observed;
    playback.video = Some(sequence.play(&options.asset_root, &audio, parent, observed));
    for mut camera in &mut cameras {
        camera.is_active = false;
    }
    commands.insert_resource(bevy::winit::WinitSettings::continuous());
}
impl Sequence {
    fn play(
        &self,
        root: &std::path::Path,
        audio: &AudioSettings,
        parent: u64,
        observed: bool,
    ) -> Video {
        let volumes: Vec<_> = self
            .stems
            .iter()
            .map(|stem| stem.volume * audio.channel_gain(stem.channel) * audio.master)
            .collect();
        let filter = match volumes.as_slice() {
            [front, center] => format!(
                "[aid1]volume={front}[stereo];[aid2]volume={center}[center];[stereo][center]join=inputs=2:channel_layout=3.0:map=0.0-FL|0.1-FR|1.0-FC[ao]"
            ),
            [front, center, lfe, surround] => format!(
                "[aid1]volume={front}[stereo];[aid2]volume={center}[center];[aid3]volume={lfe}[lfe];[aid4]volume={surround}[rear];\
                 [stereo][center][lfe][rear]join=inputs=4:channel_layout=5.1:map=0.0-FL|0.1-FR|1.0-FC|2.0-LFE|3.0-BL|3.1-BR[mix];\
                 [mix]pan=stereo|FL<FL+0.707107*FC+0.707107*LFE+0.707107*BL|FR<FR+0.707107*FC+0.707107*LFE+0.707107*BR[ao]"
            ),
            _ => panic!(
                "Unsupported cinematic stem count {} for {}",
                self.stems.len(),
                self.video
            ),
        };
        let pipe = format!(r"\\.\pipe\origins-cinematic-{}", std::process::id());
        let player = root
            .ancestors()
            .skip(1)
            .map(|p| p.join("tools/mpv/mpv.exe"))
            .find(|p| p.is_file())
            .expect("Cinematic playback needs tools/mpv/mpv.exe");
        let mut command = Command::new(player);
        command
            .args([
                "--no-config",
                "--no-terminal",
                "--osc=no",
                "--input-default-bindings=no",
                "--input-terminal=no",
                "--input-vo-keyboard=yes",
                "--audio-channels=stereo",
                "--cache=yes",
                "--cache-pause=yes",
                "--cache-pause-initial=yes",
                "--cache-pause-wait=1",
                "--video-sync=audio",
                "--hwdec=auto-safe",
                "--title=Origins",
            ])
            .arg(format!("--wid={parent}"))
            .arg(format!("--input-ipc-server={pipe}"))
            .args(
                self.stems
                    .iter()
                    .map(|stem| format!("--audio-file={}", root.join(&stem.path).display())),
            )
            .arg(format!("--lavfi-complex={filter}"))
            .arg(root.join(&self.video))
            .stdin(Stdio::null());
        if observed {
            // Synchronous PNG compression can stall mpv telemetry past the validator timeout.
            command.args([
                "--pause=yes",
                "--screenshot-png-compression=0",
                "--screenshot-png-filter=0",
            ]);
        }
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let player = command.spawn().expect("start mpv cinematic player");
        // Stop and Restart can terminate the game without running Video::drop.
        // Alpha8's job handle belongs to this game process, even in the editor.
        #[cfg(all(windows, feature = "renzora"))]
        renzora_platform_api::child_process::tie_to_editor(&player, "the Origins movie player");
        Video {
            player,
            pipe,
            connection: None,
            skip_enabled: false,
            #[cfg(feature = "dev-tools")]
            exit_seen: None,
        }
    }
}

fn send_command(pipe: &mut File, command: serde_json::Value) {
    // The IPC pipe can close before try_wait reports exit.
    if let Err(error) = writeln!(pipe, "{{\"command\":{command}}}") {
        let disconnected = error.kind() == std::io::ErrorKind::BrokenPipe
            || cfg!(windows) && matches!(error.raw_os_error(), Some(232 | 233));
        if !disconnected {
            panic!("cinematic command failed: {error}");
        }
    }
}

fn advance(
    state: Res<State<GameState>>,
    mut playback: ResMut<LoadingPlayback>,
    mut next: ResMut<NextState<GameState>>,
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    #[cfg(feature = "dev-tools")] mut observed: Option<
        ResMut<crate::validation::cinematic::Playback>,
    >,
    #[cfg(feature = "dev-tools")] mut controller: Option<ResMut<crate::validation::Controller>>,
    #[cfg(feature = "dev-tools")] mut commands: Commands,
) {
    let skippable = playback.skippable;
    let Some(video) = playback.video.as_mut() else {
        return;
    };
    #[cfg(feature = "dev-tools")]
    if **state == GameState::Ending
        && let Some(observed) = observed.as_mut()
    {
        match observed.poll(&video.pipe) {
            Ok(controls) => {
                if let Some(controller) = controller.as_mut() {
                    for control in controls {
                        match control.as_str() {
                            "validator-toggle-pause" => controller.request_pause_toggle(),
                            "validator-abort" => controller.request_abort(),
                            _ => {}
                        }
                    }
                }
            }
            Err(reason) => {
                if observed.failed(reason.clone()) {
                    commands.queue(move |world: &mut World| crate::validation::fail(world, reason));
                }
                return;
            }
        }
        if let Some(status) = video.player.try_wait().expect("cinematic player status") {
            let exited = video.exit_seen.get_or_insert_with(std::time::Instant::now);
            if observed.terminal.is_none()
                && status.success()
                && exited.elapsed().as_secs_f32() < 1.
            {
                return;
            }
            if let Err(reason) = observed.exited() {
                if observed.failed(reason.clone()) {
                    commands.queue(move |world: &mut World| crate::validation::fail(world, reason));
                }
                return;
            }
            playback.video = None;
            playback.done = true;
            next.set(GameState::GameOver);
        }
        return;
    }
    if video.connection.is_none() {
        if let Ok(mut pipe) = OpenOptions::new().read(true).write(true).open(&video.pipe) {
            send_command(
                &mut pipe,
                serde_json::json!(["show-text", "Loading world...", 600000]),
            );
            video.connection = Some(pipe);
        }
    }
    if let Some(status) = video.player.try_wait().expect("cinematic player status") {
        assert!(status.success(), "cinematic player failed: {status}");
        playback.video = None;
        playback.done = true;
        if **state == GameState::Ending {
            next.set(GameState::GameOver);
        }
        return;
    }
    if skippable != video.skip_enabled {
        if let Some(pipe) = video.connection.as_mut() {
            let binding = if skippable { "quit" } else { "ignore" };
            for key in ["ESC", "SPACE"] {
                send_command(pipe, serde_json::json!(["keybind", key, binding]));
            }
            let prompt = if skippable {
                "ESC / SPACE   Skip"
            } else {
                "Loading world..."
            };
            send_command(pipe, serde_json::json!(["show-text", prompt, 600000]));
            video.skip_enabled = skippable;
        }
    }
    if skippable
        && windows.single().is_ok_and(|window| window.focused)
        && (keys.just_pressed(KeyCode::Escape) || keys.just_pressed(KeyCode::Space))
        && let Some(pipe) = video.connection.as_mut()
    {
        send_command(pipe, serde_json::json!(["quit"]));
    }
}
fn close(
    mut commands: Commands,
    mut playback: ResMut<LoadingPlayback>,
    mut cameras: Query<&mut Camera, With<crate::rendering::GameCamera>>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    *playback = LoadingPlayback::default();
    for mut camera in &mut cameras {
        camera.is_active = true;
    }
    commands.queue(crate::rendering::reset_history);
    for mut window in &mut windows {
        window.focused = true;
    }
    commands.insert_resource(bevy::winit::WinitSettings::game());
}

#[cfg(feature = "renzora")]
#[test]
fn scene_play_skips_the_intro_on_restart_but_never_skips_the_ending() {
    use GameState::{Ending, Loading, Playing, StartingSession};

    for preview in [false, true] {
        let mut app = App::new();
        app.add_plugins(CinematicPlugin)
            .init_schedule(OnEnter(Loading))
            .init_schedule(OnEnter(StartingSession))
            .init_schedule(OnEnter(Ending));
        if preview {
            skip_scene_intro(&mut app);
        }
        let world = app.world_mut();
        world.run_schedule(OnEnter(Loading));
        assert_eq!(world.resource::<LoadingPlayback>().done, preview);
        for _ in 0..2 {
            world.run_schedule(OnEnter(StartingSession));
            assert_eq!(world.resource::<LoadingPlayback>().done, preview);
            world.run_schedule(OnEnter(Playing));
            assert!(!world.resource::<LoadingPlayback>().done);
        }
        world.run_schedule(OnEnter(Ending));
        assert!(!world.resource::<LoadingPlayback>().done);
    }
}
