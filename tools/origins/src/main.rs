//! Build the pinned Renzora distribution. The game itself lives in the Runtime plugin.
use anyhow::{Context, Result, bail, ensure};
use files::{copy, link};
use std::{env, fs, path::Path, process::Command};

mod bootstrap;
mod files;
mod patches;
mod project;
mod svg;

const ENGINE_TAG: &str = "r1-alpha8";
const ENGINE: &str = "125451b3382132b8fd6785e5f519c7ff9b1cfd76";

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("starting {cmd:?}"))?;
    ensure!(status.success(), "{cmd:?} exited with {status}");
    Ok(())
}

// The project, its Bevy submodule and the SDK have separate indexes.
fn git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");
    cmd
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
    bootstrap::vendor(root, engine)?;
    for patch in ["engine.patch", "lock.patch"] {
        patches::sync(root, engine, patch)?;
    }
    run(cargo(engine).args(["renzora", "sync"]))?;
    run(cargo(engine).args(["renzora", "sync", "--check"]))?;
    run(cargo(engine).args(["renzora", "check-bevy"]))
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
    origins_build::verify_session(&dir)
        .with_context(|| format!("checking game capture in {}", dir.display()))
}

fn distribute(root: &Path, engine: &Path, dist: &Path) -> Result<()> {
    let sdk = env::var_os("DLSS_SDK").context("Set DLSS_SDK to the Origins DLSS SDK")?;
    let lib = Path::new(&sdk).join("lib/Windows_x86_64/rel");
    let dlls = ["nvngx_dlss.dll", "nvngx_dlssd.dll"];
    for dll in dlls {
        ensure!(
            lib.join(dll).is_file(),
            "Missing {dll} under {}",
            lib.display()
        );
    }
    prepare(root, engine)?;
    run(cargo(engine).args(["renzora", "dist"]))?;
    for dll in dlls {
        copy(&lib.join(dll), &dist.join(dll))?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .context("expected tools/origins under the checkout")?;
    let engine = root.join("target/renzora");
    let dist = engine.join("dist/windows-x64");
    let mut args = env::args_os().skip(1);
    let action = args.next().unwrap_or_else(|| "play".into());
    let action = action.to_str().context("invalid command name")?;
    match action {
        "stage" => project::stage_command(root, args.collect()),
        "prepare" => prepare(root, &engine),
        "dist" => distribute(root, &engine, &dist),
        "check" | "test" => {
            prepare(root, &engine)?;
            let mut cmd = cargo(&engine);
            cmd.args([
                action,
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
            run(cmd.args(args))
        }
        "editor" | "play" | "smoke" => {
            let mut launch = project::launch(root, &dist, action, &args.collect::<Vec<_>>())?;
            distribute(root, &engine, &dist)?;
            if action == "smoke" {
                smoke(root, &mut launch)
            } else {
                run(&mut launch)
            }
        }
        _ => bail!("usage: cargo origins [prepare|stage|check|test|dist|editor|play|smoke]"),
    }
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
}
