//! Build the pinned Renzora distribution. The game itself lives in the Runtime plugin.
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, process::Command};

mod svg;

const ENGINE: &str = "125451b3382132b8fd6785e5f519c7ff9b1cfd76";
const VENDOR: &[&str] = &[
    "avian3d",
    "bevy_heavy",
    "bevy_transform_interpolation",
    "glam_matrix_extras",
    "glamx",
    "parry3d",
];

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("starting {cmd:?}"))?;
    ensure!(status.success(), "{cmd:?} exited with {status}");
    Ok(())
}

fn copy(source: &Path, dest: &Path) -> Result<()> {
    if source.is_dir() {
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy(&entry.path(), &dest.join(entry.file_name()))?;
        }
    } else if !dest.exists() || fs::read(source)? != fs::read(dest)? {
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::copy(source, dest).with_context(|| format!("copying {}", source.display()))?;
    }
    Ok(())
}

fn link(source: &Path, dest: &Path) -> Result<()> {
    if !dest.exists() {
        junction::create(source, dest)?;
    }
    ensure!(
        source.canonicalize()? == dest.canonicalize()?,
        "unexpected junction at {}",
        dest.display()
    );
    Ok(())
}

// The six packages are checked against the standalone lock before unpacking.
// Their manifests must use paths into the engine's own Bevy and math crates.
fn vendor(root: &Path, engine: &Path) -> Result<()> {
    let lock: toml::Table = fs::read_to_string(root.join("Cargo.lock"))?.parse()?;
    for name in VENDOR {
        let pkg = lock["package"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"].as_str() == Some(name))
            .context("missing locked package")?;
        let filename = format!("{name}-{}.crate", pkg["version"].as_str().unwrap());
        let archive = root.join("target").join(&filename);
        if !archive.exists() {
            run(Command::new("curl.exe")
                .args(["--fail", "--location", "--retry", "3", "--output"])
                .arg(&archive)
                .arg(format!("https://static.crates.io/crates/{name}/{filename}")))?;
        }
        let hash = Sha256::digest(fs::read(&archive)?);
        ensure!(
            format!("{hash:x}") == pkg["checksum"].as_str().unwrap(),
            "checksum mismatch on {filename}"
        );
        let dest = engine.join("vendor").join(name);
        fs::create_dir_all(&dest)?;
        run(Command::new("tar.exe")
            .arg("-xf")
            .arg(archive)
            .arg("--strip-components=1")
            .arg("-C")
            .arg(dest))?;
    }
    let fork = root.join("vendor/bevy/crates");
    copy(&fork.join("dlss_wgpu"), &engine.join("vendor/dlss_wgpu"))?;
    copy(
        &fork.join("bevy_anti_alias/src/dlss"),
        &engine.join("vendor/origins_dlss/src"),
    )?;
    run(Command::new("git")
        .current_dir(engine)
        .arg("apply")
        .arg(root.join("renzora/vendor.patch")))
}

fn apply(engine: &Path, patch: &Path) -> Result<()> {
    let git = || {
        let mut cmd = Command::new("git");
        cmd.current_dir(engine).arg("apply");
        cmd
    };
    if !git()
        .args(["--reverse", "--check"])
        .arg(patch)
        .output()?
        .status
        .success()
    {
        run(git().arg(patch))?;
    }
    Ok(())
}

fn cargo(engine: &Path) -> Command {
    let mut cmd = Command::new("cargo");
    // Let rustup select the engine's own toolchain. Origins installs its
    // custom Vulkan DLSS plugin instead of registering NGX twice.
    cmd.current_dir(engine)
        .env_remove("RUSTUP_TOOLCHAIN")
        .env("RENZORA_DLSS", "0");
    cmd
}

fn prepare(root: &Path, engine: &Path) -> Result<()> {
    ensure!(
        root.join("vendor/bevy/crates/dlss_wgpu/Cargo.toml")
            .is_file(),
        "Run git submodule update --init --recursive first"
    );
    fs::create_dir_all(root.join("target"))?;
    if !engine.exists() {
        run(Command::new("git")
            .args([
                "clone",
                "--depth",
                "1",
                "--branch",
                "r1-alpha8",
                "https://github.com/renzora/engine.git",
            ])
            .arg(engine))?;
    }
    let rev = Command::new("git")
        .current_dir(engine)
        .args(["rev-parse", "HEAD"])
        .output()?;
    ensure!(
        String::from_utf8(rev.stdout)?.trim() == ENGINE,
        "wrong Renzora checkout in target/renzora"
    );
    let inputs = root.join("renzora");
    let plugin = engine.join("crates/renzora_origins");
    copy(&inputs.join("renzora_origins"), &plugin)?;
    for dir in ["src", "gameplay"] {
        link(&root.join(dir), &plugin.join(dir))?;
    }
    link(&inputs, &plugin.join("project"))?;
    copy(
        &inputs.join("origins_dlss"),
        &engine.join("vendor/origins_dlss"),
    )?;
    let stamp = engine.join("target/origins-vendor");
    let mut hash = Sha256::new();
    for file in ["renzora/vendor.patch", "Cargo.lock"] {
        hash.update(fs::read(root.join(file))?);
    }
    hash.update(
        Command::new("git")
            .current_dir(root.join("vendor/bevy"))
            .args(["rev-parse", "HEAD"])
            .output()?
            .stdout,
    );
    let expected = format!("{:x}", hash.finalize());
    if fs::read_to_string(&stamp).ok().as_ref() != Some(&expected) {
        vendor(root, engine)?;
        fs::create_dir_all(stamp.parent().unwrap())?;
        fs::write(stamp, expected)?;
    }
    for patch in ["engine.patch", "lock.patch"] {
        apply(engine, &inputs.join(patch))?;
    }
    run(cargo(engine).args(["renzora", "sync", "--check"]))?;
    run(cargo(engine).args(["renzora", "check-bevy"]))
}

// Project Settings writes to the staged project.toml. Refresh unedited copies
// when the tracked settings change without overwriting local editor changes.
fn stage_settings(root: &Path) -> Result<()> {
    let template = root.join("renzora/project.toml");
    let config = root.join("target/assets/project.toml");
    let last = root.join("target/origins-project.toml");
    let current = match fs::read(&config) {
        Ok(data) => Some(data),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    if let Some(current) = current
        && current != fs::read(&template)?
        && Some(current) != fs::read(&last).ok()
    {
        eprintln!("Keeping local project settings at {}", config.display());
        return Ok(());
    }
    copy(&template, &config)?;
    copy(&template, &last)
}

fn project(root: &Path) -> Result<()> {
    let assets = root.join("target/assets");
    ensure!(
        assets
            .join("world.glb")
            .metadata()
            .is_ok_and(|m| m.len() > 0),
        "Missing world.glb. Run tools/export_assets.ps1 before playing."
    );
    for name in [
        "game.json",
        "cinematics.json",
        "enemies.json",
        "weapons.json",
        "audio.json",
        "fx_catalog.json",
        "ui",
    ] {
        copy(
            &root.join("gameplay/origins").join(name),
            &assets.join(name),
        )?;
    }
    svg::stage(&assets.join("ui"))?;
    link(&root.join("renzora/scenes"), &assets.join("scenes"))?;
    stage_settings(root)
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let engine = root.join("target/renzora");
    let dist = engine.join("dist/windows-x64");
    let action = env::args().nth(1).unwrap_or_else(|| "play".into());
    match action.as_str() {
        "stage" => return project(root),
        "prepare" | "check" | "test" | "dist" | "editor" | "play" => prepare(root, &engine)?,
        _ => bail!("usage: cargo origins [prepare|stage|check|test|dist|editor|play]"),
    }
    match action.as_str() {
        "prepare" => return Ok(()),
        "check" | "test" => {
            let mut cmd = cargo(&engine);
            cmd.args([
                &action,
                "--profile",
                "dist",
                "--locked",
                "-p",
                "renzora_origins",
                "--lib",
            ]);
            if action == "check" {
                cmd.arg("--tests");
            }
            return run(cmd.args(env::args_os().skip(2)));
        }
        _ => {}
    }
    if action != "dist" {
        project(root)?;
    }
    run(cargo(&engine).args(["renzora", "dist"]))?;
    let sdk = env::var_os("DLSS_SDK").context("Set DLSS_SDK to the Origins DLSS SDK")?;
    for dll in ["nvngx_dlss.dll", "nvngx_dlssd.dll"] {
        copy(
            &Path::new(&sdk).join("lib/Windows_x86_64/rel").join(dll),
            &dist.join(dll),
        )?;
    }
    if action != "dist" {
        let mut launch = Command::new(dist.join("renzora.exe"));
        if action == "play" {
            launch.arg("--no-editor");
        }
        run(launch
            .arg("--project")
            .arg(root.join("target/assets"))
            .args(env::args_os().skip(2)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_follow_the_template_until_edited_locally() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("staging-{}", std::process::id()));
        let template = root.join("renzora/project.toml");
        let config = root.join("target/assets/project.toml");
        fs::create_dir_all(template.parent().unwrap())?;
        fs::write(&template, "first")?;
        stage_settings(&root)?;
        assert_eq!(fs::read_to_string(&config)?, "first");
        fs::write(&template, "second")?;
        stage_settings(&root)?;
        assert_eq!(fs::read_to_string(&config)?, "second");
        fs::write(&config, "editor")?;
        fs::write(&template, "third")?;
        stage_settings(&root)?;
        assert_eq!(fs::read_to_string(&config)?, "editor");
        fs::remove_file(config)?;
        fs::remove_file(template)?;
        fs::remove_file(root.join("target/origins-project.toml"))?;
        Ok(())
    }
}
