//! Local JSON saves. A missing file means first launch. A read failure must
//! reach the owner before it decides whether writing is safe.
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(crate) fn local_path(file: &str) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("Origins").join(file))
}

pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(serde_json::from_slice(&data)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn write(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing save directory"))?;
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    fs::create_dir_all(parent)?;
    // Keep replacement on the same volume. The file is private to this write
    // and drops automatically on a failed write, sync, or rename.
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(&bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path)?;
    Ok(())
}

#[test]
fn failed_saves_preserve_the_last_document_and_clean_up_only_their_own_files() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("nested/profile.json");
    assert!(read::<u32>(&path).unwrap().is_none());
    write(&path, &11).unwrap();
    let other = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&other, "busy").unwrap();
    write(&path, &12).unwrap();
    // An array cannot be a JSON object key.
    assert!(write(&path, &std::collections::BTreeMap::from([([1, 2], 3)])).is_err());
    assert_eq!(read::<u32>(&path).unwrap(), Some(12));
    assert_eq!(fs::read_to_string(other).unwrap(), "busy");
    let blocked = path.with_file_name("directory");
    fs::create_dir(&blocked).unwrap();
    assert!(write(&blocked, &13).is_err());
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 3);
    fs::write(&path, b"{").unwrap();
    assert!(read::<u32>(&path).is_err());
}
