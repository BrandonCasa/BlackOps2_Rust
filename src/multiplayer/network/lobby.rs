use super::{
    DISCOVERY_PREFIX, MAX_NAME, MAX_PLAYERS, MAX_ZOMBIES_PLAYERS, invalid, random, valid_name,
};
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

const REFRESH: Duration = Duration::from_secs(2);
const EXPIRY: Duration = Duration::from_secs(6);
const MAX_LISTINGS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lobby {
    pub name: String,
    pub map: String,
    pub mode: String,
    pub zombies: bool,
    pub capacity: u8,
    pub bots: u8,
    pub public: bool,
}

impl Lobby {
    pub(super) fn validate(&self) -> io::Result<()> {
        let limit = if self.zombies {
            MAX_ZOMBIES_PLAYERS
        } else {
            MAX_PLAYERS
        };
        let valid_id = |id: &str| {
            (1..=64).contains(&id.len())
                && id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        };
        if !valid_name(&self.name, MAX_NAME * 2) {
            return Err(invalid("Invalid lobby name"));
        }
        if !valid_id(&self.map) || !valid_id(&self.mode) {
            return Err(invalid("Invalid map or game mode"));
        }
        if !(1..=limit).contains(&self.capacity) || self.bots > self.capacity {
            return Err(invalid("Invalid player or bot count"));
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Advert {
    id: u64,
    lobby: Lobby,
    players: u8,
    locked: bool,
}

pub(super) struct Discovery {
    socket: UdpSocket,
    advert: Advert,
    response: Vec<u8>,
}

fn on_lan(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_unicast_link_local() || ip.is_loopback(),
    }
}

fn port_conflict(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
    )
}

// TCP and UDP reservations are independent in both directions. Hold each
// candidate until TCP has claimed the same port, with bounded retries.
fn shared_port(
    mut reserve: impl FnMut() -> io::Result<UdpSocket>,
) -> io::Result<(TcpListener, UdpSocket)> {
    let mut remaining = 16;
    loop {
        let socket = reserve()?;
        remaining -= 1;
        match TcpListener::bind(socket.local_addr()?) {
            Ok(listener) => return Ok((listener, socket)),
            Err(e) if remaining > 0 && port_conflict(&e) => continue,
            Err(e) => return Err(e),
        }
    }
}

impl Discovery {
    pub(super) fn bind(
        requested: SocketAddr,
        listener: &mut TcpListener,
        lobby: &Lobby,
        locked: bool,
    ) -> io::Result<Self> {
        let socket = match UdpSocket::bind(listener.local_addr()?) {
            Ok(socket) => socket,
            Err(error) if requested.port() == 0 && port_conflict(&error) => {
                let (tcp, udp) = shared_port(|| UdpSocket::bind(requested))?;
                *listener = tcp;
                udp
            }
            Err(error) => return Err(error),
        };
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            advert: Advert {
                id: u64::from_le_bytes(random()?),
                lobby: lobby.clone(),
                players: 0,
                locked,
            },
            response: Vec::new(),
        })
    }

    pub(super) fn answer(&mut self, players: u8) {
        let mut request = [0; 17];
        for _ in 0..32 {
            let Ok((n, addr)) = self.socket.recv_from(&mut request) else {
                break;
            };
            if n != 16 || !request.starts_with(DISCOVERY_PREFIX) || !on_lan(addr.ip()) {
                continue;
            }
            self.advert.players = players;
            self.response.clear();
            self.response.extend_from_slice(&request[..n]);
            if serde_json::to_writer(&mut self.response, &self.advert).is_ok() {
                let _ = self.socket.send_to(&self.response, addr);
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Listing {
    pub addr: SocketAddr,
    pub lobby: Lobby,
    pub players: u8,
    pub locked: bool,
    pub ping_ms: u32,
    id: u64,
    seen: Instant,
}

#[derive(Resource)]
pub struct Browser {
    socket: UdpSocket,
    port: u16,
    request: [u8; 16],
    sent: Instant,
    listings: Vec<Listing>,
}

impl Browser {
    pub fn search(port: u16) -> io::Result<Self> {
        let mut browser = Self::new(port)?;
        browser.probe(Instant::now());
        Ok(browser)
    }

    fn new(port: u16) -> io::Result<Self> {
        if port == 0 {
            return Err(invalid("Supply a nonzero LAN port"));
        }
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_nonblocking(true)?;
        socket.set_broadcast(true)?;
        let mut request = [0; 16];
        request[..8].copy_from_slice(DISCOVERY_PREFIX);
        request[8..].copy_from_slice(&random::<8>()?);
        Ok(Self {
            socket,
            port,
            request,
            sent: Instant::now(),
            listings: Vec::new(),
        })
    }

    fn probe(&mut self, now: Instant) {
        self.sent = now;
        let sequence = u64::from_le_bytes(self.request[8..].try_into().unwrap()).wrapping_add(1);
        self.request[8..].copy_from_slice(&sequence.to_le_bytes());
        for ip in [Ipv4Addr::LOCALHOST, Ipv4Addr::BROADCAST] {
            let _ = self.socket.send_to(&self.request, (ip, self.port));
        }
    }

    /// Returns whether the server list changed, including expired entries.
    pub fn poll(&mut self) -> bool {
        let now = Instant::now();
        let mut response = [0; 1024];
        let mut updated = false;
        for _ in 0..32 {
            let Ok((n, addr)) = self.socket.recv_from(&mut response) else {
                break;
            };
            if addr.port() != self.port || !on_lan(addr.ip()) {
                continue;
            }
            if let Some(bytes) = response[..n].strip_prefix(&self.request)
                && let Ok(advert) = serde_json::from_slice::<Advert>(bytes)
                && advert.lobby.public
                && advert.players <= advert.lobby.capacity
                && advert.lobby.validate().is_ok()
            {
                updated |= self.record(addr, advert, now);
            }
        }
        if updated {
            self.listings
                .sort_unstable_by_key(|item| (item.ping_ms, Reverse(item.players), item.addr));
        }
        if now.duration_since(self.sent) >= REFRESH {
            let count = self.listings.len();
            self.listings
                .retain(|item| now.duration_since(item.seen) < EXPIRY);
            updated |= count != self.listings.len();
            self.probe(now);
        }
        updated
    }

    fn record(&mut self, addr: SocketAddr, advert: Advert, now: Instant) -> bool {
        let listing = Listing {
            addr,
            lobby: advert.lobby,
            players: advert.players,
            locked: advert.locked,
            ping_ms: now.duration_since(self.sent).as_millis() as u32,
            id: advert.id,
            seen: now,
        };
        if let Some(old) = self
            .listings
            .iter_mut()
            .find(|old| old.id == listing.id || old.addr == addr)
        {
            // A local host can reply both to the broadcast and to the loopback probe.
            if old.seen >= self.sent && old.addr.ip().is_loopback() && !addr.ip().is_loopback() {
                return false;
            }
            old.seen = now;
            if *old == listing {
                return false;
            }
            *old = listing;
        } else if self.listings.len() < MAX_LISTINGS {
            self.listings.push(listing);
        } else {
            return false;
        }
        true
    }

    pub fn listings(&self) -> &[Listing] {
        &self.listings
    }

    pub fn find(&self, zombies: bool, mode: Option<&str>) -> Option<&Listing> {
        self.listings.iter().find(|item| {
            !item.locked
                && item.players < item.lobby.capacity
                && item.lobby.zombies == zombies
                && mode.is_none_or(|id| item.lobby.mode == id)
        })
    }
}
