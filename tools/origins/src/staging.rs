//! Standalone builds and the editor must replace the directory entry without
//! truncating a hard-linked copy in another project's asset tree.
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

// A single authored JSON can be tens of megabytes. Avoid loading two
// complete copies just to decide whether to update the staged file.
pub(crate) fn matches_file(source: &Path, dest: &Path) -> io::Result<bool> {
    let mut old = match fs::File::open(dest) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    let mut new = fs::File::open(source)?;
    if new.metadata()?.len() != old.metadata()?.len() {
        return Ok(false);
    }
    let mut a = [0; 64 * 1024];
    let mut b = [0; 64 * 1024];
    loop {
        let n = new.read(&mut a)?;
        if n == 0 {
            return Ok(true);
        }
        old.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
}

pub(crate) fn replace(dest: &Path, mut data: impl Read) -> io::Result<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| io::Error::other("missing destination directory"))?;
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    io::copy(&mut data, &mut temp)?;
    temp.persist(dest)?;
    Ok(())
}

pub(crate) fn stage(source: &Path, dest: &Path) -> io::Result<()> {
    if !matches_file(source, dest)? {
        replace(dest, fs::File::open(source)?)?;
    }
    Ok(())
}

#[test]
fn staging_replaces_only_the_export_entry() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("menu.svg");
    let destination = dir.path().join("ui/menu.svg");
    fs::write(&source, "frame")?;
    stage(&source, &destination)?;
    let linked = dir.path().join("other-export.svg");
    fs::hard_link(&destination, &linked)?;
    let stale = destination.with_added_extension(format!("{}.tmp", std::process::id()));
    fs::write(&stale, "busy")?;
    fs::write(&source, "panel")?;
    stage(&source, &destination)?;
    assert_eq!(fs::read(&destination)?, b"panel");
    assert_eq!(fs::read(&linked)?, b"frame");
    assert_eq!(fs::read(&stale)?, b"busy");
    Ok(())
}

#[test]
fn interrupted_staging_preserves_the_last_complete_export() -> io::Result<()> {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("interrupted source"))
        }
    }
    let dir = tempfile::tempdir()?;
    let dest = dir.path().join("game.json");
    fs::write(&dest, "complete")?;
    assert!(replace(&dest, b"partial".as_slice().chain(Broken)).is_err());
    assert_eq!(fs::read(&dest)?, b"complete");
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}
