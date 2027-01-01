use super::{
    AssetRoot, CampaignInstalled, Connection, Launch, LaunchError, MatchConfig, arsenal,
    level::Level,
    menu,
    network::{self, Client, Server},
    rules::Mode,
    zombies,
};
use crate::{
    assets::{LaunchOptions, argument, asset_directory, installed_assets},
    maps::MapId,
};
use bevy::{app::ScheduleRunnerPlugin, asset::io::AssetSourceBuilder, prelude::*};
use std::{
    env,
    ffi::OsString,
    io::{Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

const STEP: Duration = Duration::from_nanos(16_666_667);

#[derive(Resource)]
struct MenuSession;

pub(crate) fn load_failed(world: &mut World, reason: String) {
    if world.contains_resource::<MenuSession>() {
        world.write_message(Launch::Disconnected(reason));
    } else {
        world.write_message(AppExit::error());
    }
}

pub fn run(args: Vec<OsString>) -> Result<AppExit, String> {
    if legacy(&args) {
        return Ok(crate::solo_app(LaunchOptions::try_parse(args.into_iter())?)?.run());
    }
    let options = Options::parse(args)?;
    let from_menu = options.session;
    let root = options.root;
    let launch = if from_menu {
        read_session(std::io::stdin().lock())?
    } else {
        options.selection
    };
    let mut app = match prepare(&root, launch, options.headless) {
        Ok(app) => app,
        // Level loading can fail after Winit has created this process's
        // one event loop. Return to the menu in a fresh process, as on leave.
        Err(reason) if from_menu => {
            handoff(&root, &Launch::Disconnected(reason))?;
            return Ok(AppExit::Success);
        }
        Err(reason) => return Err(reason),
    };
    let (sender, receiver) = mpsc::channel();
    app.add_message::<Launch>();
    if from_menu {
        app.insert_resource(MenuSession);
    }
    #[cfg(feature = "dev-tools")]
    super::validation::install(&mut app);
    app.add_systems(
        Last,
        move |mut requests: MessageReader<Launch>,
              mut exit: MessageWriter<AppExit>,
              mut pending: Local<Option<(Launch, Instant)>>,
              mut music: Option<ResMut<menu::music::Music>>| {
            #[cfg(feature = "dev-tools")]
            if super::validation::intercept() {
                requests.clear();
                return;
            }
            if let Some(next) = requests.read().last()
                && pending.is_none()
            {
                *pending = Some((next.clone(), Instant::now()));
            }
            if let Some((_, since)) = pending.as_ref()
                && since.elapsed() < Duration::from_millis(400)
                && music.as_mut().is_some_and(|m| m.fade_for_exit())
            {
                return;
            }
            if let Some((next, _)) = pending.take() {
                let _ = sender.send(next);
                exit.write(AppExit::Success);
            }
        },
    );
    let exit = app.run();
    if let Ok(selection) = receiver.try_recv() {
        match selection {
            Launch::Quit => {}
            Launch::Campaign => {
                let Some(executable) = campaign() else {
                    return Err("The single-player game is not installed".into());
                };
                Command::new(executable)
                    .spawn()
                    .map_err(|err| err.to_string())?;
            }
            selection => handoff(&root, &selection)?,
        }
    }
    Ok(exit)
}

const MAX_SELECTION: usize = 64 * 1024;

fn read_session(input: impl Read) -> Result<Launch, String> {
    let mut bytes = Vec::new();
    input
        .take(MAX_SELECTION as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("Read menu selection: {err}"))?;
    if bytes.len() > MAX_SELECTION {
        return Err("Menu selection too large".into());
    }
    serde_json::from_slice(&bytes).map_err(|err| format!("Invalid menu selection: {err}"))
}

// A private pipe keeps join passwords out of process arguments. Serialize
// before spawning so a failed or oversized selection leaves no child waiting.
fn handoff(root: &Path, selection: &Launch) -> Result<(), String> {
    let bytes = serde_json::to_vec(selection).map_err(|err| format!("Prepare session: {err}"))?;
    if bytes.len() > MAX_SELECTION {
        return Err("Menu selection too large".into());
    }
    let mut child = Command::new(env::current_exe().map_err(|err| err.to_string())?)
        .args(["--session", "--asset-root"])
        .arg(root)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|err| format!("Start session: {err}"))?;
    child
        .stdin
        .take()
        .expect("piped session input")
        .write_all(&bytes)
        .map_err(|err| format!("Send session: {err}"))
}

// Only the original standalone flags select solo Zombies. New server
// options and misspelled flags must reach the command-line parser.
fn legacy(args: &[OsString]) -> bool {
    !args.is_empty()
        && args.chunks(2).all(|pair| {
            pair[0] == "--asset-root"
                || pair[0] == "--map"
                    && !pair
                        .get(1)
                        .is_some_and(|value| value.as_encoded_bytes().starts_with(b"mp_"))
        })
}

fn campaign() -> Option<PathBuf> {
    let path = env::var_os("ORIGINS_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            Some(
                PathBuf::from(env::var_os("ProgramFiles(x86)")?)
                    .join("Steam/steamapps/common/Call of Duty Black Ops II"),
            )
        })?
        .join("t6sp.exe");
    path.is_file().then_some(path)
}

struct Options {
    session: bool,
    root: PathBuf,
    headless: bool,
    selection: Launch,
}

impl Options {
    fn parse(args: Vec<OsString>) -> Result<Self, String> {
        let mut root = None;
        let mut config = MatchConfig::default();
        let mut host = false;
        let mut bind = None;
        let mut connect = None;
        let mut headless = false;
        let mut public = false;
        let mut survival = false;
        let mut menu = false;
        let mut multiplayer = false;
        let mut map = None;
        let mut bots = None;
        let mut capacity = None;
        let mut match_selected = false;
        let mut time_limit = None;
        let mut score_limit = None;
        let mut team_count = None;
        let mut hardcore = false;
        let mut args = args.into_iter().peekable();
        let session = args.next_if(|arg| arg == "--session").is_some();
        while let Some(arg) = args.next() {
            let flag = arg.to_str().ok_or("Invalid argument")?;
            let mut value = || {
                argument(flag, &mut args)?
                    .into_string()
                    .map_err(|_| format!("Invalid value for {flag}"))
            };
            match flag {
                "--asset-root" => {
                    root = Some(asset_directory(&mut args)?);
                    continue;
                }
                "--menu" if !session => {
                    menu = true;
                    continue;
                }
                "--dedicated" => {
                    host = true;
                    headless = true;
                    if args.next_if(|arg| arg == "mp").is_some() {
                        multiplayer = true;
                    } else if args.next_if(|arg| arg == "zombies").is_some() {
                        survival = true;
                    }
                }
                "--mp" => multiplayer = true,
                "--headless" => headless = true,
                "--host" => host = true,
                "--public" => public = true,
                "--map" => map = Some(value()?),
                "--mode" => {
                    multiplayer = true;
                    config.mode = Mode::parse(&value()?).ok_or("Unknown match mode")?;
                }
                "--bots" => bots = Some(value()?.parse::<u8>().map_err(|_| "Invalid bot count")?),
                "--name" => config.name = value()?,
                "--capacity" => {
                    capacity = Some(value()?.parse::<u8>().map_err(|_| "Invalid lobby size")?)
                }
                "--bind" => {
                    bind = Some(
                        value()?
                            .parse::<SocketAddr>()
                            .map_err(|_| "Invalid server address")?,
                    )
                }
                "--join" => connect = Some(value()?.parse().map_err(|_| "Invalid lobby address")?),
                "--score-limit" => {
                    score_limit = Some(value()?.parse().map_err(|_| "Invalid score limit")?)
                }
                "--time-limit" => {
                    time_limit = Some(value()?.parse().map_err(|_| "Invalid time limit")?)
                }
                "--teams" => team_count = Some(value()?.parse().map_err(|_| "Invalid team count")?),
                "--hardcore" => hardcore = true,
                _ => return Err(format!("Unknown game option {flag}")),
            }
            match_selected = true;
        }
        if (menu || session) && match_selected {
            return Err("Cannot combine --menu or --session with another launch mode".into());
        }
        if host && connect.is_some() {
            return Err("Cannot join a game while hosting".into());
        }
        if !host && (bind.is_some() || public || capacity.is_some()) {
            return Err("Use --host or --dedicated to configure a server".into());
        }
        let root = match root {
            Some(path) => path,
            None => installed_assets(Path::is_dir)?,
        };
        if !match_selected {
            return Ok(Self {
                root,
                headless,
                session,
                selection: Launch::Menu,
            });
        }
        config.asset_root = root.clone();
        if host || connect.is_some() {
            config.password = env::var("ORIGINS_MATCH_PASSWORD").unwrap_or_default();
        }
        let map_id = map.as_deref().and_then(MapId::parse);
        if multiplayer && (survival || map_id.is_some()) {
            return Err("Choose a multiplayer map for this match".into());
        }
        if survival && map.is_some() && map_id.is_none() {
            return Err("Choose a Zombies map for the survival server".into());
        }
        let zombies = survival || map_id.is_some();
        if zombies {
            config.map = map_id.unwrap_or_default().key().to_owned();
        } else if let Some(name) = map {
            config.map = name;
        }
        config.settings = config.mode.defaults();
        if let Some(limit) = score_limit {
            config.settings.score_limit = limit;
        }
        if let Some(limit) = time_limit {
            config.settings.time_limit = limit;
        }
        if let Some(teams) = team_count {
            config.settings.team_count = teams;
        }
        config.settings.hardcore = hardcore;
        config.bots = bots.unwrap_or(if host || connect.is_some() {
            0
        } else {
            config.bots
        });
        if zombies && config.bots > 0 {
            return Err("Survival sessions only accept human survivors".into());
        }
        if host {
            let capacity = capacity.unwrap_or(if zombies {
                network::MAX_ZOMBIES_PLAYERS
            } else {
                network::MAX_PLAYERS
            });
            if !headless && config.bots >= capacity {
                return Err("A hosted match needs one slot for the host".into());
            }
            config.connection = Connection::Host {
                bind,
                capacity,
                public,
            };
        } else if let Some(address) = connect {
            config.connection = Connection::Join(address);
        }
        Ok(Self {
            root,
            headless,
            session,
            selection: Launch::Multiplayer(config),
        })
    }
}

fn prepare(root: &Path, launch: Launch, headless: bool) -> Result<App, String> {
    let mut config = match launch {
        Launch::Menu => return Ok(menu_app(root, None)),
        Launch::Disconnected(reason) => return Ok(menu_app(root, Some(reason))),
        Launch::Zombies(map) => {
            let id = MapId::parse(&map).ok_or("Unknown Zombies map")?;
            let mut app = crate::solo_app(LaunchOptions::resolve(root.to_owned(), Some(id))?)?;
            app.insert_resource(AssetRoot(root.to_owned())).add_systems(
                OnEnter(crate::GameState::MainMenu),
                |mut next: MessageWriter<Launch>| {
                    next.write(Launch::Menu);
                },
            );
            return Ok(app);
        }
        Launch::Multiplayer(config) => config,
        Launch::Quit | Launch::Campaign => return Err("Invalid session type".into()),
    };
    config.asset_root = root.to_owned();
    let mut connection = None;
    let mut server = None;
    let mut survival = false;
    if let Connection::Join(address) = config.connection {
        let mut client = Client::connect(
            address,
            config.name.clone(),
            std::mem::take(&mut config.password),
        )
        .map_err(|err| err.to_string())?;
        // The server owns map selection. Only load assets after admission.
        let start = Instant::now();
        while client.lobby().is_none() {
            client.poll();
            if let Some(error) = client.error() {
                return Err(error.to_owned());
            }
            if start.elapsed() > Duration::from_secs(15) {
                return Err("The lobby did not respond".into());
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        let lobby = client.lobby().unwrap();
        survival = lobby.zombies;
        if !survival {
            config.mode = Mode::parse(&lobby.mode).ok_or("Unknown server game mode")?;
            config.settings = config.mode.defaults();
        }
        config.map.clone_from(&lobby.map);
        config.bots = 0;
        connection = Some(client);
    } else if let Some((address, lobby)) = config.host_lobby(headless) {
        survival = lobby.zombies;
        let listener = Server::bind(address, lobby, std::mem::take(&mut config.password))
            .map_err(|err| format!("Host on {address}: {err}"))?;
        println!(
            "Hosting {} on {}",
            config.map,
            listener.local_addr().map_err(|err| err.to_string())?
        );
        server = Some(listener);
    }
    let directory = if survival {
        let map = MapId::parse(&config.map).ok_or("Unknown Zombies map")?;
        config.map = map.key().into();
        map.root(root)
    } else {
        config.validate()?;
        config.level_root()
    };
    if !headless && !directory.join("world.json").is_file() {
        return Err(format!("Missing world export for {}", config.map));
    }
    let mut app = if headless {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(STEP)),
            TransformPlugin,
            bevy::state::app::StatesPlugin,
            AssetPlugin::default(),
        ))
        .init_asset::<Mesh>();
        app
    } else {
        window(
            root,
            &directory,
            if survival { "Zombies" } else { "Multiplayer" },
            survival,
        )
    };
    app.insert_resource(AssetRoot(root.to_owned()))
        .insert_resource(Time::<Fixed>::from_duration(STEP))
        .add_plugins((
            avian3d::prelude::PhysicsPlugins::new(FixedPostUpdate),
            network::NetworkPlugin,
        ));
    if let Some(server) = server {
        app.insert_resource(server);
    }
    if let Some(client) = connection {
        app.insert_resource(client);
    }
    if survival {
        zombies::install(&mut app, &config, headless)?;
    } else {
        Level::install(&mut app, &config, headless)?;
        app.add_plugins(super::combat::CombatPlugin { headless });
        if !headless {
            app.add_plugins((arsenal::ArsenalPlugin, menu::MatchUiPlugin));
        }
    }
    app.insert_resource(config);
    Ok(app)
}

fn menu_app(root: &Path, failure: Option<String>) -> App {
    let mut app = window(root, root, "Main Menu", false);
    if let Some(error) = failure {
        app.insert_resource(LaunchError(error));
    }
    app.insert_resource(AssetRoot(root.to_owned()))
        .insert_resource(CampaignInstalled(campaign().is_some()))
        .add_plugins(menu::MenuPlugin);
    app
}

fn window(root: &Path, level: &Path, title: &str, survival: bool) -> App {
    let mut app = App::new();
    let primary = crate::window::primary(title);
    #[cfg(feature = "dev-tools")]
    let primary = super::validation::test_window(primary);
    app.register_asset_source(
        "library",
        AssetSourceBuilder::platform_default(&root.to_string_lossy(), None),
    )
    // glTF loads base colors as sRGB. The native shaders filter those
    // same files as encoded bytes, so their image handles must be distinct.
    .register_asset_source(
        "equipment",
        AssetSourceBuilder::platform_default(&root.to_string_lossy(), None),
    )
    .insert_resource(crate::run_log::RunLog::open().expect("Create the game run log"));
    let mut plugins = DefaultPlugins.build();
    if survival {
        // Zombies opens one native room output, just as in solo.
        plugins = plugins.disable::<bevy::audio::AudioPlugin>();
    } else {
        menu::music::install(&mut app, root);
    }
    crate::window::install(
        &mut app,
        plugins,
        primary,
        level.to_string_lossy().into_owned(),
    );

    app
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(input: &str) -> Vec<OsString> {
        input.split_whitespace().map(Into::into).collect()
    }

    fn parse(input: &str) -> Result<Options, String> {
        Options::parse(args(&format!("--asset-root . {input}")))
    }

    #[test]
    fn background_failure_returns_to_the_menu_only_for_menu_sessions() {
        let mut app = App::new();
        app.add_message::<Launch>();
        let world = app.world_mut();
        let fail = || crate::assets::LoadFailure("truncated world.json".into());
        world.commands().queue(fail());
        world.flush();
        assert!(
            world
                .resource_mut::<Messages<AppExit>>()
                .drain()
                .next()
                .unwrap()
                .is_error()
        );
        assert!(world.resource::<Messages<Launch>>().is_empty());

        world.insert_resource(MenuSession);
        world.commands().queue(fail());
        world.flush();
        assert!(world.resource::<Messages<AppExit>>().is_empty());
        assert!(
            matches!(world.resource_mut::<Messages<Launch>>().drain().next(),
            Some(Launch::Disconnected(reason)) if reason == "truncated world.json")
        );
    }

    #[test]
    fn launch_pipe_preserves_failures_and_rejects_truncation_and_oversize() {
        let reason = "Missing map data at C:\\games\\测试";
        let mut data = serde_json::to_vec(&Launch::Disconnected(reason.into())).unwrap();
        assert!(
            matches!(read_session(data.as_slice()), Ok(Launch::Disconnected(s)) if s == reason)
        );
        assert!(read_session(&data[..data.len() - 1]).is_err());
        data.resize(MAX_SELECTION, b' ');
        assert!(read_session(data.as_slice()).is_ok());
        data.push(b'!');
        assert!(matches!(read_session(data.as_slice()), Err(e) if e == "Menu selection too large"));
    }

    #[test]
    fn existing_map_launches_keep_the_zombies_path() {
        assert!(!legacy(&[]));
        for map in MapId::ALL {
            assert!(legacy(&args(&format!(
                "--map {} --asset-root here",
                map.key()
            ))));
        }
        assert!(legacy(&args("--asset-root here")));
        assert!(!legacy(&args("--map mp_hijacked")));
        assert!(!legacy(&args("--dedicated zombies --map origins")));
    }

    #[test]
    fn malformed_options_never_fall_through_to_a_window_or_an_unrequested_server() {
        for input in [
            "--unknown",
            "--capacity 4",
            "--bind 127.0.0.1:0",
            "--menu --mp",
            "--session --map origins",
            "--dedicated mp --map origins",
            "--mp --dedicated zombies",
            "--asset-root --map origins",
        ] {
            assert!(!legacy(&args(input)), "{input}");
            assert!(parse(input).is_err(), "{input}");
        }
        let launch = Options::parse(args("--session --asset-root .")).unwrap();
        assert!(launch.session && launch.root.is_absolute());
        let launch = parse("--time-limit 120 --hardcore").unwrap();
        let Launch::Multiplayer(config) = launch.selection else {
            panic!()
        };
        assert!(config.settings.hardcore);
        assert_eq!(config.settings.time_limit, 120);
    }

    #[test]
    fn private_dedicated_server_is_headless_and_uses_the_selected_playlist() {
        let options = parse(
            "--dedicated mp --map mp_raid --bind 127.0.0.1:0 --mode dom --bots 7 --capacity 12",
        )
        .unwrap();
        assert!(options.headless);
        let Launch::Multiplayer(config) = options.selection else {
            panic!()
        };
        assert_eq!(config.mode, Mode::Domination);
        assert_eq!(config.settings, Mode::Domination.defaults());
        let (address, lobby) = config.host_lobby(options.headless).unwrap();
        assert_eq!(address.port(), 0);
        assert_eq!(lobby.name, "Dedicated server");
        assert_eq!(lobby.mode, config.mode.id());
        assert_eq!(lobby.bots, 7);
        assert_eq!(lobby.map, "mp_raid");
        assert!(!lobby.public);
        assert_eq!(lobby.capacity, 12);
    }

    #[test]
    fn survival_host_keeps_the_selected_player_and_interface() {
        let options = parse("--host --map origins --name Sam --bind 127.0.0.1:49761").unwrap();
        let Launch::Multiplayer(config) = options.selection else {
            panic!()
        };
        assert!(!options.headless);
        assert_eq!(config.name, "Sam");
        let (address, lobby) = config.host_lobby(options.headless).unwrap();
        assert_eq!(address, "127.0.0.1:49761".parse().unwrap());
        assert_eq!(lobby.name, "Sam's game");
        assert_eq!(lobby.mode, "survival");
        assert!(lobby.zombies);
    }

    #[test]
    fn survival_sessions_are_limited_to_their_own_maps() {
        for map in MapId::ALL {
            let options = parse(&format!("--dedicated zombies --map {}", map.zone())).unwrap();
            let Launch::Multiplayer(config) = options.selection else {
                panic!()
            };
            let (_, lobby) = config.host_lobby(options.headless).unwrap();
            assert!(options.headless);
            assert!(lobby.zombies);
            assert_eq!(lobby.map, map.key());
            assert_eq!(lobby.capacity, 4);
        }
        let options = parse("--host --map deadair --capacity 4").unwrap();
        let Launch::Multiplayer(host) = options.selection else {
            panic!()
        };
        let (_, lobby) = host.host_lobby(false).unwrap();
        assert!(lobby.zombies);
        assert_eq!(lobby.map, "deadair");
        assert_eq!(lobby.capacity, 4);
        assert!(parse("--dedicated zombies --map mp_raid").is_err());
        assert!(parse("--host --join 127.0.0.1:49760").is_err());
        assert!(parse("--host --capacity 6 --bots 6").is_err());
        assert!(parse("--public --mp").is_err());
        assert!(matches!(
            parse("--mode tdm").unwrap().selection,
            Launch::Multiplayer(_)
        ));
    }
}
