//! Menu navigation shared by the front end, match pause menu and BRP.
mod classes;
mod hud;
mod lobby;
pub(super) mod music;
mod options;
mod profile;
#[cfg(test)]
mod tests;
mod view;

use super::{
    AssetRoot, CampaignInstalled, Launch, LaunchError, MatchConfig, arsenal,
    arsenal::Loadout,
    combat::{LocalPlayer, Soldier},
    maps, network, rules,
};
use crate::input::{Setting, SettingsMenu};
use crate::{
    input::{Action, Binding, ControlSettings, gamepad::Gamepads, settings},
    maps::MapId,
};
use bevy::{
    input::{ButtonState, keyboard::KeyboardInput, mouse::MouseWheel},
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use classes::Slot;
#[cfg(test)]
pub(super) use hud::assert_guest_scoreboard;
#[cfg(feature = "dev-tools")]
pub(super) use hud::inspect_match_ui;
use lobby::{Field, LobbyState, MatchOption};
use profile::PlayerFile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub struct MenuPlugin;
pub struct MatchUiPlugin;

/// Match overlays that yield to the pause menu and scoreboard.
#[derive(Component)]
pub(super) struct HudLayer;

#[derive(Resource, Default)]
pub struct InputBlocked(pub bool);

#[derive(Message, Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuCommand {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    Clear,
    PageUp,
    PageDown,
    Focus(usize),
    Text(String),
    Backspace,
    Bind(Binding),
}

#[cfg(any(test, feature = "dev-tools"))]
#[derive(Serialize)]
pub(super) struct MenuStatus<'a> {
    sequence: u64,
    page: &'static str,
    selected: usize,
    rows: Vec<&'a str>,
    values: Vec<&'a str>,
    editing: bool,
    capturing: bool,
    detail: &'a str,
    error: Option<&'a str>,
    map: &'static str,
    mode: &'static str,
    class: usize,
    points: usize,
}

#[cfg(feature = "dev-tools")]
pub(super) fn status(world: &World) -> Option<MenuStatus<'_>> {
    world.get_resource::<Menu>().map(Menu::status)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Campaign,
    Multiplayer,
    Zombies,
    Private,
    Rules,
    Modes,
    Maps,
    ZombieMaps,
    ZombieHost,
    FindMatch,
    Search,
    Browser,
    Connect,
    Classes,
    Class,
    Items(Slot),
    Streaks,
    Streak(usize),
    Record,
    Prestige,
    Options,
    Controls,
    Bindings,
    Audio,
    Playing,
    Pause,
    Leave,
    Quit,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Home => "Main Menu",
            Self::Campaign => "Campaign",
            Self::Multiplayer => "Multiplayer",
            Self::Zombies => "Zombies",
            Self::Private => "Private Match",
            Self::Rules => "Edit Game Rules",
            Self::Modes => "Choose Game Mode",
            Self::Maps => "Choose Map",
            Self::ZombieMaps => "Choose Zombies Map",
            Self::ZombieHost => "Host Zombies",
            Self::FindMatch => "Public Match",
            Self::Search => "Finding Match",
            Self::Browser => "Server Browser",
            Self::Connect => "Direct Connect",
            Self::Classes => "Create a Class",
            Self::Class => "Edit Class",
            Self::Items(slot) => slot.label(),
            Self::Streaks => "Scorestreaks",
            Self::Streak(_) => "Choose Scorestreak",
            Self::Record => "Combat Record",
            Self::Prestige => "Enter Prestige",
            Self::Options => "Options",
            Self::Controls => "Controls",
            Self::Bindings => "Key Bindings",
            Self::Audio => "Audio",
            Self::Playing => "Playing",
            Self::Pause => "Match Menu",
            Self::Leave => "Leave Match?",
            Self::Quit => "Quit Game?",
        }
    }
}

#[derive(Clone)]
enum Choice {
    Open(Page),
    Back,
    Quit,
    Campaign,
    Leave,
    Resume,
    Class(usize),
    SaveClass,
    ResetClass,
    ClearClass,
    Item(Slot, String),
    ClearSlot(Slot),
    SetStreak(usize, String),
    RecordFilter,
    Prestige,
    Match(MatchOption),
    Edit(Field),
    Fov,
    Setting(Setting),
    Rebind(Action),
}

struct Row {
    icon: Option<&'static str>,
    label: String,
    value: String,
    hint: String,
    choice: Choice,
}

impl Row {
    fn adjustable(&self) -> bool {
        use MatchOption::*;
        matches!(
            self.choice,
            Choice::RecordFilter
                | Choice::Fov
                | Choice::Setting(_)
                | Choice::Match(
                    Hosting
                        | Capacity
                        | Bots
                        | Score
                        | Time
                        | Rounds
                        | Teams
                        | GunSelection
                        | Hardcore
                        | FriendlyFire
                )
        )
    }

    fn new(label: impl Into<String>, choice: Choice) -> Self {
        Self {
            label: label.into(),
            icon: None,
            value: String::new(),
            hint: String::new(),
            choice,
        }
    }

    fn open(page: Page, hint: &str) -> Self {
        Self::new(page.title(), Choice::Open(page)).hint(hint)
    }

    fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
}

#[derive(Resource)]
struct Menu {
    sequence: u64,
    first_row: usize,
    page: Page,
    parents: Vec<(Page, usize)>,
    selected: usize,
    rows: Vec<Row>,
    error: Option<String>,
    in_match: bool,
    campaign_installed: bool,
    player: PlayerFile,
    save_path: Option<PathBuf>,
    class: usize,
    draft: Loadout,
    draft_name: String,
    lobby: LobbyState,
    edit: Option<(Field, String)>,
    capture: Option<Action>,
    apply_class: bool,
    record_filter: Option<rules::Mode>,
}

impl Menu {
    fn new(
        root: PathBuf,
        in_match: bool,
        campaign_installed: bool,
        mut save_path: Option<PathBuf>,
    ) -> Self {
        let mut error = None;
        let player = save_path
            .as_deref()
            .map(PlayerFile::read)
            .transpose()
            .unwrap_or_else(|e| {
                save_path = None;
                error = Some(e);
                None
            })
            .unwrap_or_default();
        Self {
            page: if in_match { Page::Playing } else { Page::Home },
            parents: Vec::new(),
            selected: 0,
            rows: Vec::new(),
            error,
            in_match,
            campaign_installed,
            class: player.selected,
            draft: player.current().clone(),
            draft_name: player.class_names[player.selected].clone(),
            player,
            save_path,
            lobby: LobbyState::new(root),
            edit: None,
            capture: None,
            apply_class: false,
            sequence: 0,
            first_row: 0,
            record_filter: None,
        }
    }

    fn save_player(&mut self) {
        let result = self
            .save_path
            .as_deref()
            .ok_or_else(|| "Profile unavailable. Changes apply only to this session.".to_owned())
            .and_then(|path| self.player.save(path));
        if let Err(error) = result {
            self.error = Some(error);
        }
    }

    fn refresh(&mut self, controls: &ControlSettings) {
        let cancel = || Row::new("Cancel", Choice::Back);
        let rows = match self.page {
            Page::Home => vec![
                Row::open(
                    Page::Multiplayer,
                    "Join a public lobby or set up your own match.",
                ),
                Row::open(
                    Page::Zombies,
                    "Survive the rounds solo or with a private party.",
                ),
                Row::open(
                    Page::Campaign,
                    if self.campaign_installed {
                        "Open the installed single-player game through Steam."
                    } else {
                        "The Steam single-player game is not installed."
                    },
                ),
                Row::open(
                    Page::Options,
                    "Customize controls, audio and display settings.",
                ),
                Row::new("Quit Game", Choice::Open(Page::Quit)).hint("Return to desktop."),
            ],
            Page::Campaign if self.campaign_installed => vec![
                Row::new("Launch in Steam", Choice::Campaign)
                    .hint("Leave this application and open the Steam campaign."),
                cancel(),
            ],
            Page::Campaign => vec![Row::new("Back", Choice::Back).hint("Return to the main menu.")],
            Page::Multiplayer => vec![
                Row::open(
                    Page::FindMatch,
                    "Find a public multiplayer game on your local network.",
                ),
                Row::open(Page::Private, "Choose a map, game mode, rules and bots."),
                Row::open(
                    Page::Browser,
                    "Browse LAN servers or enter a server address.",
                ),
                Row::open(Page::Classes, "Equip a custom Pick 10 loadout."),
                Row::open(
                    Page::Streaks,
                    "Choose rewards you earn by scoring in a single life.",
                ),
                Row::open(Page::Record, "View your career stats, level and prestige."),
                Row::open(Page::Options, "Adjust settings or change your player name."),
            ],
            Page::Classes | Page::Class | Page::Items(_) | Page::Streaks | Page::Streak(_) => {
                self.class_rows()
            }
            Page::Record => vec![
                Row::new("Stats", Choice::RecordFilter)
                    .value(self.record_filter.map_or("Career", rules::Mode::title))
                    .hint("Use left or right to inspect individual game modes."),
                Row::new("Player name", Choice::Edit(Field::Name)).value(&self.player.name),
                Row::open(
                    Page::Prestige,
                    "Reach the end of level 55 to start a new prestige.",
                ),
                Row::new("Back", Choice::Back),
            ],
            Page::Prestige => vec![
                cancel(),
                Row::new("Enter prestige", Choice::Prestige)
                    .hint("Reset your level to 1. Career stats are retained."),
            ],
            Page::Options | Page::Controls | Page::Bindings | Page::Audio => {
                self.options_rows(controls)
            }
            Page::Playing => Vec::new(),
            Page::Pause => vec![
                Row::new("Resume", Choice::Resume).hint("Return to the match."),
                Row::new("Choose Class", Choice::Open(Page::Classes))
                    .hint("Change class on your next spawn."),
                Row::open(Page::Options, "Adjust controls and audio."),
                Row::new("Leave Match", Choice::Open(Page::Leave)).hint("Return to the main menu."),
            ],
            Page::Leave => vec![
                cancel().hint("Stay in the current match."),
                Row::new("Leave Match", Choice::Leave)
                    .hint("Leave the game and return to the main menu."),
            ],
            Page::Quit => vec![
                cancel().hint("Return to the main menu."),
                Row::new("Quit Game", Choice::Quit)
                    .hint("Close the game and return to the desktop."),
            ],
            _ => self.lobby_rows(),
        };
        self.set_rows(rows);
    }

    fn set_rows(&mut self, rows: Vec<Row>) {
        // LAN results are sorted by ping. Follow the same host before scrolling
        // the selection into view, or focus Refresh if it has disappeared.
        if self.page == Page::Browser
            && let Some(Row {
                choice: Choice::Match(MatchOption::Join(addr)),
                ..
            }) = self.rows.get(self.selected)
        {
            self.selected = rows
                .iter()
                .position(
                    |row| matches!(row.choice, Choice::Match(MatchOption::Join(a)) if a == *addr),
                )
                .or_else(|| {
                    rows.iter()
                        .position(|row| matches!(row.choice, Choice::Match(MatchOption::Refresh)))
                })
                .unwrap_or_default();
        }
        self.rows = rows;
        self.focus(self.selected);
    }

    fn focus(&mut self, index: usize) {
        self.selected = index.min(self.rows.len().saturating_sub(1));
        self.first_row = self
            .first_row
            .clamp(
                self.selected.saturating_sub(view::PAGE_SIZE - 1),
                self.selected,
            )
            .min(self.rows.len().saturating_sub(view::PAGE_SIZE));
    }

    fn open(&mut self, page: Page) {
        self.parents.push((self.page, self.selected));
        self.page = page;
        self.first_row = 0;
        self.selected = match page {
            Page::Classes => self.player.selected,
            Page::Items(_) => 1,
            Page::Maps => self.lobby.map,
            Page::ZombieMaps => self.lobby.zombie as usize,
            Page::Modes => rules::Mode::ALL
                .iter()
                .position(|m| *m == self.lobby.mode)
                .unwrap_or(0),
            _ => 0,
        };
        if matches!(page, Page::Browser | Page::Search) {
            self.lobby.search();
        }
        if page == Page::Connect {
            self.lobby.password.clear();
        }
        if matches!(page, Page::Multiplayer | Page::Zombies) {
            self.lobby.zombies = page == Page::Zombies;
        }
    }

    fn back(&mut self) {
        if self.edit.take().is_some() || self.capture.take().is_some() {
            return;
        }
        if matches!(self.page, Page::Search | Page::Browser) {
            self.lobby.stop_search();
        }
        if matches!(
            self.page,
            Page::Private | Page::ZombieHost | Page::Browser | Page::Connect
        ) {
            self.lobby.password.clear();
        }
        match self.page {
            Page::Playing => self.open(Page::Pause),
            Page::Home => self.open(Page::Quit),
            _ => {
                if let Some((page, row)) = self.parents.pop() {
                    self.page = page;
                    self.selected = row;
                    self.first_row = 0;
                    if page == Page::Home {
                        self.lobby.zombies = false;
                    }
                }
            }
        }
    }

    fn resume(&mut self) {
        self.parents.clear();
        self.page = Page::Playing;
        self.selected = 0;
    }

    fn run_command(
        &mut self,
        command: &MenuCommand,
        controls: &mut ControlSettings,
    ) -> Result<Option<Launch>, String> {
        use MenuCommand::*;
        self.sequence = self.sequence.wrapping_add(1);
        self.error = None;
        if let Some(action) = self.capture {
            match *command {
                Bind(binding) => controls.rebind(action, Some(binding))?,
                Clear => controls.rebind(action, None)?,
                Back => (),
                _ => return Ok(None),
            }
            self.capture = None;
        } else if self.edit.is_some() {
            self.type_text(command)?;
            if self.edit.is_some() {
                return Ok(None);
            }
        } else if self.navigate(command) {
            return Ok(None);
        } else {
            match *command {
                Back => self.back(),
                _ if self.rows.is_empty() => return Ok(None),
                Clear => match self.rows[self.selected].choice {
                    Choice::Open(Page::Items(slot))
                    | Choice::Item(slot, _)
                    | Choice::ClearSlot(slot) => slot.change(&mut self.draft, None)?,
                    Choice::Rebind(action) => controls.rebind(action, None)?,
                    Choice::Edit(Field::Password) => self.lobby.password.clear(),
                    _ => return Ok(None),
                },
                Select | Left | Right => {
                    let step = match command {
                        Left => -1,
                        Right => 1,
                        _ => 0,
                    };
                    if let Some(launch) = self.activate(step, controls)? {
                        return Ok(Some(launch));
                    }
                }
                _ => return Ok(None),
            }
        }
        self.refresh(controls);
        Ok(None)
    }

    // Keep live server listings and class previews intact when only focus moves.
    fn navigate(&mut self, command: &MenuCommand) -> bool {
        use MenuCommand::*;
        let count = self.rows.len();
        let index = match *command {
            Up if count > 0 => (self.selected + count - 1) % count,
            Down if count > 0 => (self.selected + 1) % count,
            PageUp => self.selected.saturating_sub(view::PAGE_SIZE),
            PageDown => self.selected + view::PAGE_SIZE,
            Focus(index) if index < count => index,
            _ => return false,
        };
        self.focus(index);
        true
    }

    fn activate(
        &mut self,
        step: i32,
        controls: &mut ControlSettings,
    ) -> Result<Option<Launch>, String> {
        let choice = self.rows[self.selected].choice.clone();
        match choice {
            Choice::Setting(setting) => {
                SettingsMenu::Multiplayer.adjust(setting, controls, if step < 0 { -1. } else { 1. })
            }
            Choice::Fov => {
                let increment = if step < 0 { -5. } else { 5. };
                self.player.fov = (self.player.fov + increment).clamp(65., 120.);
                self.save_player();
            }
            Choice::Match(option) => return self.change_match(option, step),
            Choice::RecordFilter => {
                let modes = rules::Mode::ALL;
                let current = modes
                    .iter()
                    .position(|m| Some(*m) == self.record_filter)
                    .unwrap_or(modes.len());
                let delta = if step < 0 { modes.len() } else { 1 };
                self.record_filter = modes.get((current + delta) % (modes.len() + 1)).copied();
            }
            _ if step != 0 => (),
            Choice::Open(page) => {
                if let Page::Items(Slot::Attachments(primary) | Slot::Camo(primary)) = page
                    && classes::gun(&self.draft, primary).is_none()
                {
                    return Err("Select a weapon first.".into());
                }
                self.open(page);
            }
            Choice::Back => self.back(),
            Choice::Campaign => return Ok(Some(Launch::Campaign)),
            Choice::Quit => return Ok(Some(Launch::Quit)),
            Choice::Leave => return Ok(Some(Launch::Menu)),
            Choice::Resume => self.resume(),
            Choice::Edit(field) => self.start_edit(field),
            Choice::Rebind(action) => self.capture = Some(action),
            Choice::Class(index) => {
                self.class = index;
                if self.in_match {
                    self.player.selected = index;
                    self.apply_class = true;
                    self.save_player();
                    self.resume();
                } else {
                    self.draft = self.player.classes[index].clone();
                    self.draft_name = self.player.class_names[index].clone();
                    self.open(Page::Class);
                }
            }
            Choice::SaveClass => {
                self.draft.validate()?;
                self.player.classes[self.class] = self.draft.clone();
                self.player.class_names[self.class] = self.draft_name.clone();
                self.player.selected = self.class;
                self.save_player();
                self.back();
            }
            Choice::ResetClass => self.draft = Loadout::preset(self.class),
            Choice::ClearClass => self.draft = Loadout::empty(),
            Choice::Item(slot, id) => {
                slot.change(&mut self.draft, Some(&id))?;
                if matches!(slot, Slot::Weapon(_) | Slot::Camo(_)) {
                    self.back();
                }
            }
            Choice::ClearSlot(slot) => {
                slot.change(&mut self.draft, None)?;
                self.back();
            }
            Choice::SetStreak(index, id) => self.set_streak(index, id)?,
            Choice::Prestige => {
                if !self.player.profile.enter_prestige() {
                    return Err("Finish level 55 before entering the next prestige.".into());
                }
                self.save_player();
                self.back();
            }
        }
        Ok(None)
    }

    #[cfg(any(test, feature = "dev-tools"))]
    fn status(&self) -> MenuStatus<'_> {
        let detail = self.rows.get(self.selected).map_or("", |r| r.hint.as_str());
        let is_class = matches!(self.page, Page::Class | Page::Items(_));
        MenuStatus {
            sequence: self.sequence,
            page: self.page.title(),
            selected: self.selected,
            rows: self.rows.iter().map(|row| row.label.as_str()).collect(),
            values: self.rows.iter().map(|row| row.value.as_str()).collect(),
            editing: self.edit.is_some(),
            capturing: self.capture.is_some(),
            detail,
            error: self.error.as_deref(),
            map: self.lobby.map_id(),
            mode: self.lobby.mode.id(),
            class: if is_class {
                self.class
            } else {
                self.player.selected
            },
            points: if is_class {
                &self.draft
            } else {
                self.player.current()
            }
            .points(),
        }
    }
}

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        settings::install(app, settings::local_path());
        app.add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Camera2d);
        });
        install(app);
    }
}

impl Plugin for MatchUiPlugin {
    fn build(&self, app: &mut App) {
        install(app);
        hud::install(app);
        app.add_systems(Update, disconnect);
    }
}

fn disconnect(
    client: Option<Res<network::Client>>,
    level: Option<Res<super::LevelReady>>,
    time: Res<Time<Virtual>>,
    rules: Res<rules::MatchRules>,
    local: Query<&Soldier, With<LocalPlayer>>,
    mut notified: Local<bool>,
    mut launch: MessageWriter<Launch>,
) {
    if !*notified
        && let Some(client) = client
        && let Some(reason) = client.error()
    {
        // Wait for a pending fixed tick, then let the guest leave a completed
        // scoreboard with Enter even if the host has already left.
        let scoreboard = rules.phase == rules::Phase::Finished
            && local.single().is_ok_and(|me| rules.player(me.id).is_some());
        if level.is_some()
            && !time.is_paused()
            && (client.has_disconnected_snapshot() || scoreboard)
        {
            return;
        }
        *notified = true;
        launch.write(Launch::Disconnected(format!("Disconnected. {reason}")));
    }
}

fn install(app: &mut App) {
    #[cfg(not(feature = "renzora"))]
    crate::hud::install_svg(app);
    view::install(app);
    app.add_message::<Launch>()
        .add_message::<MenuCommand>()
        .init_resource::<InputBlocked>()
        .add_systems(Startup, setup)
        .add_systems(
            PreUpdate,
            (input, apply, cursor)
                .chain()
                .after(bevy::input::InputSystems)
                .before(crate::multiplayer::combat::CombatSet::Input),
        )
        .add_systems(Update, (volume, lobby::refresh_browser, view::draw).chain())
        .add_systems(PostUpdate, view::scale.before(bevy::ui::UiSystems::Layout));
}

fn setup(
    mut commands: Commands,
    root: Res<AssetRoot>,
    campaign: Option<Res<CampaignInstalled>>,
    failure: Option<Res<LaunchError>>,
    config: Option<Res<MatchConfig>>,
    controls: Res<ControlSettings>,
) {
    let mut menu = Menu::new(
        root.0.clone(),
        config.is_some(),
        campaign.is_some_and(|c| c.0),
        crate::persistence::local_path("multiplayer.json"),
    );
    if let Some(failure) = failure {
        menu.error = Some(failure.0.clone());
    }
    if let Some(config) = config {
        menu.lobby.map = maps().iter().position(|m| m.id == config.map).unwrap_or(0);
        menu.lobby.mode = config.mode;
        menu.lobby.settings = config.settings;
        menu.lobby.bots = config.bots;
    }
    menu.refresh(&controls);
    commands.insert_resource(menu);
}

fn volume(controls: Res<ControlSettings>, sound: Option<ResMut<bevy::audio::GlobalVolume>>) {
    if controls.is_changed()
        && let Some(mut sound) = sound
    {
        sound.volume = bevy::audio::Volume::Linear(controls.audio.master);
    }
}

fn apply(
    mut commands: MessageReader<MenuCommand>,
    mut menu: ResMut<Menu>,
    mut controls: ResMut<ControlSettings>,
    mut store: ResMut<settings::SettingsStore>,
    config: Option<ResMut<MatchConfig>>,
    mut blocked: ResMut<InputBlocked>,
    mut launch: MessageWriter<Launch>,
) {
    if commands.is_empty() {
        return;
    }
    let previous_fov = menu.player.fov;
    for command in commands.read() {
        match menu.run_command(command, &mut controls) {
            Ok(Some(action)) => {
                launch.write(action);
                break;
            }
            Ok(None) => (),
            Err(error) => menu.error = Some(error),
        }
    }
    blocked.0 = menu.in_match && menu.page != Page::Playing;
    if let Some(mut config) = config {
        if menu.apply_class {
            config.loadout = menu.player.current().clone();
            menu.apply_class = false;
        }
        if previous_fov != menu.player.fov {
            config.fov = menu.player.fov;
        }
    }
    if let Some(error) = store.save_changes(&controls) {
        menu.error = Some(error);
    }
}

fn cursor(
    blocked: Res<InputBlocked>,
    menu: Res<Menu>,
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
) {
    if menu.in_match
        && let Ok((window, cursor)) = windows.single_mut()
    {
        crate::input::update_cursor(window, cursor, !blocked.0);
    }
}

fn input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    pads: Gamepads,
    mut typed: MessageReader<KeyboardInput>,
    mut scroll: MessageReader<MouseWheel>,
    windows: Query<&Window, With<PrimaryWindow>>,
    menu: Res<Menu>,
    controls: Res<ControlSettings>,
    mut previous: Local<Option<Vec2>>,
    mut out: MessageWriter<MenuCommand>,
) {
    let mut send = |command| {
        out.write(command);
    };
    if menu.page == Page::Playing {
        if controls.just_pressed(Action::Pause, &keys, &mouse)
            || keys.just_pressed(KeyCode::Escape)
            || pads.just_pressed(GamepadButton::Start)
        {
            send(MenuCommand::Back);
        }
        typed.clear();
        scroll.clear();
        return;
    }
    let wheel: f32 = scroll.read().map(|w| w.y).sum();
    if let Some(_action) = menu.capture {
        typed.clear();
        if keys.just_pressed(KeyCode::Escape) || pads.just_pressed(GamepadButton::East) {
            send(MenuCommand::Back);
        } else if keys.just_pressed(KeyCode::Delete) {
            send(MenuCommand::Clear);
        } else if let Some(&key) = keys.get_just_pressed().next() {
            send(MenuCommand::Bind(Binding::Key(key)));
        } else if let Some(&button) = mouse.get_just_pressed().next() {
            send(MenuCommand::Bind(Binding::Mouse(button)));
        } else if wheel != 0. {
            send(MenuCommand::Bind(if wheel > 0. {
                Binding::WheelUp
            } else {
                Binding::WheelDown
            }));
        }
        return;
    }
    if menu.edit.is_some() {
        if typed.is_empty() {
            if pads.just_pressed(GamepadButton::East) {
                send(MenuCommand::Back);
            } else if pads.just_pressed(GamepadButton::South) {
                send(MenuCommand::Select);
            }
            return;
        }
        for event in typed.read().filter(|e| e.state == ButtonState::Pressed) {
            match event.key_code {
                KeyCode::Enter | KeyCode::NumpadEnter => send(MenuCommand::Select),
                KeyCode::Escape => send(MenuCommand::Back),
                KeyCode::Backspace => send(MenuCommand::Backspace),
                KeyCode::Delete => send(MenuCommand::Clear),
                _ => {
                    if let Some(text) = &event.text {
                        send(MenuCommand::Text(text.to_string()));
                    }
                }
            }
        }
        return;
    }
    typed.clear();
    if let Ok(window) = windows.single()
        && let Some(point) = window.cursor_position()
        && (*previous != Some(point) || mouse.just_pressed(MouseButton::Left))
    {
        *previous = Some(point);
        if let Some((index, action)) = view::pointer(window, point, &menu) {
            if menu.selected != index {
                send(MenuCommand::Focus(index));
            }
            if mouse.just_pressed(MouseButton::Left) {
                send(action);
                return;
            }
        }
    }
    if mouse.just_pressed(MouseButton::Right)
        || pads.just_pressed(GamepadButton::East)
        || (menu.page == Page::Pause && pads.just_pressed(GamepadButton::Start))
    {
        send(MenuCommand::Back);
    } else if wheel != 0. {
        send(if wheel > 0. {
            MenuCommand::Up
        } else {
            MenuCommand::Down
        });
    } else {
        for (key, command) in [
            (KeyCode::ArrowUp, MenuCommand::Up),
            (KeyCode::ArrowDown, MenuCommand::Down),
            (KeyCode::ArrowLeft, MenuCommand::Left),
            (KeyCode::ArrowRight, MenuCommand::Right),
            (KeyCode::PageUp, MenuCommand::PageUp),
            (KeyCode::PageDown, MenuCommand::PageDown),
            (KeyCode::Delete, MenuCommand::Clear),
            (KeyCode::Escape, MenuCommand::Back),
            (KeyCode::Enter, MenuCommand::Select),
            (KeyCode::NumpadEnter, MenuCommand::Select),
            (KeyCode::Space, MenuCommand::Select),
        ] {
            if keys.just_pressed(key) {
                send(command);
                return;
            }
        }
        for (button, command) in [
            (GamepadButton::DPadUp, MenuCommand::Up),
            (GamepadButton::DPadDown, MenuCommand::Down),
            (GamepadButton::DPadLeft, MenuCommand::Left),
            (GamepadButton::DPadRight, MenuCommand::Right),
            (GamepadButton::South, MenuCommand::Select),
        ] {
            if pads.just_pressed(button) {
                send(command);
                break;
            }
        }
    }
}
