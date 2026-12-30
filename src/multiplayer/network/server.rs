use super::{
    Challenge, HANDSHAKE_TIMEOUT, Join, Lobby, MAX_NAME, Rejection, TIMEOUT, VERSION, Welcome,
    access_key,
    channel::{
        CHALLENGE, Channel, Encoder, INPUT, JOIN, MAX_INPUT, PING, PONG, REJECTED, SNAPSHOT,
        WELCOME, encode,
    },
    invalid,
    lobby::Discovery,
    random, valid_name,
};
use bevy::prelude::Resource;
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::VecDeque,
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    time::Instant,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Event<I> {
    Joined { slot: u8, name: String },
    Left { slot: u8 },
    Input { slot: u8, value: I },
}

struct Peer {
    channel: Channel,
    challenge: Challenge,
    slot: Option<u8>,
    received_input: bool,
    closing: Option<Instant>,
    queued: u8,
}

impl Peer {
    fn new(stream: TcpStream, locked: bool) -> io::Result<Self> {
        let challenge = Challenge {
            version: VERSION,
            nonce: random()?,
            locked,
        };
        let mut channel = Channel::new(stream)?;
        channel.send(encode(CHALLENGE, &challenge)?)?;
        Ok(Self {
            channel,
            challenge,
            slot: None,
            received_input: false,
            closing: None,
            queued: 0,
        })
    }

    fn reject(&mut self, reason: Rejection) -> io::Result<()> {
        self.channel.send(encode(REJECTED, &reason)?)?;
        Err(invalid(reason.message()))
    }
}

#[derive(Resource)]
pub struct Server {
    listener: TcpListener,
    discovery: Option<Discovery>,
    closed: bool,
    lobby: Lobby,
    key: Option<[u8; 32]>,
    host: bool,
    peers: Vec<Peer>,
    events: VecDeque<Event<Vec<u8>>>,
    snapshots: Encoder,
}

impl Server {
    pub fn bind(addr: SocketAddr, lobby: Lobby, password: String) -> io::Result<Self> {
        lobby.validate()?;
        let key = access_key(&password)?;
        let mut listener = TcpListener::bind(addr)?;
        let discovery = lobby
            .public
            .then(|| Discovery::bind(addr, &mut listener, &lobby, key.is_some()))
            .transpose()?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            discovery,
            closed: false,
            lobby,
            key,
            host: false,
            peers: Vec::new(),
            events: VecDeque::new(),
            snapshots: Encoder::default(),
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    pub fn lobby(&self) -> &Lobby {
        &self.lobby
    }

    pub fn has_remote_players(&self) -> bool {
        self.peers.iter().any(|peer| peer.slot.is_some())
    }

    pub fn players(&self) -> u8 {
        u8::from(self.host) + self.peers.iter().filter(|peer| peer.slot.is_some()).count() as u8
    }

    pub fn reserve_host(&mut self) {
        self.host = true;
        if let Some(index) = self.peers.iter().position(|peer| peer.slot == Some(0)) {
            let _ = self.peers[index].reject(Rejection::Reserved);
            self.disconnect(index);
        }
    }

    /// Keep playing clients connected for the scoreboard, but stop discovery
    /// and cancel any joins the simulation has not consumed yet. Returns true
    /// only on the transition to closed.
    pub fn close_admission(&mut self) -> bool {
        if self.closed {
            return false;
        }
        self.closed = true;
        self.discovery = None;
        for index in (0..self.peers.len()).rev() {
            if let Some(id) = self.peers[index].slot
                && self
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Joined { slot, .. } if *slot == id))
            {
                self.end_pending(index);
            }
        }
        true
    }

    pub fn reject_unspawned(&mut self, slot: u8) {
        if self.closed
            && let Some(index) = self.peers.iter().position(|peer| peer.slot == Some(slot))
        {
            self.end_pending(index);
        }
    }

    fn end_pending(&mut self, index: usize) {
        // The client may already have sent its first ping. Dropping a socket
        // with unread data can reset it before the rejection is delivered.
        self.release_slot(index);
        let peer = &mut self.peers[index];
        peer.closing = Some(Instant::now());
        let _ = peer.reject(Rejection::Finished);
    }

    fn join(&mut self, index: usize, join: Join) -> io::Result<()> {
        if !valid_name(&join.name, MAX_NAME) {
            return self.peers[index].reject(Rejection::Name);
        }
        if let Some(key) = &self.key
            && join.proof.map(blake3::Hash::from)
                != Some(self.peers[index].challenge.proof(key, &join.name))
        {
            return self.peers[index].reject(Rejection::Password);
        }
        let Some(slot) = (u8::from(self.host)..self.lobby.capacity)
            .find(|&id| !self.peers.iter().any(|peer| peer.slot == Some(id)))
        else {
            return self.peers[index].reject(Rejection::Full);
        };
        let welcome = Welcome {
            slot,
            lobby: self.lobby.clone(),
        };
        let peer = &mut self.peers[index];
        peer.channel.send(encode(WELCOME, &welcome)?)?;
        peer.slot = Some(slot);
        self.events.push_back(Event::Joined {
            slot,
            name: join.name,
        });
        Ok(())
    }

    fn disconnect(&mut self, index: usize) {
        self.release_slot(index);
        self.peers.swap_remove(index);
    }

    fn release_slot(&mut self, index: usize) {
        let Some(slot) = self.peers[index].slot.take() else {
            return;
        };
        // If the simulation never observed this join, there's no player to remove.
        let mut joined = false;
        self.events.retain(|event| match event {
            Event::Joined { slot: id, .. } if *id == slot => {
                joined = true;
                false
            }
            Event::Input { slot: id, .. } => *id != slot,
            _ => true,
        });
        if !joined {
            self.events.push_back(Event::Left { slot });
        }
    }

    fn receive(&mut self, index: usize) -> io::Result<()> {
        self.peers[index].channel.flush()?;
        if self.peers[index]
            .closing
            .is_some_and(|start| start.elapsed() >= HANDSHAKE_TIMEOUT)
        {
            return Err(io::ErrorKind::TimedOut.into());
        }
        for _ in 0..32 {
            let peer = &mut self.peers[index];
            let Some((kind, bytes)) = peer.channel.next(MAX_INPUT)? else {
                break;
            };
            if peer.closing.is_some() {
                continue;
            }
            match (peer.slot, kind) {
                (None, JOIN) if self.closed => return peer.reject(Rejection::Finished),
                (None, JOIN) => {
                    let join = serde_json::from_slice(bytes)?;
                    self.join(index, join)?;
                }
                (Some(slot), INPUT) => {
                    peer.received_input = true;
                    // Bound per-player memory while a map is loading or a game is paused.
                    if peer.queued < 128 {
                        self.events.push_back(Event::Input {
                            slot,
                            value: std::mem::take(bytes),
                        });
                        peer.queued += 1;
                    } else if let Some(Event::Input { value, .. }) =
                        self.events.iter_mut().rev().find(
                            |event| matches!(event, Event::Input { slot: id, .. } if *id == slot),
                        )
                    {
                        std::mem::swap(value, bytes);
                    }
                }
                (Some(_), PING) => peer.channel.send(encode(PONG, &())?)?,
                _ => return Err(invalid("Unexpected game packet")),
            }
        }
        let peer = &self.peers[index];
        let timeout = if peer.slot.is_none() {
            HANDSHAKE_TIMEOUT
        } else if !peer.received_input {
            super::LOAD_TIMEOUT
        } else {
            TIMEOUT
        };
        if peer.channel.last_packet.elapsed() >= timeout {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }

    pub fn poll(&mut self) {
        for _ in 0..8 {
            let Ok((stream, _)) = self.listener.accept() else {
                break;
            };
            if self.peers.len() < self.lobby.capacity as usize + 8
                && let Ok(peer) = Peer::new(stream, self.key.is_some())
            {
                self.peers.push(peer);
            }
        }
        for index in (0..self.peers.len()).rev() {
            if self.receive(index).is_err() {
                self.disconnect(index);
            }
        }
        if self.discovery.is_some() {
            let players = self.players();
            if let Some(discovery) = &mut self.discovery {
                discovery.answer(players);
            }
        }
    }

    pub fn drain<I: DeserializeOwned>(&mut self) -> impl Iterator<Item = Event<I>> {
        for peer in &mut self.peers {
            peer.queued = 0;
        }
        self.events.drain(..).filter_map(|event| match event {
            Event::Joined { slot, name } => Some(Event::Joined { slot, name }),
            Event::Left { slot } => Some(Event::Left { slot }),
            Event::Input { slot, value } => Some(Event::Input {
                slot,
                value: serde_json::from_slice(&value).ok()?,
            }),
        })
    }

    pub fn broadcast(&mut self, snapshot: &impl Serialize) -> bool {
        if !self.has_remote_players() {
            return false;
        }
        let Ok(frame) = self.snapshots.encode(SNAPSHOT, snapshot) else {
            log::warn!("Unable to encode the game snapshot within the packet limit");
            return false;
        };
        for index in (0..self.peers.len()).rev() {
            let peer = &mut self.peers[index];
            if peer.slot.is_some() && peer.channel.send(frame.clone()).is_err() {
                self.disconnect(index);
            }
        }
        true
    }
}
