//! Local preview controls on the authored map root. Renzora owns the Play
//! transition, including the scene save, the Game panel and the child process.

use bevy::prelude::*;
use renzora_editor_api::{AppEditorExt, EditorCommands, InspectorEntry};
use renzora_origins::{
    LevelPreview,
    preview::{self, RendererPreview},
};
use renzora_project_api::{CurrentProject, LiveLinkEndpoint, PlayModeState};
use renzora_ui::{
    UiInteraction, UiInteractionReactions,
    font::ui_font,
    inspector::{inspector_body, inspector_row},
    reactive::tracked::{bind_2way, bind_display, bind_text},
    theme::{rgb, value_text, warn_amber},
    widgets::{DragRange, drag_value, dropdown_with_warnings, icon_label_button},
};

const ID: &str = "origins.renderer_preview";

pub(super) fn install(app: &mut App) {
    // Alpha8 records declarative field changes against the focused document.
    // These settings belong to the local project preferences, including Reset.
    app.register_inspector(InspectorEntry {
        type_id: ID,
        display_name: "Origins Preview",
        icon: "eye",
        category: "Origins",
        has_fn: |world, entity| world.get::<LevelPreview>(entity).is_some(),
        add_fn: None,
        remove_fn: None,
        is_enabled_fn: None,
        set_enabled_fn: None,
        fields: Vec::new(),
    })
    .register_native_inspector_ui(ID, drawer)
    .add_systems(Update, click.in_set(UiInteractionReactions));
}

fn preset_index(preview: &RendererPreview) -> usize {
    preview::PRESETS
        .iter()
        .position(|&name| name == preview.preset())
        .unwrap_or(0)
}

fn drawer(world: &mut World, level: Entity) -> Entity {
    let initial = world
        .get_resource::<RendererPreview>()
        .map(|p| (preset_index(p), p.brightness()));
    let overridden = std::env::var("ORIGINS_RENDERER").is_ok();
    let supported = preview::supports_ray_tracing(world);
    let active = if !supported {
        "Off (unsupported)".into()
    } else if overridden {
        format!("{} (launch override)", preview::active_preset())
    } else {
        preview::active_preset().to_owned()
    };
    let warning = if overridden {
        Some((
            0,
            "ORIGINS_RENDERER takes priority in both the editor and Game panel.",
        ))
    } else if !supported {
        Some((
            2,
            "Vulkan ray queries or required device limits are unavailable. Ray tracing will stay off.",
        ))
    } else {
        None
    };
    inspector_body(world, |commands, fonts| {
        let text = |commands: &mut Commands, label: &str| {
            commands
                .spawn((
                    Text::new(label),
                    ui_font(&fonts.ui, 11.),
                    TextColor(rgb(value_text())),
                ))
                .id()
        };
        let Some((selected, brightness)) = initial else {
            return text(commands, "Open with --project");
        };
        let root = commands
            .spawn(Node {
                width: percent(100.),
                min_width: px(0.),
                flex_direction: FlexDirection::Column,
                row_gap: px(4.),
                ..default()
            })
            .id();
        let active = text(commands, &active);
        let scene = text(commands, "");
        bind_text(commands, scene, move |world| {
            if !supported {
                "Off".into()
            } else if overridden {
                preview::active_preset().into()
            } else {
                preview::scene_preset(world.untracked()).into()
            }
        });
        let warnings: Vec<_> = (0..preview::PRESETS.len())
            .map(|i| {
                warning
                    .filter(|(first, _)| i >= *first)
                    .map(|(_, reason)| reason.to_owned())
            })
            .collect();
        let preset = dropdown_with_warnings(commands, fonts, preview::PRESETS, &warnings, selected);
        bind_2way(
            commands,
            preset,
            |w| w.get_resource::<RendererPreview>().map_or(0, preset_index),
            move |w, &i: &usize| {
                if w.get::<LevelPreview>(level).is_some()
                    && let Some(name) = preview::PRESETS.get(i)
                {
                    preview::set_preset(w, name);
                }
            },
        );
        let mut rows = vec![
            inspector_row(commands, &fonts.ui, "Active RT", active),
            inspector_row(commands, &fonts.ui, "Preview RT", preset),
            inspector_row(commands, &fonts.ui, "Scene Play RT", scene),
        ];
        if supported && !overridden {
            let note = text(
                commands,
                "Reopen the editor to apply this mode to the viewport.",
            );
            commands.entity(note).insert(TextColor(rgb(warn_amber())));
            bind_display(commands, note, |w| {
                preview::scene_preset(w.untracked()) != preview::active_preset()
            });
            rows.push(note);
        }
        if let Some((first, reason)) = warning {
            let note = text(commands, reason);
            commands.entity(note).insert(TextColor(rgb(warn_amber())));
            bind_display(commands, note, move |w| {
                w.get_resource::<RendererPreview>().is_some_and(|p| {
                    first == 0
                        || (preset_index(p) != 1 && preview::scene_preset(w.untracked()) != "Off")
                })
            });
            rows.push(note);
        }
        let slider = drag_value(commands, &fonts.ui, "", value_text(), brightness, 0.01);
        commands
            .entity(slider)
            .insert(DragRange { min: 0.5, max: 1.5 });
        bind_2way(
            commands,
            slider,
            |w| {
                w.get_resource::<RendererPreview>()
                    .map_or(1., RendererPreview::brightness)
            },
            move |w, &value: &f32| {
                if w.get::<LevelPreview>(level).is_some() {
                    preview::set_brightness(w, value);
                }
            },
        );
        let play = icon_label_button(commands, fonts, "play-circle", "Play Current Scene");
        commands.entity(play).insert(PreviewButton(level, |world| {
            if let Err(reason) = play_current_scene(world) {
                renzora_log_api::console_warn("Origins Preview", reason);
            }
        }));
        let reset = icon_label_button(commands, fonts, "arrow-counter-clockwise", "Reset Preview");
        commands
            .entity(reset)
            .insert(PreviewButton(level, preview::reset));
        let status = text(commands, "");
        bind_text(commands, status, |w| {
            if w.get_resource::<RendererPreview>()
                .is_some_and(|p| p.error().is_some())
            {
                "Preview save failed".into()
            } else if !w.contains_resource::<LiveLinkEndpoint>() {
                "Live link unavailable".into()
            } else {
                "Applies on scene play".into()
            }
        });
        rows.extend([
            inspector_row(commands, &fonts.ui, "Brightness", slider),
            play,
            reset,
            inspector_row(commands, &fonts.ui, "Game panel", status),
        ]);
        commands.entity(root).add_children(&rows);
        root
    })
}

#[derive(Component, Clone, Copy)]
struct PreviewButton(Entity, fn(&mut World));

fn click(
    buttons: Query<(&UiInteraction, &PreviewButton), Changed<UiInteraction>>,
    queue: Option<Res<EditorCommands>>,
) {
    let Some(queue) = queue else { return };
    for (interaction, &PreviewButton(level, action)) in &buttons {
        if *interaction == UiInteraction::Pressed {
            queue.push(move |world: &mut World| {
                if world.get::<LevelPreview>(level).is_some() {
                    action(world);
                }
            });
        }
    }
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
    fn preview_uses_native_controls_without_recording_scene_fields() {
        use renzora_editor_api::{InspectorRegistry, NativeInspectorRegistry};

        let mut app = App::new();
        install(&mut app);
        let world = app.world();
        let entry = world
            .resource::<InspectorRegistry>()
            .iter()
            .find(|e| e.type_id == ID)
            .unwrap();
        assert!(entry.fields.is_empty());
        assert!(
            world
                .resource::<NativeInspectorRegistry>()
                .get(ID)
                .is_some()
        );
    }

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
