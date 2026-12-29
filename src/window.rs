//! Window and renderer setup shared by the menu, multiplayer and solo hosts.
use bevy::{app::PluginGroupBuilder, prelude::*, render::settings::WgpuSettings};

pub(super) fn primary(title: &str) -> Window {
    Window {
        title: title.to_owned(),
        mode: bevy::window::WindowMode::BorderlessFullscreen(
            bevy::window::MonitorSelection::Primary,
        ),
        present_mode: bevy::window::PresentMode::AutoVsync,
        decorations: false,
        resolution: bevy::window::WindowResolution::new(1920, 1080),
        ..default()
    }
}

pub(super) fn install(
    app: &mut App,
    plugins: PluginGroupBuilder,
    primary: Window,
    file_path: String,
) {
    let mut settings = WgpuSettings {
        backends: Some(bevy::render::settings::Backends::VULKAN),
        ..default()
    };
    let plugins = crate::configure_renderer(app, &mut settings, plugins);
    app.insert_resource(bevy::winit::WinitSettings::game())
        .add_plugins(
            plugins
                .set(bevy::log::LogPlugin {
                    custom_layer: crate::run_log::layer,
                    ..default()
                })
                .set(AssetPlugin {
                    file_path,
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
}
