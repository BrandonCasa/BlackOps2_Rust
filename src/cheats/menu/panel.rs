//! The sandbox uses a single scrolling action list. Navigation, search and
//! feedback stay in view even when a weapon name needs more than one line.
use super::*;
use bevy::{
    input_focus::{AutoFocus, tab_navigation::TabGroup},
    text::{LineHeight, TextCursorStyle},
    ui_widgets::{Button, ControlOrientation, ScrollArea, Scrollbar, ScrollbarThumb, TextInput},
};

pub(super) const AMBER: Color = Color::srgb(1., 0.64, 0.22);
pub(super) const MUTED: Color = Color::srgb(0.72, 0.75, 0.78);
pub(super) const ACTIVE: Color = Color::srgb(0.49, 0.96, 0.77);
pub(super) const ROW: Color = Color::srgb(0.11, 0.125, 0.14);
pub(super) const EDGE: Color = Color::srgb(0.24, 0.265, 0.29);

fn units(value: f32) -> Val {
    Val::VMin(value / 7.2)
}

fn font(handle: &Handle<Font>, size: f32) -> TextFont {
    TextFont::from_font_size(FontSize::VMin(size / 7.2)).with_font(handle.clone())
}

fn text(label: impl Into<String>, size: f32, color: Color, face: &Handle<Font>) -> impl Bundle {
    (
        Text::new(label),
        font(face, size),
        LineHeight::RelativeToFont(1.05),
        TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
        TextColor(color),
        Pickable::IGNORE,
    )
}

fn strip() -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: units(12.),
        flex_shrink: 0.,
        ..default()
    }
}

fn button(click: Click, tab: i32, node: Node) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Choice(click),
        TabIndex(tab),
        Node {
            padding: UiRect::axes(units(12.), units(6.)),
            border: UiRect::all(px(1.)),
            justify_content: JustifyContent::SpaceBetween,
            ..node
        },
        BackgroundColor(ROW),
        BorderColor::all(EDGE),
    )
}

pub(super) fn spawn(
    commands: &mut Commands,
    camera: Entity,
    map: crate::maps::MapId,
    category: Category,
    rows: Vec<(String, Action)>,
    face: &Handle<Font>,
) {
    let root = commands
        .spawn((
            MenuRoot,
            UiTargetCamera(camera),
            GlobalZIndex(200),
            TabGroup::modal(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100.),
                height: percent(100.),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.014, 0.02, 0.76)),
        ))
        .id();
    let panel = commands
        .spawn((
            ChildOf(root),
            Node {
                width: percent(94.),
                max_width: units(900.),
                height: percent(92.),
                max_height: units(960.),
                padding: UiRect::axes(units(20.), units(14.)),
                flex_direction: FlexDirection::Column,
                row_gap: units(10.),
                border: UiRect::top(units(3.)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.049, 0.057, 0.068)),
            BorderColor::all(AMBER),
        ))
        .id();
    commands.spawn((
        ChildOf(panel),
        strip(),
        children![
            text(map.title().to_uppercase(), 31., AMBER, face),
            text("CHEAT MENU", 31., Color::WHITE, face),
            (
                Summary,
                text("", 18., ACTIVE, face),
                Node {
                    margin: UiRect::left(Val::Auto),
                    ..default()
                }
            ),
            (
                button(Click::Close, 0, strip()),
                children![
                    text("Close", 19., Color::WHITE, face),
                    text("ESC", 16., MUTED, face)
                ]
            )
        ],
    ));
    commands
        .spawn((
            ChildOf(panel),
            Node {
                column_gap: units(5.),
                align_items: AlignItems::Stretch,
                ..strip()
            },
        ))
        .with_children(|tabs| {
            for (index, tab) in Category::ALL.into_iter().enumerate() {
                let color = if category == tab { AMBER } else { Color::WHITE };
                tabs.spawn((
                    button(
                        Click::Category(tab),
                        index as i32 + 1,
                        Node {
                            flex_basis: px(0.),
                            flex_grow: 1.,
                            min_width: px(0.),
                            min_height: units(44.),
                            column_gap: units(6.),
                            ..strip()
                        },
                    ),
                    children![
                        text(tab.title(), 20., color, face),
                        (
                            text(format!("CTRL+{}", index + 1), 16., MUTED, face),
                            Node {
                                flex_shrink: 0.,
                                ..default()
                            },
                        )
                    ],
                ));
            }
        });
    commands.spawn((
        ChildOf(panel),
        strip(),
        children![
            text("Search", 20., Color::WHITE, face),
            (
                Search,
                AutoFocus,
                TextInput,
                EditableText {
                    allow_newlines: false,
                    ..default()
                },
                TextLayout::no_wrap(),
                TextCursorStyle {
                    color: AMBER,
                    selection_color: Color::srgb(0.43, 0.26, 0.10),
                    unfocused_selection_color: Color::srgb(0.19, 0.22, 0.26),
                    ..default()
                },
                TabIndex(4),
                font(face, 21.),
                TextColor(Color::WHITE),
                Node {
                    height: units(42.),
                    flex_grow: 1.,
                    min_width: px(0.),
                    padding: UiRect::axes(units(10.), units(5.)),
                    border: UiRect::all(px(1.)),
                    ..default()
                },
                BorderColor::all(EDGE),
                BackgroundColor(Color::srgb(0.025, 0.031, 0.038)),
            ),
            (
                Clear,
                button(
                    Click::Clear,
                    -1,
                    Node {
                        display: Display::None,
                        ..strip()
                    }
                ),
                children![text("Clear", 18., AMBER, face)]
            ),
            (
                ResultCount,
                text(format!("{} results", rows.len()), 18., MUTED, face)
            ),
        ],
    ));
    let frame = commands
        .spawn((
            ChildOf(panel),
            Node {
                flex_grow: 1.,
                flex_basis: px(0.),
                min_height: px(0.),
                column_gap: units(8.),
                ..default()
            },
        ))
        .id();
    let scroll = commands
        .spawn((
            ChildOf(frame),
            List,
            ScrollArea,
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.,
                flex_basis: px(0.),
                min_width: px(0.),
                overflow: Overflow::scroll_y(),
                row_gap: units(4.),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(scroll),
        NoResults,
        text(
            "No matches. Clear the search or try another tab.",
            21.,
            MUTED,
            face,
        ),
        Node {
            display: Display::None,
            padding: UiRect::all(units(18.)),
            ..default()
        },
    ));
    for (index, (label, action)) in rows.into_iter().enumerate() {
        let detail = match &action {
            Action::Weapon(id) => id.strip_prefix("weapon.").unwrap_or(id),
            Action::Spawn(tools::Spawn::Enemy { .. }) => "Enemy",
            Action::Spawn(tools::Spawn::Powerup(_)) => "Power-up",
            Action::Spawn(tools::Spawn::MysteryBox) => "Station",
            _ => "",
        };
        let detail = detail.to_owned();
        let id = match &action {
            Action::Weapon(id) => id.as_str(),
            Action::Spawn(tools::Spawn::Enemy { id, .. } | tools::Spawn::Powerup(id)) => {
                id.as_str()
            }
            _ => "",
        };
        let click = Click::Action(action.clone());
        commands
            .spawn((
                ChildOf(scroll),
                button(
                    click,
                    10 + index as i32,
                    Node {
                        min_height: units(46.5),
                        ..strip()
                    },
                ),
                Row {
                    index,
                    search: search_key(&format!("{label} {id} {detail}")),
                },
            ))
            .with_children(|row| {
                row.spawn((
                    Pickable::IGNORE,
                    Node {
                        flex_grow: 1.,
                        min_width: px(0.),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                ))
                .with_children(|name| {
                    name.spawn(text(label, 22., Color::WHITE, face));
                    if !detail.is_empty() {
                        name.spawn(text(detail, 16., MUTED, face));
                    }
                });
                row.spawn((
                    Badge(action),
                    text("", 17., MUTED, face),
                    Node {
                        flex_shrink: 0.,
                        padding: UiRect::axes(units(10.), units(3.)),
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                ));
            });
    }
    commands.spawn((
        ChildOf(frame),
        Node {
            width: units(14.),
            flex_shrink: 0.,
            ..default()
        },
        Scrollbar::new(scroll, ControlOrientation::Vertical, 24.),
        BackgroundColor(ROW),
        children![(
            ScrollbarThumb::default(),
            Hovered::default(),
            BackgroundColor(Color::srgb(0.54, 0.56, 0.58))
        )],
    ));
    commands.spawn((
        ChildOf(panel),
        Notice,
        text("", 18., AMBER, face),
        Node {
            display: Display::None,
            flex_shrink: 0.,
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(panel),
        Node {
            justify_content: JustifyContent::SpaceBetween,
            ..strip()
        },
        children![
            text("CTRL + F   Search", 17., MUTED, face),
            text("UP / DOWN   Navigate", 17., MUTED, face),
            text("ENTER   Select", 17., MUTED, face),
            text("F1   Close", 17., MUTED, face),
        ],
    ));
}
