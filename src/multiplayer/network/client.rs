use super::{
    Challenge, HANDSHAKE_TIMEOUT, Join, Lobby, MAX_NAME, Rejection, TIMEOUT, VERSION, Welcome,
    access_key,
    channel::{
        CHALLENGE, Channel, Encoder, INPUT, JOIN, MAX_INPUT, MAX_SNAPSHOT, PING, PONG, REJECTED,
        SNAPSHOT, WELCOME, encode,
    },
    invalid, valid_name,
};
use bevy::prelude::Resource;
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io,
    net::{SocketAddr, TcpStream},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

struct Identity {
    name: String,
    key: Option<[u8; 32]>,
}

#[derive(Resource)]
pub struct Client {
    connecting: Option<JoinHandle<io::Result<TcpStream>>>,
    channel: Option<Channel>,
    identity: Option<Identity>,
    welcome: Option<Welcome>,
    snapshot: Vec<u8>,
    disconnected_snapshot: Option<(u8, Vec<u8>)>,
    inputs: Encoder,
    error: Option<String>,
    ping_ms: u32,
    last_ping: Option<Instant>,
}

impl Client {
    pub fn connect(addr: SocketAddr, name: String, password: String) -> io::Result<Self> {
        if !valid_name(&name, MAX_NAME) {
            return Err(invalid("Invalid player name"));
        }
        if addr.port() == 0 || addr.ip().is_unspecified() || addr.ip().is_multicast() {
            return Err(invalid("Invalid server address"));
        }
        let key = access_key(&password)?;
        let connecting = thread::Builder::new()
            .name("connect".into())
            .spawn(move || TcpStream::connect_timeout(&addr, Duration::from_secs(5)))?;
        Ok(Self {
            connecting: Some(connecting),
            channel: None,
            identity: Some(Identity { name, key }),
            welcome: None,
            snapshot: Vec::new(),
            disconnected_snapshot: None,
            inputs: Encoder::default(),
            error: None,
            ping_ms: 0,
            last_ping: None,
        })
    }

    pub fn slot(&self) -> Option<u8> {
        self.welcome.as_ref().map(|w| w.slot)
    }

    pub fn lobby(&self) -> Option<&Lobby> {
        self.welcome.as_ref().map(|w| &w.lobby)
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn ping_ms(&self) -> u32 {
        self.ping_ms
    }

    fn fail(&mut self, error: io::Error) {
        // A complete match result can arrive in the same poll as the host's FIN.
        // Keep it separate from the closed session and never expose a partial packet.
        if matches!(
            error.kind(),
            io::ErrorKind::UnexpectedEof
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::NotConnected
        ) && !self.snapshot.is_empty()
            && let Some(welcome) = &self.welcome
            && !welcome.lobby.zombies
        {
            self.disconnected_snapshot = Some((welcome.slot, std::mem::take(&mut self.snapshot)));
        }
        self.error = Some(error.to_string());
        self.channel = None;
        self.identity = None;
        self.welcome = None;
        self.snapshot = Vec::new();
    }

    pub(crate) fn has_disconnected_snapshot(&self) -> bool {
        self.disconnected_snapshot.is_some()
    }

    pub(crate) fn take_disconnected_snapshot<S: DeserializeOwned>(&mut self) -> Option<(u8, S)> {
        let (slot, bytes) = self.disconnected_snapshot.take()?;
        Some((slot, serde_json::from_slice(&bytes).ok()?))
    }

    fn receive(&mut self) -> io::Result<()> {
        if self
            .connecting
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
            && let Some(handle) = self.connecting.take()
        {
            let stream = handle
                .join()
                .map_err(|_| io::Error::other("Connection failed"))??;
            self.channel = Some(Channel::new(stream)?);
        }
        let Some(channel) = &mut self.channel else {
            return Ok(());
        };
        channel.flush()?;
        for _ in 0..32 {
            let limit = if self.welcome.is_some() {
                MAX_SNAPSHOT
            } else {
                MAX_INPUT
            };
            let Some((kind, bytes)) = channel.next(limit)? else {
                break;
            };
            match kind {
                CHALLENGE if self.identity.is_some() => {
                    let challenge: Challenge = serde_json::from_slice(bytes)?;
                    if challenge.version != VERSION {
                        return Err(invalid("Incompatible game version"));
                    }
                    let identity = self.identity.take().unwrap();
                    let proof = identity
                        .key
                        .filter(|_| challenge.locked)
                        .map(|key| *challenge.proof(&key, &identity.name).as_bytes());
                    channel.send(encode(
                        JOIN,
                        &Join {
                            name: identity.name,
                            proof,
                        },
                    )?)?;
                }
                WELCOME if self.identity.is_none() && self.welcome.is_none() => {
                    let welcome: Welcome = serde_json::from_slice(bytes)?;
                    welcome.lobby.validate()?;
                    if welcome.slot >= welcome.lobby.capacity {
                        return Err(invalid("Invalid player slot"));
                    }
                    self.welcome = Some(welcome);
                }
                REJECTED => {
                    let rejection: Rejection = serde_json::from_slice(bytes)?;
                    return Err(invalid(rejection.message()));
                }
                SNAPSHOT if self.welcome.is_some() => std::mem::swap(&mut self.snapshot, bytes),
                PONG if self.welcome.is_some() => {
                    if let Some(sent) = self.last_ping {
                        self.ping_ms = sent.elapsed().as_millis() as u32;
                    }
                }
                _ => return Err(invalid("Unexpected game packet")),
            }
        }
        let timeout = if self.welcome.is_some() {
            TIMEOUT
        } else {
            HANDSHAKE_TIMEOUT
        };
        if channel.last_packet.elapsed() >= timeout {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if self.welcome.is_some()
            && self
                .last_ping
                .is_none_or(|sent| sent.elapsed() >= Duration::from_secs(2))
        {
            channel.send(encode(PING, &())?)?;
            self.last_ping = Some(Instant::now());
        }
        Ok(())
    }

    pub fn poll(&mut self) {
        if let Err(error) = self.receive() {
            self.fail(error);
        }
    }

    pub fn send(&mut self, input: &impl Serialize) -> bool {
        let (Some(_), Some(channel)) = (&self.welcome, &mut self.channel) else {
            return false;
        };
        let Ok(frame) = self.inputs.encode(INPUT, input) else {
            return false;
        };
        if let Err(error) = channel.send(frame) {
            self.fail(error);
            return false;
        }
        true
    }

    pub fn snapshot<S: DeserializeOwned>(&mut self) -> Option<S> {
        if self.snapshot.is_empty() {
            return None;
        }
        let decoded = serde_json::from_slice(&self.snapshot);
        self.snapshot.clear();
        match decoded {
            Ok(value) => Some(value),
            Err(_) => {
                self.fail(invalid("Incompatible game state"));
                None
            }
        }
    }
}
