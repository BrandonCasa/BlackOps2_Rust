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

pub(crate) fn wait_for(what: &str, seconds: u64, mut ready: impl FnMut() -> Result<bool>) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !ready()? {
        ensure!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(350));
    }
    Ok(())
}

pub(crate) struct Lab {
    pub(crate) project: PathBuf,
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

    // editor_state only names the project's boot scene. The switcher shows
    // which document Save and Play Current Scene would actually use.
    pub(crate) fn origins_active(&mut self) -> Result<bool> {
        let ui = self
            .mcp
            .text("ui_find", json!({"contains":"scene-switcher"}))?;
        Ok(ui.lines().any(|line| {
            line.split_whitespace().nth(1) == Some("scene-switcher")
                && line
                    .split('"')
                    .nth(1)
                    .is_some_and(|label| label.eq_ignore_ascii_case("origins"))
        }))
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
            bsn.contains("origins::LevelPreview:") && !bsn.contains("origins::SourceMesh:"),
            "start with a clean Origins lab scene"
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
        Ok(lab)
    }
}
