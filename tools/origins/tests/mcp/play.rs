//! Exercise the live Game panel and require evidence from this child.
use super::lab::{Lab, SCENE, wait_for};
use anyhow::{Context, Result, ensure};
use base64::prelude::*;
use serde_json::json;
use std::{thread, time::Duration};

impl Lab {
    fn check_frames(&mut self, run: &str) -> Result<()> {
        let mut log = String::new();
        let mut good = 0;
        // The game can acknowledge simulation several seconds before its
        // first visible frame, especially after Stop and a second Play.
        // Keep every dark sample in the log and require two consecutive
        // visible frames within the bounded startup window.
        for sample in 1..=12 {
            thread::sleep(Duration::from_millis(750));
            ensure!(self.playing()?, "game exited during {run} capture");
            let shot = self.mcp.call("game_screenshot", json!({}))?;
            ensure!(
                shot["type"] == "image" && shot["mimeType"] == "image/png",
                "expected game PNG"
            );
            let png =
                BASE64_STANDARD.decode(shot["data"].as_str().context("missing game image")?)?;
            let frame =
                origins_build::inspect(&png).with_context(|| format!("{run} frame {sample}"))?;
            let line = format!(
                "{run} frame {sample}: {}x{}, luma p10/p50/p90={}/{}/{}, lit tiles={}/16, visible={}",
                frame.width,
                frame.height,
                frame.p10,
                frame.p50,
                frame.p90,
                frame.lit_tiles,
                frame.visible()
            );
            println!("{line}");
            log.push_str(&line);
            log.push('\n');
            self.record(&format!("{run}-frames.txt"), &log)?;
            self.record(&format!("{run}-{sample}.png"), png)?;
            good = if frame.visible() { good + 1 } else { 0 };
            if good == 2 {
                return Ok(());
            }
        }
        anyhow::bail!("{run} did not produce two consecutive visible gameplay frames\n{log}")
    }

    pub(crate) fn play(&mut self, run: &str, expected: &[&str]) -> Result<()> {
        let workspace = self.workspace()?;
        println!(
            "{run} before Play: workspace={}, visible viewports={}",
            workspace.0, workspace.1
        );
        // Old gameplay lines can survive Stop. Only accept new acknowledgements.
        let mut checks = vec![("instead of the boot scene", String::new())];
        checks.extend(expected.iter().map(|&line| (line, String::new())));
        checks.push(("Origins entered gameplay", String::new()));
        for (needle, before) in &mut checks {
            *before = self.console(needle)?;
        }
        self.edit("click", json!({"target":"top-bar-play-caret"}))?;
        self.edit("click", json!({"target":"Play Current Scene"}))?;
        let result = (|| -> Result<()> {
            wait_for("the Play process", 30, || self.playing())?;
            let mut log = String::new();
            for (needle, mut before) in checks {
                wait_for(needle, 120, || {
                    ensure!(self.playing()?, "game exited before {needle}");
                    let now = self.console(needle)?;
                    // Alpha8 can fold repeats into one line with an (xN)
                    // suffix. Evicting old lines alone isn't a fresh event.
                    let line = now.lines().last().unwrap_or_default();
                    if !line.contains(needle) || before.ends_with(&now) {
                        before = now;
                        return Ok(false);
                    }
                    println!("{run} {line}");
                    log.push_str(line);
                    log.push('\n');
                    Ok(true)
                })?;
            }
            self.record(&format!("{run}-console.txt"), &log)?;
            ensure!(
                log.replace('\\', "/")
                    .contains(&format!("Playing {SCENE} instead of the boot scene")),
                "Play used a different scene\n{log}"
            );
            // A separate game window also supplies Live Link frames and
            // leaves the workspace unchanged. Verify the shell took focus.
            let ui = self
                .mcp
                .text("ui_find", json!({"contains":"play-session-button"}))?;
            ensure!(
                ui.lines()
                    .filter(|s| s.split_whitespace().nth(1) == Some("play-session-button"))
                    .count()
                    == 2,
                "missing embedded Stop and Restart controls. Enable Embed Game in Editor"
            );
            self.check_frames(run)
        })();
        // Stop also cancels a queued Play while scripts are still building.
        self.playing()?;
        self.mcp.text("set_play_mode", json!({"mode":"stop"}))?;
        wait_for("Stop and editor workspace restoration", 20, || {
            Ok(!self.playing()? && self.origins_active()? && self.workspace()? == workspace)
        })?;
        println!(
            "{run} stopped: restored workspace={}, visible viewports={}",
            workspace.0, workspace.1
        );
        result
    }
}
