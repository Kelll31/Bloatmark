//! Windows can omit the component in the Darwin descriptor of a one-feature,
//! one-component MSI. This applies only to the preflighted Bloatmark fixture.
use super::{Result, fail, portable, string, wide};
use std::path::Path;
use uuid::Uuid;
use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLSTATE, INSTALLSTATE_LOCAL, MsiEnumFeaturesW, MsiQueryFeatureStateW,
};

// MSI represents each little-endian DWORD of a Windows GUID with five
// least-significant-first digits. Encode the approved product, so no
// alternative representation or overflow can alias a different GUID.
fn descriptor(product: &str) -> Result<[u8; 21]> {
    const DIGITS: &[u8; 85] =
        b"!$%&'()*+,-.0123456789=?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_\x60abcdefghijklmnopqrstuvwxyz{}~";
    let guid = Uuid::parse_str(product).map_err(|_| fail("invalid approved ProductCode"))?;
    let mut result = [b'<'; 21];
    for (word, digits) in guid
        .to_bytes_le()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(result.as_chunks_mut::<5>().0.iter_mut())
    {
        let mut value = u32::from_le_bytes(*word);
        for digit in digits {
            *digit = DIGITS[(value % 85) as usize];
            value /= 85;
        }
    }
    Ok(result)
}

// Reconstruct the one permitted MS-SHLLINK layout from the approved path
// and ProductCode. This checks both Darwin strings, the entire header, the
// working directory and terminal block. Extra targets, arguments, blocks or
// alternative encodings must never be treated as a compact advertised link.
fn canonical(product: &str, exe: &Path) -> Result<Vec<u8>> {
    let dir = exe
        .parent()
        .and_then(Path::to_str)
        .ok_or_else(|| fail("invalid approved shortcut directory"))?;
    let workdir: Vec<_> = format!("{dir}\\").encode_utf16().collect();
    let count = u16::try_from(workdir.len()).map_err(|_| fail("shortcut directory too long"))?;
    let mut link = vec![0u8; 76];
    link[..4].copy_from_slice(&76u32.to_le_bytes());
    link[4..20].copy_from_slice(&[1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70]);
    link[20..24].copy_from_slice(&0x1090u32.to_le_bytes()); // WorkingDir, Unicode, DarwinID
    link[60] = 1; // SW_SHOWNORMAL
    link.extend(count.to_le_bytes());
    link.extend(workdir.into_iter().flat_map(u16::to_le_bytes));

    let id = descriptor(product)?;
    let mut block = [0u8; 788];
    block[..4].copy_from_slice(&788u32.to_le_bytes());
    block[4..8].copy_from_slice(&0xa000_0006u32.to_le_bytes());
    block[8..8 + id.len()].copy_from_slice(&id);
    for (i, ch) in id.into_iter().enumerate() {
        block[268 + 2 * i] = ch;
    }
    link.extend(block);
    link.extend(0u32.to_le_bytes());
    Ok(link)
}

fn singleton(
    mut enumerate: impl FnMut(u32) -> Result<Option<(String, String)>>,
    state: impl FnOnce() -> INSTALLSTATE,
) -> Result<()> {
    let Some((name, parent)) = enumerate(0)? else {
        return Err(fail("compact shortcut has no installed feature"));
    };
    if name != "Application" || !parent.is_empty() || enumerate(1)?.is_some() {
        return Err(fail(
            "compact shortcut requires exactly one root Application feature",
        ));
    }
    let status = state();
    if status != INSTALLSTATE_LOCAL {
        return Err(fail(&format!(
            "compact shortcut feature is not local (state {status})"
        )));
    }
    Ok(())
}

fn check_block(link: &[u8], product: &str, exe: &Path) -> Result<()> {
    if link != canonical(product, exe)? {
        return Err(fail(
            "compact Darwin link differs from the approved product and directory",
        ));
    }
    Ok(())
}

pub(super) fn check(path: &str, product: &str, exe: &Path) -> Result<()> {
    check_block(&portable::read_local(Path::new(path), 4096)?, product, exe)?;
    let product = wide(product);
    singleton(
        |index| {
            let (mut name, mut parent) = ([0u16; 40], [0u16; 40]);
            // SAFETY: both output buffers have room for MAX_FEATURE_CHARS + 1.
            // Their input ProductCode is terminated and lives through enumeration.
            let status = unsafe {
                MsiEnumFeaturesW(
                    product.as_ptr(),
                    index,
                    name.as_mut_ptr(),
                    parent.as_mut_ptr(),
                )
            };
            match status {
                ERROR_SUCCESS => Ok(Some((string(&name)?, string(&parent)?))),
                ERROR_NO_MORE_ITEMS => Ok(None),
                other => Err(fail(&format!("MsiEnumFeaturesW failed (Win32 {other})"))),
            }
        },
        || {
            // SAFETY: both inputs are terminated. This call only reads the
            // published feature state and cannot install or repair anything.
            unsafe { MsiQueryFeatureStateW(product.as_ptr(), wide("Application").as_ptr()) }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
        INSTALLSTATE_ADVERTISED, INSTALLSTATE_SOURCE, INSTALLSTATE_UNKNOWN,
    };

    const BASE: &str = "{4BF1EE9B-429F-85BB-ABA6-94682F578BAA}";
    const NEXT: &str = "{424E37F8-59BD-8B2D-A201-2045CA106E94}";
    const EXE: &str = r"C:\Program Files\local.bloatmark\bloatmark.exe";

    #[test]
    fn canonical_link_matches_the_observed_windows_installer_sample() {
        let exe = Path::new(EXE);
        assert_eq!(&descriptor(BASE).unwrap(), b"ENgJ@KcI}RxI%]I6y)n_<");
        let bytes = canonical(BASE, exe).unwrap();
        assert_eq!(bytes.len(), 936);
        // Original Windows 11 output. No live VM, installer or .lnk file is needed.
        assert_eq!(
            portable::digest(&bytes),
            "fff41a2b60adb7228e986274fe1781f503854e7540d11916836c697ee8b5f66a"
        );
        check_block(&bytes, BASE, exe).unwrap();
        check_block(&canonical(NEXT, exe).unwrap(), NEXT, exe).unwrap();
        assert!(check_block(&bytes, NEXT, exe).is_err());
        assert!(check_block(&bytes, BASE, Path::new(r"C:\unrelated\bloatmark.exe")).is_err());
        assert!(descriptor("bogus").is_err());
    }

    #[test]
    fn no_extra_or_modified_link_fields_are_accepted() {
        let exe = Path::new(EXE);
        let mut bytes = canonical(BASE, exe).unwrap();
        // Header, flags, working directory, both descriptor encodings,
        // zero padding and the terminal DWORD all participate in the check.
        for i in 0..bytes.len() {
            bytes[i] ^= 1;
            assert!(check_block(&bytes, BASE, exe).is_err(), "offset {i}");
            bytes[i] ^= 1;
        }
        assert!(check_block(&bytes[..bytes.len() - 1], BASE, exe).is_err());
        bytes.extend_from_within(144..932);
        assert!(check_block(&bytes, BASE, exe).is_err());
    }

    #[test]
    fn exactly_one_local_root_application_must_be_registered() {
        let inspect = |features: &[(&str, &str)], state| {
            singleton(
                |i| {
                    Ok(features
                        .get(i as usize)
                        .map(|(name, parent)| (name.to_string(), parent.to_string())))
                },
                || state,
            )
        };
        let one = [("Application", "")];
        inspect(&one, INSTALLSTATE_LOCAL).unwrap();
        for status in [
            INSTALLSTATE_ADVERTISED,
            INSTALLSTATE_SOURCE,
            INSTALLSTATE_UNKNOWN,
        ] {
            assert!(inspect(&one, status).is_err());
        }
        assert!(inspect(&[], INSTALLSTATE_LOCAL).is_err());
        assert!(inspect(&[("Other", "")], INSTALLSTATE_LOCAL).is_err());
        assert!(inspect(&[("Application", "Parent")], INSTALLSTATE_LOCAL).is_err());
        assert!(inspect(&[("Application", ""), ("Extra", "")], INSTALLSTATE_LOCAL).is_err());
        for fail_at in [0, 1] {
            let result = singleton(
                |index| {
                    if index == fail_at {
                        Err(fail("read failed"))
                    } else {
                        Ok(Some(("Application".into(), String::new())))
                    }
                },
                || INSTALLSTATE_LOCAL,
            );
            assert!(result.is_err());
        }
    }
}
