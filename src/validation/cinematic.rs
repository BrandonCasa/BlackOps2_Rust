//! Require playback evidence and a successful player exit for the ending.
use super::Controller;
use bevy::prelude::*;
use serde::Serialize;
use serde_json::Value;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

#[derive(Debug, PartialEq, Eq)]
enum Control {
    TogglePause,
    Abort,
}

// This is also the public wire format returned to the validation runner.
#[derive(Default, Serialize)]
pub(super) struct Report {
    file: PathBuf,
    position: f64,
    duration: Option<f64>,
    speed: Option<f64>,
    paused: Option<bool>,
    captures: [Option<PathBuf>; 3],
    terminal: Option<Value>,
    failure: Option<String>,
    complete: bool,
}

#[derive(Resource)]
pub(crate) struct Playback {
    pub(super) report: Report,
    directory: PathBuf,
    buffer: Vec<u8>,
    #[cfg(windows)]
    pipe: Option<windows::Pipe>,
    #[cfg(windows)]
    ping: Instant,
    #[cfg(windows)]
    started: Instant,
    released: bool,
    observed_file: bool,
    desired_pause: bool,
    pending_captures: [bool; 3],
    last_message: Instant,
    last_advance: Instant,
    progressed: bool,
    exit_seen: Option<Instant>,
    failure_saved: bool,
}

impl Playback {
    pub(crate) fn new(file: PathBuf, controller: &Controller) -> Self {
        let now = Instant::now();
        Self {
            report: Report { file, ..default() },
            directory: controller.report.clone(),
            buffer: Vec::with_capacity(8192),
            #[cfg(windows)]
            pipe: None,
            #[cfg(windows)]
            ping: now,
            #[cfg(windows)]
            started: now,
            released: false,
            observed_file: false,
            desired_pause: false,
            pending_captures: [false; 3],
            last_message: now,
            last_advance: now,
            progressed: false,
            exit_seen: None,
            failure_saved: false,
        }
    }

    pub(crate) fn pause(&mut self, paused: bool) {
        self.desired_pause = paused;
        self.last_advance = Instant::now();
    }

    #[cfg(not(windows))]
    fn poll(&mut self, _: &str) -> Result<Vec<Control>, String> {
        Err("Validator movie observation requires Windows named pipes".into())
    }

    pub(crate) fn advance(
        &mut self,
        pipe: &str,
        player: &mut std::process::Child,
        controller: Option<&mut Controller>,
    ) -> Result<bool, String> {
        if self.failure_saved {
            return Ok(false);
        }
        let controls = self.poll(pipe)?;
        if let Some(controller) = controller {
            for control in controls {
                match control {
                    Control::TogglePause => controller.request_pause_toggle(),
                    Control::Abort => controller.request_abort(),
                }
            }
        }
        let Some(status) = player
            .try_wait()
            .map_err(|e| format!("Cinematic status: {e}"))?
        else {
            return Ok(false);
        };
        // The final pipe message can arrive one poll after process exit.
        if status.success()
            && self.report.terminal.is_none()
            && self.exit_seen.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(1)
        {
            return Ok(false);
        }
        self.exited(status.success())?;
        Ok(true)
    }

    fn capture_path(&self, index: usize) -> PathBuf {
        self.directory
            .join(["ending-early.png", "ending-middle.png", "ending-late.png"][index])
    }

    // mpv writes newline-delimited JSON. One read can contain part of a
    // UTF-8 codepoint, several events, or both. Only scan each byte once.
    fn receive(&mut self, bytes: &[u8], controls: &mut Vec<Control>) -> Result<(), String> {
        for chunk in bytes.split_inclusive(|&b| b == b'\n') {
            if self.buffer.len() + chunk.len() > 1024 * 1024 {
                return Err("Cinematic IPC message exceeds 1 MiB".into());
            }
            self.buffer.extend_from_slice(chunk);
            if !chunk.ends_with(b"\n") {
                continue;
            }
            let message: Value = serde_json::from_slice(&self.buffer)
                .map_err(|e| format!("Cinematic IPC message: {e}"))?;
            self.buffer.clear();
            self.last_message = Instant::now();
            if message["event"] == "client-message" {
                match message["args"][0].as_str() {
                    Some("validator-skip") => return Err("Ending playback was skipped".into()),
                    Some("validator-toggle-pause") => controls.push(Control::TogglePause),
                    Some("validator-abort") => controls.push(Control::Abort),
                    _ => (),
                }
            } else {
                self.observe(message);
            }
            if let Some(reason) = &self.report.failure {
                return Err(reason.clone());
            }
        }
        Ok(())
    }

    fn check_telemetry(&self) -> Result<(), String> {
        if self.last_message.elapsed() > Duration::from_secs(5) {
            return Err("Cinematic telemetry lost".into());
        }
        if self.released
            && !self.desired_pause
            && self.last_advance.elapsed() > Duration::from_secs(5)
        {
            return Err("Ending playback stopped advancing".into());
        }
        Ok(())
    }
    fn observe(&mut self, message: Value) {
        // mpv clears observed properties as it unloads the file.
        if self.report.terminal.is_some() || self.report.failure.is_some() {
            return;
        }
        match message["event"].as_str() {
            Some("property-change") => match message["name"].as_str() {
                Some("path") => {
                    if let Some(path) = message["data"].as_str() {
                        self.observed_file = path.replace('\\', "/").eq_ignore_ascii_case(
                            &self.report.file.to_string_lossy().replace('\\', "/"),
                        );
                        if !self.observed_file {
                            self.report.failure = Some(format!("Unexpected ending movie: {path}"));
                        }
                    }
                }
                Some("time-pos") => {
                    if let Some(position) = message["data"].as_f64() {
                        if position + 0.05 < self.report.position {
                            self.report.failure = Some("Ending playback moved backwards".into());
                        }
                        if position > self.report.position {
                            self.progressed = true;
                            self.last_advance = Instant::now();
                        }
                        self.report.position = self.report.position.max(position);
                    }
                }
                Some("duration") => {
                    self.report.duration = message["data"].as_f64().filter(|d| *d > 0.)
                }
                Some("speed") => {
                    self.report.speed = message["data"].as_f64();
                    if self
                        .report
                        .speed
                        .is_some_and(|speed| (speed - 1.).abs() > 1e-6)
                    {
                        self.report.failure = Some("Ending playback speed changed".into());
                    }
                }
                Some("pause") => self.report.paused = message["data"].as_bool(),
                _ => {}
            },
            Some("seek") => {
                self.report.failure = Some("Ending playback was sought or skipped".into())
            }
            Some("end-file") => {
                let natural = self.released
                    && self.observed_file
                    && self.progressed
                    && self.report.speed == Some(1.)
                    && message["reason"] == "eof"
                    && message.get("file_error").is_none_or(Value::is_null)
                    && self
                        .report
                        .duration
                        .is_some_and(|d| (d - self.report.position).abs() <= 1.)
                    && self.report.captures.iter().all(Option::is_some);
                if !natural {
                    self.report.failure =
                        Some("Ending stopped without complete natural playback".into());
                }
                self.report.terminal = Some(message);
                return;
            }
            _ => {}
        }
        if let Some(id) = message["request_id"]
            .as_u64()
            .filter(|id| (100..103).contains(id))
        {
            let index = id as usize - 100;
            let path = self.capture_path(index);
            if self.pending_captures[index] && message["error"] == "success" && path.is_file() {
                self.report.captures[index] = Some(path);
            } else {
                self.report.failure = Some(format!("Ending screenshot {} failed", index + 1));
            }
        }
    }

    fn save(&self) -> std::io::Result<()> {
        crate::persistence::write(&self.directory.join("ending.json"), &self.report)
    }

    fn exited(&mut self, success: bool) -> Result<(), String> {
        if let Some(reason) = &self.report.failure {
            return Err(reason.clone());
        }
        if !success {
            return Err("Cinematic player exited unsuccessfully".into());
        }
        if self.report.terminal.is_none() {
            return Err("Movie exited before natural EOF was observed".into());
        }
        self.report.complete = true;
        self.save()
            .map_err(|error| format!("Save ending result: {error}"))
    }

    pub(crate) fn failed(&mut self, reason: String) -> bool {
        if self.failure_saved {
            return false;
        }
        self.report.complete = false;
        self.report.failure = Some(reason);
        self.desired_pause = true;
        #[cfg(windows)]
        if self.pipe.is_some() {
            let _ = self.send(serde_json::json!(["set_property", "pause", true]), 32);
        }
        if let Err(error) = self.save() {
            error!("Save cinematic failure: {error}");
        }
        self.failure_saved = true;
        true
    }
}
