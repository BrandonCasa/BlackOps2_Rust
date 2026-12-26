//! Validate the managed project before copying files or preparing the SDK.
use super::{
    files::{copy, link, replace},
    svg,
};
use anyhow::{Context, Result, bail, ensure};
use std::{ffi::OsString, fs, io::Read, path::Path, process::Command};

pub(super) enum Mode<'a> {
    Stage,
    Editor,
    Play(Option<&'a Path>),
}

const AUTHORED: &[&str] = &[
    "game.json",
    "cinematics.json",
    "enemies.json",
    "weapons.json",
    "audio.json",
    "fx_catalog.json",
    "ui",
];

fn argument<'a>(args: &'a [OsString], flag: &str) -> Result<Option<&'a Path>> {
    let Some(i) = args.iter().position(|s| s == flag) else {
        return Ok(None);
    };
    let value = args
        .get(i + 1)
        .filter(|s| !s.is_empty() && !s.to_string_lossy().starts_with("--"))
        .with_context(|| format!("Expected a path after {flag}"))?;
    Ok(Some(Path::new(value)))
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Level {
    #[default]
    Origins,
    TranZit,
    DieRise,
    Buried,
}

impl Level {
    fn parse(args: &mut Vec<OsString>) -> Result<Self> {
        let Some(index) = args.iter().position(|v| v == "--map") else {
            return Ok(Self::Origins);
        };
        let name = argument(args, "--map")?
            .unwrap()
            .to_string_lossy()
            .to_ascii_lowercase();
        args.drain(index..=index + 1);
        ensure!(
            !args.iter().any(|v| v == "--map"),
            "Choose one map per session"
        );
        ensure!(
            argument(args, "--project")?.is_none() && argument(args, "--rpak")?.is_none(),
            "Use --map with a managed export or pass your own project path"
        );
        match name.as_str() {
            "origins" | "zm_tomb" => Ok(Self::Origins),
            "tranzit" | "transit" | "zm_transit" => Ok(Self::TranZit),
            "dierise" | "die rise" | "zm_highrise" => Ok(Self::DieRise),
            "buried" | "zm_buried" => Ok(Self::Buried),
            _ => bail!("Unknown map {name}. Choose origins, tranzit, dierise or buried"),
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Origins => "origins",
            Self::TranZit => "tranzit",
            Self::DieRise => "dierise",
            Self::Buried => "buried",
        }
    }
    fn assets(self, root: &Path) -> std::path::PathBuf {
        let library = root.join("target/assets");
        if self == Self::Origins {
            library
        } else {
            library.join("levels").join(self.key())
        }
    }
}

pub(super) fn stage_command(root: &Path, mut args: Vec<OsString>) -> Result<()> {
    let level = Level::parse(&mut args)?;
    ensure!(args.is_empty(), "Expected stage [--map <level>]");
    stage_level(root, Mode::Stage, level)
}

pub(super) fn launch(root: &Path, dist: &Path, action: &str, args: &[OsString]) -> Result<Command> {
    let mut rest = args.to_vec();
    let level = Level::parse(&mut rest)?;
    let args = rest.as_slice();
    let mut cmd = Command::new(dist.join("renzora.exe"));
    // Bevy would otherwise resolve fallback files under tools/origins.
    // Keep explicit BEVY_ASSET_ROOT and the caller's relative path arguments.
    cmd.env_remove("CARGO_MANIFEST_DIR");
    if args.is_empty() {
        cmd.current_dir(dist);
    }
    let mode = if action == "editor" {
        Mode::Editor
    } else {
        cmd.arg("--no-editor");
        Mode::Play(argument(args, "--scene")?)
    };
    // Alpha8 reads the first --project. Never shadow an explicit project or
    // stage the checkout's settings and scenes into someone else's project.
    if argument(args, "--project")?.is_none() && argument(args, "--rpak")?.is_none() {
        stage_level(root, mode, level)?;
        cmd.arg("--project").arg(level.assets(root));
    }
    cmd.args(args);
    Ok(cmd)
}

#[cfg(test)]
fn stage(root: &Path, mode: Mode) -> Result<()> {
    stage_level(root, mode, Level::Origins)
}

fn stage_level(root: &Path, mode: Mode, level: Level) -> Result<()> {
    let assets = level.assets(root);
    if level != Level::Origins {
        let id = assets.join("map.json");
        let map: String = serde_json::from_slice(&fs::read(&id).with_context(|| {
            format!(
                "Export {} first with tools/export_assets.ps1 -Map {}",
                level.key(),
                level.key()
            )
        })?)?;
        ensure!(
            map == level.key(),
            "The map at {} belongs to {map}",
            assets.display()
        );
    }
    let template = root.join("renzora/project.toml");
    let config = assets.join("project.toml");
    let stamp = root.join(format!("target/{}-project.toml", level.key()));
    let mut tracked =
        fs::read(&template).with_context(|| format!("reading {}", template.display()))?;
    if level != Level::Origins {
        let name = match level {
            Level::TranZit => "TranZit",
            Level::DieRise => "Die Rise",
            Level::Buried => "Buried",
            _ => unreachable!(),
        };
        tracked = String::from_utf8(tracked)?
            .replacen("Origins", name, 1)
            .replace("scenes/origins.bsn", &format!("scenes/{}.bsn", level.key()))
            .into_bytes();
    }
    let current = match fs::read(&config) {
        Ok(data) => Some(data),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("reading {}", config.display())),
    };
    // Project Settings writes here. Refresh only a known unedited copy.
    let local = current
        .as_ref()
        .filter(|data| **data != tracked && fs::read(&stamp).ok().as_ref() != Some(*data));
    let (path, bytes) = if let Some(data) = local {
        eprintln!("Keeping local project settings at {}", config.display());
        (&config, data)
    } else {
        (&template, &tracked)
    };
    let project: toml::Table = toml::from_slice(bytes)
        .with_context(|| format!("Check project settings in {}", path.display()))?;
    for key in ["name", "version", "main_scene"] {
        ensure!(
            project.get(key).is_some_and(toml::Value::is_str),
            "Set {key} in {} to a string for Renzora alpha8",
            path.display()
        );
    }
    if !matches!(mode, Mode::Stage) {
        check_start(root, &project, mode, level)?;
    }
    fs::create_dir_all(&assets)?;
    link(&root.join("renzora/scenes"), &assets.join("scenes"))?;
    if local.is_none() {
        if current.as_ref() != Some(&tracked) {
            replace(&config, tracked.as_slice())?;
        }
        replace(&stamp, tracked.as_slice())?;
    }
    if level != Level::Origins {
        let ui = assets.join("ui");
        fs::create_dir_all(&ui)?;
        for family in ["origins", "maps", level.key()] {
            let authored = root.join("gameplay").join(family).join("ui");
            for entry in fs::read_dir(authored)? {
                let source = entry?.path();
                let dest = ui.join(source.file_name().unwrap());
                if source.extension().is_none_or(|ext| ext != "svg")
                    || (family == "origins" && !dest.is_file())
                {
                    continue;
                }
                copy(&source, &dest)?;
                svg::stage_file(&source, &dest)?;
            }
        }
        return Ok(());
    }
    let authored = root.join("gameplay/origins");
    for name in AUTHORED {
        copy(&authored.join(name), &assets.join(name))
            .with_context(|| format!("staging gameplay/origins/{name}"))?;
    }
    svg::stage(&authored.join("ui"), &assets.join("ui"))
}

fn check_start(root: &Path, project: &toml::Table, mode: Mode, level: Level) -> Result<()> {
    let assets = level.assets(root);
    let scene = match mode {
        Mode::Play(Some(path)) => path,
        _ => Path::new(project["main_scene"].as_str().unwrap()),
    };
    // On the first run the scenes junction does not exist yet.
    let path = match scene.strip_prefix("scenes") {
        Ok(name) => root.join("renzora/scenes").join(name),
        Err(_) => assets.join(scene),
    };
    if matches!(mode, Mode::Editor) && !path.is_file() {
        eprintln!(
            "No boot scene at {}. Set Main Scene in Project Settings before Play.",
            path.display()
        );
        return Ok(());
    }
    let scene = fs::read_to_string(&path).with_context(|| {
        format!(
            "Cannot open {}. Check main_scene in project.toml or pass --scene scenes/<map>.bsn",
            path.display()
        )
    })?;
    // Only require an export for a serialized Origins level. Other alpha8
    // scenes, including empty prototypes, can open and play on their own.
    if !scene
        .lines()
        .any(|line| line.trim_start().starts_with("origins::LevelPreview:"))
    {
        return Ok(());
    }
    if project
        .get("physics")
        .and_then(|p| p.get("backend_3d"))
        .and_then(toml::Value::as_str)
        != Some("avian3d")
    {
        let message = "Origins needs backend_3d = \"avian3d\" under [physics] in project.toml";
        if matches!(mode, Mode::Editor) {
            eprintln!("{message}");
            return Ok(());
        }
        bail!(message);
    }
    check_export(root, matches!(mode, Mode::Play(None)), level).with_context(|| {
        let key = level.key();
        format!("Incomplete {key} export. Run pwsh -File tools/export_assets.ps1 -Map {key} with -GameDir pointing to the English BO2 Zombies installation")
    })
}

fn require(path: &Path) -> Result<()> {
    ensure!(
        path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0),
        "Missing or empty file {}",
        path.display()
    );
    Ok(())
}

// Boot dependencies only. The exporter owns the full scan of textures,
// recordings and animation bindings.
const COMMON_BOOT: &[&str] = &[
    "world.json",
    "native_models.json",
    "world_visibility.json",
    "clipmap.json",
    "entities.json",
    "brush_hulls.json",
    "pathdata.json",
    "source-actor-clips.json",
    "source-model-clips.json",
    "source-viewmodel-clips.json",
    "source-hands.json",
    "source-weapons.json",
    "source-attachments.json",
];
const ORIGINS_BOOT: &[&str] = &[
    "model_export/veh_t6_dlc_mkiv_tank.collision.json",
    "images/zm_tomb_lut_win.ktx2",
    "vision/zm_tomb.vision",
];

const VICTIS_BOOT: &[&str] = &[
    "game.json",
    "fx_catalog.json",
    "weapons.json",
    "enemies.json",
    "audio.json",
    "stations.json",
    "cinematics.json",
    "pack_camos.json",
];

fn check_export(root: &Path, intro: bool, level: Level) -> Result<()> {
    let assets = level.assets(root);
    let specific = if level == Level::Origins {
        ORIGINS_BOOT
    } else {
        VICTIS_BOOT
    };
    for name in COMMON_BOOT.iter().chain(specific) {
        require(&assets.join(name))?;
    }
    let path = assets.join("collision-bevy.glb");
    let mut file = fs::File::open(&path).with_context(|| format!("opening {}", path.display()))?;
    let mut header = [0; 20];
    let complete = file.read_exact(&mut header).is_ok();
    let length = u32::from_le_bytes(header[8..12].try_into()?);
    let json_length = u32::from_le_bytes(header[12..16].try_into()?);
    ensure!(
        complete
            && &header[..8] == b"glTF\x02\0\0\0"
            && u64::from(length) == file.metadata()?.len()
            && &header[16..] == b"JSON"
            && json_length > 0
            && json_length.is_multiple_of(4)
            && json_length <= length.saturating_sub(20),
        "Invalid or truncated GLB at {}",
        path.display()
    );
    if intro {
        let manifest = if level == Level::Origins {
            root.join("gameplay/origins/cinematics.json")
        } else {
            assets.join("cinematics.json")
        };
        let movies: serde_json::Value = serde_json::from_slice(&fs::read(&manifest)?)
            .with_context(|| format!("reading {}", manifest.display()))?;
        let intro = &movies["intro"];
        if intro.is_null() && level == Level::TranZit {
            return Ok(());
        }
        require(&root.join("target/tools/mpv/mpv.exe"))?;
        require(
            &assets.join(
                intro["video"]
                    .as_str()
                    .context("missing intro video path")?,
            ),
        )?;
        for stem in intro["stems"]
            .as_array()
            .context("missing intro audio stems")?
        {
            require(&assets.join(stem["path"].as_str().context("missing intro sound path")?))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = include_str!("../../../renzora/project.toml");

    fn fixture() -> Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("renzora/scenes"))?;
        fs::write(root.join("renzora/project.toml"), CONFIG)?;
        fs::write(
            root.join("renzora/scenes/origins.bsn"),
            "entity 1 {\n origins::LevelPreview: (),\n}",
        )?;
        fs::create_dir_all(root.join("gameplay/origins/ui"))?;
        for name in AUTHORED.iter().filter(|name| name.ends_with(".json")) {
            fs::write(root.join("gameplay/origins").join(name), "{}")?;
        }
        Ok(dir)
    }

    #[test]
    fn selected_map_keeps_its_project_and_import_settings_isolated() -> Result<()> {
        let dir = fixture()?;
        let root = dir.path();
        let svg = r#"<svg width="32" height="16"/>"#;
        for name in ["maps", "dierise", "buried", "origins"] {
            let folder = root.join("gameplay").join(name).join("ui");
            fs::create_dir_all(&folder)?;
            fs::write(folder.join(format!("{name}.svg")), svg)?;
        }
        let assets = Level::DieRise.assets(root);
        let ui = assets.join("ui");
        fs::create_dir_all(&ui)?;
        fs::write(ui.join("personal.svg"), "untouched")?;
        fs::write(assets.join("map.json"), r#""tranzit""#)?;
        assert!(stage_level(root, Mode::Stage, Level::DieRise).is_err());
        assert!(!assets.join("project.toml").exists());
        fs::write(assets.join("map.json"), r#""dierise""#)?;
        stage_command(root, vec!["--map".into(), "zm_highrise".into()])?;
        let project = fs::read_to_string(assets.join("project.toml"))?.parse::<toml::Table>()?;
        assert_eq!(project["main_scene"].as_str(), Some("scenes/dierise.bsn"));
        for family in ["dierise", "maps"] {
            assert_eq!(fs::read_to_string(ui.join(format!("{family}.svg")))?, svg);
            assert!(ui.join(format!("{family}.svg.toml")).is_file());
        }
        for family in ["origins", "buried"] {
            assert!(!ui.join(format!("{family}.svg")).exists());
        }
        assert!(!ui.join("personal.svg.toml").exists());
        assert!(!Level::Origins.assets(root).join("project.toml").exists());
        Ok(())
    }

    #[test]
    fn map_argument_is_unambiguous_and_consumed_by_the_launcher() -> Result<()> {
        for bad in [
            vec!["--map"],
            vec!["--map", "unavailable"],
            vec!["--map", "buried", "--map", "tranzit"],
            vec!["--project", "custom", "--map", "tranzit"],
            vec!["--map", "dierise", "--rpak", "custom.rpak"],
        ] {
            assert!(Level::parse(&mut bad.into_iter().map(OsString::from).collect()).is_err());
        }
        let mut args = vec!["--map".into(), "TranZit".into(), "--fullscreen".into()];
        assert_eq!(Level::parse(&mut args)?, Level::TranZit);
        assert_eq!(args, [OsString::from("--fullscreen")]);
        assert_eq!(Level::parse(&mut args)?, Level::Origins);
        Ok(())
    }

    #[test]
    fn staging_refreshes_templates_but_keeps_renamed_and_invalid_local_projects() -> Result<()> {
        let dir = fixture()?;
        let root = dir.path();
        let config = root.join("target/assets/project.toml");
        stage(root, Mode::Stage)?;
        let update = CONFIG.replace("Origins", "Updated");
        fs::write(root.join("renzora/project.toml"), &update)?;
        stage(root, Mode::Stage)?;
        assert_eq!(fs::read_to_string(&config)?, update);
        let renamed = CONFIG.replace("Origins", "My custom project");
        fs::write(&config, &renamed)?;
        fs::write(root.join("renzora/project.toml"), CONFIG)?;
        stage(root, Mode::Stage)?;
        assert_eq!(fs::read_to_string(&config)?, renamed);
        fs::write(&config, "[unfinished")?;
        assert!(stage(root, Mode::Stage).is_err());
        assert_eq!(fs::read_to_string(config)?, "[unfinished");
        Ok(())
    }

    #[test]
    fn staging_only_generates_settings_for_authored_images() -> Result<()> {
        let dir = fixture()?;
        let root = dir.path();
        let assets = root.join("target/assets");
        fs::create_dir_all(assets.join("ui"))?;
        fs::write(assets.join("ui/custom.svg"), "<svg/>")?;
        fs::write(assets.join("ui/custom.svg.toml"), "scale = 5.0")?;
        fs::write(
            root.join("gameplay/origins/ui/hud.svg"),
            r#"<svg width="32" height="32"/>"#,
        )?;
        stage(root, Mode::Stage)?;
        assert!(assets.join("ui/hud.svg.toml").is_file());
        assert_eq!(
            fs::read_to_string(assets.join("ui/custom.svg.toml"))?,
            "scale = 5.0"
        );
        Ok(())
    }

    #[test]
    fn a_conflicting_scene_directory_stops_staging_before_writes() -> Result<()> {
        let dir = fixture()?;
        let assets = dir.path().join("target/assets");
        fs::create_dir_all(assets.join("scenes"))?;
        fs::write(assets.join("scenes/my_map.bsn"), "unsaved work")?;
        fs::write(assets.join("game.json"), "unrelated")?;
        assert!(stage(dir.path(), Mode::Stage).is_err());
        assert_eq!(
            fs::read_to_string(assets.join("scenes/my_map.bsn"))?,
            "unsaved work"
        );
        assert_eq!(fs::read_to_string(assets.join("game.json"))?, "unrelated");
        assert!(!assets.join("project.toml").exists());
        Ok(())
    }

    #[test]
    fn only_the_selected_level_requires_an_export() -> Result<()> {
        let dir = fixture()?;
        let root = dir.path();
        let dist = root.join("dist");
        let scene = root.join("renzora/scenes/prototype.bsn");
        let args = ["--scene".into(), "scenes/prototype.bsn".into()];
        assert!(launch(root, &dist, "play", &args).is_err());
        assert!(launch(root, &dist, "play", &[]).is_err());
        assert!(!root.join("target/assets/project.toml").exists());
        fs::write(&scene, "// origins::LevelPreview: (),\nentity 1 {}")?;
        let command = launch(root, &dist, "play", &args)?;
        assert_eq!(command.get_current_dir(), None);
        assert!(command.get_args().any(|arg| arg == "--no-editor"));
        assert!(
            command
                .get_envs()
                .any(|(key, value)| key == "CARGO_MANIFEST_DIR" && value.is_none())
        );
        Ok(())
    }

    #[test]
    fn an_explicit_project_bypasses_staging_and_keeps_relative_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let args = ["--project".into(), "my project".into()];
        let command = launch(root, &root.join("dist"), "editor", &args)?;
        assert_eq!(command.get_current_dir(), None);
        assert!(command.get_args().eq(args.iter().map(OsString::as_os_str)));
        assert!(!root.join("target").exists());
        Ok(())
    }

    #[test]
    fn selected_maps_require_their_own_valid_collision_and_intro() -> Result<()> {
        let dir = fixture()?;
        let root = dir.path();
        for level in [Level::TranZit, Level::DieRise, Level::Buried] {
            let assets = level.assets(root);
            fs::create_dir_all(&assets)?;
            for name in COMMON_BOOT.iter().chain(VICTIS_BOOT) {
                fs::write(assets.join(name), "{}")?;
            }
            let collision = assets.join("collision-bevy.glb");
            let glb = b"glTF\x02\0\0\0\x18\0\0\0\x04\0\0\0JSON{}  ";
            fs::write(&collision, &glb[..glb.len() - 1])?;
            assert!(check_export(root, false, level).is_err());
            fs::write(&collision, glb)?;
            check_export(root, false, level)?;
            // Only TranZit boots without a cinematic.
            assert_eq!(
                check_export(root, true, level).is_ok(),
                level == Level::TranZit
            );
            fs::write(assets.join("weapons.json"), "")?;
            assert!(check_export(root, false, level).is_err());
        }
        Ok(())
    }

    #[test]
    fn truncated_collision_is_rejected_and_scene_play_does_not_need_the_intro() -> Result<()> {
        let dir = fixture()?;
        let root = dir.path();
        let assets = root.join("target/assets");
        for name in COMMON_BOOT.iter().chain(ORIGINS_BOOT) {
            let file = assets.join(name);
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(file, "fixture")?;
        }
        let glb = b"glTF\x02\0\0\0\x18\0\0\0\x04\0\0\0JSON{}  ";
        let collision = assets.join("collision-bevy.glb");
        fs::write(&collision, &glb[..glb.len() - 1])?;
        let scene = Path::new("scenes/origins.bsn");
        assert!(stage(root, Mode::Play(Some(scene))).is_err());
        assert!(!assets.join("game.json").exists());
        // A valid outer length can still hide an invalid first chunk.
        for (offset, byte) in [(12, 8), (12, 3), (12, 0), (16, b'B')] {
            let mut invalid = *glb;
            invalid[offset] = byte;
            fs::write(&collision, invalid)?;
            assert!(check_export(root, false, Level::Origins).is_err());
        }
        fs::write(collision, glb)?;
        stage(root, Mode::Play(Some(scene)))?;
        stage(root, Mode::Editor)?;
        assert!(stage(root, Mode::Play(None)).is_err());
        Ok(())
    }
}
