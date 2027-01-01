//! Windows Installer accepts a file name, not a byte slice. Give it only a
//! private, pinned copy, never a path controlled by an imported application.
use super::{mismatch, portable};
use crate::Result;
use std::fs::File;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use windows_sys::Win32::Foundation::{ERROR_FILE_INVALID, ERROR_SUCCESS};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::MsiGetFileVersionW;

pub(super) fn read(bytes: &[u8]) -> Result<Option<(String, String)>> {
    let parent = std::path::absolute(std::env::temp_dir())?;
    portable::check_path(&parent)?;
    let dir = tempfile::tempdir_in(parent)?;
    let path = dir.path().join("payload.bin");
    portable::write_new(&path, bytes)?;
    let mut pin = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)?;
    // Re-read after acquiring the lock: no writer or delete sharing is
    // permitted while the path-based API inspects these exact bytes.
    portable::check_path(&path)?;
    let meta = pin.metadata()?;
    if !meta.is_file() || meta.len() != bytes.len() as u64 {
        return Err(mismatch("unexpected file in version query"));
    }
    let mut buffer = [0u8; 16384];
    for chunk in bytes.chunks(buffer.len()) {
        pin.read_exact(&mut buffer[..chunk.len()])?;
        if &buffer[..chunk.len()] != chunk {
            return Err(mismatch("temporary file changed before version query"));
        }
    }
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut version = [0u16; 73];
    // A library can list dozens of languages, far more than a File row holds.
    let mut language = [0u16; 4096];
    let mut v_len = version.len() as u32;
    let mut l_len = language.len() as u32;
    // SAFETY: path is a NUL-terminated local path. Both writable buffers
    // include space for a terminator. This API never runs the file.
    let status = unsafe {
        MsiGetFileVersionW(
            path.as_ptr(),
            version.as_mut_ptr(),
            &mut v_len,
            language.as_mut_ptr(),
            &mut l_len,
        )
    };
    drop(pin);
    dir.close()?;
    match status {
        ERROR_FILE_INVALID => Ok(None), // no version resource
        ERROR_SUCCESS => Ok(Some((string(&version)?, string(&language)?))),
        other => Err(mismatch(&format!("MsiGetFileVersionW returned {other}"))),
    }
}

fn string(buffer: &[u16]) -> Result<String> {
    let end = buffer
        .iter()
        .position(|v| *v == 0)
        .ok_or_else(|| mismatch("unterminated MSI version data"))?;
    String::from_utf16(&buffer[..end]).map_err(|_| mismatch("invalid MSI version data"))
}
