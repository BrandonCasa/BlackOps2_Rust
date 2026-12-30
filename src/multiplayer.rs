//! Shared front end, multiplayer sessions and private Zombies hosts.
pub mod arsenal;
pub mod combat;
mod launch;
mod level;
pub mod menu;
pub mod network;
pub mod rules;
mod scene;
#[cfg(feature = "dev-tools")]
mod validation;
mod zombies;

pub(crate) use launch::load_failed;
pub use launch::run;
pub use level::{Level, LevelReady, Spawn};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::OnceLock,
};

#[derive(Resource, Clone)]
pub struct AssetRoot(pub PathBuf);

#[derive(Resource)]
pub struct LaunchError(pub String);

#[derive(Resource)]
pub struct CampaignInstalled(pub bool);

#[derive(Deserialize, Debug)]
pub struct MapInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub dlc: Option<u8>,
}

pub fn maps() -> &'static [MapInfo] {
    static MAPS: OnceLock<Vec<MapInfo>> = OnceLock::new();
    MAPS.get_or_init(|| {
        serde_json::from_str(include_str!("../gameplay/multiplayer/maps.json"))
            .expect("Multiplayer map catalog")
    })
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub enum Connection {
    #[default]
    Offline,
    Host {
        bind: Option<SocketAddr>,
        capacity: u8,
        public: bool,
    },
    Join(SocketAddr),
}

#[derive(Resource, Clone, Serialize, Deserialize)]
pub struct MatchConfig {
    pub asset_root: PathBuf,
    pub map: String,
    pub mode: rules::Mode,
    pub settings: rules::MatchSettings,
    pub bots: u8,
    pub name: String,
    pub loadout: arsenal::Loadout,
    pub streaks: [String; 3],
    pub fov: f32,
    pub connection: Connection,
    pub password: String,
}

impl Default for MatchConfig {
    fn default() -> Self {
        let mode = rules::Mode::default();
        Self {
            asset_root: default(),
            map: maps()[0].id.to_owned(),
            mode,
            settings: mode.defaults(),
            bots: 5,
            name: "Player".into(),
            loadout: default(),
            streaks: rules::default_streaks(),
            fov: 90.,
            connection: Connection::Offline,
            password: String::new(),
        }
    }
}

impl MatchConfig {
    pub fn level_root(&self) -> PathBuf {
        self.asset_root.join("levels").join(&self.map)
    }

    // Advertise the match we're about to start. The menu and CLI only choose
    // how to connect, so they cannot publish a different map or player count.
    fn host_lobby(&self, dedicated: bool) -> Option<(SocketAddr, network::Lobby)> {
        let Connection::Host {
            bind,
            capacity,
            public,
        } = self.connection
        else {
            return None;
        };
        let zombies = crate::maps::MapId::parse(&self.map).is_some();
        let address = bind
            .unwrap_or_else(|| SocketAddr::from((Ipv4Addr::UNSPECIFIED, network::DEFAULT_PORT)));
        let lobby = network::Lobby {
            name: if dedicated {
                "Dedicated server".into()
            } else {
                format!("{}'s game", self.name)
            },
            map: self.map.clone(),
            mode: if zombies { "survival" } else { self.mode.id() }.into(),
            zombies,
            capacity,
            bots: self.bots,
            public,
        };
        Some((address, lobby))
    }

    fn validate(&self) -> Result<(), String> {
        if !maps().iter().any(|entry| entry.id == self.map) {
            return Err(format!("Unknown multiplayer map {}", self.map));
        }
        if !network::valid_name(&self.name, network::MAX_NAME) {
            return Err("Invalid player name".into());
        }
        if !(50.0..=150.0).contains(&self.fov) {
            return Err("Invalid field of view".into());
        }
        if self.bots > network::MAX_PLAYERS {
            return Err("Too many bots".into());
        }
        self.loadout.validate()?;
        if !rules::valid_streaks(&self.streaks) {
            return Err("Invalid scorestreak selection".into());
        }
        self.settings.validate(self.mode)
    }
}

#[derive(Message, Clone, Serialize, Deserialize)]
pub enum Launch {
    Menu,
    MultiplayerMenu,
    Disconnected(String),
    Campaign,
    Zombies(String),
    Multiplayer(MatchConfig),
    Quit,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_catalog_maps_can_resolve_levels() {
        let mut ids = std::collections::HashSet::new();
        assert_eq!(maps().len(), 31);
        for map in maps() {
            assert!(ids.insert(map.id));
            assert!(map.id.starts_with("mp_"));
            assert!(!map.name.trim().is_empty());
            for mode in rules::Mode::ALL {
                MatchConfig {
                    map: map.id.to_owned(),
                    settings: mode.defaults(),
                    mode,
                    ..default()
                }
                .validate()
                .unwrap();
            }
        }
        for bad in ["", "../origins", "mp_raid/..", "zm_tomb"] {
            assert!(
                MatchConfig {
                    map: bad.into(),
                    ..default()
                }
                .validate()
                .is_err()
            );
        }
    }
}
