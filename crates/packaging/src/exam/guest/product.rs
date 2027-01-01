//! Questions to Windows Installer about products that are installed.
use super::super::placed::Component;
use std::{collections::HashMap, ptr::null_mut};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLPROPERTY_INSTALLEDPRODUCTNAME, INSTALLPROPERTY_VERSIONSTRING, INSTALLSTATE_ABSENT,
    INSTALLSTATE_DEFAULT, INSTALLSTATE_LOCAL, INSTALLSTATE_SOURCE, MsiGetComponentPathW,
    MsiGetProductInfoW, MsiQueryFeatureStateW, MsiQueryProductStateW,
};
use windows_sys::core::PCWSTR;

const MAX_TEXT: usize = 32_768;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn text(buffer: &[u16], length: u32) -> String {
    let end = (length as usize).min(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

pub(super) fn registered(code: &str) -> bool {
    // SAFETY: the code ends with a zero and outlives the query.
    let state = unsafe { MsiQueryProductStateW(wide(code).as_ptr()) };
    state == INSTALLSTATE_DEFAULT
}

fn info(code: &str, property: PCWSTR) -> Option<String> {
    let mut buffer = vec![0u16; MAX_TEXT];
    let mut length = buffer.len() as u32;
    // SAFETY: the property is a constant of Windows, and the buffer has the
    // length that is passed with it.
    let status = unsafe {
        MsiGetProductInfoW(
            wide(code).as_ptr(),
            property,
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    (status == 0).then(|| text(&buffer, length))
}

pub(super) fn name(code: &str) -> Option<String> {
    info(code, INSTALLPROPERTY_INSTALLEDPRODUCTNAME)
}

pub(super) fn version(code: &str) -> Option<String> {
    info(code, INSTALLPROPERTY_VERSIONSTRING)
}

pub(super) fn feature(code: &str, feature: &str) -> bool {
    // SAFETY: both texts end with a zero and outlive the query.
    let state = unsafe { MsiQueryFeatureStateW(wide(code).as_ptr(), wide(feature).as_ptr()) };
    matches!(state, INSTALLSTATE_LOCAL | INSTALLSTATE_SOURCE)
}

fn component(product: &str, code: &str) -> Component {
    let mut buffer = vec![0u16; MAX_TEXT];
    let mut length = buffer.len() as u32;
    // SAFETY: both codes end with a zero, and the buffer has the length that
    // is passed with it.
    let state = unsafe {
        MsiGetComponentPathW(
            wide(product).as_ptr(),
            wide(code).as_ptr(),
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    // With a path, an absent component is installed and lost its key file.
    let lost = state == INSTALLSTATE_ABSENT && (1..MAX_TEXT as u32).contains(&length);
    let local = lost || state == INSTALLSTATE_LOCAL;
    Component {
        local: local || state == INSTALLSTATE_SOURCE,
        key_path: if local {
            text(&buffer, length)
        } else {
            String::new()
        },
    }
}

/// The state of these components, which are named by their codes.
pub(super) fn components<'a>(
    product: &str,
    codes: impl Iterator<Item = &'a String>,
) -> HashMap<String, Component> {
    let codes = codes.filter(|code| !code.is_empty());
    codes
        .map(|code| (code.clone(), component(product, code)))
        .collect()
}

/// Without this, Windows Installer could show its own window for a query.
pub(super) fn silent() {
    use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
        INSTALLUILEVEL_NONE, MsiSetInternalUI,
    };
    // SAFETY: no window is passed, so none has to outlive the call.
    unsafe { MsiSetInternalUI(INSTALLUILEVEL_NONE, null_mut()) };
}
