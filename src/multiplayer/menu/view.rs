use super::{
    Choice, Field, Loadout, Menu, MenuCommand, Page, Slot, arsenal::catalog, lobby::MatchOption,
    maps, rules::Mode,
};
use crate::{hud::native::rect, input::menu::MenuFont};
use bevy::{
    prelude::*,
    text::{FontSize, LineBreak, LineHeight},
    window::PrimaryWindow,
};

pub(super) const PAGE_SIZE: usize = 10;
pub(super) const ORANGE: Color = Color::srgb(1., 0.54, 0.12);
pub(super) const PALE: Color = Color::srgb(0.82, 0.87, 0.9);
pub(super) const MUTED: Color = Color::srgb(0.58, 0.67, 0.73);
pub(super) const DARK: Color = Color::srgba(0.018, 0.026, 0.034, 0.88);
const RULE: Color = Color::srgba(0.8, 0.9, 1., 0.28);
const SIZE: Vec2 = Vec2::new(1280., 720.);
const LEFT: f32 = 84.;
const WIDTH: f32 = 486.;

#[derive(Component)]
pub(super) struct MenuRoot;

#[derive(Component)]
struct SearchDot(u8);

pub(super) fn install(app: &mut App) {
    crate::maps::dead_air::install_poster(app);
    let face = app
        .world_mut()
        .resource_mut::<Assets<Font>>()
        .add(Font::from_bytes(
            include_bytes!("../../input/fonts/Rajdhani-SemiBold.ttf").to_vec(),
        ));
    app.insert_resource(MenuFont(face))
        .add_systems(Update, search_indicator);
}

fn search_indicator(time: Res<Time<Real>>, mut dots: Query<(&SearchDot, &mut BackgroundColor)>) {
    for (dot, mut color) in &mut dots {
        let phase = time.elapsed_secs() * 5. - f32::from(dot.0);
        color.0 = ORANGE.with_alpha(0.6 + phase.sin() * 0.4);
    }
}

fn factor(window: &Window) -> f32 {
    (window.width() / SIZE.x)
        .min(window.height() / SIZE.y)
        .max(0.01)
}

pub(super) fn scale(windows: Query<&Window, With<PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    if let Ok(window) = windows.single() {
        let value = factor(window);
        if scale.0 != value {
            scale.0 = value;
        }
    }
}

fn layout(menu: &Menu) -> (f32, f32, usize) {
    let (top, stride) = match menu.page {
        Page::Home => (248., 53.),
        Page::Multiplayer | Page::Zombies | Page::Pause => (195., 48.),
        Page::Quit | Page::Leave | Page::Campaign | Page::Prestige => (282., 52.),
        _ => (155., 43.),
    };
    (top, stride, menu.first_row)
}

pub(super) fn pointer(window: &Window, cursor: Vec2, menu: &Menu) -> Option<(usize, MenuCommand)> {
    let point =
        (cursor - Vec2::new(window.width(), window.height()) * 0.5) / factor(window) + SIZE * 0.5;
    hit(point, menu)
}

fn hit(point: Vec2, menu: &Menu) -> Option<(usize, MenuCommand)> {
    if (654. ..=695.).contains(&point.y) {
        if (LEFT..=243.).contains(&point.x) {
            return Some((menu.selected, MenuCommand::Select));
        }
        if (252. ..=389.).contains(&point.x) {
            return Some((menu.selected, MenuCommand::Back));
        }
    }
    let (top, stride, start) = layout(menu);
    if point.x < LEFT || point.x > LEFT + WIDTH || point.y < top {
        return None;
    }
    let index = ((point.y - top) / stride) as usize;
    if index >= PAGE_SIZE {
        return None;
    }
    let row = menu.rows.get(start + index)?;
    let command = if row.adjustable() && (LEFT + 228. ..=LEFT + 268.).contains(&point.x) {
        MenuCommand::Left
    } else if row.adjustable() && point.x >= LEFT + WIDTH - 40. {
        MenuCommand::Right
    } else {
        MenuCommand::Select
    };
    Some((start + index, command))
}

pub(super) fn canvas() -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    }
}

#[test]
fn pointer_adjusts_slider_rows_and_respects_the_scroll_offset() {
    let mut menu = Menu::new(Default::default(), false, false, None);
    menu.open(Page::Audio);
    menu.refresh(&Default::default());
    let (y, stride, _) = layout(&menu);
    let center = y + stride * 0.5;
    assert!(matches!(
        hit(Vec2::new(LEFT + 247., center), &menu),
        Some((0, MenuCommand::Left))
    ));
    assert!(matches!(
        hit(Vec2::new(LEFT + WIDTH - 20., center), &menu),
        Some((0, MenuCommand::Right))
    ));
    assert!(matches!(
        hit(Vec2::new(283., 672.), &menu),
        Some((0, MenuCommand::Back))
    ));
    menu.open(Page::Maps);
    menu.selected = PAGE_SIZE + 4;
    menu.refresh(&Default::default());
    let (y, _, _) = layout(&menu);
    assert!(matches!(
        hit(Vec2::new(LEFT + WIDTH - 20., y + 3.), &menu),
        Some((5, MenuCommand::Select))
    ));
    assert!(hit(Vec2::ZERO, &menu).is_none());
}

pub(super) fn frame() -> Node {
    Node {
        width: px(SIZE.x),
        height: px(SIZE.y),
        flex_shrink: 0.,
        ..default()
    }
}

pub(super) fn label(
    font: &MenuFont,
    value: impl Into<String>,
    size: f32,
    color: Color,
) -> impl Bundle {
    (
        Text::new(value),
        TextFont::from_font_size(FontSize::Px(size)).with_font(font.0.clone()),
        LineHeight::RelativeToFont(1.05),
        TextColor(color),
        TextLayout::no_wrap(),
        Pickable::IGNORE,
    )
}

pub(super) fn sprite(server: &AssetServer, path: impl Into<String>, color: Color) -> ImageNode {
    ImageNode {
        image: server.load(format!("library://{}", path.into())),
        image_mode: NodeImageMode::Stretch,
        color,
        ..default()
    }
}

pub(super) fn icon(server: &AssetServer, name: &str, color: Color) -> ImageNode {
    sprite(server, format!("multiplayer/ui/{name}.svg"), color)
}

pub(super) fn draw(
    mut commands: Commands,
    menu: Res<Menu>,
    face: Res<MenuFont>,
    server: Res<AssetServer>,
    root: Query<Entity, With<MenuRoot>>,
) {
    if !menu.is_changed() {
        return;
    }
    for entity in &root {
        commands.entity(entity).despawn();
    }
    if menu.page == Page::Playing {
        return;
    }
    let background = if menu.in_match {
        Color::srgba(0., 0., 0., 0.64)
    } else {
        Color::BLACK
    };
    commands
        .spawn((
            MenuRoot,
            GlobalZIndex(120),
            canvas(),
            BackgroundColor(background),
        ))
        .with_children(|root| {
            root.spawn(frame()).with_children(|parent| {
                let ui = Screen {
                    menu: &menu,
                    face: &face,
                    server: &server,
                };
                ui.header(parent);
                ui.choices(parent);
                ui.preview(parent);
                ui.footer(parent);
                ui.overlay(parent);
            });
        });
}

struct Screen<'a> {
    menu: &'a Menu,
    face: &'a MenuFont,
    server: &'a AssetServer,
}

impl Screen<'_> {
    fn text(
        &self,
        parent: &mut ChildSpawnerCommands,
        text: impl Into<String>,
        size: f32,
        color: Color,
        node: Node,
    ) {
        parent.spawn((label(self.face, text, size, color), node));
    }

    fn right(
        &self,
        parent: &mut ChildSpawnerCommands,
        text: impl Into<String>,
        size: f32,
        color: Color,
        node: Node,
    ) {
        parent
            .spawn((label(self.face, text, size, color), node))
            .insert(TextLayout::no_wrap().with_justify(Justify::Right));
    }

    fn paragraph(&self, parent: &mut ChildSpawnerCommands, text: &str, color: Color, node: Node) {
        parent
            .spawn((label(self.face, text, 20., color), node))
            .insert(TextLayout::new(Justify::Left, LineBreak::WordOrCharacter));
    }

    fn image(&self, parent: &mut ChildSpawnerCommands, path: &str, node: Node) -> bool {
        if !self.menu.lobby.root.join(path).is_file() {
            return false;
        }
        parent.spawn((sprite(self.server, path, Color::WHITE), node));
        true
    }

    fn header(&self, parent: &mut ChildSpawnerCommands) {
        let menu = self.menu;
        if !menu.in_match {
            let art = if menu.lobby.zombies && menu.page != Page::Home {
                "menu_zm_background_main"
            } else if menu.page == Page::Home {
                "menu_mp_soldiers"
            } else {
                "menu_mp_background_main2"
            };
            parent.spawn((
                rect(0., 0., 1280., 720.),
                BackgroundColor(Color::srgb(0.07, 0.105, 0.14)),
            ));
            self.image(
                parent,
                &format!("multiplayer/ui/{art}.png"),
                rect(0., 0., 1280., 720.),
            );
            parent.spawn((
                rect(0., 0., 1280., 720.),
                BackgroundGradient::from(LinearGradient::to_right(vec![
                    ColorStop::new(Color::srgba(0., 0., 0., 0.86), percent(0)),
                    ColorStop::new(Color::srgba(0., 0., 0., 0.45), percent(37)),
                    ColorStop::new(Color::srgba(0., 0., 0., 0.04), percent(72)),
                    ColorStop::new(Color::srgba(0., 0., 0., 0.35), percent(100)),
                ])),
            ));
        }
        if menu.page == Page::Home {
            if !self.image(
                parent,
                "multiplayer/ui/menu_mp_title_screen.png",
                rect(81., 98., 497., 62.),
            ) {
                self.text(
                    parent,
                    "ORIGINS",
                    62.,
                    Color::WHITE,
                    rect(88., 92., 460., 70.),
                );
            }
            self.text(parent, "MAIN MENU", 19., ORANGE, rect(90., 172., 390., 26.));
        } else {
            let parent_page = menu
                .parents
                .last()
                .map(|(p, _)| *p)
                .unwrap_or(Page::Multiplayer);
            let category = match parent_page {
                Page::Playing => "MULTIPLAYER".into(),
                _ => parent_page.title().to_uppercase(),
            };
            self.text(parent, category, 17., ORANGE, rect(88., 46., 600., 24.));
            let title = match menu.page {
                Page::Class => menu.draft_name.to_uppercase(),
                Page::Classes if menu.in_match => "CHOOSE CLASS".into(),
                page => page.title().to_uppercase(),
            };
            self.text(parent, title, 46., Color::WHITE, rect(86., 68., 720., 56.));
            parent.spawn((rect(86., 129., 1108., 1.), BackgroundColor(RULE)));
            parent.spawn((rect(86., 128., 72., 3.), BackgroundColor(ORANGE)));
        }
        if !menu.in_match {
            parent.spawn((rect(878., 55., 316., 58.), BackgroundColor(DARK)));
            parent.spawn((rect(878., 55., 3., 58.), BackgroundColor(ORANGE)));
            parent.spawn((icon(self.server, "rank", ORANGE), rect(896., 65., 38., 38.)));
            self.text(
                parent,
                short(&menu.player.name, 23),
                21.,
                Color::WHITE,
                rect(950., 62., 236., 25.),
            );
            let progress = &menu.player.profile;
            self.text(
                parent,
                format!(
                    "LV {}    /    {}",
                    progress.level(),
                    progress.rank().to_uppercase()
                ),
                15.,
                MUTED,
                rect(951., 88., 231., 18.),
            );
        }
    }

    fn choices(&self, parent: &mut ChildSpawnerCommands) {
        let menu = self.menu;
        let (top, stride, start) = layout(menu);
        let size = if stride > 50. {
            31.
        } else if stride > 45. {
            26.
        } else {
            22.
        };
        let height = stride - 4.;
        for (index, row) in menu.rows.iter().enumerate().skip(start).take(PAGE_SIZE) {
            let y = top + (index - start) as f32 * stride;
            let selected = menu.selected == index;
            if selected {
                parent.spawn((
                    icon(self.server, "selection", ORANGE),
                    rect(LEFT, y, WIDTH, height),
                ));
            } else {
                parent.spawn((
                    rect(LEFT, y, WIDTH, height),
                    BackgroundGradient::from(LinearGradient::to_right(vec![
                        ColorStop::auto(Color::srgba(0., 0., 0., 0.52)),
                        ColorStop::auto(Color::srgba(0., 0., 0., 0.26)),
                    ])),
                ));
            }
            let ink = if selected { Color::BLACK } else { PALE };
            let inset = if let Some(glyph) = row.icon {
                parent.spawn((
                    icon(self.server, glyph, ink),
                    rect(LEFT + 13., y + (height - 20.) * 0.5, 20., 20.),
                ));
                41.
            } else {
                16.
            };
            let width = if row.value.is_empty() {
                WIDTH - 27.
            } else {
                245.
            };
            let label_text = short(
                &row.label.to_uppercase(),
                if row.value.is_empty() { 34 } else { 25 },
            );
            let label_size = if row.adjustable() && label_text.len() > 22 {
                16.
            } else if !row.value.is_empty() && label_text.len() > 19 {
                18.
            } else {
                size
            };
            self.text(
                parent,
                label_text,
                label_size,
                ink,
                rect(
                    LEFT + inset,
                    y + (height - label_size) * 0.5,
                    width + 16. - inset,
                    height,
                ),
            );
            if !row.value.is_empty() {
                let ink = if selected { Color::BLACK } else { ORANGE };
                let value = short(
                    &row.value.to_uppercase(),
                    if row.adjustable() { 18 } else { 23 },
                );
                let bounds = if row.adjustable() {
                    for (x, angle) in [
                        (LEFT + 243., std::f32::consts::PI),
                        (LEFT + WIDTH - 26., 0.),
                    ] {
                        parent.spawn((
                            icon(self.server, "arrow", ink),
                            rect(x, y + (height - 15.) * 0.5, 10., 15.),
                            UiTransform::from_rotation(Rot2::radians(angle)),
                        ));
                    }
                    rect(LEFT + 262., y + (height - 17.) * 0.5, WIDTH - 303., height)
                } else {
                    rect(LEFT + 244., y + (height - 17.) * 0.5, WIDTH - 260., height)
                };
                self.right(parent, value, 17., ink, bounds);
            }
        }
        if menu.rows.len() > PAGE_SIZE {
            let rail = PAGE_SIZE as f32 * stride - 4.;
            let extent = PAGE_SIZE as f32 / menu.rows.len() as f32 * rail;
            let offset = start as f32 / menu.rows.len() as f32 * rail;
            parent.spawn((
                rect(LEFT + WIDTH + 7., top, 3., rail),
                BackgroundColor(RULE),
            ));
            parent.spawn((
                rect(LEFT + WIDTH + 7., top + offset, 3., extent),
                BackgroundColor(ORANGE),
            ));
        }
    }

    fn map_panel(
        &self,
        parent: &mut ChildSpawnerCommands,
        level: &crate::multiplayer::MapInfo,
        mode: Mode,
        subtitle: String,
    ) {
        panel(parent);
        self.image(
            parent,
            &format!("levels/{}/preview.png", level.id),
            rect(629., 164., 552., 310.5),
        );
        self.text(
            parent,
            level.name.to_uppercase(),
            36.,
            Color::WHITE,
            rect(646., 493., 500., 41.),
        );
        let installed = super::lobby::exported(&self.menu.lobby.root.join("levels").join(level.id));
        let subtitle = if installed {
            &subtitle[..]
        } else {
            "EXPORT REQUIRED"
        };
        self.text(
            parent,
            format!("{}    /    {subtitle}", mode.title().to_uppercase()),
            20.,
            ORANGE,
            rect(647., 539., 510., 30.),
        );
    }

    fn preview(&self, parent: &mut ChildSpawnerCommands) {
        let menu = self.menu;
        let focused = menu.rows.get(menu.selected).map(|row| &row.choice);
        let map = maps()[menu.lobby.map].name;
        let mode = menu.lobby.mode;
        match menu.page {
            Page::Campaign => {
                parent.spawn((rect(617., 260., 576., 166.), BackgroundColor(DARK)));
                parent.spawn((rect(617., 260., 576., 2.), BackgroundColor(ORANGE)));
                let (title, description) = if menu.campaign_installed {
                    (
                        "SINGLE PLAYER",
                        "Launch the installed campaign in a separate window using Steam.",
                    )
                } else {
                    (
                        "CAMPAIGN UNAVAILABLE",
                        "Install the single-player game in your Steam library to launch it here.",
                    )
                };
                self.text(
                    parent,
                    title,
                    30.,
                    Color::WHITE,
                    rect(645., 287., 512., 38.),
                );
                self.paragraph(parent, description, PALE, rect(646., 341., 510., 70.));
            }
            Page::Maps | Page::Private | Page::Rules => {
                let index = match focused {
                    Some(Choice::Match(MatchOption::Map(index))) => *index,
                    _ => menu.lobby.map,
                };
                self.map_panel(
                    parent,
                    &maps()[index],
                    mode,
                    if menu.lobby.bots == 1 {
                        "1 BOT".into()
                    } else {
                        format!("{} BOTS", menu.lobby.bots)
                    },
                );
            }
            Page::Modes | Page::FindMatch => {
                let mode = match focused {
                    Some(Choice::Match(MatchOption::Mode(m))) => *m,
                    _ => mode,
                };
                panel(parent);
                self.image(
                    parent,
                    &format!("multiplayer/ui/playlist_{}.png", playlist(mode)),
                    rect(770., 162., 270., 270.),
                );
                self.text(
                    parent,
                    mode.title().to_uppercase(),
                    33.,
                    Color::WHITE,
                    rect(646., 446., 512., 42.),
                );
                self.paragraph(
                    parent,
                    mode.description(),
                    PALE,
                    rect(647., 495., 500., 66.),
                );
            }
            Page::Search | Page::Browser | Page::Connect => {
                if let Some(Choice::Match(MatchOption::Join(addr))) = focused
                    && let Some(listing) = menu.lobby.listing(*addr)
                    && let Some(level) = maps().iter().find(|map| map.id == listing.lobby.map)
                    && let Some(mode) = Mode::parse(&listing.lobby.mode)
                {
                    self.map_panel(parent, level, mode, format!("{} MS", listing.ping_ms));
                    return;
                }
                panel(parent);
                let title = match menu.page {
                    Page::Search if menu.lobby.searching() => "SEARCHING",
                    Page::Search => "SEARCH STOPPED",
                    Page::Connect => "DIRECT CONNECTION",
                    _ if menu.lobby.zombies => "ZOMBIES SERVERS",
                    _ => "MULTIPLAYER SERVERS",
                };
                self.text(parent, title, 22., PALE, rect(647., 178., 460., 28.));
                parent.spawn((rect(647., 217., 512., 1.), BackgroundColor(RULE)));
                if menu.page == Page::Search && menu.lobby.searching() {
                    for index in 0..3 {
                        parent.spawn((
                            SearchDot(index),
                            rect(1105. + f32::from(index) * 22., 184., 10., 10.),
                            BackgroundColor(ORANGE),
                        ));
                    }
                }
                self.image(
                    parent,
                    "multiplayer/ui/menu_mp_playlist_map.png",
                    rect(647., 240., 512., 265.),
                );
                self.text(
                    parent,
                    match menu.page {
                        Page::Search => mode.title().to_uppercase(),
                        Page::Connect if menu.lobby.zombies => "ZOMBIES".into(),
                        Page::Connect => "MULTIPLAYER".into(),
                        _ => "LOCAL NETWORK".into(),
                    },
                    26.,
                    ORANGE,
                    rect(647., 516., 515., 35.),
                );
            }
            Page::Classes | Page::Class | Page::Items(_) => self.class_panel(parent),
            Page::Streaks | Page::Streak(_) => {
                let reward = match focused {
                    Some(Choice::SetStreak(_, id)) => id,
                    _ => &menu.player.streaks[menu.selected.min(2)],
                };
                let score = catalog()
                    .scorestreaks
                    .iter()
                    .find(|s| s.id == *reward)
                    .map_or(0, |s| s.score);
                panel(parent);
                self.gear(parent, reward, rect(790., 202., 230., 230.));
                self.text(
                    parent,
                    catalog().label(reward).to_uppercase(),
                    33.,
                    Color::WHITE,
                    rect(646., 464., 500., 42.),
                );
                self.text(
                    parent,
                    format!("{} SCORE", score),
                    22.,
                    ORANGE,
                    rect(647., 518., 500., 30.),
                );
            }
            Page::Record | Page::Prestige => {
                let profile = &menu.player.profile;
                let record = menu
                    .record_filter
                    .map_or_else(|| profile.career(), |mode| profile.record(mode));
                panel(parent);
                self.text(
                    parent,
                    format!(
                        "LEVEL {}     /     PRESTIGE {}",
                        profile.level(),
                        profile.prestige
                    ),
                    30.,
                    ORANGE,
                    rect(646., 185., 500., 36.),
                );
                let stats = [
                    ("Career XP", profile.xp),
                    (
                        "XP to next level",
                        profile.next_level_xp().saturating_sub(profile.xp),
                    ),
                    ("Matches", record.matches),
                    ("Wins", record.wins),
                    ("Kills", record.kills),
                    ("Deaths", record.deaths),
                    ("Score", record.score),
                    ("Best streak", record.best_streak),
                    ("Assists", record.assists),
                    ("Headshots", record.headshots),
                    ("Captures", record.captures),
                    ("Defends", record.defends),
                ];
                for (i, (name, value)) in stats.into_iter().enumerate() {
                    let y = 243. + (i % 6) as f32 * 50.;
                    let x = 646. + (i / 6) as f32 * 273.;
                    parent.spawn((rect(x, y - 8., 243., 1.), BackgroundColor(RULE)));
                    self.text(
                        parent,
                        name.to_uppercase(),
                        17.,
                        PALE,
                        rect(x, y + 3., 149., 32.),
                    );
                    self.right(
                        parent,
                        value.to_string(),
                        21.,
                        Color::WHITE,
                        rect(x + 138., y, 103., 32.),
                    );
                }
            }
            Page::ZombieMaps | Page::Zombies | Page::ZombieHost => {
                let zombie = match focused {
                    Some(Choice::Match(MatchOption::ZombieMap(zombie))) => *zombie,
                    _ => menu.lobby.zombie,
                };
                if zombie == crate::maps::MapId::DeadAir {
                    parent.spawn((
                        crate::maps::dead_air::poster(self.server),
                        rect(649., 180., 535., 301.),
                    ));
                }
                parent.spawn((rect(649., 481., 535., 70.), BackgroundColor(DARK)));
                if zombie == crate::maps::MapId::DeadAir {
                    self.right(
                        parent,
                        "1-4 PLAYERS",
                        20.,
                        ORANGE,
                        rect(1009., 505., 152., 32.),
                    );
                }
                self.text(
                    parent,
                    zombie.full_title().to_uppercase(),
                    25.,
                    Color::WHITE,
                    rect(672., 501., 499., 39.),
                );
            }
            Page::Pause => {
                self.text(
                    parent,
                    map.to_uppercase(),
                    32.,
                    PALE,
                    rect(642., 188., 500., 38.),
                );
                self.text(
                    parent,
                    mode.title().to_uppercase(),
                    23.,
                    ORANGE,
                    rect(642., 234., 500., 30.),
                );
            }
            _ => (),
        }
    }

    fn gear(&self, parent: &mut ChildSpawnerCommands, id: &str, node: Node) {
        self.image(parent, &format!("multiplayer/arsenal/icons/{id}.png"), node);
    }

    fn class_panel(&self, parent: &mut ChildSpawnerCommands) {
        let menu = self.menu;
        let class = if menu.page == Page::Classes {
            &menu.player.classes[menu.selected]
        } else {
            &menu.draft
        };
        panel(parent);
        let points = class.points();
        let ink = if points <= Loadout::LIMIT {
            ORANGE
        } else {
            Color::srgb(1., 0.25, 0.18)
        };
        self.text(
            parent,
            "PICK 10",
            24.,
            Color::WHITE,
            rect(645., 174., 160., 31.),
        );
        for i in 0..Loadout::LIMIT {
            let path = if i < points { "point" } else { "point_empty" };
            parent.spawn((
                icon(self.server, path, if i < points { ink } else { MUTED }),
                rect(813. + 25. * i as f32, 179., 19., 19.),
            ));
        }
        self.right(
            parent,
            format!("{points} / {}", Loadout::LIMIT),
            24.,
            ink,
            rect(1084., 174., 75., 29.),
        );
        parent.spawn((rect(645., 218., 514., 1.), BackgroundColor(RULE)));
        if let Some(Choice::Item(slot, id)) = menu.rows.get(menu.selected).map(|row| &row.choice) {
            let preview = match slot {
                Slot::Weapon(_) | Slot::Camo(_) | Slot::Wildcards => rect(674., 236., 462., 231.),
                Slot::Lethal | Slot::Tactical => rect(841., 287., 128., 128.),
                _ => rect(790., 236., 231., 231.),
            };
            self.gear(parent, id, preview);
            self.text(
                parent,
                catalog().label(id).to_uppercase(),
                30.,
                Color::WHITE,
                rect(645., 484., 510., 45.),
            );
            if let Err(error) = class.validate() {
                self.paragraph(parent, &error, ORANGE, rect(645., 529., 510., 44.));
            } else if let Some(details) = slot.weapon_details(class, id) {
                self.text(parent, details, 18., PALE, rect(645., 532., 514., 25.));
            }
            return;
        }
        for (i, gun) in [&class.primary, &class.secondary].into_iter().enumerate() {
            let x = 645. + 262. * i as f32;
            let title = if i == 0 { "PRIMARY" } else { "SECONDARY" };
            self.text(parent, title, 16., MUTED, rect(x, 234., 230., 20.));
            if let Some(gun) = gun {
                if gun.camo != "none" {
                    self.gear(parent, &gun.camo, rect(x + 194., 231., 44., 22.));
                }
                self.gear(parent, &gun.weapon, rect(x, 258., 238., 119.));
                self.text(
                    parent,
                    catalog().label(&gun.weapon).to_uppercase(),
                    23.,
                    Color::WHITE,
                    rect(x, 381., 243., 27.),
                );
                self.text(
                    parent,
                    short(&Slot::Attachments(i == 0).value(class), 31),
                    15.,
                    PALE,
                    rect(x, 410., 240., 21.),
                );
            } else {
                self.text(parent, "EMPTY", 18., MUTED, rect(x, 316., 230., 22.));
            }
        }
        let gear = class
            .perks
            .iter()
            .flatten()
            .chain(&class.lethal)
            .chain(&class.tactical)
            .chain(&class.wildcards);
        parent.spawn((rect(645., 444., 514., 1.), BackgroundColor(RULE)));
        for (i, item) in gear.take(10).enumerate() {
            let x = 644. + i as f32 * 52.;
            if class.wildcards.contains(item) {
                self.gear(parent, item, rect(x - 18., 464., 82., 41.));
            } else {
                self.gear(parent, item, rect(x, 462., 46., 46.));
            }
        }
        let status = class
            .validate()
            .err()
            .filter(|message| menu.error.as_ref() != Some(message))
            .unwrap_or_else(|| {
                format!(
                    "PERKS  {}     /     EQUIPMENT  {}     /     WILDCARDS  {}",
                    class.perks.iter().map(Vec::len).sum::<usize>(),
                    class.lethal.len() + class.tactical.len(),
                    class.wildcards.len()
                )
            });
        self.text(
            parent,
            short(&status, 54),
            17.,
            ORANGE,
            rect(645., 532., 514., 25.),
        );
    }

    fn footer(&self, parent: &mut ChildSpawnerCommands) {
        let menu = self.menu;
        let hint = menu
            .rows
            .get(menu.selected)
            .map_or("", |row| row.hint.as_str());
        parent.spawn((
            rect(0., 575., 1280., 145.),
            BackgroundGradient::from(LinearGradient::to_bottom(vec![
                ColorStop::auto(Color::srgba(0., 0., 0., 0.)),
                ColorStop::auto(Color::srgba(0., 0., 0., 0.95)),
            ])),
        ));
        let detail = menu.error.as_deref().unwrap_or(hint);
        self.paragraph(
            parent,
            detail,
            if menu.error.is_some() { ORANGE } else { PALE },
            rect(87., 594., 1080., 46.),
        );
        parent.spawn((rect(86., 646., 1108., 1.), BackgroundColor(RULE)));
        for (x, key, value) in [
            (87., "ENTER", "SELECT"),
            (261., "ESC", "BACK"),
            (410., "ARROWS", "NAVIGATE / ADJUST"),
        ] {
            self.text(parent, key, 17., ORANGE, rect(x, 662., 76., 23.));
            self.text(parent, value, 17., PALE, rect(x + 70., 662., 230., 23.));
        }
        if menu.rows.len() > PAGE_SIZE {
            self.right(
                parent,
                format!("{}   /   {}", menu.selected + 1, menu.rows.len()),
                18.,
                PALE,
                rect(956., 660., 235., 24.),
            );
        }
    }

    fn overlay(&self, parent: &mut ChildSpawnerCommands) {
        let (field, value, hint) = if let Some((field, value)) = &self.menu.edit {
            let input = if *field == Field::Password {
                "*".repeat(value.chars().count().min(36))
            } else {
                value
                    .chars()
                    .skip(value.chars().count().saturating_sub(36))
                    .collect()
            };
            (
                field.label(),
                format!("{input}_"),
                "Enter to save    /    Delete to clear    /    Esc to cancel",
            )
        } else if let Some(action) = self.menu.capture {
            (
                super::options::action_name(action),
                "PRESS A KEY OR MOUSE BUTTON".into(),
                "Delete to unbind    /    Esc to cancel",
            )
        } else {
            return;
        };
        parent.spawn((
            rect(0., 0., 1280., 720.),
            BackgroundColor(Color::srgba(0., 0., 0., 0.76)),
        ));
        parent.spawn((
            rect(320., 242., 640., 236.),
            BackgroundColor(Color::srgb(0.035, 0.046, 0.056)),
        ));
        parent.spawn((rect(320., 242., 640., 3.), BackgroundColor(ORANGE)));
        if self.menu.edit.is_some() {
            parent.spawn((rect(344., 315., 592., 54.), BackgroundColor(Color::BLACK)));
            parent.spawn((rect(344., 368., 592., 1.), BackgroundColor(RULE)));
        }
        self.text(
            parent,
            field.to_uppercase(),
            28.,
            PALE,
            rect(350., 270., 580., 38.),
        );
        self.text(
            parent,
            &value,
            if value.chars().count() > 30 { 22. } else { 27. },
            Color::WHITE,
            rect(350., 326., 578., 42.),
        );
        self.paragraph(
            parent,
            self.menu.error.as_deref().unwrap_or(hint),
            ORANGE,
            rect(350., 402., 580., 62.),
        );
    }
}

fn panel(parent: &mut ChildSpawnerCommands) {
    parent.spawn((rect(617., 152., 576., 428.), BackgroundColor(DARK)));
    parent.spawn((rect(617., 151., 576., 1.), BackgroundColor(RULE)));
    parent.spawn((rect(617., 579., 576., 1.), BackgroundColor(RULE)));
}

pub(super) fn short(text: &str, length: usize) -> String {
    if text.chars().count() <= length {
        text.to_owned()
    } else {
        format!(
            "{}...",
            text.chars()
                .take(length.saturating_sub(3))
                .collect::<String>()
        )
    }
}

fn playlist(mode: Mode) -> &'static str {
    match mode {
        Mode::TeamDeathmatch => "tdm",
        Mode::FreeForAll => "ffa",
        Mode::Domination => "domination",
        Mode::Demolition => "demolition",
        Mode::KillConfirmed => "kill_confirm",
        Mode::Hardpoint => "koth",
        Mode::Headquarters => "headquarters",
        Mode::CaptureTheFlag => "ctf",
        Mode::SearchAndDestroy => "search_destroy",
        Mode::GunGame => "gungame",
        Mode::OneInTheChamber => "oic",
        Mode::Sharpshooter => "sharpshooter",
        Mode::SticksAndStones => "sticksnstones",
        Mode::OneFlag => "single_ctf",
    }
}
