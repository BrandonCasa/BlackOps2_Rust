//! Local preview controls on the authored map root. Renzora owns the Play
//! transition, including the scene save, the Game panel and the child process.

use bevy::prelude::*;
use renzora_editor_api::{AppEditorExt, FieldDef, FieldType, FieldValue, InspectorEntry};
use renzora_origins::{
    LevelPreview,
    preview::{self, RendererPreview},
};
use renzora_project_api::{CurrentProject, LiveLinkEndpoint, PlayModeState};

pub(super) fn install(app: &mut App) {
    app.register_inspector(InspectorEntry {
        type_id: "origins.renderer_preview",
        display_name: "Origins Preview",
        icon: "eye",
        category: "Origins",
        has_fn: |world, entity| world.get::<LevelPreview>(entity).is_some(),
        add_fn: None,
        remove_fn: None,
        is_enabled_fn: None,
        set_enabled_fn: None,
        fields: vec![
            FieldDef {
                name: "Active RT",
                field_type: FieldType::ReadOnly,
                get_fn: |world, _| {
                    let active = if !world.contains_resource::<RendererPreview>() {
                        "Open with --project".into()
                    } else if !preview::supports_ray_tracing(world) {
                        "Off (unsupported)".into()
                    } else if launch_override() {
                        format!("{} (launch override)", preview::active_preset())
                    } else {
                        preview::active_preset().into()
                    };
                    Some(FieldValue::ReadOnly(active))
                },
                set_fn: |_, _, _| {},
            },
            FieldDef {
                name: "Preview RT",
                field_type: FieldType::CheckedEnum {
                    options: preview::PRESETS,
                    warning: preset_warning,
                },
                get_fn: |world, _| {
                    let preview = world.get_resource::<RendererPreview>()?;
                    Some(FieldValue::Enum(preview.preset().into()))
                },
                set_fn: |world, _, value| {
                    if let FieldValue::Enum(preset) = value {
                        preview::set_preset(world, &preset);
                    }
                },
            },
            FieldDef {
                name: "Viewport RT",
                field_type: FieldType::ReadOnly,
                get_fn: |world, _| {
                    world.get_resource::<RendererPreview>()?;
                    Some(FieldValue::ReadOnly(if launch_override() {
                        "ORIGINS_RENDERER".into()
                    } else {
                        "Reopen editor to apply".into()
                    }))
                },
                set_fn: |_, _, _| {},
            },
            FieldDef {
                name: "Brightness",
                field_type: FieldType::Float {
                    speed: 0.01,
                    min: 0.5,
                    max: 1.5,
                },
                get_fn: |world, _| {
                    let preview = world.get_resource::<RendererPreview>()?;
                    Some(FieldValue::Float(preview.brightness()))
                },
                set_fn: |world, _, value| {
                    if let FieldValue::Float(brightness) = value {
                        preview::set_brightness(world, brightness);
                    }
                },
            },
            FieldDef {
                name: "Play Current Scene",
                field_type: FieldType::Button {
                    icon: "play-circle",
                },
                get_fn: |world, _| {
                    (!world.contains_resource::<RendererPreview>())
                        .then_some(FieldValue::Bool(false))
                },
                set_fn: |world, _, _| {
                    if let Err(reason) = play_current_scene(world) {
                        renzora_log_api::console_warn("Origins Preview", reason);
                    }
                },
            },
            FieldDef {
                name: "Reset Preview",
                field_type: FieldType::Button {
                    icon: "arrow-counter-clockwise",
                },
                get_fn: |world, _| {
                    (!world.contains_resource::<RendererPreview>())
                        .then_some(FieldValue::Bool(false))
                },
                set_fn: |world, _, _| preview::reset(world),
            },
            FieldDef {
                name: "Game panel",
                field_type: FieldType::ReadOnly,
                get_fn: |world, _| {
                    let preview = world.get_resource::<RendererPreview>()?;
                    let status = if preview.error().is_some() {
                        "Preview save failed"
                    } else if !world.contains_resource::<LiveLinkEndpoint>() {
                        "Live link unavailable"
                    } else {
                        "Applies on scene play"
                    };
                    Some(FieldValue::ReadOnly(status.into()))
                },
                set_fn: |_, _, _| {},
            },
        ],
    });
}

fn launch_override() -> bool {
    std::env::var("ORIGINS_RENDERER").is_ok()
}

fn preset_warning(world: &World, _: Entity, index: usize) -> Option<String> {
    if launch_override() {
        return Some("ORIGINS_RENDERER takes priority in both the editor and Game panel.".into());
    }
    if index >= 2 && !preview::supports_ray_tracing(world) {
        return Some("Vulkan ray queries or required device limits are unavailable. Ray tracing will stay off.".into());
    }
    None
}

fn play_current_scene(world: &mut World) -> Result<(), &'static str> {
    if !world.contains_resource::<LiveLinkEndpoint>() {
        return Err("The Game panel needs Renzora's live link to use local preview settings.");
    }
    let project = world
        .get_resource::<CurrentProject>()
        .ok_or("Open a project first.")?;
    // Same project-relative path used by the Play Current Scene menu.
    let scene = project
        .config
        .editor_last_scene
        .as_ref()
        .filter(|path| !path.is_empty())
        .unwrap_or(&project.config.main_scene)
        .clone();
    let mut preview = world
        .get_resource_mut::<RendererPreview>()
        .ok_or("Open the Origins project with --project first.")?;
    if !preview.save() {
        return Err("Could not save this preview. Check the editor settings file and retry.");
    }
    let mut play = world
        .get_resource_mut::<PlayModeState>()
        .ok_or("Play mode is unavailable.")?;
    request_scene(&mut play, scene)
}

fn request_scene(play: &mut PlayModeState, scene: String) -> Result<(), &'static str> {
    // In alpha8 a second Play would stop the current game or simulation.
    if !play.is_editing()
        || play.game_launched
        || play.request_play
        || play.request_stop
        || play.request_simulate
        || play.request_pause
    {
        return Err("Stop the running game or simulation before starting a preview.");
    }
    if scene.is_empty() {
        return Err("Save the scene before starting a preview.");
    }
    play.play_scene = Some(scene);
    play.request_play = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use renzora_project_api::PlayState;

    #[test]
    fn preview_uses_scene_play_and_leaves_an_existing_request_alone() {
        let mut play = PlayModeState::default();
        request_scene(&mut play, "scenes/custom.bsn".into()).unwrap();
        assert!(play.request_play);
        assert!(request_scene(&mut play, "scenes/other.bsn".into()).is_err());
        assert_eq!(play.play_scene.as_deref(), Some("scenes/custom.bsn"));
    }

    #[test]
    fn preview_never_stops_a_running_game_or_simulation() {
        for mut play in [
            PlayModeState {
                game_launched: true,
                ..default()
            },
            PlayModeState {
                state: PlayState::Simulating,
                ..default()
            },
        ] {
            assert!(request_scene(&mut play, "scenes/custom.bsn".into()).is_err());
            assert!(!play.request_play && !play.request_stop && play.play_scene.is_none());
        }
    }
}
