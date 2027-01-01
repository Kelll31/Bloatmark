use crate::{Failure, Result};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

pub fn read(path: &Path, max: u64) -> Result<Vec<u8>> {
    let f = File::open(path).map_err(|_| Failure::input("cannot open input file"))?;
    if !f.metadata()?.is_file() {
        return Err(Failure::input("regular file expected"));
    }
    let mut bytes = Vec::new();
    f.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(Failure::input("input too large"));
    }
    Ok(bytes)
}
pub fn ensure_parent(path: &Path) -> Result<()> {
    for parent in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(parent) {
            Ok(m) => {
                if m.is_symlink() {
                    return Err(Failure::input("redirected output path"));
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if m.file_attributes() & 0x400 != 0 {
                        return Err(Failure::input("output path contains a reparse point"));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?
    }
    Ok(())
}
pub fn write(path: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    ensure_parent(path)?;
    let mut f = File::create_new(path)
        .map_err(|_| Failure::input("cannot create file, use a fresh output path"))?;
    let written = f.write_all(data.as_ref()).and_then(|()| f.flush());
    drop(f);
    if let Err(error) = written {
        // Half a file must not look like a finished one.
        fs::remove_file(path)?;
        return Err(error.into());
    }
    Ok(())
}
pub fn json(path: &Path, data: &impl serde::Serialize) -> Result<()> {
    write(path, serde_json::to_vec_pretty(data)?)
}

/// Build next to the destination and atomically expose the completed tree.
/// The temporary directory is the only tree owned by the guard.
pub fn output<T>(path: &Path, build: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    ensure_parent(path)?;
    if path.try_exists()? {
        return Err(Failure::input(
            "output already exists, choose a new directory",
        ));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = tempfile::Builder::new()
        .prefix(".bloatmark-")
        .tempdir_in(parent)?;
    let result = build(temp.path())?;
    if path.try_exists()? {
        return Err(Failure::input("destination appeared during export"));
    }
    fs::rename(temp.path(), path)?;
    // No implicit cleanup at the old name after the rename.
    let _ = temp.keep();
    Ok(result)
}
