//! Only fixed Cedar value names and read-only machine facts are queried.
//! Raw bytes never enter an export.
use super::wide;
use crate::{Entry, Result, digest, incomplete, invalid};
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::*;

const PRODUCT_KEY: &str = r"Software\Bloatmark.Cedar";
const VERSION: &str = "Version";

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns only a successfully created child handle.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn status(code: u32) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

fn read(root: HKEY, path: &str, value: &str, view: u32) -> io::Result<Option<(u32, Vec<u8>)>> {
    let path = wide(path);
    let name = wide(value);
    let mut buffer = vec![0u8; 16 * 1024];
    let mut len = buffer.len() as u32;
    let mut kind = 0;
    // SAFETY: borrowed predefined root. The name buffers and output slice
    // outlive this synchronous call. ERROR_MORE_DATA remains a coverage gap.
    let code = unsafe {
        RegGetValueW(
            root,
            path.as_ptr(),
            name.as_ptr(),
            view | RRF_RT_ANY | RRF_NOEXPAND,
            &mut kind,
            buffer.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        return Ok(None);
    }
    status(code)?;
    buffer.truncate(len as usize);
    Ok(Some((kind, buffer)))
}

pub(super) fn machine_string(path: &str, value: &str) -> Result<Option<String>> {
    let Some((kind, bytes)) = read(HKEY_LOCAL_MACHINE, path, value, RRF_SUBKEY_WOW6464KEY)? else {
        return Ok(None);
    };
    if kind != REG_SZ || bytes.len() % 2 != 0 {
        return Err(invalid("unexpected machine registry type"));
    }
    let words = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .take_while(|v| *v != 0)
        .collect::<Vec<_>>();
    Ok(Some(
        String::from_utf16(&words).map_err(|_| invalid("registry string is not UTF-16"))?,
    ))
}

pub(super) fn machine_dword(path: &str, value: &str) -> Result<Option<u32>> {
    match read(HKEY_LOCAL_MACHINE, path, value, RRF_SUBKEY_WOW6464KEY)? {
        None => Ok(None),
        Some((REG_DWORD, data)) if data.len() == 4 => {
            Ok(Some(u32::from_le_bytes(data.try_into().unwrap())))
        }
        _ => Err(invalid("expected a DWORD")),
    }
}

pub(super) fn product_entries() -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for (root, hive) in [(HKEY_CURRENT_USER, "HKCU"), (HKEY_LOCAL_MACHINE, "HKLM")] {
        for (view, flag) in [("32", RRF_SUBKEY_WOW6432KEY), ("64", RRF_SUBKEY_WOW6464KEY)] {
            for (name, label) in [(VERSION, VERSION), ("", "(default)")] {
                if let Some((kind, raw)) = read(root, PRODUCT_KEY, name, flag)? {
                    let path = format!("registry/{hive}/{view}/Software/Bloatmark.Cedar/{label}");
                    entries.push(Entry {
                        category: "registry".into(),
                        identity: path.clone(),
                        path,
                        logical_bytes: Some(raw.len() as u64),
                        allocated_bytes: None,
                        modified_100ns: None,
                        sha256: Some(digest(&raw)),
                        flags: vec![format!("reg_type_{kind}")],
                    });
                }
            }
        }
    }
    Ok(entries)
}

pub(super) fn create_version(version: &str) -> Result<()> {
    let mut raw = null_mut();
    let mut disposition = 0;
    let path = wide(PRODUCT_KEY);
    // SAFETY: fixed HKCU child only. A successful call transfers a key
    // handle to Key. Existing keys are never overwritten.
    status(unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            null(),
            &mut raw,
            &mut disposition,
        )
    })?;
    let key = Key(raw);
    if disposition != REG_CREATED_NEW_KEY {
        return Err(incomplete("Cedar registry key already exists"));
    }
    let data = wide(version);
    let name = wide(VERSION);
    // SAFETY: the UTF-16 bytes include a terminator. The key is live and
    // owned by this scope. Any access error aborts the guest experiment.
    status(unsafe {
        RegSetValueExW(
            key.0,
            name.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        )
    })?;
    Ok(())
}

pub(super) fn remove_version(version: &str) -> Result<()> {
    let expected = wide(version)
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    if read(
        HKEY_CURRENT_USER,
        PRODUCT_KEY,
        VERSION,
        RRF_SUBKEY_WOW6464KEY,
    )? != Some((REG_SZ, expected))
    {
        return Err(incomplete(
            "refusing to remove a changed Cedar registry key",
        ));
    }
    let path = wide(PRODUCT_KEY);
    // SAFETY: a fixed leaf under the guest account, created for this run;
    // RegDeleteKeyEx does not recursively remove other keys.
    status(unsafe { RegDeleteKeyExW(HKEY_CURRENT_USER, path.as_ptr(), KEY_WOW64_64KEY, 0) })?;
    Ok(())
}

pub(super) fn install_in_progress() -> Result<bool> {
    let path = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\InProgress");
    let mut raw = null_mut();
    // SAFETY: predefined root, fixed read-only child, local UTF-16. A
    // missing key is a distinct state. Access denial aborts the baseline.
    let code = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            path.as_ptr(),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut raw,
        )
    };
    if matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        return Ok(false);
    }
    status(code)?;
    drop(Key(raw));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn win32_machine_registry_reads_both_views_without_writes() {
        let version = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        for view in [RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY] {
            let item = read(HKEY_LOCAL_MACHINE, version, "CurrentBuildNumber", view).unwrap();
            assert!(matches!(item,Some((REG_SZ,raw)) if raw.len()>=4));
        }
        let current = machine_string(version, "CurrentBuildNumber")
            .unwrap()
            .unwrap();
        assert!(current.parse::<u32>().is_ok());
        assert!(machine_dword(version, "UBR").unwrap().is_some());
        assert!(
            read(
                HKEY_LOCAL_MACHINE,
                version,
                "BloatmarkMissingFixture",
                RRF_SUBKEY_WOW6464KEY
            )
            .unwrap()
            .is_none()
        );
    }
}
