//! Build the pinned Renzora distribution. The game itself lives in the Runtime plugin.
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, process::Command};

mod bootstrap;
mod patches;
mod project;
mod svg;

const ENGINE_TAG: &str = "r1-alpha8";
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
    if let Err(err) = dest.symlink_metadata() {
        if err.kind() != std::io::ErrorKind::NotFound {
            return Err(err.into());
        }
        junction::create(source, dest)
            .with_context(|| format!("linking {} to {}", dest.display(), source.display()))?;
    }
    let source = source.canonicalize()?;
    ensure!(
        dest.canonicalize().is_ok_and(|path| path == source),
        "{} is not linked to {}. Back up any local files and move the conflicting path aside before retrying.",
        dest.display(),
        source.display(),
    );
    Ok(())
}

// The six packages are checked against the standalone lock before unpacking.
// Their manifests must use paths into the engine's own Bevy and math crates.
fn vendor(root: &Path, engine: &Path) -> Result<()> {
    let lock: toml::Table = fs::read_to_string(root.join("Cargo.lock"))?.parse()?;
    for name in VENDOR {
        let archive = bootstrap::archive(&root.join("target"), &lock, name)?;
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

fn cargo(engine: &Path) -> Command {
    let mut cmd = Command::new("cargo");
    // Let rustup select the engine's own toolchain. Origins installs its
    // custom Vulkan DLSS plugin instead of registering NGX twice.
    cmd.current_dir(engine)
        .env_remove("RUSTUP_TOOLCHAIN")
        // Match the verified engine checkout. Without the release stamp the
        // updater ranks this build below its own tag, even on Stable.
        .env("RENZORA_RELEASE_TAG", ENGINE_TAG)
        .env("RENZORA_BUILD_COMMIT", ENGINE)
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
    bootstrap::checkout(engine)?;
    let inputs = root.join("renzora");
    let plugin = engine.join("crates/renzora_origins");
    fs::create_dir_all(&plugin)?;
    for dir in ["src", "gameplay"] {
        link(&root.join(dir), &plugin.join(dir))?;
    }
    link(&inputs, &plugin.join("project"))?;
    copy(&inputs.join("renzora_origins"), &plugin)?;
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
        patches::sync(root, engine, patch)?;
    }
    run(cargo(engine).args(["renzora", "sync"]))?;
    run(cargo(engine).args(["renzora", "sync", "--check"]))?;
    run(cargo(engine).args(["renzora", "check-bevy"]))
}

// Renzora's bench exits successfully even if a game stalls in its own
// loading state. Check the Runtime plugin's transition as well as its capture.
fn verify_session(dir: &Path) -> Result<()> {
    ensure!(
        fs::read_to_string(dir.join("runtime.log"))?.contains("Origins entered gameplay"),
        "Origins did not reach gameplay. See {}",
        dir.join("runtime.log").display()
    );
    for name in ["run.json", "end.png"] {
        ensure!(
            dir.join(name).metadata().is_ok_and(|f| f.len() > 0),
            "missing Renzora capture {}",
            dir.join(name).display()
        );
    }
    Ok(())
}

fn smoke(root: &Path, launch: &mut Command) -> Result<()> {
    let dir = root.join("target").join(format!(
        "origins-smoke-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis()
    ));
    fs::create_dir(&dir)?;
    println!("Recording the opening session in {}", dir.display());
    // In alpha8, the initial wait and the first step each use this settle
    // interval. Allow the full intro to finish before recording gameplay.
    run(launch
        .arg("--bench")
        .arg(&dir)
        .args(["--bench-settle", "108", "--bench-seconds", "4"])
        .env("RUST_LOG", "warn,renzora_origins=info,renzora_physics=info")
        .stderr(fs::File::create(dir.join("runtime.log"))?))?;
    verify_session(&dir)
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
    let launch = match action.as_str() {
        "stage" => return project::stage(root, project::Mode::Stage),
        "editor" | "play" | "smoke" => {
            let args = env::args_os().skip(2).collect::<Vec<_>>();
            Some(project::launch(root, &dist, &action, &args)?)
        }
        "prepare" | "check" | "test" | "dist" => None,
        _ => bail!("usage: cargo origins [prepare|stage|check|test|dist|editor|play|smoke]"),
    };
    prepare(root, &engine)?;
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
                "-p",
                "renzora_origins_editor",
                "--lib",
            ]);
            if action == "check" {
                cmd.arg("--tests");
            }
            return run(cmd.args(env::args_os().skip(2)));
        }
        _ => {}
    }
    run(cargo(&engine).args(["renzora", "dist"]))?;
    let sdk = env::var_os("DLSS_SDK").context("Set DLSS_SDK to the Origins DLSS SDK")?;
    for dll in ["nvngx_dlss.dll", "nvngx_dlssd.dll"] {
        copy(
            &Path::new(&sdk).join("lib/Windows_x86_64/rel").join(dll),
            &dist.join(dll),
        )?;
    }
    if let Some(mut launch) = launch {
        if action == "smoke" {
            return smoke(root, &mut launch);
        }
        run(&mut launch)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dist_reports_the_project_engine_release_to_the_updater() -> Result<()> {
        let project: toml::Table = include_str!("../../../renzora/project.toml").parse()?;
        let mut cmd = cargo(Path::new("target/renzora"));
        cmd.args(["renzora", "dist"]);
        let stamp = |name: &str| {
            cmd.get_envs()
                .find(|(key, _)| *key == name)
                .and_then(|(_, value)| value?.to_str())
        };
        assert_eq!(
            stamp("RENZORA_RELEASE_TAG"),
            project["created_with"].as_str()
        );
        assert_eq!(stamp("RENZORA_BUILD_COMMIT"), Some(ENGINE));
        Ok(())
    }

    #[test]
    fn a_capture_of_a_stalled_loading_screen_fails_the_smoke_test() -> Result<()> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("smoke-test-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("runtime.log"), "Origins runtime loading")?;
        fs::write(dir.join("run.json"), "{}")?;
        fs::write(dir.join("end.png"), [1])?;
        assert!(verify_session(&dir).is_err());
        fs::write(dir.join("runtime.log"), "Origins entered gameplay")?;
        verify_session(&dir)?;
        fs::remove_file(dir.join("end.png"))?;
        assert!(verify_session(&dir).is_err());
        fs::remove_file(dir.join("run.json"))?;
        fs::remove_file(dir.join("runtime.log"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
