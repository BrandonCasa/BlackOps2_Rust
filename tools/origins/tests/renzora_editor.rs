//! Opt-in, live alpha8 integration test. See README.md before running.
mod mcp;

#[path = "mcp/frame.rs"]
mod frame;

use anyhow::{Context, Result, ensure};
use base64::prelude::*;
use mcp::lab::{Lab, SCENE, wait_for};
use serde_json::json;
use std::{fs, thread, time::Duration};

impl Lab {
    fn position(&mut self, id: &str) -> Result<[f32; 3]> {
        let text = self.mcp.text(
            "inspect_entity",
            json!({"entity":id, "component":"Transform"}),
        )?;
        let value = text
            .lines()
            .find_map(|s| s.trim().strip_prefix("translation = "))
            .with_context(|| format!("missing translation in {text}"))?;
        Ok(serde_json::from_str(value)?)
    }

    fn save(&mut self, expected: usize) -> Result<()> {
        self.edit("save_scene", json!({}))?;
        // The MCP acknowledgement only schedules the save. Inspect its output.
        let path = self.project.join(SCENE);
        wait_for(
            &format!("{expected} saved mesh overrides in {}", path.display()),
            10,
            || {
                let scene = fs::read_to_string(&path)?;
                Ok(scene.contains("origins::PlayerStart:")
                    && scene.matches("origins::SourceMesh:").count() == expected)
            },
        )?;
        let scene = fs::read_to_string(path)?;
        self.record(&format!("saved-{expected}.bsn"), &scene)?;
        if expected == 2 {
            ensure!(
                scene.contains("origins::SourceMesh: Model(0)")
                    && scene.contains("origins::SourceMesh: Surface(0)"),
                "wrong saved mesh identities"
            );
        }
        println!("Saved {expected} mesh overrides");
        Ok(())
    }

    fn check_frames(&mut self, run: &str) -> Result<()> {
        let mut log = String::new();
        let mut good = 0;
        // Gameplay can start a few frames ahead of presentation. Give the
        // renderer time to settle, then require two consecutive good samples.
        for sample in 1..=4 {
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
                frame::inspect(&png).with_context(|| format!("{run} frame {sample}"))?;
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

    fn play(&mut self, edited: bool) -> Result<()> {
        let run = if edited { "edited" } else { "replay" };
        let workspace = self.workspace()?;
        println!(
            "{run} before Play: workspace={}, visible viewports={}",
            workspace.0, workspace.1
        );
        // Old gameplay lines can survive Stop. Only accept new acknowledgements.
        let mut checks = vec![("instead of the boot scene", 0)];
        if edited {
            checks.push(("Applied 2 authored mesh edits", 0));
        }
        checks.push(("Origins entered gameplay", 0));
        for (needle, before) in &mut checks {
            *before = self.console(needle)?.matches(*needle).count();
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
                    let count = now.matches(needle).count();
                    if count <= before {
                        // The Console evicts old lines as its buffer fills.
                        before = count;
                        return Ok(false);
                    }
                    let line = now.lines().last().unwrap_or_default();
                    println!("{run} {line}");
                    log.push_str(line);
                    log.push('\n');
                    Ok(true)
                })?;
            }
            self.record(&format!("{run}-console.txt"), &log)?;
            ensure!(
                log.replace('\\', "/").contains(SCENE),
                "Play used a different scene\n{log}"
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

// IDs are opaque and change on every load. Count the generated leaves in
// each branch, then pick source index zero by its stable name suffix.
fn placement<'a>(tree: &'a str, group: &str, expected: usize) -> Result<&'a str> {
    let (_, branch) = tree
        .split_once(&format!("\n  {group} ["))
        .with_context(|| format!("missing {group}"))?;
    let mut leaves = branch
        .lines()
        .skip(1)
        .take_while(|s| s.starts_with("    "))
        .filter(|s| s.starts_with("      "));
    let count = leaves.clone().count();
    ensure!(
        count == expected,
        "{group}: expected {expected} placements, found {count}"
    );
    let line = leaves
        .find(|s| s.contains("_00000 ["))
        .context("missing placement zero")?;
    println!("Found {count} {group}. Testing {}", line.trim());
    line.rsplit_once(" [")
        .and_then(|(_, id)| id.strip_suffix(']'))
        .context("missing entity id")
}

#[test]
#[ignore = "requires a disposable Origins project in a running alpha8 editor with MCP Server"]
fn renzora_editor() -> Result<()> {
    let mut lab = Lab::connect()?;
    let tree = lab.mcp.text("scene_tree", json!({}))?;
    ensure!(
        tree.lines()
            .filter(|s| s.trim_start().starts_with("player_start ["))
            .count()
            == 1,
        "expected one player_start"
    );
    let ids = [
        placement(&tree, "static_models", 14_480)?,
        placement(&tree, "world_surfaces", 6_306)?,
    ];
    let mut moved = Vec::new();
    let result = (|| -> Result<()> {
        for id in ids {
            let original = lab.position(id)?;
            let mut position = original;
            position[1] += 0.5;
            lab.edit("set_transform", json!({"entity":id, "position":position}))?;
            moved.push((id, original));
            ensure!(lab.position(id)? == position, "move failed for {id}");
        }
        lab.save(2)?;
        lab.play(true)
    })();
    // Undo only successful requests, even after a failed assertion or capture.
    if !moved.is_empty() {
        for (id, original) in moved.into_iter().rev() {
            let undo = lab.edit("undo", json!({}))?;
            ensure!(undo == "undid: move", "unexpected undo history: {undo}");
            ensure!(lab.position(id)? == original, "undo failed for {id}");
        }
        lab.save(0)?;
    }
    result?;
    // Play again after Undo with no overrides. This also exercises reconnecting
    // the Live Link and restoring the same editing workspace a second time.
    lab.play(false)
}
