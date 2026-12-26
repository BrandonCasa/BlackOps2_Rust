//! Shared preflight and safety checks for the two live editor tests.
use super::Mcp;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime},
};

pub(crate) const SCENE: &str = "scenes/origins.bsn";

// The switcher only shows a file stem. Alpha8 persists the actual scene
// used by SaveCurrentScene under the unmodified editor_state project path.
fn saved_scene_is_lab(settings: &str, project: &str) -> bool {
    // Never include settings contents (or parser diagnostics) in test logs.
    let Ok(settings) = settings.parse::<toml::Table>() else {
        return false;
    };
    let Some(lab) = settings.get("projects").and_then(|p| p.get(project)) else {
        return false;
    };
    let expected = Path::new(SCENE);
    if lab
        .get("last_scene")
        .and_then(|v| v.as_str())
        .map(Path::new)
        != Some(expected)
    {
        return false;
    }
    // An active tab with the same stem as the lab but a different path
    // would be indistinguishable in ui_find. Reject ambiguous sessions.
    lab.get("open_tabs").is_none_or(|tabs| {
        tabs.as_array().is_some_and(|tabs| {
            tabs.iter().all(|tab| {
                let Some(path) = tab.get("path").and_then(|v| v.as_str()).map(Path::new) else {
                    return false;
                };
                path == expected
                    || !path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.eq_ignore_ascii_case("origins"))
            })
        })
    })
}

fn isolated_project() -> Result<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let lab = root.join("target/editor-lab");
    let attested = PathBuf::from(
        env::var_os("ORIGINS_MCP_LAB").context("set ORIGINS_MCP_LAB per tests/README.md")?,
    );
    ensure!(
        attested.is_absolute() && attested.canonicalize()? == lab,
        "expected {}",
        lab.display()
    );
    // Staged assets/scenes is itself a junction into the tracked project.
    // A matching project name or even a copied project.toml is insufficient.
    for file in [SCENE, "project.toml"] {
        let copy = lab.join(file);
        ensure!(
            copy.canonicalize()? == copy,
            "lab path must not follow links: {file}"
        );
        for original in ["renzora", "target/assets"] {
            ensure!(
                !same_file::is_same_file(&copy, root.join(original).join(file))?,
                "shared lab file: {file}"
            );
        }
    }
    Ok(lab)
}

pub(crate) fn wait_for(
    what: &str,
    seconds: u64,
    mut ready: impl FnMut() -> Result<bool>,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !ready()? {
        ensure!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(350));
    }
    Ok(())
}

pub(crate) struct Lab {
    project: PathBuf,
    evidence: Option<PathBuf>,
    pub(crate) mcp: Mcp,
}

impl Lab {
    pub(crate) fn record(&self, name: &str, data: impl AsRef<[u8]>) -> Result<()> {
        if let Some(out) = &self.evidence {
            fs::write(out.join(name), data)?;
        }
        Ok(())
    }

    // Repeat this check before every mutation, including cleanup. The
    // editor may have switched projects since the previous request.
    pub(crate) fn playing(&mut self) -> Result<bool> {
        let state = self.mcp.text("editor_state", json!({}))?;
        let path = state
            .lines()
            .next()
            .and_then(|s| s.strip_prefix("project: Origins at "))
            .context("open the disposable Origins project")?;
        ensure!(
            Path::new(path).canonicalize()? == self.project
                && state.lines().any(|s| s == "main scene: scenes/origins.bsn")
                && state.lines().any(|s| s == "phase: the editor"),
            "wrong editor or scene\n{state}"
        );
        if state.lines().any(|s| s == "mode: editing") {
            let home = env::var_os("HOME")
                .or_else(|| env::var_os("USERPROFILE"))
                .context("cannot locate Renzora's per-user settings")?;
            let settings = fs::read_to_string(PathBuf::from(home).join(".renzora/settings.toml"))?;
            ensure!(
                saved_scene_is_lab(&settings, path),
                "close any other origins tabs and select {SCENE} in the lab's scene switcher"
            );
            return Ok(false);
        }
        ensure!(
            state.lines().any(|s| s.starts_with("mode: playing (")),
            "unexpected mode\n{state}"
        );
        Ok(true)
    }

    pub(crate) fn edit(&mut self, tool: &str, args: Value) -> Result<String> {
        ensure!(
            isolated_project()? == self.project,
            "lab changed during test"
        );
        ensure!(!self.playing()?, "stop Play before editing");
        ensure!(
            self.origins_active()?,
            "show the origins scene in the top bar before editing"
        );
        self.mcp.text(tool, args)
    }

    // MCP acknowledges a queued save. Validate and record the same snapshot
    // after the editor has written the expected changes.
    pub(crate) fn save_scene(
        &mut self,
        snapshot: &str,
        matches: impl Fn(&str) -> bool,
    ) -> Result<String> {
        self.edit("save_scene", json!({}))?;
        let path = self.project.join(SCENE);
        let mut scene = String::new();
        wait_for(snapshot, 10, || {
            scene = fs::read_to_string(&path)?;
            Ok(scene.trim_end().ends_with('}')
                && scene.contains("origins::LevelPreview:")
                && matches(&scene))
        })?;
        self.record(snapshot, &scene)?;
        Ok(scene)
    }

    // editor_state only names the project's boot scene. The switcher shows
    // which document Save and Play Current Scene would actually use.
    pub(crate) fn origins_active(&mut self) -> Result<bool> {
        let ui = self
            .mcp
            .text("ui_find", json!({"contains":"scene-switcher"}))?;
        let mut switches = ui
            .lines()
            .filter(|s| s.split_whitespace().nth(1) == Some("scene-switcher"));
        Ok(switches
            .next()
            .and_then(|s| s.split('"').nth(1))
            .is_some_and(|s| s.eq_ignore_ascii_case("origins"))
            && switches.next().is_none())
    }

    pub(crate) fn workspace(&mut self) -> Result<(String, usize)> {
        // With no name this tool only lists the workspaces and the current one.
        let list = self.mcp.text("set_workspace", json!({}))?;
        let (_, active) = list
            .rsplit_once(". Showing: ")
            .context("missing workspace name")?;
        let ui = self
            .mcp
            .text("ui_find", json!({"contains":"native-viewport"}))?;
        let views = ui
            .lines()
            .filter(|line| line.split_whitespace().nth(1) == Some("native-viewport"))
            .count();
        Ok((active.to_owned(), views))
    }

    pub(crate) fn console(&mut self, needle: &str) -> Result<String> {
        self.mcp
            .text("read_console", json!({"contains":needle, "limit":500}))
    }

    pub(crate) fn connect() -> Result<Self> {
        let project = isolated_project()?;
        let bsn = fs::read_to_string(project.join(SCENE))?;
        ensure!(
            bsn.contains("origins::LevelPreview:")
                && !bsn.contains("origins::SourceMesh:")
                && !bsn.contains("origins::ZombiePaths:")
                // Ctrl+S also writes nested scenes back to their source files.
                && !bsn.contains("::SceneInstance"),
            "start with a clean Origins lab scene without nested scenes"
        );
        let evidence = if env::var("ORIGINS_MCP_EVIDENCE").as_deref() == Ok("1") {
            let stamp = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_millis();
            let out = project.with_file_name(format!("origins-editor-{stamp}"));
            fs::create_dir(&out)?;
            println!("Evidence in {}", out.display());
            Some(out)
        } else {
            None
        };
        let mut lab = Lab {
            project,
            evidence,
            mcp: Mcp::connect()?,
        };
        ensure!(!lab.playing()?, "already playing");
        ensure!(
            lab.origins_active()?,
            "show the origins document in the top bar"
        );
        Ok(lab)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_requires_the_lab_path_and_an_unambiguous_tab() {
        let settings = "[projects.lab]\nlast_scene='scenes/origins.bsn'\n";
        assert!(saved_scene_is_lab(settings, "lab"));
        assert!(!saved_scene_is_lab(settings, "another-project"));
        assert!(!saved_scene_is_lab(
            &settings.replace("scenes/", "../"),
            "lab"
        ));
        let tabs = format!("{settings}[[projects.lab.open_tabs]]\npath='other/Origins.bsn'");
        assert!(!saved_scene_is_lab(&tabs, "lab"));
    }
}
