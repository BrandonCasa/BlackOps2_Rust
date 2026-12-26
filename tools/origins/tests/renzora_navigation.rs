//! Live editor test of the viewport tool, independent of the Play smoke test.
mod mcp;

use anyhow::{Context, Result, ensure};
use mcp::lab::{Lab, SCENE, wait_for};
use serde_json::json;
use std::fs;

const TOOL: &str = "vp-tool:origins.zombie_paths";
const MOVE: &str = "vp-tool:origins.path_move";
const PATHS: &str = "origins::ZombiePaths:";

impl Lab {
    fn visible(&mut self, name: &str) -> Result<bool> {
        let ui = self.mcp.text("ui_find", json!({"contains":name}))?;
        Ok(ui
            .lines()
            .any(|s| s.split_whitespace().nth(1) == Some(name)))
    }

    fn click(&mut self, name: &str) -> Result<()> {
        // The plugin resolves the visible centre of the named element in
        // physical pixels, including the viewport's current dock geometry.
        self.edit("click", json!({"target":name}))?;
        Ok(())
    }

    fn click_world(&mut self, point: [f32; 3]) -> Result<()> {
        ensure!(self.workspace()?.1 == 1, "show one 3D viewport");
        self.edit(
            "set_view",
            json!({
                "eye":[69.9008, -7.72087, -140.8016], "target":point
            }),
        )?;
        self.click("native-viewport")
    }

    fn save_paths(&mut self, stage: &str, extended: bool) -> Result<()> {
        self.edit("save_scene", json!({}))?;
        let path = self.project.join(SCENE);
        wait_for(&format!("path save after {stage}"), 10, || {
            let bsn = fs::read_to_string(&path)?;
            Ok(bsn.contains("origins::LevelPreview:")
                && bsn.trim_end().ends_with('}')
                && bsn.contains(PATHS) == extended)
        })?;
        let bsn = fs::read_to_string(path)?;
        self.record(&format!("paths-{stage}.bsn"), &bsn)?;
        ensure!(
            !bsn.contains("origins::SourceMesh:"),
            "unexpected map mesh edits"
        );
        if extended {
            let row = bsn
                .lines()
                .find(|line| line.contains(PATHS))
                .context("missing paths")?;
            let value = row.split_whitespace().collect::<String>();
            ensure!(
                value.contains(r#"added:{"node.editor.000001":"#)
                    && value.contains(r#"anchor:"node.native.2206""#)
                    && value.contains(r#"("node.native.2206","node.editor.000001")"#)
                    && value.contains(r#"("node.editor.000001","node.native.2206")"#),
                "expected one waypoint and both directions from node 2206, got {row}"
            );
        } else {
            ensure!(!bsn.contains(PATHS), "Undo left path overrides");
        }
        println!("Saved {stage}, extension present={extended}");
        Ok(())
    }

    fn step_path_history(&mut self, redo: bool) -> Result<()> {
        let reply = self.edit("undo", json!({"redo":redo}))?;
        let verb = if redo { "redid" } else { "undid" };
        ensure!(
            reply == format!("{verb}: Extend zombie path"),
            "unexpected history: {reply}"
        );
        Ok(())
    }
}

#[test]
#[ignore = "requires a clean, disposable Origins lab with a visible 3D viewport and MCP Server"]
fn renzora_navigation() -> Result<()> {
    let mut lab = Lab::connect()?;
    ensure!(
        lab.workspace()?.1 == 1 && lab.visible(TOOL)? && !lab.visible(MOVE)?,
        "open one 3D viewport with Edit zombie paths available and the tool off"
    );

    let ready = "Ready to edit zombie paths";
    let before = lab.console(ready)?;
    lab.click(TOOL)?;
    let mut extension_present = false;
    let result = (|| -> Result<()> {
        wait_for(ready, 60, || {
            let log = lab.console(ready)?;
            Ok(log.contains(ready) && log != before && lab.visible(MOVE)?)
        })?;
        // The green node at the entrance of the spawn room, then an adjacent
        // clear patch of floor. The tool validates the actual exported collision.
        lab.click_world([68.2752, -8.232648, -136.5504])?;
        wait_for("selection of the zombie node", 5, || {
            lab.visible("vp-tool:origins.path_frame")
        })?;
        lab.click("vp-tool:origins.path_extend")?;
        lab.click_world([69.9, -9.011, -136.55])?;
        wait_for("the selected custom waypoint", 10, || {
            lab.visible("vp-tool:origins.path_remove")
        })?;
        extension_present = true;
        lab.save_paths("extended", true)?;
        // Never retry Undo if a previous request had an uncertain outcome.
        extension_present = false;
        lab.step_path_history(false)?;
        lab.save_paths("undone", false)?;
        lab.step_path_history(true)?;
        extension_present = true;
        lab.save_paths("redone", true)?;
        lab.click(TOOL)?;
        wait_for("path editor to close", 5, || Ok(!lab.visible(MOVE)?))?;
        lab.play(
            "paths",
            &["Applied zombie paths: 0 moved, 1 new nodes, 2 added and 0 removed directed links"],
        )
    })();

    if let Ok(log) = lab.console("Zombie paths") {
        println!(
            "{}",
            log.lines().rev().take(4).collect::<Vec<_>>().join("\n")
        );
    }
    let cleanup = if extension_present {
        lab.step_path_history(false)
            .and_then(|_| lab.save_paths("restored", false))
    } else {
        Ok(())
    };
    if lab.visible(MOVE)? {
        lab.click(TOOL)?;
        wait_for("path editor to close", 5, || Ok(!lab.visible(MOVE)?))?;
    }
    cleanup?;
    result
}
