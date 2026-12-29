#![cfg(feature = "game")]
#![forbid(unsafe_code)]

#[cfg(all(not(debug_assertions), feature = "dev-tools"))]
compile_error!("Development tools are development-only; omit dev-tools for release builds.");

#[cfg(all(
    not(debug_assertions),
    any(
        feature = "profile-tracy",
        feature = "profile-tracy-memory",
        feature = "profile-chrome"
    )
))]
compile_error!(
    "Release builds forbid profiling; use the development profile for Tracy or Chrome captures."
);

pub mod access;
pub mod achievements;
pub mod actions;
mod animation;
pub mod assets;
pub mod audio;
pub mod barriers;
pub mod buildables;
pub mod chamber;
pub mod cheats;
pub mod cinematics;
pub mod combat_effects;
pub mod crafting;
pub mod damage;
pub mod economy;
pub mod enemies;
pub mod environment;
pub mod equipment;
pub mod finale;
pub mod frontend;
pub mod gameplay;
pub mod generators;
pub mod hit_regions;
pub mod hud;
pub mod input;
pub mod interactions;
pub mod life;
pub mod lures;
pub mod main_quest;
pub mod maps;
pub mod mines;
pub mod movement;
#[cfg(not(feature = "renzora"))]
pub mod multiplayer;
mod native_fx;
pub mod navigation;
pub mod origins;
pub mod panzer;
pub mod perk_effects;
pub mod perks;
mod persistence;
pub mod player;
pub mod player_health;
mod plugins;
pub mod portals;
pub mod powerups;
pub mod presentation;
pub mod projectiles;
pub mod quest_recovery;
pub mod quests;
pub mod rendering;
#[cfg(feature = "renzora")]
mod renzora;
pub mod rituals;
pub mod robots;
pub mod rounds;
#[cfg(not(feature = "renzora"))]
mod run_log;
#[cfg(feature = "renzora")]
pub use renzora::{
    LevelPreview, MapGroup, OriginsPlugin, PlayerStart, SourceMesh, has_export, is_origins,
    is_origins_project, preview, retain_authored, spawn,
};

#[cfg(not(feature = "renzora"))]
use bevy::anti_alias::dlss as upscale;
#[cfg(feature = "renzora")]
use origins_dlss as upscale;
mod session;
pub mod side_rewards;
pub mod side_secrets;
pub mod solo_revive;
pub mod staff_fields;
pub mod staff_puzzles;
pub mod staff_upgrades;
pub mod stations;
pub mod tablets;
pub mod tank;
#[cfg(test)]
mod test_support;
#[cfg(feature = "dev-tools")]
mod validation;
pub mod weapons;

use bevy::{
    app::PluginGroupBuilder,
    prelude::*,
    render::settings::{WgpuFeatures, WgpuSettings},
};

#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameState {
    #[default]
    Loading,
    MainMenu,
    StartingSession,
    Playing,
    Paused,
    GameOver,
    Ending,
}

#[cfg(not(feature = "renzora"))]
pub fn app(arguments: impl Iterator<Item = std::ffi::OsString>) -> App {
    let log = run_log::RunLog::open().expect("Create the game run log");
    let options = assets::LaunchOptions::parse(arguments);
    let map = maps::MapId::at(&options.asset_root);
    let cinematics = cinematics::Cinematics::load(&options.asset_root);
    // Debug glTF loader frames need extra stack space.
    bevy::tasks::IoTaskPool::get_or_init(|| {
        bevy::tasks::TaskPoolBuilder::new()
            .num_threads((bevy::tasks::available_parallelism() / 4).clamp(1, 4))
            .stack_size(64 * 1024 * 1024)
            .thread_name("IO Task Pool".into())
            .build()
    });
    let mut app = App::new();
    app.insert_resource(log);
    let mut render_settings = WgpuSettings {
        backends: Some(bevy::render::settings::Backends::VULKAN),
        ..default()
    };
    app.insert_resource(cinematics)
        .insert_resource(bevy::winit::WinitSettings::game());
    let asset_root = options.asset_root.to_string_lossy().into_owned();
    app.insert_resource(options).insert_resource(map);
    let default_plugins =
        configure_renderer(&mut app, &mut render_settings, DefaultPlugins.build());
    app.add_plugins(
        default_plugins
            .disable::<bevy::audio::AudioPlugin>()
            .set(bevy::log::LogPlugin {
                custom_layer: run_log::layer,
                ..default()
            })
            .set(AssetPlugin {
                file_path: asset_root,
                ..default()
            })
            .set(bevy::render::RenderPlugin {
                render_creation: bevy::render::settings::RenderCreation::Automatic(Box::new(
                    render_settings,
                )),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: map.title().into(),
                    mode: bevy::window::WindowMode::BorderlessFullscreen(
                        bevy::window::MonitorSelection::Primary,
                    ),
                    present_mode: bevy::window::PresentMode::AutoVsync,
                    decorations: false,
                    resolution: bevy::window::WindowResolution::new(1920, 1080),
                    ..default()
                }),
                ..default()
            }),
    );
    install_game(&mut app);
    app
}

/// Both hosts need the same device features and surface attributes before
/// DefaultPlugins creates the Vulkan device and registers the glTF loader.
pub fn configure_renderer(
    app: &mut App,
    settings: &mut WgpuSettings,
    plugins: PluginGroupBuilder,
) -> PluginGroupBuilder {
    settings.features |= WgpuFeatures::DEPTH32FLOAT_STENCIL8;
    app.insert_resource(crate::upscale::DlssProjectId(
        bevy::asset::uuid::Uuid::from_u128(0x8e091984_d832_4d03_9f7c_38a3fca674dc),
    ));
    let neural_rendering_dll = std::env::var_os("ORIGINS_DLSS_NR_DLL")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::current_exe().ok().and_then(|exe| {
                let dll = exe.parent()?.join("nvngx_dlssnr.dll");
                dll.is_file().then_some(dll)
            })
        });
    if let Some(library_path) = neural_rendering_dll {
        app.insert_resource(
            crate::upscale::neural_rendering::DlssNeuralRenderingConfig { library_path },
        );
    }
    // The standalone Bevy fork already registers DLSS in DefaultPlugins.
    #[cfg(feature = "renzora")]
    app.add_plugins(upscale::DlssInitPlugin);
    plugins.set(
        bevy::gltf::GltfPlugin::default()
            .add_custom_vertex_attribute("SURFACE", assets::ATTRIBUTE_SURFACE),
    )
}

fn install_game(app: &mut App) {
    #[cfg(not(feature = "renzora"))]
    app.add_plugins(
        avian3d::prelude::PhysicsPlugins::new(PostUpdate)
            .with_collision_hooks::<crate::enemies::RagdollCollisionHooks>(),
    );
    app.init_state::<GameState>()
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .add_plugins(plugins::GamePlugins)
        .add_plugins(plugins::ZombiesPlugins);
    if maps::is_origins(app) {
        app.add_plugins(plugins::OriginsPlugins);
    } else {
        app.add_plugins(maps::ScenarioPlugin);
    }

    #[cfg(feature = "dev-tools")]
    validation::install(app);
}
