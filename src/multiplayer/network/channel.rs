use super::invalid;
use serde::Serialize;
use std::{
    collections::VecDeque,
    io::{self, ErrorKind, Read, Write},
    net::TcpStream,
    sync::Arc,
    time::Instant,
};

pub(super) const CHALLENGE: u8 = 1;
pub(super) const JOIN: u8 = 2;
pub(super) const WELCOME: u8 = 3;
pub(super) const REJECTED: u8 = 4;
pub(super) const INPUT: u8 = 5;
pub(super) const SNAPSHOT: u8 = 6;
pub(super) const PING: u8 = 7;
pub(super) const PONG: u8 = 8;

pub(super) const MAX_INPUT: usize = 4096;
pub(super) const MAX_SNAPSHOT: usize = 512 * 1024;
const HEADER: usize = 5;

pub(super) type Frame = Arc<Vec<u8>>;

#[derive(Default)]
pub(super) struct Encoder(Frame);

impl Encoder {
    // Most sends finish immediately. Keep their allocation for the next tick,
    // but never copy or overwrite a frame still queued on a slow connection.
    pub fn encode(&mut self, kind: u8, value: &impl Serialize) -> io::Result<Frame> {
        if Arc::strong_count(&self.0) > 1 {
            self.0 = Frame::default();
        }
        let bytes = Arc::make_mut(&mut self.0);
        bytes.clear();
        bytes.resize(HEADER, kind);
        serde_json::to_writer(&mut *bytes, value)?;
        let length = bytes.len() - HEADER;
        let max = if kind == SNAPSHOT {
            MAX_SNAPSHOT
        } else {
            MAX_INPUT
        };
        if length > max {
            self.0 = Frame::default();
            return Err(invalid("Game packet exceeds size limit"));
        }
        bytes[1..HEADER].copy_from_slice(&(length as u32).to_be_bytes());
        Ok(self.0.clone())
    }
}

pub(super) fn encode(kind: u8, value: &impl Serialize) -> io::Result<Frame> {
    Encoder::default().encode(kind, value)
}

fn fill(stream: &mut TcpStream, bytes: &mut [u8], offset: &mut usize) -> io::Result<bool> {
    while *offset < bytes.len() {
        match stream.read(&mut bytes[*offset..]) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => *offset += n,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(false),
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

pub(super) struct Channel {
    stream: TcpStream,
    header: [u8; HEADER],
    header_read: usize,
    body: Vec<u8>,
    body_read: usize,
    pending: VecDeque<Frame>,
    written: usize,
    pub last_packet: Instant,
}

impl Channel {
    pub fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            header: [0; HEADER],
            header_read: 0,
            body: Vec::new(),
            body_read: 0,
            pending: VecDeque::new(),
            written: 0,
            last_packet: Instant::now(),
        })
    }

    /// Parse in place, take the payload for a deferred command, or swap it
    /// with the previous snapshot. Only complete packets leave the channel.
    pub fn next(&mut self, max: usize) -> io::Result<Option<(u8, &mut Vec<u8>)>> {
        if self.header_read < HEADER {
            if !fill(&mut self.stream, &mut self.header, &mut self.header_read)? {
                return Ok(None);
            }
            let length = u32::from_be_bytes(self.header[1..].try_into().unwrap()) as usize;
            if length > max || length == 0 || (self.header[0] != SNAPSHOT && length > MAX_INPUT) {
                return Err(invalid("Invalid game packet size"));
            }
            self.body.resize(length, 0);
        }
        if !fill(&mut self.stream, &mut self.body, &mut self.body_read)? {
            return Ok(None);
        }
        self.header_read = 0;
        self.body_read = 0;
        self.last_packet = Instant::now();
        Ok(Some((self.header[0], &mut self.body)))
    }

    pub fn send(&mut self, frame: Frame) -> io::Result<()> {
        if frame[0] == SNAPSHOT && !self.pending.is_empty() {
            // A partially written frame must finish, but an unsent world state is obsolete.
            let mut partial = self.written != 0;
            self.pending
                .retain(|old| std::mem::take(&mut partial) || old[0] != SNAPSHOT);
        }
        if self.pending.len() >= 128 {
            return Err(io::Error::new(
                ErrorKind::ConnectionAborted,
                "Slow connection",
            ));
        }
        self.pending.push_back(frame);
        self.flush()
    }

    pub fn flush(&mut self) -> io::Result<()> {
        while let Some(frame) = self.pending.front() {
            match self.stream.write(&frame[self.written..]) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => self.written += n,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(error) => return Err(error),
            }
            if self.written == frame.len() {
                self.pending.pop_front();
                self.written = 0;
            }
        }
        Ok(())
    }
}
