//! LAN discovery and reliable, server-authoritative game sessions.
//! The simulation owns its commands and world state. Neither crosses the
//! connection until the server has assigned the sender a player slot.

mod channel;
mod client;
mod input;
mod lobby;
mod server;
#[cfg(test)]
pub(super) mod tests;

pub use client::Client;
pub(crate) use input::InputBuffer;
pub use lobby::{Browser, Listing, Lobby};
pub use server::{Event, Server};

use bevy::prelude::{App, IntoScheduleConfigs, Plugin, PreUpdate, ResMut, SystemSet, Vec3};
use serde::{Deserialize, Serialize};
use std::{io, time::Duration};

pub const DEFAULT_PORT: u16 = 49760;
pub const MAX_NAME: usize = 24;
pub const MAX_PLAYERS: u8 = 18;
pub const MAX_ZOMBIES_PLAYERS: u8 = 4;

// Discovery and direct joins must agree on the gameplay protocol.
const DISCOVERY_PREFIX: &[u8; 8] = b"ORIGLAN\x02";
const VERSION: u16 = DISCOVERY_PREFIX[7] as u16;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const LOAD_TIMEOUT: Duration = Duration::from_secs(180);
const TIMEOUT: Duration = Duration::from_secs(45);

pub struct NetworkPlugin;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NetworkPump;

impl Plugin for NetworkPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, pump.in_set(NetworkPump));
    }
}

fn pump(server: Option<ResMut<Server>>, client: Option<ResMut<Client>>) {
    if let Some(mut server) = server {
        server.poll();
    }
    if let Some(mut client) = client {
        client.poll();
    }
}

pub(super) fn valid_name(name: &str, limit: usize) -> bool {
    !name.trim().is_empty() && name.chars().count() <= limit && !name.chars().any(char::is_control)
}

pub(super) fn valid_pose(
    name: &str,
    position: Vec3,
    velocity: Vec3,
    angles: [f32; 2],
    height: [f32; 2],
) -> bool {
    valid_name(name, MAX_NAME)
        && position.is_finite()
        && velocity.is_finite()
        && height.into_iter().all(|h| (0.1..=2.5).contains(&h))
        && angles.into_iter().all(f32::is_finite)
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)
        .map_err(|_| io::Error::other("Game session entropy unavailable"))?;
    Ok(bytes)
}

fn access_key(password: &str) -> io::Result<Option<[u8; 32]>> {
    if password.len() > 128 {
        return Err(invalid("Lobby password exceeds 128 bytes"));
    }
    Ok((!password.is_empty())
        .then(|| blake3::derive_key("origins LAN lobby access v1", password.as_bytes())))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Challenge {
    version: u16,
    nonce: [u8; 32],
    locked: bool,
}

impl Challenge {
    fn proof(&self, key: &[u8; 32], name: &str) -> blake3::Hash {
        blake3::Hasher::new_keyed(key)
            .update(&self.nonce)
            .update(name.as_bytes())
            .finalize()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    name: String,
    proof: Option<[u8; 32]>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Welcome {
    slot: u8,
    lobby: Lobby,
}

#[derive(Serialize, Deserialize)]
enum Rejection {
    Full,
    Finished,
    Password,
    Name,
    Reserved,
}

impl Rejection {
    fn message(&self) -> &'static str {
        match self {
            Self::Full => "The lobby is full",
            Self::Finished => "The match has ended",
            Self::Password => "Incorrect lobby password",
            Self::Name => "Invalid player name",
            Self::Reserved => "Slot reserved for the host",
        }
    }
}
