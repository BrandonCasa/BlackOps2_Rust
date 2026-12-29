//! Keep an existing SDK checkout usable when the project's patches change.
//! Build the old-to-new delta in a disposable index. Only the final, checked
//! git apply touches the working tree. Never reset the SDK or its real index.
use super::{files, git, run};
use anyhow::{Context, Result, bail, ensure};
use std::{fs, path::Path, process::Command};

// The SDK generator writes CRLF on every host. Compare LF-normalized text
// without ignoring indentation changes or changing the user's Git config.
fn apply(engine: &Path) -> Command {
    let mut cmd = git(engine);
    cmd.args(["-c", "core.autocrlf=input", "apply"]);
    cmd
}

fn applied(engine: &Path, patch: &Path) -> Result<bool> {
    Ok(apply(engine)
        .args(["--reverse", "--check"])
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
    // Check the previous patch first. A smaller replacement can pass a
    // reverse check while obsolete hunks are still in the working tree.
    let changed = !files::matches_file(&patch, &stamp)?;
    let upgrading = changed && stamp.is_file() && applied(engine, &stamp)?;
    if upgrading
        || (!applied(engine, &patch)? && !apply(engine).arg(&patch).output()?.status.success())
    {
        let temp = tempfile::tempdir_in(&cache)?;
        let previous = if upgrading {
            stamp.clone()
        } else {
            let old = temp.path().join("previous.patch");
            previous_patch(root, engine, name, &old)?;
            old
        };
        migrate(engine, &previous, &patch, temp.path()).with_context(|| {
            format!(
                "Could not update {name} in {}. Check the SDK for overlapping local edits.",
                engine.display()
            )
        })?;
    }
    if changed {
        files::replace(&stamp, fs::File::open(&patch)?)?;
    }
    Ok(())
}

fn previous_patch(root: &Path, engine: &Path, name: &str, previous: &Path) -> Result<()> {
    let rel = format!("renzora/{name}");
    let revisions = git(root)
        .args(["log", "-n", "12", "--format=%H", "--", &rel])
        .output()?;
    ensure!(revisions.status.success(), "Cannot read history of {rel}");
    for hash in String::from_utf8(revisions.stdout)?.lines() {
        let candidate = git(root)
            .args(["show", &format!("{hash}:{rel}")])
            .output()?;
        if candidate.status.success() {
            fs::write(previous, candidate.stdout)?;
            if applied(engine, previous)? {
                return Ok(());
            }
        }
    }
    bail!(
        "No matching previous {name} in {}. Check for overlapping local edits.",
        engine.display()
    )
}

fn migrate(engine: &Path, old: &Path, new: &Path, dir: &Path) -> Result<()> {
    let git_index = || {
        let mut cmd = git(engine);
        cmd.env("GIT_INDEX_FILE", dir.join("index"));
        cmd
    };
    let stage = |patch: &Path| -> Result<()> {
        run(git_index().args(["read-tree", "HEAD"]))?;
        run(git_index().args(["apply", "--cached"]).arg(patch))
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
        run(apply(engine).arg(path))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_preserves_unrelated_work_and_rejects_conflicts() -> Result<()> {
        let temp = tempfile::tempdir()?;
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
        let extra = engine.join("extra.txt");
        fs::write(&extra, "original\n")?;
        run(git(&engine).args(["add", "scene.txt", "extra.txt"]))?;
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
        // Renzora sync rewrites touched manifests with CRLF, including on
        // hosts where Git checks out LF. Re-running and upgrading must work.
        fs::write(&scene, "first\r\ntwo\r\nlast\r\n")?;
        sync(root, &engine, "engine.patch")?;
        assert_eq!(fs::read(&scene)?, b"first\r\ntwo\r\nlast\r\n");
        // The previous patch was never committed. This upgrade uses the stamp.
        update("three")?;
        sync(root, &engine, "engine.patch")?;
        assert_eq!(fs::read_to_string(&scene)?, "first\nthree\nlast\n");
        // A subset still passes a reverse check. Disjoint changes pass a
        // forward check. Neither should leave removed edits in the SDK.
        let change = "--- a/extra.txt\n+++ b/extra.txt\n@@ -1 +1 @@\n-original\n+patched\n";
        let both = fs::read_to_string(&patch)? + change;
        fs::write(&patch, both)?;
        sync(root, &engine, "engine.patch")?;
        assert_eq!(fs::read_to_string(&extra)?, "patched\n");
        update("three")?;
        sync(root, &engine, "engine.patch")?;
        assert_eq!(fs::read_to_string(&extra)?, "original\n");
        fs::write(&patch, change)?;
        sync(root, &engine, "engine.patch")?;
        assert_eq!(fs::read_to_string(&scene)?, "first\nbase\nlast\n");
        update("three")?;
        sync(root, &engine, "engine.patch")?;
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
