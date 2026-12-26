//! Keep browsing on the search widget. Alpha8 records declarative inspector
//! field changes in scene history, even when they only select a list item.
use super::{editing, label};
use bevy::prelude::*;
use renzora_editor_api::{AppEditorExt, EditorCommands, EditorSelection, InspectorEntry};
use renzora_origins::{LevelPreview, SourceMesh};
use renzora_ui::{
    UiInteraction, UiInteractionReactions,
    font::ui_font,
    inspector::{fill_control, inspector_body},
    reactive::bind_display,
    theme::{rgb, value_text},
    widgets::{EmberTextInput, HoverTooltip, icon_button, icon_label_button, search_input},
};

const ID: &str = "origins.restore_source";

pub(super) fn install(app: &mut App) {
    app.register_inspector(InspectorEntry {
        type_id: ID,
        display_name: "Deleted Meshes",
        icon: "trash",
        category: "Origins",
        has_fn: |w, level| {
            w.get::<LevelPreview>(level).is_some() && !SourceMesh::deleted(w, level).is_empty()
        },
        add_fn: None,
        remove_fn: None,
        is_enabled_fn: None,
        set_enabled_fn: None,
        fields: vec![],
    })
    .register_native_inspector_ui(ID, drawer)
    .add_systems(
        Update,
        (click, refresh)
            .chain()
            .in_set(UiInteractionReactions)
            .run_if(any_with_component::<Search>),
    );
}

#[derive(Component)]
struct Search {
    level: Entity,
    revision: (Option<u32>, Option<u32>),
    query: String,
    matches: Vec<SourceMesh>,
    index: usize,
}

impl Search {
    fn new(world: &World, level: Entity, query: &str) -> Self {
        let matches = filter(SourceMesh::deleted(world, level), query, |key| {
            key.source_name(world, level)
        });
        Self {
            level,
            revision: SourceMesh::deleted_revision(world, level),
            query: query.to_owned(),
            matches,
            index: 0,
        }
    }

    fn selected(&self) -> Option<SourceMesh> {
        self.matches.get(self.index).copied()
    }

    fn current(&self, world: &World, text: &str) -> bool {
        self.query == text && self.revision == SourceMesh::deleted_revision(world, self.level)
    }

    fn summary(&self, world: &World) -> String {
        if self.revision.1.is_none() {
            return "Loading map meshes…".into();
        }
        let Some(key) = self.selected() else {
            return "No matching deleted mesh".into();
        };
        let name = key
            .source_name(world, self.level)
            .unwrap_or("Missing from export");
        format!(
            "{} of {} · {}\n{name}",
            self.index + 1,
            self.matches.len(),
            label(key)
        )
    }
}

fn filter<'a>(
    deleted: &[SourceMesh],
    text: &str,
    name: impl Fn(SourceMesh) -> Option<&'a str>,
) -> Vec<SourceMesh> {
    let text = text.trim();
    let number = text.parse::<u32>().ok();
    deleted
        .iter()
        .rev()
        .copied()
        .filter(|&key| {
            let (SourceMesh::Model(index) | SourceMesh::Surface(index)) = key else {
                return false;
            };
            if let Some(number) = number {
                return index == number;
            }
            text.is_empty()
                || name(key).is_some_and(|s| {
                    s.as_bytes()
                        .windows(text.len())
                        .any(|w| w.eq_ignore_ascii_case(text.as_bytes()))
                })
        })
        .collect()
}

#[derive(Component, Clone, Copy)]
enum Action {
    Previous(Entity),
    Next(Entity),
    Restore(Entity),
}

#[derive(Component)]
struct Caption(Entity);

fn drawer(world: &mut World, level: Entity) -> Entity {
    let search = Search::new(world, level, "");
    inspector_body(world, |commands, fonts| {
        let root = commands
            .spawn(Node {
                width: Val::Percent(100.),
                min_width: Val::Px(0.),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.),
                ..default()
            })
            .id();
        let row = commands
            .spawn(Node {
                min_width: Val::Px(0.),
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.),
                ..default()
            })
            .id();
        let input = search_input(commands, fonts, "Mesh name or index", "");
        fill_control(commands, input);
        commands
            .entity(input)
            .insert((search, Name::new("Find deleted mesh")));
        commands.entity(row).add_child(input);
        for (icon, tip, action) in [
            ("caret-left", "Previous match", Action::Previous(input)),
            ("caret-right", "Next match", Action::Next(input)),
        ] {
            let button = icon_button(commands, fonts, icon);
            commands
                .entity(button)
                .insert((action, HoverTooltip::new(tip)));
            bind_display(commands, button, move |w| {
                w.get::<Search>(input).is_some_and(|s| s.matches.len() > 1)
            });
            commands.entity(row).add_child(button);
        }
        let status = commands
            .spawn((
                Text::new(""),
                ui_font(&fonts.ui, 11.),
                TextColor(rgb(value_text())),
            ))
            .id();
        commands.entity(input).insert(Caption(status));
        let restore = icon_label_button(
            commands,
            fonts,
            "arrow-counter-clockwise",
            "Restore from export",
        );
        commands.entity(restore).insert(Action::Restore(input));
        bind_display(commands, restore, move |w| {
            editing(w)
                && w.get::<Search>(input)
                    .and_then(Search::selected)
                    .and_then(|key| key.source_name(w, level))
                    .is_some()
        });
        commands.entity(root).add_children(&[row, status, restore]);
        root
    })
}

fn refresh(
    world: &World,
    mut commands: Commands,
    inputs: Query<(Entity, &EmberTextInput, Ref<Search>, &Caption)>,
) {
    for (input, field, search, caption) in &inputs {
        if search.current(world, &field.value) {
            if search.is_changed() {
                commands
                    .entity(caption.0)
                    .try_insert(Text::new(search.summary(world)));
            }
            continue;
        }
        let mut next = Search::new(world, search.level, &field.value);
        if field.value == search.query
            && let Some(key) = search.selected()
        {
            next.index = next
                .matches
                .iter()
                .position(|&item| item == key)
                .unwrap_or(0);
        }
        commands
            .entity(caption.0)
            .try_insert(Text::new(next.summary(world)));
        commands.entity(input).try_insert(next);
    }
}

fn click(
    actions: Query<(&UiInteraction, &Action), Changed<UiInteraction>>,
    mut inputs: Query<&mut Search>,
    queue: Option<Res<EditorCommands>>,
) {
    for (interaction, &action) in &actions {
        if *interaction != UiInteraction::Pressed {
            continue;
        }
        let (Action::Previous(input) | Action::Next(input) | Action::Restore(input)) = action;
        let Ok(mut search) = inputs.get_mut(input) else {
            continue;
        };
        let Some(key) = search.selected() else {
            continue;
        };
        let count = search.matches.len();
        match action {
            Action::Previous(_) => search.index = (search.index + count - 1) % count,
            Action::Next(_) => search.index = (search.index + 1) % count,
            Action::Restore(_) => {
                if let Some(queue) = &queue {
                    queue.push(move |world| restore(world, input, key));
                }
            }
        }
    }
}

fn restore(world: &mut World, input: Entity, key: SourceMesh) {
    let Some(search) = world.get::<Search>(input) else {
        return;
    };
    let Some(field) = world.get::<EmberTextInput>(input) else {
        return;
    };
    let level = search.level;
    if editing(world)
        && world.get::<LevelPreview>(level).is_some()
        && search.current(world, &field.value)
        && search.selected() == Some(key)
        && let Some(entity) = key.restore(world, level)
    {
        renzora_undo::record_spawned(world, &[entity], "Restore deleted map mesh");
        world.resource::<EditorSelection>().set(Some(entity));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SourceMesh::{Model, Surface};
    use renzora_shell_api::undo::{UndoStacks, undo_once};

    #[test]
    fn search_finds_names_and_exact_source_indices_in_reverse_deletion_order() {
        let keys = [Model(17), Model(117), Surface(17)];
        let name = |key| match key {
            Model(17) => Some("Portable_Lantern"),
            Model(117) => Some("wall_lantern"),
            _ => None,
        };
        assert_eq!(filter(&keys, " 0017 ", name), [Surface(17), Model(17)]);
        assert_eq!(filter(&keys, "LANTERN", name), [Model(117), Model(17)]);
        assert_eq!(
            filter(&keys, "", name),
            [Surface(17), Model(117), Model(17)]
        );
        assert!(filter(&keys, "barrel", name).is_empty());
    }

    #[test]
    fn browsing_wraps_without_changing_scene_or_undo_history() {
        let mut app = App::new();
        app.init_resource::<EditorCommands>()
            .init_resource::<UndoStacks>()
            .add_systems(Update, click);
        let world = app.world_mut();
        let level = world.spawn(LevelPreview).id();
        let mut search = Search::new(world, level, "");
        search.matches = vec![Model(7), Surface(9)];
        let input = world.spawn(search).id();
        for (action, expected) in [
            (Action::Previous(input), Surface(9)),
            (Action::Next(input), Model(7)),
        ] {
            app.world_mut().spawn((UiInteraction::Pressed, action));
            app.update();
            assert_eq!(
                app.world().get::<Search>(input).unwrap().selected(),
                Some(expected)
            );
        }
        assert!(app.world().resource::<EditorCommands>().is_empty());
        assert!(!app.world().resource::<UndoStacks>().scene_edited);
        assert!(!undo_once(app.world_mut()));
    }
}
