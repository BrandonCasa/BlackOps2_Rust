//! Local-only BRP controls for exercising real match systems in dev builds.
use super::{
    Connection, Launch, LevelReady, MatchConfig,
    combat::{self, Control, ScriptedControl, Soldier},
    menu::{self, MenuCommand},
    network::{Client, Server},
    rules::MatchRules,
    zombies::{self, Survival, Survivor},
};
use crate::player::Player;
use crate::upscale::{Dlss, DlssPerfQualityMode, DlssRayReconstructionFeature};
use bevy::{
    app::FixedMain,
    camera::MainPassResolutionOverride,
    prelude::*,
    remote::{BrpError, BrpResult, RemoteMethods, RemotePlugin, http::RemoteHttpPlugin},
    render::{Render, RenderApp, RenderSystems, camera::MipBias, view::ExtractedView},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{env, net::Ipv4Addr, time::Duration};

#[derive(Resource, Default)]
struct Driver {
    tick: u64,
    frames: u64,
    launch: Option<Value>,
    pause_after_start: bool,
    scoreboard: Option<bool>,
}

// A native-size window can still contain an upscaled main pass. Read the
// effective size and quality from the render camera after DLSS preparation.
#[derive(Clone, Copy)]
struct Resolution {
    output: UVec2,
    render: UVec2,
    quality: Option<DlssPerfQualityMode>,
    reconstruction: bool,
    mip_bias: f32,
}

#[derive(Clone, Default, Resource)]
struct ResolutionProbe(std::sync::Arc<std::sync::Mutex<Option<Resolution>>>);

fn read_resolution(
    views: Query<
        (
            &ExtractedView,
            Option<&MainPassResolutionOverride>,
            Option<&Dlss>,
            Option<&Dlss<DlssRayReconstructionFeature>>,
            Option<&MipBias>,
        ),
        With<crate::rendering::frame::NativeRenderView>,
    >,
    probe: Res<ResolutionProbe>,
) {
    *probe.0.lock().unwrap() = views.single().ok().map(|(view, size, sr, rr, bias)| {
        let output = view.viewport.zw();
        Resolution {
            output,
            render: size.map_or(output, |s| s.0),
            quality: sr
                .map(|d| d.perf_quality_mode)
                .or_else(|| rr.map(|d| d.perf_quality_mode)),
            reconstruction: rr.is_some(),
            mip_bias: bias.map_or(0., |b| b.0),
        }
    });
}

pub(super) fn intercept() -> bool {
    env::var_os("ORIGINS_MP_BRP_PORT").is_some()
        && env::var_os("ORIGINS_MP_BRP_INTERCEPT").is_some()
}

pub(super) fn test_window(mut window: Window) -> Window {
    if env::var_os("ORIGINS_MP_BRP_PORT").is_some() {
        if env::var_os("ORIGINS_MP_BRP_NATIVE_WINDOW").is_none() {
            window.resolution = bevy::window::WindowResolution::new(1600, 900);
        }
        crate::validation::windowed(&mut window, env::var_os("ORIGINS_MP_BACKGROUND").is_none());
    }
    window
}

pub(super) fn install(app: &mut App) {
    let Ok(address) = env::var("ORIGINS_MP_BRP_PORT") else {
        return;
    };
    let port = address
        .parse()
        .expect("ORIGINS_MP_BRP_PORT must be a port number");
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        let probe = ResolutionProbe::default();
        render.insert_resource(probe.clone()).add_systems(
            Render,
            read_resolution.in_set(RenderSystems::PrepareBindGroups),
        );
        app.insert_resource(probe);
    }
    // Accelerate free play only. Paused BRP steps advance FixedMain manually
    // and must still execute exactly the requested number of ticks.
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_relative_speed_f64(f64::from(crate::validation::launch_speed()));
    app.insert_resource(Driver {
        pause_after_start: env::var_os("ORIGINS_MP_PAUSE").is_some(),
        ..default()
    })
    .add_systems(FixedLast, tick.run_if(resource_exists::<LevelReady>))
    .add_systems(PreUpdate, scoreboard_input.after(crate::input::collect))
    .add_systems(Last, frame)
    .add_plugins((
        RemotePlugin::default()
            .with_method_main("origins/mp/state", state)
            .with_method_main("origins/mp/command", command),
        RemoteHttpPlugin::default()
            .with_address(Ipv4Addr::LOCALHOST)
            .with_port(port),
    ));
    let old = app.world_mut().remove_resource::<RemoteMethods>().unwrap();
    let mut methods = RemoteMethods::new();
    for name in old
        .methods()
        .into_iter()
        .filter(|name| name.starts_with("origins/mp/") || name == "rpc.discover")
    {
        methods.insert(name.clone(), *old.get(&name).unwrap());
    }
    app.insert_resource(methods);
}

// The scoreboard is a held local UI action, outside the replicated combat
// controls. Allow presentation tests to hold it across menu transitions.
fn scoreboard_input(driver: Res<Driver>, input: Option<ResMut<crate::input::GameInput>>) {
    if let (Some(true), Some(mut input)) = (driver.scoreboard, input) {
        input.scoreboard = true;
    }
}

fn frame(mut driver: ResMut<Driver>, mut launches: MessageReader<Launch>) {
    driver.frames += 1;
    for launch in launches.read() {
        driver.launch = Some(match launch {
            Launch::Menu => json!({"type": "menu"}),
            Launch::Disconnected(_) => json!({"type": "disconnected"}),
            Launch::Campaign => json!({"type": "campaign"}),
            Launch::Zombies(map) => json!({"type": "zombies", "map": map}),
            Launch::Multiplayer(config) if crate::maps::MapId::parse(&config.map).is_some() => {
                let kind = if matches!(config.connection, Connection::Host { .. }) {
                    "zombies_host"
                } else {
                    "zombies_join"
                };
                json!({"type": kind, "map": config.map})
            }
            Launch::Multiplayer(config) => json!({
                "type": "multiplayer", "map": config.map, "mode": config.mode, "bots": config.bots,
                "host": config.host_lobby(false).map(|(_, lobby)| lobby),
                "join": matches!(config.connection, Connection::Join(_)), "loadout": config.loadout,
            }),
            Launch::Quit => json!({"type": "quit"}),
        });
    }
}

fn tick(
    mut driver: ResMut<Driver>,
    mut time: ResMut<Time<Virtual>>,
    mut fixed: ResMut<Time<Fixed>>,
) {
    driver.tick += 1;
    if driver.pause_after_start && driver.tick >= 3 {
        driver.pause_after_start = false;
        time.pause();
        let extra = fixed.overstep();
        fixed.discard_overstep(extra);
    }
}

fn state(_: In<Option<Value>>, world: &mut World) -> BrpResult {
    Ok(snapshot(world))
}

fn snapshot(world: &mut World) -> Value {
    let driver = world.resource::<Driver>();
    let menu = menu::status(world);
    let config = world.get_resource::<MatchConfig>();
    let mut value = json!({
        "process_id": std::process::id(),
        "ready": (config.is_none() && menu.is_some()) || world.contains_resource::<LevelReady>() && driver.tick > 0 && !driver.pause_after_start,
        "tick": driver.tick, "frame": driver.frames, "launch": driver.launch,
        "paused": world.resource::<Time<Virtual>>().is_paused(),
        "speed": world.resource::<Time<Virtual>>().relative_speed_f64(),
        "map": config.map(|cfg| &cfg.map),
        "menu": menu,
        "music": menu::music::inspect(world),
        "rules": world.get_resource::<MatchRules>(),
        "players": [],
        "server": world.get_resource::<Server>().map(|s| json!({
            "lobby": s.lobby(), "addr": s.local_addr().ok(), "players": s.players()
        })),
        "client": world.get_resource::<Client>().map(|c| json!({
            "lobby": c.lobby(), "slot": c.slot(), "error": c.error(), "ping_ms": c.ping_ms()
        }))
    });
    // Survival installs its own viewmodel renderer, without the MP Gear material.
    if world.contains_resource::<Assets<super::scene::Gear>>()
        || (world.contains_resource::<Survival>()
            && world.contains_resource::<crate::input::GameInput>())
    {
        value["renderer"] = crate::rendering::hybrid::inspect();
        if let Some(probe) = world.get_resource::<ResolutionProbe>()
            && let Some(resolution) = *probe.0.lock().unwrap()
        {
            value["renderer"]["resolution"] = json!({
                "output": resolution.output,
                "render": resolution.render,
                "dlss": resolution.quality.map(|q| format!("{q:?}")).unwrap_or_else(|| "off".into()),
                "ray_reconstruction": resolution.reconstruction,
                "mip_bias": resolution.mip_bias,
            });
        }
        if let Some(gear) = super::gear_light::inspect(world) {
            value["renderer"]["gear"] = gear;
        }
    }
    if world.contains_resource::<Survival>() {
        let survival = world.resource::<Survival>();
        value["survival"] = json!({
            "round": survival.round, "remaining": survival.remaining, "intermission": survival.intermission,
            "over": survival.over
        });
        let mut actors = zombies::inspect(world);
        value["players"] = actors["players"].take();
        value["walkers"] = actors["walkers"].take();
        value["ordnance"] = actors["ordnance"].take();
        if let Some(audio) = zombies::inspect_audio(world) {
            value["survival"]["audio"] = audio;
        }
    } else if config.is_some() {
        if driver.scoreboard.is_some() {
            value["match_ui"] = menu::inspect_match_ui(world);
        }
        value["players"] = combat::inspect_players(world);
        value["arsenal"] = super::arsenal::inspect(world);
        value["tracers"] = combat::inspect_trails(world);
        if world.contains_resource::<Assets<super::scene::Gear>>() {
            use bevy_pbr::{MeshMaterial3d, StandardMaterial};
            let mut meshes = world.query::<(
                &Mesh3d,
                Has<MeshMaterial3d<super::scene::Gear>>,
                Has<MeshMaterial3d<StandardMaterial>>,
                Has<super::scene::BaseGear>,
                Option<&ViewVisibility>,
            )>();
            let mut counts = [0_u32; 5];
            for (_, gear, standard, source, visible) in meshes.iter(world) {
                counts[0] += 1;
                counts[1] += u32::from(gear);
                counts[2] += u32::from(standard);
                counts[3] += u32::from(source);
                counts[4] += u32::from(gear && visible.is_some_and(|flag| flag.get()));
            }
            let [total, gear, standard, sources, visible] = counts;
            value["meshes"] = json!({
                "total": total, "gear": gear, "standard": standard, "sources": sources,
                "visible": visible
            });
        }
    }
    value
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Menu {
        command: MenuCommand,
    },
    Pause {
        paused: bool,
    },
    Step {
        ticks: u32,
    },
    Control {
        id: u32,
        control: Control,
    },
    Release {
        id: u32,
    },
    ZombiesGrant {
        slot: u8,
        weapon: String,
    },
    Scoreboard {
        held: bool,
    },
    Place {
        id: u32,
        position: Vec3,
        yaw: f32,
        pitch: f32,
    },
    SelectClass {
        id: u32,
        loadout: super::arsenal::Loadout,
    },
    SelectStreaks {
        id: u32,
        streaks: [String; 3],
    },
    Viewmodel {
        visible: bool,
    },
    Blade {
        visible: bool,
    },
    RenderFeature {
        feature: crate::rendering::RenderFeature,
        enabled: bool,
    },
    Screenshot,
    Quit,
}

fn error(message: impl Into<String>) -> BrpError {
    BrpError {
        code: -32602,
        message: message.into(),
        data: None,
    }
}

fn entity(world: &mut World, id: u32) -> Result<Entity, BrpError> {
    let selected = if world.contains_resource::<Survival>() {
        world
            .query::<(Entity, &Survivor)>()
            .iter(world)
            .find_map(|(entity, actor)| (u32::from(actor.id) == id).then_some(entity))
    } else {
        world
            .query::<(Entity, &Soldier)>()
            .iter(world)
            .find_map(|(entity, actor)| (actor.id == id).then_some(entity))
    };
    selected.ok_or_else(|| error(format!("Unknown player {id}")))
}

fn command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let mut params = params.ok_or_else(|| error("Missing command"))?;
    // A validator opens a new connection per request. Its previous state
    // response may belong to a process that has since released the port.
    if let Some(pid) = params.as_object_mut().and_then(|p| p.remove("process_id"))
        && pid.as_u64() != Some(u64::from(std::process::id()))
    {
        return Err(error("Command belongs to a different game process"));
    }
    let request: Action = serde_json::from_value(params).map_err(|err| error(err.to_string()))?;
    match request {
        Action::Menu { command } => {
            if !world.contains_resource::<Messages<MenuCommand>>() {
                return Err(error("No menu in this app"));
            }
            world.resource_mut::<Driver>().launch = None;
            world.write_message(command);
        }
        Action::Pause { paused } => {
            let mut time = world.resource_mut::<Time<Virtual>>();
            if paused {
                time.pause();
                time.advance_by(Duration::ZERO);
                let extra = world.resource::<Time<Fixed>>().overstep();
                world.resource_mut::<Time<Fixed>>().discard_overstep(extra);
            } else {
                time.unpause();
            }
        }
        Action::Step { ticks } => {
            if !world.contains_resource::<LevelReady>()
                || !world.resource::<Time<Virtual>>().is_paused()
            {
                return Err(error("Pause a loaded match before stepping"));
            }
            if !(1..=600).contains(&ticks) {
                return Err(error("Step count must be 1 through 600"));
            }
            let duration = world.resource::<Time<Fixed>>().timestep();
            world.schedule_scope(FixedMain, |world, schedule| {
                for _ in 0..ticks {
                    world.resource_mut::<Time<Virtual>>().advance_by(duration);
                    world.resource_mut::<Time<Fixed>>().advance_by(duration);
                    *world.resource_mut::<Time>() = world.resource::<Time<Fixed>>().as_generic();
                    schedule.run(world);
                }
            });
            world
                .resource_mut::<Time<Virtual>>()
                .advance_by(Duration::ZERO);
            *world.resource_mut::<Time>() = world.resource::<Time<Virtual>>().as_generic();
            return Ok(snapshot(world));
        }
        Action::Control { id, control } => {
            let control = control
                .normalized()
                .ok_or_else(|| error("Invalid player input"))?;
            let player = entity(world, id)?;
            world.entity_mut(player).insert(ScriptedControl(control));
        }
        Action::Release { id } => {
            let player = entity(world, id)?;
            let mut actor = world.entity_mut(player);
            actor.remove::<ScriptedControl>();
            if let Some(mut input) = actor.get_mut::<zombies::Input>() {
                input.0 = Control {
                    yaw: input.0.yaw,
                    pitch: input.0.pitch,
                    ..default()
                };
            }
        }
        Action::Scoreboard { held } => {
            if !world.contains_resource::<MatchRules>()
                || !world.contains_resource::<LevelReady>()
                || !world.contains_resource::<menu::InputBlocked>()
                || !world.contains_resource::<crate::input::GameInput>()
            {
                return Err(error("The scoreboard requires a loaded graphical match"));
            }
            world.resource_mut::<Driver>().scoreboard = Some(held);
        }
        Action::ZombiesGrant { slot, weapon } => {
            if !world.contains_resource::<Server>()
                || world.contains_resource::<Client>()
                || !world.contains_resource::<Survival>()
                || !world.contains_resource::<LevelReady>()
                || !world.resource::<Time<Virtual>>().is_paused()
            {
                return Err(error(
                    "Pause a loaded Zombies server before staging a weapon",
                ));
            }
            zombies::grant(world, slot, &weapon).map_err(error)?;
        }
        Action::Place {
            id,
            position,
            yaw,
            pitch,
        } => {
            if world.contains_resource::<Client>() {
                return Err(error("Only the server can place a player"));
            }
            if !position.is_finite() || !yaw.is_finite() || !pitch.is_finite() {
                return Err(error("Invalid position"));
            }
            let entity = entity(world, id)?;
            let mut actor = world.entity_mut(entity);
            actor.get_mut::<Transform>().unwrap().translation = position;
            let reset = |player: &mut Player| {
                player.yaw = yaw;
                player.pitch = pitch;
                player.velocity = Vec3::ZERO;
                player.grounded = false;
            };
            if let Some(mut player) = actor.get_mut::<Player>() {
                reset(&mut player);
            } else if let Some(mut survivor) = actor.get_mut::<Survivor>() {
                reset(&mut survivor.player);
            }
        }
        Action::SelectClass { id, loadout } => {
            if world.contains_resource::<Client>() {
                return Err(error("Only the server can change spawn classes"));
            }
            combat::choose_class(world, id, loadout).map_err(error)?;
        }
        Action::SelectStreaks { id, streaks } => {
            if world.contains_resource::<Client>() {
                return Err(error("Only the server can change spawn streaks"));
            }
            combat::choose_streaks(world, id, streaks).map_err(error)?;
        }
        Action::RenderFeature { feature, enabled } => {
            if !world.resource::<Time<Virtual>>().is_paused()
                || !world.contains_resource::<Assets<super::scene::Gear>>()
            {
                return Err(error(
                    "Rendering comparisons require a paused graphical match",
                ));
            }
            feature.set(enabled);
        }
        Action::Viewmodel { visible } => {
            if !world.resource::<Time<Virtual>>().is_paused() {
                return Err(error("Pause before comparing local weapon captures"));
            }
            if !super::arsenal::set_viewmodel_visible(world, visible) {
                return Err(error("No local first-person model"));
            }
        }
        Action::Blade { visible } => {
            if !world.resource::<Time<Virtual>>().is_paused() {
                return Err(error("Pause before comparing local blade captures"));
            }
            if !super::arsenal::set_blade_visible(world, visible) {
                return Err(error("No local ballistic blade"));
            }
        }
        Action::Screenshot => {
            use bevy::render::view::screenshot::{Screenshot, save_to_disk};
            let path = env::var_os("ORIGINS_MP_CAPTURE").ok_or_else(|| error("No capture path"))?;
            if world.query::<&Window>().iter(world).next().is_none() {
                return Err(error("No render window"));
            }
            world
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(std::path::PathBuf::from(path)));
        }
        Action::Quit => {
            world.write_message(AppExit::Success);
        }
    }
    Ok(json!({"frame": world.resource::<Driver>().frames}))
}

#[test]
fn scoreboard_script_holds_only_the_ui_action_and_releases_to_native_input() {
    use crate::input::GameInput;
    let mut app = App::new();
    app.init_resource::<Driver>()
        .init_resource::<GameInput>()
        .add_systems(PreUpdate, scoreboard_input);
    let request = json!({"action":"scoreboard", "held":true});
    let denied = command(In(Some(request)), app.world_mut()).unwrap_err();
    assert!(denied.message.contains("loaded graphical match"));
    for (script, native, expected) in [
        (None, false, false),
        (Some(true), false, true),
        (Some(false), false, false),
        (Some(false), true, true),
    ] {
        app.world_mut().resource_mut::<GameInput>().scoreboard = native;
        app.world_mut().resource_mut::<Driver>().scoreboard = script;
        app.update();
        assert_eq!(app.world().resource::<GameInput>().scoreboard, expected);
    }
}

#[test]
fn staging_a_zombies_weapon_requires_an_authoritative_survival_server() {
    let mut app = App::new();
    let params = json!({"action":"zombies_grant", "slot":1, "weapon":"slipgun_zm"});
    assert!(matches!(
        serde_json::from_value::<Action>(params.clone()),
        Ok(Action::ZombiesGrant { slot: 1, .. })
    ));
    let denied = command(In(Some(params)), app.world_mut()).unwrap_err();
    assert!(denied.message.contains("loaded Zombies server"));
}

#[test]
fn stale_runner_cannot_quit_a_replacement_game() {
    let mut app = App::new();
    app.init_resource::<Driver>();
    let pid = std::process::id();
    for owner in [json!(pid.wrapping_add(1)), Value::Null, json!("")] {
        assert!(
            command(
                In(Some(json!({"action":"quit","process_id":owner}))),
                app.world_mut()
            )
            .is_err()
        );
    }
    assert!(app.world().resource::<Messages<AppExit>>().is_empty());
    command(
        In(Some(json!({"action":"quit","process_id":pid}))),
        app.world_mut(),
    )
    .unwrap();
    assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 1);
}
