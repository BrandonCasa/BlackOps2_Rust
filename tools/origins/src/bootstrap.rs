//! Publish downloads only after checking the exact revision or checksum.
//! Temporary paths sit beside their destinations so publication is a rename.
use super::{
    ENGINE, ENGINE_TAG,
    files::{copy, replace},
    git, run,
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn checkout(engine: &Path) -> Result<()> {
    let staging = if engine.try_exists()? {
        None
    } else {
        let dir = tempfile::tempdir_in(engine.parent().context("missing SDK parent")?)?;
        run(git(dir.path())
            .args([
                "clone",
                "--depth",
                "1",
                "--branch",
                ENGINE_TAG,
                "https://github.com/renzora/engine.git",
            ])
            .arg("."))?;
        Some(dir)
    };
    let path = staging.as_ref().map_or(engine, |dir| dir.path());
    let rev = git(path).args(["rev-parse", "--verify", "HEAD"]).output()?;
    ensure!(
        rev.status.success()
            && String::from_utf8_lossy(&rev.stdout).trim() == ENGINE
            && path.join("Cargo.toml").is_file()
            && path.join("bevy/Cargo.toml").is_file(),
        "Expected a complete Renzora {ENGINE_TAG} checkout at {ENGINE} in {}. Preserve any local SDK edits, move a different checkout aside and rerun cargo origins prepare.",
        path.display()
    );
    if let Some(dir) = staging {
        fs::rename(dir.path(), engine)?;
    }
    Ok(())
}

fn locked_archive<'a>(lock: &'a toml::Table, name: &str) -> Result<(String, &'a str)> {
    let mut packages = lock
        .get("package")
        .and_then(toml::Value::as_array)
        .context("missing packages in Cargo.lock")?
        .iter()
        .filter(|p| p.get("name").and_then(toml::Value::as_str) == Some(name));
    let package = packages
        .next()
        .with_context(|| format!("missing {name} in Cargo.lock"))?;
    ensure!(
        packages.next().is_none(),
        "ambiguous {name} version in Cargo.lock"
    );
    let version = package
        .get("version")
        .and_then(toml::Value::as_str)
        .filter(|v| {
            !v.is_empty()
                && v.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c))
        })
        .with_context(|| format!("invalid version for {name} in Cargo.lock"))?;
    let checksum = package
        .get("checksum")
        .and_then(toml::Value::as_str)
        .filter(|sha| sha.len() == 64 && sha.bytes().all(|c| c.is_ascii_hexdigit()))
        .with_context(|| format!("invalid checksum for {name} in Cargo.lock"))?;
    Ok((format!("{name}-{version}.crate"), checksum))
}

fn archive(cache: &Path, lock: &toml::Table, name: &str) -> Result<PathBuf> {
    let (filename, checksum) = locked_archive(lock, name)?;
    let archive = cache.join(&filename);
    verified_download(&archive, checksum, |partial| {
        run(Command::new("curl.exe")
            .args(["--fail", "--location", "--retry", "3", "--output"])
            .arg(partial)
            .arg(format!("https://static.crates.io/crates/{name}/{filename}")))
    })
    .with_context(|| format!("preparing {filename}"))?;
    Ok(archive)
}

// These packages and the DLSS fork must use the SDK's Bevy and math crates.
const VENDOR: &[&str] = &[
    "avian3d",
    "bevy_heavy",
    "bevy_transform_interpolation",
    "glam_matrix_extras",
    "glamx",
    "parry3d",
];

pub(super) fn vendor(root: &Path, engine: &Path) -> Result<()> {
    let fork = root.join("vendor/bevy");
    let vendor = engine.join("vendor");
    copy(
        &root.join("renzora/origins_dlss"),
        &vendor.join("origins_dlss"),
    )?;
    let patch = root.join("renzora/vendor.patch");
    let lock = fs::read(root.join("Cargo.lock"))?;
    let bevy = git(&fork)
        .args(["rev-parse", "--verify", "HEAD"])
        .output()?;
    ensure!(bevy.status.success(), "Cannot read vendor/bevy revision");
    let hash = Sha256::new()
        .chain_update(fs::read(&patch)?)
        .chain_update(&lock)
        .chain_update(bevy.stdout)
        .finalize();
    let expected = format!("{hash:x}");
    let stamp = engine.join("target/origins-vendor");
    if stamp.try_exists()? {
        if fs::read_to_string(&stamp)? == expected
            && VENDOR
                .iter()
                .all(|name| vendor.join(name).join("Cargo.toml").is_file())
            && vendor.join("dlss_wgpu/Cargo.toml").is_file()
            && vendor.join("origins_dlss/src/mod.rs").is_file()
        {
            return Ok(());
        }
        // A failed update must not leave an old stamp on a mixed set of sources.
        fs::remove_file(&stamp)?;
    }
    let lock = toml::from_slice(&lock)?;
    for name in VENDOR {
        let archive = archive(&root.join("target"), &lock, name)?;
        let dest = vendor.join(name);
        fs::create_dir_all(&dest)?;
        run(Command::new("tar.exe")
            .arg("-xf")
            .arg(archive)
            .arg("--strip-components=1")
            .arg("-C")
            .arg(dest))?;
    }
    copy(&fork.join("crates/dlss_wgpu"), &vendor.join("dlss_wgpu"))?;
    copy(
        &fork.join("crates/bevy_anti_alias/src/dlss"),
        &vendor.join("origins_dlss/src"),
    )?;
    run(git(engine).arg("apply").arg(&patch))?;
    replace(&stamp, expected.as_bytes()).with_context(|| format!("writing {}", stamp.display()))
}

fn verified_download(
    path: &Path,
    checksum: &str,
    fetch: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let valid = |path: &Path| -> Result<bool> {
        let hash = Sha256::digest(fs::read(path)?);
        Ok(format!("{hash:x}").eq_ignore_ascii_case(checksum))
    };
    // Older builds wrote straight to the cache, including interrupted downloads.
    if path.try_exists()? && valid(path)? {
        return Ok(());
    }
    let partial = tempfile::NamedTempFile::new_in(path.parent().context("missing crate cache")?)?
        .into_temp_path();
    fetch(&partial)?;
    ensure!(valid(&partial)?, "checksum mismatch against Cargo.lock");
    partial.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_or_unverified_downloads_never_replace_the_cache() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fixture-1.0.0.crate");
        let checksum = format!("{:x}", Sha256::digest(b"complete"));
        let result = verified_download(&path, &checksum, |partial| {
            fs::write(partial, b"part")?;
            anyhow::bail!("interrupted")
        });
        assert!(result.is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        fs::write(&path, b"old partial")?;
        let result = verified_download(&path, &checksum, |partial| {
            Ok(fs::write(partial, b"wrong")?)
        });
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("checksum mismatch")
        );
        assert_eq!(fs::read(&path)?, b"old partial");
        verified_download(&path, &checksum, |partial| {
            Ok(fs::write(partial, b"complete")?)
        })?;
        assert_eq!(fs::read(&path)?, b"complete");
        verified_download(&path, &checksum, |_| panic!("warm cache must stay offline"))?;
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn lock_selects_the_exact_archive_and_rejects_ambiguity() -> Result<()> {
        let expected = format!("{:x}", Sha256::digest(b"pinned"));
        let entry =
            format!("[[package]]\nname = 'fixture'\nversion = '2.0.0'\nchecksum = '{expected}'\n");
        let lock = entry.parse()?;
        let (filename, checksum) = locked_archive(&lock, "fixture")?;
        assert_eq!(filename, "fixture-2.0.0.crate");
        assert_eq!(checksum, expected);
        let both = entry.clone() + &entry.replace("2.0.0", "1.0.0");
        assert!(locked_archive(&both.parse()?, "fixture").is_err());
        let truncated = entry.replace(&expected, "abcd");
        assert!(locked_archive(&truncated.parse()?, "fixture").is_err());
        Ok(())
    }
}
