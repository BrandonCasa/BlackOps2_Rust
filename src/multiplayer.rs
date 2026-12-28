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

pub use launch::run;
pub use level::{Level, LevelReady, Spawn};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, path::PathBuf, sync::OnceLock};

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
    pub host: Option<network::Lobby>,
    pub bind: Option<SocketAddr>,
    pub connect: Option<SocketAddr>,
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
            host: None,
            bind: None,
            connect: None,
            password: String::new(),
        }
    }
}

impl MatchConfig {
    pub fn level_root(&self) -> PathBuf {
        self.asset_root.join("levels").join(&self.map)
    }

    fn validate(&self) -> Result<(), String> {
        if !maps().iter().any(|entry| entry.id == self.map) {
            return Err(format!("Unknown multiplayer map {}", self.map));
        }
        if self.connect.is_some() && self.host.is_some() {
            return Err("Choose either host or join".into());
        }
        if self.name.trim().is_empty()
            || self.name.chars().count() > network::MAX_NAME
            || self.name.chars().any(char::is_control)
        {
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
    Disconnected(String),
    Campaign,
    Zombies(String),
    ZombiesHost {
        lobby: network::Lobby,
        password: String,
    },
    ZombiesJoin {
        address: SocketAddr,
        name: String,
        password: String,
        map: String,
    },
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
