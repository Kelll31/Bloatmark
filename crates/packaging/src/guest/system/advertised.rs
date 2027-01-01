//! Windows Installer reads advertised links through the shell. A verification
//! thread can already belong to a multithreaded COM apartment after WMI.
//! Create a separate STA for this read, without resolving or executing a link.
mod compact;
use super::{Result, fail, portable, string, wide};
use crate::guest::fixture::Link;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLSTATE_LOCAL, MsiGetComponentPathW, MsiGetShortcutTargetW,
};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

const MAX_LINK: u64 = 64 * 1024;

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: this guard is local to the worker that initialized COM.
        unsafe { CoUninitialize() };
    }
}

fn in_sta<T: Send>(job: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("msi-shortcut-read".into())
            .spawn_scoped(scope, move || {
                // SAFETY: the worker is a fresh thread. S_OK and S_FALSE
                // both require exactly one matching CoUninitialize.
                let hr =
                    unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
                if hr < 0 {
                    return Err(fail(&format!(
                        "shortcut STA initialization failed (0x{hr:08X})"
                    )));
                }
                let _apartment = Apartment;
                job()
            })?
            .join()
            .map_err(|_| fail("shortcut worker panicked"))?
    })
}

fn identity(path: &str, product: &str, expected: &str, singleton: Option<&Path>) -> Result<()> {
    let (mut owner, mut feature, mut component) = ([0u16; 40], [0u16; 40], [0u16; 40]);
    // SAFETY: the three buffers include room for 38 WCHARs and the NUL.
    // The full, terminated path is alive for the duration of this call.
    let code = unsafe {
        MsiGetShortcutTargetW(
            wide(path).as_ptr(),
            owner.as_mut_ptr(),
            feature.as_mut_ptr(),
            component.as_mut_ptr(),
        )
    };
    if let Some(exe) = compact_target(
        code,
        (&owner, &feature, &component),
        product,
        expected,
        singleton,
    )? {
        compact::check(path, product, exe)?;
    }
    Ok(())
}

fn compact_target<'a>(
    code: u32,
    (owner, feature, component): (&[u16], &[u16], &[u16]),
    product: &str,
    expected: &str,
    singleton: Option<&'a Path>,
) -> Result<Option<&'a Path>> {
    if code != 0 {
        return Err(fail(&format!(
            "MsiGetShortcutTargetW failed for the installed Start menu link (Win32 {code})"
        )));
    }
    if !string(owner)?.eq_ignore_ascii_case(product) {
        return Err(fail(
            "advertised shortcut ProductCode differs from the approved MSI",
        ));
    }
    if string(feature)? != "Application" {
        return Err(fail(
            "advertised shortcut does not select the Application feature",
        ));
    }
    let id = string(component)?;
    if id.is_empty() {
        if singleton.is_none() {
            return Err(fail("missing ComponentId in a non-singleton shortcut"));
        }
        return Ok(singleton);
    }
    if !id.eq_ignore_ascii_case(expected) {
        return Err(fail(
            "advertised shortcut ComponentId differs from the approved executable component",
        ));
    }
    Ok(None)
}

/// Arguments stored in a link. After the fixed header come an optional
/// item list and location block, then counted UTF-16 strings in fixed order.
fn arguments(link: &[u8]) -> Option<String> {
    const HEADER: usize = 76;
    const TARGET: u32 = 0x01;
    const LOCATION: u32 = 0x02;
    const ARGUMENTS: u32 = 0x20;
    const UNICODE: u32 = 0x80;
    let word = |at: usize| {
        Some(usize::from(u16::from_le_bytes(
            link.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    let flags = u32::from_le_bytes(link.get(20..24)?.try_into().ok()?);
    if flags & ARGUMENTS == 0 {
        return Some(String::new());
    }
    if flags & UNICODE == 0 {
        return None;
    }
    let mut at = HEADER;
    if flags & TARGET != 0 {
        at += 2 + word(at)?;
    }
    if flags & LOCATION != 0 {
        let size = u32::from_le_bytes(link.get(at..at + 4)?.try_into().ok()?);
        at = at.checked_add(size as usize)?;
    }
    // Description, relative path and working directory precede the arguments.
    for flag in [0x04, 0x08, 0x10] {
        if flags & flag != 0 {
            at += 2 + word(at)? * 2;
        }
    }
    let end = at + 2 + word(at)? * 2;
    let units: Vec<_> = link
        .get(at + 2..end)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .collect();
    String::from_utf16(&units).ok()
}

fn check_arguments(link: &[u8], expected: &str) -> Result<()> {
    let actual = arguments(link).ok_or_else(|| fail("truncated Start menu shortcut"))?;
    if actual != expected {
        return Err(fail("shortcut arguments differ from the approved plan"));
    }
    Ok(())
}

pub(in crate::guest) fn check(
    link: &Link,
    product: &str,
    expected: &str,
    singleton: bool,
) -> Result<()> {
    let exe = link.exe.as_path();
    let path = link
        .path
        .to_str()
        .ok_or_else(|| fail("invalid shortcut path"))?;
    let file = Path::new(path);
    portable::check_path(file)?;
    if !file.is_file() {
        return Err(fail("installed Start menu shortcut file is missing"));
    }
    // Keep the advertised target lookup and any required byte comparison
    // on the same file. The link cannot be replaced or written meanwhile.
    let _pin = std::fs::File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(file)?;
    portable::check_path(file)?;
    check_arguments(&portable::read_local(file, MAX_LINK)?, link.arguments)?;
    in_sta(|| {
        identity(path, product, expected, singleton.then_some(exe))?;
        let mut value = [0u16; 1024];
        let mut len = value.len() as u32;
        // SAFETY: both GUIDs are from the approved package model. They were
        // matched against the shortcut before this read-only component query.
        let state = unsafe {
            MsiGetComponentPathW(
                wide(product).as_ptr(),
                wide(expected).as_ptr(),
                value.as_mut_ptr(),
                &mut len,
            )
        };
        if state != INSTALLSTATE_LOCAL {
            return Err(fail(&format!(
                "shortcut component is not installed locally (state {state})"
            )));
        }
        if len as usize >= value.len()
            || !std::ffi::OsStr::new(&string(&value)?).eq_ignore_ascii_case(exe.as_os_str())
        {
            return Err(fail(
                "advertised shortcut key path differs from the installed executable",
            ));
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Com::{
        APTTYPE_MAINSTA, APTTYPE_STA, COINIT_MULTITHREADED, CoGetApartmentType,
    };

    const TEST_GUID: &str = "{FA06F1CC-752A-87F3-AA51-F78871010539}";
    // A standalone shell link with no executable path or arguments. Both
    // GUID fields use one test component, with no registered product.
    fn synthetic() -> Vec<u8> {
        let id = "9ROFyC\x60%dSOki$T)NeC6";
        let descriptor = format!("{id}Application>{id}");
        let mut data = vec![0u8; 76 + 788 + 4];
        data[..4].copy_from_slice(&76u32.to_le_bytes());
        data[4..20].copy_from_slice(&[1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70]);
        data[20..24].copy_from_slice(&0x1080u32.to_le_bytes()); // Unicode + HasDarwinID
        data[60] = 1;
        data[76..80].copy_from_slice(&788u32.to_le_bytes());
        data[80..84].copy_from_slice(&0xa0000006u32.to_le_bytes());
        data[84..84 + descriptor.len()].copy_from_slice(descriptor.as_bytes());
        for (i, c) in descriptor.bytes().enumerate() {
            data[344 + 2 * i] = c;
        }
        data
    }
    fn link(path: &Path) -> Link {
        Link {
            path: path.to_owned(),
            exe: "x".into(),
            arguments: "",
        }
    }

    #[test]
    fn arguments_must_be_flagged_and_match_exactly() {
        let mut data = synthetic();
        assert!(check_arguments(&data, "").is_ok());
        assert!(check_arguments(&data, "index open").is_err());
        let text: Vec<u16> = "index open".encode_utf16().collect();
        let count = (text.len() as u16).to_le_bytes();
        let field = count
            .into_iter()
            .chain(text.into_iter().flat_map(u16::to_le_bytes));
        data.splice(76..76, field); // strings follow the header
        data[20..24].copy_from_slice(&0x10a0u32.to_le_bytes());
        assert!(check_arguments(&data, "index open").is_ok());
        assert!(check_arguments(&data, "index").is_err());
        // Arguments nobody approved are refused as well.
        assert!(check_arguments(&data, "").is_err());
        assert!(check_arguments(&data[..22], "").is_err());
        assert!(check_arguments(&data[..90], "index open").is_err());
    }

    #[test]
    fn advertised_identity_is_read_in_an_sta_even_with_an_mta_caller() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("inert.lnk");
        std::fs::write(&file, synthetic())?;
        let path = file.to_str().unwrap();
        // Exercise the file sharing used in production. This synthetic link is
        // recognized, but the deliberately unregistered component is not local.
        assert!(
            check(&link(&file), TEST_GUID, TEST_GUID, false)
                .unwrap_err()
                .to_string()
                .contains("not installed locally")
        );
        // SAFETY: this thread only uses COM after successful initialization.
        let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
        assert!(hr >= 0);
        let _apartment = Apartment;
        in_sta(|| {
            let (mut kind, mut qualifier) = (0, 0);
            // SAFETY: two valid integer outputs on the current thread.
            assert_eq!(unsafe { CoGetApartmentType(&mut kind, &mut qualifier) }, 0);
            assert!(matches!(kind, APTTYPE_STA | APTTYPE_MAINSTA));
            identity(path, TEST_GUID, TEST_GUID, None)?;
            assert!(
                identity(path, "different", TEST_GUID, None)
                    .unwrap_err()
                    .to_string()
                    .contains("ProductCode")
            );
            assert!(
                identity(path, TEST_GUID, "different", None)
                    .unwrap_err()
                    .to_string()
                    .contains("ComponentId")
            );
            Ok(())
        })
    }

    #[test]
    fn only_a_successful_singleton_lookup_can_omit_its_component() {
        let exe = Path::new(r"C:\Program Files\local.bloatmark\bloatmark.exe");
        let probe = |status, owner: &str, feature: &str, component: &str, single: bool| {
            compact_target(
                status,
                (&wide(owner), &wide(feature), &wide(component)),
                TEST_GUID,
                TEST_GUID,
                single.then_some(exe),
            )
        };
        assert_eq!(
            probe(0, TEST_GUID, "Application", "", true).unwrap(),
            Some(exe)
        );
        for single in [true, false] {
            assert_eq!(
                probe(0, TEST_GUID, "Application", TEST_GUID, single).unwrap(),
                None
            );
            assert!(probe(1627, TEST_GUID, "Application", "", single).is_err());
            assert!(probe(0, "another product", "Application", "", single).is_err());
            assert!(probe(0, TEST_GUID, "other feature", "", single).is_err());
            assert!(probe(0, TEST_GUID, "", "", single).is_err());
            assert!(probe(0, TEST_GUID, "Application", "wrong", single).is_err());
        }
        assert!(probe(0, TEST_GUID, "Application", "", false).is_err());
    }

    #[test]
    fn a_missing_or_unadvertised_link_cannot_pass() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("missing.lnk");
        let path = file.to_str().unwrap();
        assert!(check(&link(&file), TEST_GUID, TEST_GUID, false).is_err());
        let mut corrupt = synthetic();
        corrupt[20..24].copy_from_slice(&0x80u32.to_le_bytes());
        corrupt.truncate(80);
        corrupt[76..].fill(0);
        std::fs::write(&file, corrupt)?;
        assert!(in_sta(|| identity(path, TEST_GUID, TEST_GUID, None)).is_err());
        Ok(())
    }
}
