//! Install staged assets and plugin sources without rewriting unchanged files.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

#[path = "compare.rs"]
mod compare;
pub(super) use compare::matches_file;

// Replace the directory entry only after a complete copy. In particular,
// never truncate another project's hard-linked file.
pub(super) fn replace(dest: &Path, mut data: impl Read) -> Result<()> {
    let parent = dest.parent().context("missing destination directory")?;
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    io::copy(&mut data, &mut temp)?;
    temp.persist(dest)
        .with_context(|| format!("replacing {}", dest.display()))?;
    Ok(())
}

pub(super) fn copy(source: &Path, dest: &Path) -> Result<()> {
    if source.is_dir() {
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy(&entry.path(), &dest.join(entry.file_name()))?;
        }
    } else if !matches_file(source, dest)? {
        replace(dest, fs::File::open(source)?)
            .with_context(|| format!("copying {}", source.display()))?;
    }
    Ok(())
}

pub(super) fn link(source: &Path, dest: &Path) -> Result<()> {
    if let Err(err) = dest.symlink_metadata() {
        if err.kind() != io::ErrorKind::NotFound {
            return Err(err.into());
        }
        #[cfg(windows)]
        use junction::create as link_directory;
        #[cfg(unix)]
        use std::os::unix::fs::symlink as link_directory;

        link_directory(source, dest)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_only_changed_files_without_truncating_other_exports() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("authored");
        let old = temp.path().join("old-export");
        let staged = temp.path().join("staged");
        let mut bytes = vec![0; 150_000];
        fs::write(&source, &bytes)?;
        fs::write(&old, &bytes)?;
        fs::hard_link(&old, &staged)?;
        copy(&source, &staged)?;
        assert!(same_file::is_same_file(&old, &staged)?);
        // A same-size edit at the end of a file spans multiple read buffers.
        *bytes.last_mut().unwrap() = 1;
        fs::write(&source, &bytes)?;
        copy(&source, &staged)?;
        assert_eq!(fs::read(&staged)?, bytes);
        assert_eq!(fs::read(&old)?.last(), Some(&0));
        Ok(())
    }
}
