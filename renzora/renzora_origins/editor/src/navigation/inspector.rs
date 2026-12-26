//! Native drawer so a lookup can stay entirely inside the widget. Alpha8
//! records every declarative String field change on the document undo stack.
use super::*;
use crate::inspector::{column, search_row, section, text};
use renzora_editor_api::EditorCommands;
use renzora_ui::{
    UiInteraction, UiInteractionReactions,
    inspector::inspector_body,
    reactive::{bind_display, tracked::bind_text},
    widgets::{EmberTextInput, HoverTooltip, icon_button, icon_label_button},
};

const ID: &str = "origins.zombie_paths";

pub(super) fn install(app: &mut App) {
    app.register_inspector(section(
        ID,
        "Zombie Paths",
        "path",
        |world, entity| world.get::<LevelPreview>(entity).is_some(),
        Vec::new(),
    ))
    .register_native_inspector_ui(ID, drawer)
    .add_systems(Update, click.in_set(UiInteractionReactions));
}

#[derive(Clone, Copy)]
enum Action {
    Find(Entity),
    Edit,
    Restore,
}

#[derive(Component, Clone, Copy)]
struct PathButton {
    level: Entity,
    action: Action,
}

fn drawer(world: &mut World, level: Entity) -> Entity {
    inspector_body(world, |commands, fonts| {
        let edits = text(commands, fonts, "");
        bind_text(commands, edits, move |world| {
            world
                .get::<ZombiePaths>(level)
                .map_or_else(|| "Original routes".into(), ZombiePaths::summary)
        });

        let (row, input) = search_row(commands, fonts, "Node ID or number");
        commands.entity(input).insert((
            Name::new("Zombie node ID"),
            HoverTooltip::new("Enter 2206 or a full ID such as node.editor.000001"),
        ));
        let go = icon_button(commands, fonts, "crosshair");
        commands.entity(go).insert((
            Name::new("Frame zombie node by ID"),
            HoverTooltip::new("Frame zombie node by ID"),
            PathButton {
                level,
                action: Action::Find(input),
            },
        ));
        commands.entity(row).add_child(go);
        let edit = icon_label_button(commands, fonts, "path", "Edit zombie paths");
        commands.entity(edit).insert(PathButton {
            level,
            action: Action::Edit,
        });
        let reset = icon_label_button(
            commands,
            fonts,
            "arrow-counter-clockwise",
            "Restore original paths",
        );
        commands.entity(reset).insert(PathButton {
            level,
            action: Action::Restore,
        });
        bind_display(commands, row, available);
        bind_display(commands, edit, available);
        bind_display(commands, reset, move |w| {
            available(w) && w.get::<ZombiePaths>(level).is_some()
        });
        column(commands, &[edits, row, edit, reset])
    })
}

fn click(
    actions: Query<(&UiInteraction, &PathButton), Changed<UiInteraction>>,
    inputs: Query<&EmberTextInput>,
    queue: Option<Res<EditorCommands>>,
) {
    let Some(queue) = queue else { return };
    for (interaction, &PathButton { level, action }) in &actions {
        if *interaction != UiInteraction::Pressed {
            continue;
        }
        let query = match action {
            Action::Find(input) => {
                let Ok(field) = inputs.get(input) else {
                    continue;
                };
                Some(field.value.clone())
            }
            _ => None,
        };
        queue.push(move |world: &mut World| {
            if world.get::<LevelPreview>(level).is_none() || !available(world) {
                return;
            }
            match action {
                Action::Edit => toggle(world),
                Action::Restore => restore(world, level),
                Action::Find(_) => {
                    if let Err(reason) = begin(world, query.as_deref()) {
                        warn_user(world, reason);
                    }
                }
            }
        });
    }
}

// Never infer a graph index or choose the first of two matching suffixes.
// Resolve *before* clearing entity selection so a typo leaves the field open.
pub(super) fn resolve<'a>(
    query: &str,
    ids: impl Iterator<Item = &'a str>,
) -> Result<String, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("Enter a node number or full ID first".into());
    }
    let numeric = query.bytes().all(|c| c.is_ascii_digit());
    let mut matches = ids.filter(|id| {
        if !numeric {
            return *id == query;
        }
        id.strip_prefix("node.native.")
            .or_else(|| id.strip_prefix("node.editor."))
            .is_some_and(|n| {
                !n.is_empty()
                    && n.bytes().all(|c| c.is_ascii_digit())
                    && n.trim_start_matches('0') == query.trim_start_matches('0')
            })
    });
    let first = matches
        .next()
        .ok_or("No matching zombie node. Try 2206 or a full node ID.")?;
    if let Some(other) = matches.next() {
        return Err(format!(
            "Matches {first} and {other}. Enter the full node ID."
        ));
    }
    Ok(first.to_owned())
}
