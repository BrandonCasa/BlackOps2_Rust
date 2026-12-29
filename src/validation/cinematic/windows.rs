//! Nonblocking mpv transport used only by the Windows validator.
use super::{Control, Playback};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    time::{Duration, Instant},
};

pub(super) type Pipe = interprocess::os::windows::named_pipe::DuplexPipeStream<
    interprocess::os::windows::named_pipe::pipe_mode::Bytes,
>;

impl Playback {
    pub(super) fn send(&mut self, command: Value, id: u32) -> Result<(), String> {
        writeln!(
            self.pipe.as_mut().unwrap(),
            "{}",
            json!({"command":command,"request_id":id})
        )
        .map_err(|e| format!("Cinematic IPC write: {e}"))
    }
    pub(super) fn poll(&mut self, pipe_name: &str) -> Result<Vec<Control>, String> {
        if self.report.terminal.is_some() {
            return Ok(Vec::new());
        }
        if self.pipe.is_none() {
            let stream = match Pipe::connect_by_path_with_wait_mode(
                pipe_name,
                interprocess::ConnectWaitMode::Timeout(Duration::ZERO),
            ) {
                Ok(stream) => stream,
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::WouldBlock
                    ) && self.started.elapsed() < Duration::from_secs(5) =>
                {
                    return Ok(Vec::new());
                }
                Err(error) => return Err(format!("Attach ending observation: {error}")),
            };
            stream
                .set_nonblocking(true)
                .map_err(|e| format!("Cinematic nonblocking IPC: {e}"))?;
            self.pipe = Some(stream);
            for (id, name) in ["path", "time-pos", "duration", "speed", "pause"]
                .into_iter()
                .enumerate()
            {
                self.send(json!(["observe_property", id, name]), id as u32)?;
            }
            for (key, message) in [
                ("ESC", "validator-toggle-pause"),
                ("F12", "validator-abort"),
                ("SPACE", "validator-skip"),
            ] {
                self.send(
                    json!(["keybind", key, format!("script-message {message}")]),
                    20,
                )?;
            }
            self.send(
                json!([
                    "show-text",
                    "Origins Easter egg ending | ESC pause | F12 abort",
                    600000
                ]),
                21,
            )?;
        }
        let mut controls = Vec::new();
        let mut bytes = [0u8; 8192];
        loop {
            match self.pipe.as_mut().unwrap().read(&mut bytes) {
                Ok(0) => {
                    // An empty nonblocking Windows pipe can return zero while still open.
                    break;
                }
                Ok(count) => self.receive(&bytes[..count], &mut controls)?,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {
                    if self.report.terminal.is_none() {
                        return Err("Cinematic IPC closed before terminal evidence".into());
                    }
                    break;
                }
                Err(error) => return Err(format!("Cinematic IPC read: {error}")),
            }
        }
        if self.report.terminal.is_some() {
            return Ok(controls);
        }
        self.check_telemetry()?;
        if !self.released && self.started.elapsed() > Duration::from_secs(5) {
            return Err("Ending properties were unavailable before playback".into());
        }
        if self.ping.elapsed() > Duration::from_millis(500) {
            self.send(json!(["get_property", "pause"]), 30)?;
            self.ping = Instant::now();
        }
        if !self.released
            && self.observed_file
            && self.report.duration.is_some()
            && self.report.speed == Some(1.)
            && self.report.paused == Some(true)
        {
            self.send(json!(["set_property", "pause", self.desired_pause]), 31)?;
            self.released = true;
            self.last_advance = Instant::now();
        } else if self.released && self.report.paused.is_some_and(|p| p != self.desired_pause) {
            self.send(json!(["set_property", "pause", self.desired_pause]), 31)?;
        }
        if let Some(duration) = self.report.duration {
            for (index, at) in [1., duration * 0.5, (duration - 2.).max(1.)]
                .into_iter()
                .enumerate()
            {
                if self.report.position >= at && !self.pending_captures[index] {
                    let path = self.capture_path(index);
                    self.send(
                        json!(["screenshot-to-file", path, "window"]),
                        100 + index as u32,
                    )?;
                    self.pending_captures[index] = true;
                }
            }
        }
        Ok(controls)
    }
}
