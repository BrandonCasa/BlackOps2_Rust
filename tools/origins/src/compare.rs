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
