use super::{
    Choice, ControlSettings, Launch, MapId, MatchConfig, Menu, MenuCommand, Page, Row, maps,
    network::{self, Browser, Listing, Lobby},
    rules::{MatchSettings, Mode},
};
use bevy::prelude::*;
use std::{
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Name,
    ClassName,
    Password,
    Address,
}

impl Field {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Player name",
            Self::ClassName => "Class name",
            Self::Password => "Password",
            Self::Address => "Server address",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum MatchOption {
    Start,
    StartZombies,
    HostZombies,
    Hosting,
    Capacity,
    Bots,
    Mode(Mode),
    Map(usize),
    ZombieMap(MapId),
    Score,
    Time,
    Rounds,
    Teams,
    GunSelection,
    Hardcore,
    FriendlyFire,
    Reset,
    Refresh,
    CreatePublic,
    Join(SocketAddr),
    Connect,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hosting {
    Offline,
    Private,
    Public,
}

impl Hosting {
    fn label(self) -> &'static str {
        match self {
            Self::Offline => "Local",
            Self::Private => "Direct IP",
            Self::Public => "LAN",
        }
    }
}

pub(super) struct LobbyState {
    pub root: PathBuf,
    pub map: usize,
    pub mode: Mode,
    pub settings: MatchSettings,
    pub zombie: MapId,
    pub zombies: bool,
    pub password: String,
    pub bots: u8,
    pub capacity: u8,
    address: String,
    hosting: Hosting,
    advertise_zombies: bool,
    pub(super) searching: bool,
    restart: bool,
    listings: Vec<Listing>,
}

pub(super) fn exported(level: &Path) -> bool {
    ["match.json", "world.json", "collision.bin"]
        .iter()
        .all(|file| level.join(file).is_file())
}

impl LobbyState {
    pub fn new(root: PathBuf) -> Self {
        let map = maps()
            .iter()
            .position(|m| exported(&root.join("levels").join(m.id)))
            .unwrap_or(0);
        let zombie = MapId::ALL
            .into_iter()
            .find(|m| m.root(&root).join("world.json").is_file())
            .unwrap_or_default();
        Self {
            map,
            zombie,
            mode: Mode::default(),
            settings: MatchSettings::default(),
            root,
            zombies: false,
            hosting: Hosting::Offline,
            advertise_zombies: false,
            bots: 5,
            capacity: 12,
            address: format!("127.0.0.1:{}", network::DEFAULT_PORT),
            password: String::new(),
            searching: false,
            restart: false,
            listings: Vec::new(),
        }
    }

    pub fn map_id(&self) -> &'static str {
        if self.zombies {
            self.zombie.key()
        } else {
            maps()[self.map].id
        }
    }

    pub fn search(&mut self) {
        self.restart = true;
        self.searching = true;
        self.listings.clear();
    }

    pub fn stop_search(&mut self) {
        self.searching = false;
        self.listings.clear();
    }

    pub fn listing(&self, address: SocketAddr) -> Option<&Listing> {
        self.listings.iter().find(|entry| entry.addr == address)
    }

    fn address(&self) -> Result<SocketAddr, String> {
        let text = self.address.trim();
        let addr = text
            .parse::<SocketAddr>()
            .or_else(|_| {
                text.parse::<IpAddr>()
                    .map(|ip| SocketAddr::new(ip, network::DEFAULT_PORT))
            })
            .map_err(|_| "Enter an IP address with an optional port.".to_string())?;
        if addr.port() == 0 || addr.ip().is_unspecified() || addr.ip().is_multicast() {
            return Err("Enter a valid server address and port.".into());
        }
        Ok(addr)
    }
}

fn yes(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}

fn limit(n: u32) -> String {
    if n == 0 {
        "Unlimited".into()
    } else {
        n.to_string()
    }
}

pub(super) fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn time_limit(seconds: u32) -> String {
    if seconds == 0 {
        "Unlimited".into()
    } else {
        clock(seconds)
    }
}

impl Menu {
    pub fn start_edit(&mut self, field: Field) {
        let text = match field {
            Field::Name => self.player.name.clone(),
            Field::ClassName => self.draft_name.clone(),
            Field::Password => self.lobby.password.clone(),
            Field::Address => self.lobby.address.clone(),
        };
        self.edit = Some((field, text));
    }

    pub fn type_text(&mut self, command: MenuCommand) -> Result<(), String> {
        let Some((field, text)) = &mut self.edit else {
            return Ok(());
        };
        match command {
            MenuCommand::Text(input) => {
                let max = match field {
                    Field::Name => network::MAX_NAME,
                    Field::ClassName => super::profile::MAX_CLASS_NAME,
                    Field::Address | Field::Password => 128,
                };
                for ch in input.chars().filter(|c| !c.is_control()) {
                    if text.chars().count() >= max || text.len() + ch.len_utf8() > 128 {
                        break;
                    }
                    text.push(ch);
                }
            }
            MenuCommand::Backspace => {
                text.pop();
            }
            MenuCommand::Clear => text.clear(),
            MenuCommand::Back => self.edit = None,
            MenuCommand::Select => {
                match field {
                    Field::Name => {
                        if text.trim().is_empty() {
                            return Err("Enter a player name.".into());
                        }
                        self.player.name = text.trim().to_owned();
                        self.save_player();
                    }
                    Field::ClassName => {
                        let name = text.trim();
                        if name.is_empty() {
                            return Err("Enter a class name.".into());
                        }
                        if self
                            .player
                            .class_names
                            .iter()
                            .enumerate()
                            .any(|(i, other)| i != self.class && name.eq_ignore_ascii_case(other))
                        {
                            return Err("Another class already has that name.".into());
                        }
                        self.draft_name = name.into();
                    }
                    Field::Password => self.lobby.password = text.clone(),
                    Field::Address => {
                        let address = text.trim();
                        if self.lobby.address != address {
                            self.lobby.password.clear();
                            self.lobby.address = address.to_owned();
                        }
                    }
                }
                self.edit = None;
            }
            _ => (),
        }
        Ok(())
    }

    pub fn lobby_rows(&self) -> Vec<Row> {
        use MatchOption::*;
        let lobby = &self.lobby;
        let row = |label: &str, action| Row::new(label, Choice::Match(action));
        let password = || {
            Row::new("Password", Choice::Edit(Field::Password))
                .icon("locked")
                .value(if lobby.password.is_empty() {
                    "None"
                } else {
                    "Set"
                })
                .hint("Optional lobby password. Delete clears the password.")
        };
        let mode = || {
            Row::new("Game Mode", Choice::Open(Page::Modes))
                .value(lobby.mode.title())
                .hint(if self.page == Page::FindMatch {
                    "Choose a game mode to search for on your local network."
                } else {
                    lobby.mode.description()
                })
        };
        let browse = || Row::open(Page::Browser, "Choose a LAN server or enter an address.");
        let zm_map = || {
            Row::new("Map", Choice::Open(Page::ZombieMaps))
                .value(lobby.zombie.title())
                .hint("Choose the location for your Zombies game.")
        };
        match self.page {
            Page::Private => {
                let mut rows = vec![
                    row("Start Match", Start).hint("Start with the current map, class and rules."),
                    Row::new("Map", Choice::Open(Page::Maps))
                        .value(maps()[lobby.map].name)
                        .hint("Choose the map for this match."),
                    mode(),
                    Row::open(Page::Rules, "Adjust score, time, rounds and team options."),
                    row("Lobby", Hosting).value(lobby.hosting.label()).hint(match lobby.hosting {
                        self::Hosting::Offline => "Play offline with bots. Choose Direct IP or LAN to host for other players.".into(),
                        self::Hosting::Private => format!("Host an unlisted match. Share your IP address and TCP port {} with friends.", network::DEFAULT_PORT),
                        self::Hosting::Public => "Advertise this match to other players on your local network.".into(),
                    }),
                    row("Player limit", Capacity)
                        .value(lobby.capacity.to_string())
                        .hint("The player limit includes the host and bots."),
                    row("Bots", Bots)
                        .value(lobby.bots.to_string())
                        .hint("Add computer-controlled players to this match."),
                ];
                if lobby.hosting != self::Hosting::Offline {
                    rows.push(password());
                }
                rows.extend([
                    Row::open(Page::Classes, "Choose a custom loadout."),
                    Row::open(Page::Streaks, "Select rewards for this match."),
                ]);
                rows
            }
            Page::Rules => {
                let settings = lobby.settings;
                let mut rows = vec![
                    row("Score limit", Score)
                        .value(limit(settings.score_limit))
                        .hint("Set the winning score for this game mode."),
                    row("Time limit", Time)
                        .value(time_limit(settings.time_limit))
                        .hint("Set the duration of each round."),
                    row("Round limit", Rounds)
                        .value(limit(settings.round_limit.into()))
                        .hint("Set the number of rounds for the match."),
                    row("Hardcore", Hardcore)
                        .value(yes(settings.hardcore))
                        .hint("Reduce player health and limit information on the HUD."),
                ];
                if lobby.mode.team_based() {
                    rows.push(
                        row("Friendly fire", FriendlyFire)
                            .value(yes(settings.friendly_fire))
                            .hint("Allow teammates to damage one another."),
                    );
                }
                if lobby.mode.multi_team() {
                    rows.push(
                        row("Teams", Teams)
                            .value(settings.team_count.to_string())
                            .hint("Choose three to six teams for a Multi-Team game."),
                    );
                }
                if lobby.mode == super::rules::Mode::GunGame {
                    let sets = ["Standard", "Close Quarters", "Marksman", "Random"];
                    rows.push(
                        row("Weapon set", GunSelection)
                            .value(sets[usize::from(settings.gun_selection)])
                            .hint("Choose which weapons to use for Gun Game."),
                    );
                }
                rows.push(
                    row("Restore defaults", Reset)
                        .hint("Reset all rules to the defaults for this game mode."),
                );
                rows
            }
            Page::Modes => super::rules::Mode::ALL
                .into_iter()
                .map(|m| {
                    let defaults = m.defaults();
                    row(m.title(), Mode(m))
                        .value(if m.party() { "Party" } else { "Core" })
                        .hint(format!(
                            "{}     /     Score limit {}     /     Time limit {}",
                            if m.team_based() {
                                "Teams"
                            } else {
                                "Free-for-all"
                            },
                            limit(defaults.score_limit),
                            time_limit(defaults.time_limit),
                        ))
                })
                .collect(),
            Page::Maps => maps()
                .iter()
                .enumerate()
                .map(|(index, map)| {
                    let pack = match map.dlc {
                        Some(0) => "Bonus",
                        Some(1) => "Revolution",
                        Some(2) => "Uprising",
                        Some(3) => "Vengeance",
                        Some(4) => "Apocalypse",
                        _ => "Base game",
                    };
                    row(map.name, Map(index)).value(pack)
                })
                .collect(),
            Page::Zombies => vec![
                row("Play Solo", StartZombies)
                    .hint("Select difficulty on the Zombies title screen."),
                zm_map(),
                Row::open(Page::ZombieHost, "Host a private cooperative game."),
                browse(),
                Row::open(Page::Options, "Customize controls and audio."),
            ],
            Page::ZombieMaps => MapId::ALL
                .into_iter()
                .map(|id| {
                    row(id.title(), ZombieMap(id))
                        .hint("Select this map for your next Zombies game.")
                })
                .collect(),
            Page::ZombieHost => vec![
                row("Start Server", HostZombies)
                    .hint("Host up to four players on the selected map."),
                zm_map(),
                row("List on LAN", Hosting)
                    .value(yes(lobby.advertise_zombies))
                    .hint("If disabled, share the server IP with your party."),
                password(),
            ],
            Page::FindMatch => vec![
                Row::new("Find Match", Choice::Open(Page::Search))
                    .hint("Automatically join an available public LAN game in this mode."),
                mode(),
                browse(),
                Row::open(Page::Classes, "Choose a custom class before joining."),
                Row::open(Page::Streaks, "Select your scorestreaks."),
            ],
            Page::Search => vec![
                Row::new("Cancel Search", Choice::Back)
                    .hint("Looking for public games on your local network."),
                row("Host LAN Match", CreatePublic)
                    .hint("Stop searching and set up a public lobby for this game mode."),
            ],
            Page::Browser => {
                let mut rows = vec![
                    Row::open(
                        Page::Connect,
                        "Enter a server IP address and optional port.",
                    ),
                    password(),
                    row("Refresh", Refresh)
                        .value(format!("{} servers", lobby.listings.len()))
                        .hint("Available games refresh every two seconds."),
                ];
                for entry in &lobby.listings {
                    let mut server = row(&entry.lobby.name, Join(entry.addr));
                    if entry.locked {
                        server = server.icon("locked");
                    }
                    rows.push(
                        server
                            .value(format!(
                                "{}/{}    {} ms",
                                entry.players, entry.lobby.capacity, entry.ping_ms
                            ))
                            .hint(format!(
                                "{}    {}    {}",
                                entry.lobby.map, entry.lobby.mode, entry.addr
                            )),
                    );
                }
                rows
            }
            Page::Connect => vec![
                Row::new("Server Address", Choice::Edit(Field::Address))
                    .value(&lobby.address)
                    .hint(format!(
                        "Default port {}. Delete clears the current address.",
                        network::DEFAULT_PORT
                    )),
                password(),
                row("Join Server", Connect),
            ],
            _ => unreachable!(),
        }
    }

    fn config(&self) -> MatchConfig {
        MatchConfig {
            asset_root: self.lobby.root.clone(),
            map: self.lobby.map_id().into(),
            mode: self.lobby.mode,
            settings: self.lobby.settings,
            name: self.player.name.clone(),
            bots: if self.lobby.zombies {
                0
            } else {
                self.lobby.bots
            },
            loadout: self.player.current().clone(),
            streaks: self.player.streaks.clone(),
            fov: self.player.fov,
            ..default()
        }
    }

    fn host(&self) -> Lobby {
        let state = &self.lobby;
        Lobby {
            name: format!("{}'s game", self.player.name),
            map: state.map_id().into(),
            mode: if state.zombies {
                "survival"
            } else {
                state.mode.id()
            }
            .into(),
            zombies: state.zombies,
            capacity: if state.zombies {
                network::MAX_ZOMBIES_PLAYERS
            } else {
                state.capacity
            },
            bots: if state.zombies { 0 } else { state.bots },
            public: if state.zombies {
                state.advertise_zombies
            } else {
                state.hosting == Hosting::Public
            },
        }
    }

    fn join(&self, address: SocketAddr, listing: Option<&Listing>) -> Result<Launch, String> {
        if let Some(entry) = listing {
            if entry.players >= entry.lobby.capacity {
                return Err("The server is full.".into());
            }
            if entry.locked && self.lobby.password.is_empty() {
                return Err("Enter the server password first.".into());
            }
        }
        let password = if listing.is_none_or(|entry| entry.locked) {
            self.lobby.password.clone()
        } else {
            String::new()
        };
        let mut config = self.config();
        config.bots = 0;
        config.password = password;
        config.connect = Some(address);
        if self.lobby.zombies {
            if let Some(entry) = listing {
                config.map = MapId::parse(&entry.lobby.map)
                    .ok_or("Unknown Zombies map.")?
                    .key()
                    .to_owned();
            }
            return Ok(Launch::Multiplayer(config));
        }
        if let Some(entry) = listing {
            config.map = entry.lobby.map.clone();
            config.mode = Mode::parse(&entry.lobby.mode).ok_or("Unsupported game mode.")?;
        }
        config.settings = config.mode.defaults();
        config.validate()?;
        Ok(Launch::Multiplayer(config))
    }

    pub fn change_match(
        &mut self,
        action: MatchOption,
        step: i32,
    ) -> Result<Option<Launch>, String> {
        use MatchOption::*;
        let delta = if step < 0 { -1 } else { 1 };
        let lobby = &mut self.lobby;
        let settings = &mut lobby.settings;
        match action {
            Hosting if lobby.zombies => lobby.advertise_zombies = !lobby.advertise_zombies,
            Hosting => {
                use self::Hosting::{Offline, Private, Public};
                lobby.hosting = match (lobby.hosting, delta) {
                    (Offline, 1) | (Public, -1) => Private,
                    (Private, 1) | (Offline, -1) => Public,
                    _ => Offline,
                };
            }
            Bots => lobby.bots = cycle(lobby.bots, delta, 0, lobby.capacity - 1),
            Capacity => {
                lobby.capacity = cycle(lobby.capacity, delta, 2, network::MAX_PLAYERS);
                lobby.bots = lobby.bots.min(lobby.capacity - 1);
            }
            Score => {
                let (increment, maximum) = if lobby.mode == super::rules::Mode::GunGame {
                    (10, 200)
                } else if lobby.mode.defaults().score_limit < 10 {
                    (1, 1000)
                } else {
                    (5, 1000)
                };
                settings.score_limit =
                    (settings.score_limit as i32 + delta * increment).clamp(0, maximum) as u32;
            }
            Time => {
                settings.time_limit =
                    (settings.time_limit as i32 + delta * 30).clamp(0, 3600) as u32
            }
            Rounds => settings.round_limit = cycle(settings.round_limit, delta, 0, 12),
            Teams => settings.team_count = cycle(settings.team_count, delta, 2, 6),
            GunSelection => settings.gun_selection = cycle(settings.gun_selection, delta, 0, 3),
            Hardcore => settings.hardcore = !settings.hardcore,
            FriendlyFire => settings.friendly_fire = !settings.friendly_fire,
            _ if step != 0 => (),
            Reset => *settings = lobby.mode.defaults(),
            Mode(mode) => {
                if lobby.mode != mode {
                    lobby.mode = mode;
                    *settings = mode.defaults();
                }
                self.back();
            }
            Map(index) => {
                lobby.map = index;
                self.back();
            }
            ZombieMap(id) => {
                lobby.zombie = id;
                self.back();
            }
            Start => {
                let mut config = self.config();
                config.validate()?;
                if !exported(&config.level_root()) {
                    return Err(format!(
                        "Export {} with tools/export_assets.ps1 before playing.",
                        config.map
                    ));
                }
                if self.lobby.hosting != self::Hosting::Offline {
                    config.host = Some(self.host());
                    config.password = self.lobby.password.clone();
                }
                return Ok(Some(Launch::Multiplayer(config)));
            }
            StartZombies | HostZombies => {
                let id = lobby.zombie;
                if !id.root(&lobby.root).join("world.json").is_file() {
                    return Err(format!(
                        "Export {} with tools/export_assets.ps1 before playing.",
                        id.key()
                    ));
                }
                return Ok(Some(if matches!(action, HostZombies) {
                    Launch::Multiplayer(MatchConfig {
                        host: Some(self.host()),
                        password: self.lobby.password.clone(),
                        ..self.config()
                    })
                } else {
                    Launch::Zombies(id.key().to_owned())
                }));
            }
            Refresh => lobby.search(),
            CreatePublic => {
                self.back();
                self.lobby.hosting = self::Hosting::Public;
                self.lobby.password.clear();
                self.open(Page::Private);
            }
            Join(addr) => {
                let listing = self
                    .lobby
                    .listing(addr)
                    .ok_or("Server unavailable. Refresh the list.")?;
                return self.join(addr, Some(listing)).map(Some);
            }
            Connect => return self.join(self.lobby.address()?, None).map(Some),
        }
        Ok(None)
    }
}

fn cycle(value: u8, step: i32, first: u8, last: u8) -> u8 {
    let n = i32::from(first);
    (n + (i32::from(value) - n + step).rem_euclid(i32::from(last) - n + 1)) as u8
}

pub(super) fn refresh_browser(
    mut menu: ResMut<Menu>,
    controls: Res<ControlSettings>,
    mut browser: Local<Option<Browser>>,
    mut launch: MessageWriter<Launch>,
) {
    if !menu.lobby.searching {
        if browser.is_some() {
            *browser = None;
        }
        return;
    }
    if menu.lobby.restart {
        menu.lobby.restart = false;
        match Browser::search(network::DEFAULT_PORT) {
            Ok(search) => *browser = Some(search),
            Err(error) => {
                menu.error = Some(format!("Cannot search LAN: {error}"));
                menu.lobby.stop_search();
                return;
            }
        }
    }
    let Some(browser) = browser.as_mut() else {
        return;
    };
    browser.poll();
    if menu.page == Page::Search {
        if let Some(game) = browser.find(false, Some(menu.lobby.mode.id())) {
            match menu.join(game.addr, Some(game)) {
                Ok(action) => {
                    launch.write(action);
                }
                Err(e) => menu.error = Some(e),
            }
            menu.lobby.stop_search();
        }
        return;
    }
    if menu.page != Page::Browser {
        return;
    }
    let entries = browser
        .listings()
        .iter()
        .filter(|row| row.lobby.zombies == menu.lobby.zombies);
    let same = entries
        .clone()
        .map(|e| (e.addr, &e.lobby, e.players, e.ping_ms, e.locked))
        .eq(menu
            .lobby
            .listings
            .iter()
            .map(|e| (e.addr, &e.lobby, e.players, e.ping_ms, e.locked)));
    if !same {
        let focused = menu
            .rows
            .get(menu.selected)
            .and_then(|row| match row.choice {
                Choice::Match(MatchOption::Join(addr)) => Some(addr),
                _ => None,
            });
        let updated = entries.cloned().collect();
        menu.lobby.listings = updated;
        menu.refresh(&controls);
        if let Some(addr) = focused {
            menu.selected = menu
                .rows
                .iter()
                .position(
                    |row| matches!(row.choice, Choice::Match(MatchOption::Join(a)) if a == addr),
                )
                .unwrap_or(2);
        }
    }
}
