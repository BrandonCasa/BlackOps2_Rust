//! Shared layout for authored Origins components and their native drawers.
use bevy::prelude::*;
use renzora_editor_api::{FieldDef, FieldType, FieldValue, InspectorEntry};
use renzora_ui::{
    font::{EmberFonts, ui_font},
    inspector::fill_control,
    theme::{rgb, value_text},
    widgets::search_input,
};

pub(super) fn section(
    type_id: &'static str,
    display_name: &'static str,
    icon: &'static str,
    has_fn: fn(&World, Entity) -> bool,
    fields: Vec<FieldDef>,
) -> InspectorEntry {
    InspectorEntry {
        type_id,
        display_name,
        icon,
        category: "Origins",
        has_fn,
        add_fn: None,
        remove_fn: None,
        is_enabled_fn: None,
        set_enabled_fn: None,
        fields,
    }
}

pub(super) fn read_only(
    name: &'static str,
    get_fn: fn(&World, Entity) -> Option<FieldValue>,
) -> FieldDef {
    FieldDef {
        name,
        field_type: FieldType::ReadOnly,
        get_fn,
        set_fn: |_, _, _| {},
    }
}

pub(super) fn column(commands: &mut Commands, children: &[Entity]) -> Entity {
    commands
        .spawn(Node {
            width: percent(100.),
            min_width: px(0.),
            flex_direction: FlexDirection::Column,
            row_gap: px(5.),
            ..default()
        })
        .add_children(children)
        .id()
}

pub(super) fn search_row(
    commands: &mut Commands,
    fonts: &EmberFonts,
    hint: &str,
) -> (Entity, Entity) {
    let input = search_input(commands, fonts, hint, "");
    fill_control(commands, input);
    let row = commands
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: px(4.),
            min_width: px(0.),
            ..default()
        })
        .add_child(input)
        .id();
    (row, input)
}

pub(super) fn text(commands: &mut Commands, fonts: &EmberFonts, label: &str) -> Entity {
    commands
        .spawn((
            Text::new(label),
            ui_font(&fonts.ui, 11.),
            TextColor(rgb(value_text())),
        ))
        .id()
}
