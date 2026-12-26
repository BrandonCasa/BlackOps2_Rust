//! Per-project preferences shared by the Origins editor viewport and the
//! game process that Renzora starts for Play Current Scene. They never enter
//! ControlSettings, the scene, or an exported project's configuration.

pub mod collision;

use crate::rendering::{
    display::NativeDisplaySettings,
    hybrid::{self, Mode},
};
use bevy::{
    prelude::*,
    render::renderer::{RenderAdapterInfo, RenderDevice},
};
use renzora_project_api::{CurrentProject, EditorSession, settings_file};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const PRESETS: &[&str] = &["Follow game", "Off", "Balanced", "Quality", "Ultra"];

fn label(mode: Option<Mode>) -> &'static str {
    match mode {
        None => PRESETS[0],
        Some(Mode::Original) => PRESETS[1],
        Some(Mode::Balanced) => PRESETS[2],
        Some(Mode::Quality) => PRESETS[3],
        Some(Mode::Ultra) => PRESETS[4],
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Options {
    renderer: Option<Mode>,
    brightness: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            renderer: None,
            brightness: NativeDisplaySettings::default().brightness,
        }
    }
}

impl Options {
    fn validated(mut self) -> Self {
        self.brightness = if self.brightness.is_finite() {
            self.brightness.clamp(0.5, 1.5)
        } else {
            Self::default().brightness
        };
        self
    }
}

/// Use a dedicated settings section for this project. The standard project
/// section belongs to Renzora's open tabs and last scene.
fn section(root: &Path) -> String {
    let path = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    format!("origins_preview.{}", path.display())
}

fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].as_str())
        .filter(|value| !value.is_empty() && !value.starts_with("--"))
}

pub(super) fn project_root(args: &[String]) -> Option<&Path> {
    let path = Path::new(arg(args, "--project")?);
    Some(if path.ends_with("project.toml") {
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    } else {
        path
    })
}

fn launch_section(args: &[String], editor: bool) -> Option<String> {
    // Play Game has a live link but no scene. Standalone --scene runs and
    // extra network clients have a scene but no link to the Game panel.
    if !editor {
        arg(args, "--scene")?;
        arg(args, "--live-link")?
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)?;
    }
    Some(section(project_root(args)?))
}

#[derive(Resource)]
pub struct RendererPreview {
    section: String,
    current: Options,
    saved: Options,
    error: Option<String>,
}

impl RendererPreview {
    fn load(section: String) -> Self {
        let current = settings_file::load_section::<Options>(&section)
            .unwrap_or_default()
            .validated();
        Self {
            section,
            current,
            saved: current,
            error: None,
        }
    }

    pub fn preset(&self) -> &'static str {
        label(self.current.renderer)
    }

    pub fn brightness(&self) -> f32 {
        self.current.brightness
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Called on release of a slider, or explicitly before launching Play.
    pub fn save(&mut self) -> bool {
        if self.current == self.saved {
            return true;
        }
        match settings_file::save_section(&self.section, &self.current) {
            Ok(()) => {
                self.saved = self.current;
                self.error = None;
                true
            }
            Err(error) => {
                warn!("Cannot save the Origins renderer preview: {error}");
                self.error = Some(error.to_string());
                false
            }
        }
    }
}

pub(super) fn install(app: &mut App) {
    let editor = app.world().resource::<EditorSession>().is_editor();
    let Some(section) = launch_section(&std::env::args().collect::<Vec<_>>(), editor) else {
        return;
    };
    let preview = RendererPreview::load(section);
    app.insert_resource(NativeDisplaySettings {
        brightness: preview.brightness(),
    })
    .insert_resource(preview);
    if editor {
        app.add_systems(
            PreUpdate,
            switch_project.run_if(resource_exists_and_changed::<CurrentProject>),
        )
        .add_systems(Last, save_edits);
    } else {
        // Only a linked Play Current Scene reaches this branch. Read the
        // player's usual settings and achievements in Startup, then detach
        // both save paths before the first frame or any subsequent restart.
        app.add_systems(PostStartup, keep_profile_in_memory);
    }
}

fn keep_profile_in_memory(
    mut settings: ResMut<crate::input::settings::SettingsStore>,
    mut achievements: ResMut<crate::achievements::Achievements>,
) {
    settings.path = None;
    achievements.path = None;
}

fn switch_project(
    project: Res<CurrentProject>,
    mut preview: ResMut<RendererPreview>,
    mut display: ResMut<NativeDisplaySettings>,
) {
    if !super::is_origins_project(&project) {
        return;
    }
    let key = section(&project.path);
    if key != preview.section {
        *preview = RendererPreview::load(key);
        display.brightness = preview.brightness();
    }
}

fn save_edits(
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    mut preview: ResMut<RendererPreview>,
) {
    if preview.current != preview.saved
        && preview.error.is_none()
        && !buttons.is_some_and(|buttons| buttons.pressed(MouseButton::Left))
    {
        preview.save();
    }
}

// HybridPlugin checks ORIGINS_RENDERER first. Keep a developer launch
// override authoritative for both the editor and its child process.
pub(crate) fn requested(preview: Option<&RendererPreview>, game: Mode) -> Mode {
    preview.and_then(|p| p.current.renderer).unwrap_or(game)
}

/// Resolve "Follow game" in the inspector so the next preview can be
/// compared with the current viewport. Accept both resources explicitly so
/// alpha8 can track changes to either in a reactive binding.
pub fn scene_preset(
    preview: Option<&RendererPreview>,
    settings: Option<&crate::input::ControlSettings>,
) -> &'static str {
    let game = settings
        .map(|settings| settings.graphics.renderer)
        .unwrap_or_default();
    label(Some(requested(preview, game)))
}

pub fn active_preset() -> &'static str {
    label(Some(hybrid::active_mode()))
}

pub fn supports_ray_tracing(world: &World) -> bool {
    world
        .get_resource::<RenderDevice>()
        .zip(world.get_resource::<RenderAdapterInfo>())
        .is_some_and(|(device, adapter)| hybrid::supported(device, adapter))
}

fn edit(world: &mut World, change: impl FnOnce(&mut Options)) {
    let Some(mut preview) = world.get_resource_mut::<RendererPreview>() else {
        return;
    };
    let mut options = preview.current;
    change(&mut options);
    let options = options.validated();
    if options == preview.current {
        return;
    }
    preview.current = options;
    preview.error = None;
    if let Some(mut display) = world.get_resource_mut::<NativeDisplaySettings>() {
        display.brightness = options.brightness;
    }
}

pub fn set_preset(world: &mut World, preset: &str) {
    let mode = match preset {
        "" | "Follow game" => None,
        "Off" => Some(Mode::Original),
        "Balanced" => Some(Mode::Balanced),
        "Quality" => Some(Mode::Quality),
        "Ultra" => Some(Mode::Ultra),
        _ => return,
    };
    edit(world, |options| options.renderer = mode);
}

pub fn set_brightness(world: &mut World, value: f32) {
    edit(world, |options| options.brightness = value);
}

pub fn reset(world: &mut World) {
    edit(world, |options| *options = Options::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_play_keeps_loaded_progress_and_detaches_both_save_paths() {
        use crate::{achievements::Achievements, input::settings::SettingsStore};
        let mut app = App::new();
        let (_, mut settings) = SettingsStore::load(None);
        settings.path = Some("settings.json".into());
        let mut earned = Achievements::default();
        earned.path = Some("achievements.json".into());
        earned.earned.insert("existing".into());
        app.insert_resource(settings)
            .insert_resource(earned)
            .add_systems(PostStartup, keep_profile_in_memory);
        app.update();
        assert!(app.world().resource::<SettingsStore>().path.is_none());
        let state = app.world().resource::<Achievements>();
        assert!(state.path.is_none());
        assert!(state.earned.contains("existing"));
    }

    fn launch(args: &[&str], editor: bool) -> Option<String> {
        launch_section(
            &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            editor,
        )
    }

    #[test]
    fn only_editor_and_live_link_scene_play_share_the_project_preview() {
        let editor = launch(&["--project", "my_map/project.toml"], true).unwrap();
        assert_eq!(
            launch(&["--project", "my_map"], true).as_ref(),
            Some(&editor)
        );
        assert_ne!(
            launch(&["--project", "other_map"], true).as_ref(),
            Some(&editor)
        );
        assert_eq!(
            launch(
                &[
                    "--project",
                    "my_map",
                    "--scene",
                    "scenes/a.bsn",
                    "--live-link",
                    "6223"
                ],
                false
            ),
            Some(editor)
        );
        for args in [
            &["--project", "my_map"][..],
            &["--project", "my_map", "--live-link", "6223"],
            &["--project", "my_map", "--scene", "scenes/a.bsn"],
            &[
                "--project",
                "my_map",
                "--scene",
                "a.bsn",
                "--live-link",
                "0",
            ],
            &["--scene", "scenes/a.bsn", "--live-link", "6223"],
        ] {
            assert!(launch(args, false).is_none());
        }
    }

    fn preview_world() -> World {
        let mut world = World::new();
        world.insert_resource(NativeDisplaySettings::default());
        world.insert_resource(RendererPreview {
            section: String::new(),
            current: Options::default(),
            saved: Options::default(),
            error: None,
        });
        world
    }

    #[test]
    fn preview_presets_override_only_the_renderer_request() {
        let mut world = preview_world();
        let mut game = crate::input::ControlSettings::default();
        assert_eq!(scene_preset(None, None), "Off");
        assert_eq!(scene_preset(world.get_resource(), Some(&game)), "Off");
        game.graphics.renderer = Mode::Ultra;
        world.insert_resource(game.clone());
        assert_eq!(
            scene_preset(world.get_resource(), world.get_resource()),
            "Ultra"
        );
        for (&preset, expected) in PRESETS.iter().zip([
            Mode::Ultra,
            Mode::Original,
            Mode::Balanced,
            Mode::Quality,
            Mode::Ultra,
        ]) {
            set_preset(&mut world, preset);
            assert_eq!(world.resource::<RendererPreview>().preset(), preset);
            assert_eq!(requested(world.get_resource(), Mode::Ultra), expected);
            assert_eq!(
                scene_preset(world.get_resource(), world.get_resource()),
                label(Some(expected))
            );
        }
        reset(&mut world);
        assert_eq!(
            requested(world.get_resource(), Mode::Balanced),
            Mode::Balanced
        );
        assert_eq!(world.resource::<crate::input::ControlSettings>(), &game);
        assert!(
            world.resource::<RendererPreview>().current
                == world.resource::<RendererPreview>().saved
        );
    }

    #[test]
    fn brightness_updates_live_and_reset_restores_the_native_default() {
        let mut world = preview_world();
        for (value, expected) in [(1.1, 1.1), (0., 0.5), (2., 1.5), (f32::NAN, 0.9)] {
            set_brightness(&mut world, value);
            assert_eq!(
                world.resource::<NativeDisplaySettings>().brightness,
                expected
            );
        }
        set_brightness(&mut world, 1.3);
        reset(&mut world);
        assert_eq!(world.resource::<NativeDisplaySettings>().brightness, 0.9);
    }
}
