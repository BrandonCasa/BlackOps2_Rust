use super::{
    AssetRoot, CampaignInstalled, Launch, LaunchError, MatchConfig, arsenal,
    level::Level,
    menu,
    network::{self, Client, Lobby, Server},
    rules::Mode,
    zombies,
};
use crate::maps::MapId;
use bevy::{
    app::ScheduleRunnerPlugin, asset::io::AssetSourceBuilder, prelude::*,
    render::settings::WgpuSettings,
};
use std::{
    env,
    ffi::OsString,
    io::Read,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

const STEP: Duration = Duration::from_nanos(16_666_667);

pub fn run(args: Vec<OsString>) -> Result<AppExit, String> {
    if legacy(&args) {
        return Ok(crate::app(args.into_iter()).run());
    }
    let from_menu = args.first().is_some_and(|arg| arg == "--session");
    let options = Options::parse(args)?;
    let root = options.root;
    let launch = if from_menu {
        // Winit owns one event loop per process. Pass the selection through a
        // private pipe instead of putting a join password in the command line.
        serde_json::from_reader(std::io::stdin().lock().take(65_536))
            .map_err(|err| format!("Invalid menu selection: {err}"))?
    } else {
        options.selection
    };
    let app = prepare(&root, launch, options.headless, options.bind);
    let mut app = match app {
        Ok(app) => app,
        Err(reason) if from_menu => menu_app(&root, Some(reason)),
        Err(reason) => return Err(reason),
    };
    let (sender, receiver) = mpsc::channel();
    app.add_message::<Launch>();
    #[cfg(feature = "dev-tools")]
    super::validation::install(&mut app);
    app.add_systems(
        Last,
        move |mut requests: MessageReader<Launch>, mut exit: MessageWriter<AppExit>| {
            let Some(next) = requests.read().last() else {
                return;
            };
            #[cfg(feature = "dev-tools")]
            if super::validation::intercept() {
                return;
            }
            let _ = sender.send(next.clone());
            exit.write(AppExit::Success);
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
            selection => {
                let mut child = Command::new(env::current_exe().map_err(|err| err.to_string())?)
                    .args(["--session", "--asset-root"])
                    .arg(root)
                    .stdin(Stdio::piped())
                    .spawn()
                    .map_err(|err| format!("Start session: {err}"))?;
                serde_json::to_writer(child.stdin.take().unwrap(), &selection)
                    .map_err(|err| format!("Send session: {err}"))?;
            }
        }
    }
    Ok(exit)
}

fn legacy(args: &[OsString]) -> bool {
    !args.is_empty()
        && !args.iter().any(|arg| {
            matches!(
                arg.to_str(),
                Some(
                    "--menu"
                        | "--session"
                        | "--mp"
                        | "--host"
                        | "--dedicated"
                        | "--join"
                        | "--headless"
                        | "--mode"
                        | "--bots"
                        | "--public"
                )
            )
        })
        && !args
            .windows(2)
            .any(|pair| pair[0] == "--map" && pair[1].to_string_lossy().starts_with("mp_"))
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

fn asset_root() -> Result<PathBuf, String> {
    env::current_exe()
        .map_err(|err| err.to_string())?
        .ancestors()
        .skip(1)
        .map(|parent| parent.join("assets"))
        .find(|path| path.is_dir())
        .ok_or("Place the assets directory beside the executable or its profile directory".into())
}

struct Options {
    root: PathBuf,
    headless: bool,
    bind: Option<SocketAddr>,
    selection: Launch,
}

impl Options {
    fn parse(args: Vec<OsString>) -> Result<Self, String> {
        let mut root = None;
        let mut config = MatchConfig::default();
        let mut host = false;
        let mut dedicated = false;
        let mut headless = false;
        let mut public = false;
        let mut zombies = false;
        let mut map = None;
        let mut bind = None;
        let mut bots = None;
        let mut capacity = None;
        let mut match_selected = false;
        let mut time_limit = None;
        let mut score_limit = None;
        let mut team_count = None;
        let mut hardcore = false;
        let mut args = args.into_iter().peekable();
        while let Some(arg) = args.next() {
            let flag = arg.to_str().ok_or("Invalid argument")?;
            if flag == "--asset-root" {
                root = Some(PathBuf::from(
                    args.next().ok_or("--asset-root needs a path")?,
                ));
                continue;
            }
            if flag == "--dedicated" {
                dedicated = true;
                headless = true;
                host = true;
                match args.peek().and_then(|arg| arg.to_str()) {
                    Some("zombies") => {
                        args.next();
                        zombies = true;
                    }
                    Some("mp") => {
                        args.next();
                    }
                    _ => {}
                }
                continue;
            }
            let mut value = || {
                args.next()
                    .and_then(|i| i.into_string().ok())
                    .ok_or_else(|| format!("{flag} needs a value"))
            };
            match flag {
                "--menu" | "--session" => {}
                "--mp" => match_selected = true,
                "--headless" => headless = true,
                "--host" => host = true,
                "--public" => public = true,
                "--map" => map = Some(value()?),
                "--mode" => {
                    match_selected = true;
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
                "--join" => {
                    config.connect = Some(value()?.parse().map_err(|_| "Invalid lobby address")?)
                }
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
        }
        if host && config.connect.is_some() {
            return Err("Cannot join a game while hosting".into());
        }
        if !host && (bind.is_some() || public || capacity.is_some()) {
            return Err("Use --host or --dedicated to configure a server".into());
        }
        let root = match root {
            Some(path) => std::path::absolute(path).map_err(|err| err.to_string())?,
            None => asset_root()?,
        };
        let is_match = match_selected
            || host
            || headless
            || config.connect.is_some()
            || map.is_some()
            || bots.is_some();
        if !is_match {
            return Ok(Self {
                root,
                headless,
                bind,
                selection: Launch::Menu,
            });
        }
        config.asset_root = root.clone();
        config.bind = bind;
        config.password = env::var("ORIGINS_MATCH_PASSWORD").unwrap_or_default();
        if let Some(name) = map {
            if let Some(id) = MapId::parse(&name) {
                zombies = true;
                config.map = id.key().to_owned();
            } else {
                if zombies {
                    return Err("Choose a Zombies map for the survival server".into());
                }
                config.map = name;
            }
        } else if zombies {
            config.map = MapId::default().key().to_owned();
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
        config.bots = bots.unwrap_or(if host || config.connect.is_some() {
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
            if !dedicated && config.bots >= capacity {
                return Err("A hosted match needs one slot for the host".into());
            }
            config.host = Some(Lobby {
                name: if dedicated {
                    "Dedicated server".into()
                } else {
                    format!("{}'s game", config.name)
                },
                map: config.map.clone(),
                mode: if zombies {
                    "survival"
                } else {
                    config.mode.id()
                }
                .into(),
                zombies,
                capacity,
                public,
                bots: config.bots,
            });
        }
        let selection = if zombies && host {
            Launch::ZombiesHost {
                lobby: config.host.take().unwrap(),
                password: config.password,
            }
        } else {
            Launch::Multiplayer(config)
        };
        Ok(Self {
            root,
            headless,
            bind,
            selection,
        })
    }
}

fn prepare(
    root: &Path,
    launch: Launch,
    headless: bool,
    bind: Option<SocketAddr>,
) -> Result<App, String> {
    let mut config = match launch {
        Launch::Menu => return Ok(menu_app(root, None)),
        Launch::Disconnected(reason) => return Ok(menu_app(root, Some(reason))),
        Launch::Zombies(map) => {
            let id = MapId::parse(&map).ok_or("Unknown Zombies map")?;
            if !id.root(root).join("world.json").is_file() {
                return Err(format!("Export {} before starting a match", id.title()));
            }
            let mut app = crate::app(
                [
                    "--asset-root".into(),
                    root.as_os_str().to_owned(),
                    "--map".into(),
                    id.key().into(),
                ]
                .into_iter(),
            );
            app.insert_resource(AssetRoot(root.to_owned())).add_systems(
                OnEnter(crate::GameState::MainMenu),
                |mut next: MessageWriter<Launch>| {
                    next.write(Launch::Menu);
                },
            );
            return Ok(app);
        }
        Launch::ZombiesHost { lobby, password } => MatchConfig {
            map: lobby.map.clone(),
            bots: 0,
            host: Some(lobby),
            password,
            bind,
            ..default()
        },
        Launch::ZombiesJoin {
            address,
            name,
            password,
            map,
        } => MatchConfig {
            map,
            name,
            password,
            connect: Some(address),
            bots: 0,
            ..default()
        },
        Launch::Multiplayer(config) => config,
        Launch::Quit | Launch::Campaign => return Err("Invalid session type".into()),
    };
    config.asset_root = root.to_owned();
    let mut connection = None;
    let mut server = None;
    let mut survival = false;
    if let Some(address) = config.connect {
        if config.host.is_some() {
            return Err("Choose host or join".into());
        }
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
    } else if let Some(lobby) = &config.host {
        survival = lobby.zombies;
        if lobby.map != config.map || (!survival && lobby.mode != config.mode.id()) {
            return Err("Lobby and match settings must agree".into());
        }
        let address = config
            .bind
            .unwrap_or_else(|| SocketAddr::from((Ipv4Addr::UNSPECIFIED, network::DEFAULT_PORT)));
        let listener = Server::bind(address, lobby.clone(), std::mem::take(&mut config.password))
            .map_err(|err| format!("Host on {address}: {err}"))?;
        println!(
            "Hosting {} on {}",
            lobby.map,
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
    let mut app = window(root, root, "Main Menu");
    if let Some(error) = failure {
        app.insert_resource(LaunchError(error));
    }
    app.insert_resource(AssetRoot(root.to_owned()))
        .insert_resource(CampaignInstalled(campaign().is_some()))
        .add_plugins(menu::MenuPlugin);
    app
}

fn window(root: &Path, level: &Path, title: &str) -> App {
    let mut app = App::new();
    let mut settings = WgpuSettings {
        backends: Some(bevy::render::settings::Backends::VULKAN),
        ..default()
    };
    let plugins = crate::configure_renderer(&mut app, &mut settings, DefaultPlugins.build());
    let mut primary = Window {
        title: title.to_owned(),
        mode: bevy::window::WindowMode::BorderlessFullscreen(
            bevy::window::MonitorSelection::Primary,
        ),
        present_mode: bevy::window::PresentMode::AutoVsync,
        decorations: false,
        resolution: bevy::window::WindowResolution::new(1920, 1080),
        ..default()
    };
    #[cfg(feature = "dev-tools")]
    super::validation::background(&mut primary);
    app.register_asset_source(
        "library",
        AssetSourceBuilder::platform_default(&root.to_string_lossy(), None),
    )
    .insert_resource(bevy::winit::WinitSettings::game())
    .insert_resource(crate::run_log::RunLog::open().expect("Create the game run log"))
    .add_plugins(
        plugins
            .set(bevy::log::LogPlugin {
                custom_layer: crate::run_log::layer,
                ..default()
            })
            .set(AssetPlugin {
                file_path: level.to_string_lossy().into_owned(),
                ..default()
            })
            .set(bevy::render::RenderPlugin {
                render_creation: bevy::render::settings::RenderCreation::Automatic(Box::new(
                    settings,
                )),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(primary),
                ..default()
            }),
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
        assert_eq!(config.bind.unwrap().port(), 0);
        let lobby = config.host.unwrap();
        assert_eq!(lobby.bots, 7);
        assert_eq!(lobby.map, "mp_raid");
        assert!(!lobby.public);
        assert_eq!(lobby.capacity, 12);
    }

    #[test]
    fn survival_sessions_are_limited_to_their_own_maps() {
        for map in MapId::ALL {
            let options = parse(&format!("--dedicated zombies --map {}", map.zone())).unwrap();
            let Launch::ZombiesHost { lobby, .. } = options.selection else {
                panic!()
            };
            assert!(options.headless);
            assert!(lobby.zombies);
            assert_eq!(lobby.map, map.key());
            assert_eq!(lobby.capacity, 4);
        }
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
