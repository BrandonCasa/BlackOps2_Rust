//! Opt-in, live alpha8 integration test. See README.md before running.
mod mcp;

use anyhow::{Context, Result, ensure};
use mcp::lab::{Lab, SCENE, wait_for};
use serde_json::json;
use std::fs;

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
        lab.play("edited", &["Applied 2 authored mesh edits"])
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
    lab.play("replay", &[])
}
