//! Keep an existing SDK checkout usable when the project's patches change.
//! Build the old-to-new delta in a disposable index. Only the final, checked
//! git apply touches the working tree. Never reset the SDK or its real index.
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn git(engine: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(engine)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");
    cmd
}

fn applied(engine: &Path, patch: &Path) -> Result<bool> {
    Ok(git(engine)
        .args(["apply", "--reverse", "--check"])
        .arg(patch)
        .output()?
        .status
        .success())
}

fn try_apply(engine: &Path, patch: &Path) -> Result<bool> {
    // git apply without --reject is all-or-nothing, including on a conflict.
    Ok(git(engine)
        .arg("apply")
        .arg(patch)
        .output()?
        .status
        .success())
}

/// The stamp covers an uncommitted local version too. Older versions of the
/// build tool kept no stamp, so try this file's recent revisions on upgrade.
pub(super) fn sync(root: &Path, engine: &Path, name: &str) -> Result<()> {
    let patch = root.join("renzora").join(name);
    let cache = engine.join("target/origins-patches");
    fs::create_dir_all(&cache)?;
    let stamp = cache.join(name);
    if !applied(engine, &patch)? && !try_apply(engine, &patch)? {
        upgrade(root, engine, &patch, &stamp, name).with_context(|| {
            format!(
                "Could not update {name} in {}. Check the SDK for overlapping local edits.",
                engine.display()
            )
        })?;
    }
    super::copy(&patch, &stamp)
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        for file in ["index", "index.lock", "previous.patch", "delta.patch"] {
            let _ = fs::remove_file(self.0.join(file));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn upgrade(root: &Path, engine: &Path, patch: &Path, stamp: &Path, name: &str) -> Result<()> {
    let dir = stamp.with_extension(format!("{}.tmp", std::process::id()));
    fs::create_dir(&dir)?;
    let temp = Scratch(dir);
    let previous = temp.0.join("previous.patch");
    if stamp.is_file() && applied(engine, stamp)? {
        return migrate(engine, stamp, patch, &temp.0);
    }
    let rel = format!("renzora/{name}");
    let revisions = git(root)
        .args(["log", "-n", "12", "--format=%H", "--", &rel])
        .output()?;
    for hash in String::from_utf8(revisions.stdout)?.lines() {
        let candidate = git(root)
            .args(["show", &format!("{hash}:{rel}")])
            .output()?;
        if candidate.status.success() {
            fs::write(&previous, candidate.stdout)?;
            if applied(engine, &previous)? {
                return migrate(engine, &previous, patch, &temp.0);
            }
        }
    }
    bail!("No matching previous patch found")
}

fn migrate(engine: &Path, old: &Path, new: &Path, dir: &Path) -> Result<()> {
    let git_index = || {
        let mut cmd = git(engine);
        cmd.env("GIT_INDEX_FILE", dir.join("index"));
        cmd
    };
    let stage = |patch: &Path| -> Result<()> {
        super::run(git_index().args(["read-tree", "HEAD"]))?;
        super::run(git_index().args(["apply", "--cached"]).arg(patch))
    };
    stage(old)?;
    let tree = git_index().arg("write-tree").output()?;
    ensure!(
        tree.status.success(),
        "Unable to reconstruct the previous SDK patch"
    );
    stage(new)?;
    let delta = git_index()
        .args([
            "diff",
            "--cached",
            "--no-ext-diff",
            "--no-textconv",
            "--binary",
            "--no-renames",
            String::from_utf8(tree.stdout)?.trim(),
            "--",
        ])
        .output()?;
    ensure!(delta.status.success(), "Unable to compute the SDK update");
    if !delta.stdout.is_empty() {
        let path = dir.join("delta.patch");
        fs::write(&path, delta.stdout)?;
        super::run(git(engine).arg("apply").arg(path))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run;

    #[test]
    fn upgrade_preserves_unrelated_work_and_rejects_conflicts() -> Result<()> {
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        fs::create_dir_all(&here)?;
        let temp = tempfile::tempdir_in(&here)?;
        let root = temp.path();
        let engine = root.join("sdk");
        let patch = root.join("renzora/engine.patch");
        fs::create_dir(&engine)?;
        fs::create_dir(root.join("renzora"))?;
        let scene = engine.join("scene.txt");
        let staged = engine.join("user.txt");
        for repo in [root, engine.as_path()] {
            run(git(repo).args(["init", "--quiet", "--template="]))?;
            run(git(repo).args(["config", "core.autocrlf", "false"]))?;
        }
        let commit = |repo: &Path| {
            run(git(repo).args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "core.hooksPath=no-hooks",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--quiet",
                "-m",
                "fixture",
            ]))
        };
        let update = |line: &str| {
            fs::write(
                &patch,
                format!(
                    "diff --git a/scene.txt b/scene.txt\n--- a/scene.txt\n+++ b/scene.txt\n@@ -1,3 +1,3 @@\n first\n-base\n+{line}\n last\n"
                ),
            )
        };
        fs::write(&scene, "first\nbase\nlast\n")?;
        run(git(&engine).args(["add", "scene.txt"]))?;
        commit(&engine)?;
        update("one")?;
        run(git(root).args(["add", "renzora/engine.patch"]))?;
        commit(root)?;
        // Pre-stamp alpha8 installs already have a patch from project history.
        run(git(&engine).arg("apply").arg(&patch))?;
        fs::write(&staged, "staged\n")?;
        run(git(&engine).args(["add", "user.txt"]))?;
        fs::write(&staged, "unstaged\n")?;
        update("two")?;
        sync(root, &engine, "engine.patch")?;
        sync(root, &engine, "engine.patch")?;
        assert_eq!(fs::read_to_string(&scene)?, "first\ntwo\nlast\n");
        // The previous patch was never committed. This upgrade uses the stamp.
        update("three")?;
        sync(root, &engine, "engine.patch")?;
        assert_eq!(fs::read_to_string(&scene)?, "first\nthree\nlast\n");
        fs::write(&scene, "first\nhand edited\nlast\n")?;
        update("four")?;
        assert!(sync(root, &engine, "engine.patch").is_err());
        assert_eq!(fs::read_to_string(&scene)?, "first\nhand edited\nlast\n");
        assert_eq!(fs::read_to_string(&staged)?, "unstaged\n");
        assert_eq!(
            git(&engine).args(["show", ":user.txt"]).output()?.stdout,
            b"staged\n"
        );
        Ok(())
    }
}
