//! Guest-only read-only Win32 probes. No service is started or modified.
mod advertised;
use super::{Result, fail, portable};
use std::mem::size_of_val;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, HANDLE,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_QUERY, TokenElevation, TokenElevationType, TokenElevationTypeDefault,
};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLPROPERTY_HELPLINK, INSTALLPROPERTY_INSTALLEDPRODUCTNAME, INSTALLPROPERTY_PRODUCTICON,
    INSTALLPROPERTY_PUBLISHER, INSTALLPROPERTY_URLINFOABOUT, INSTALLPROPERTY_VERSIONSTRING,
    INSTALLSTATE_DEFAULT, INSTALLSTATE_UNKNOWN, MsiEnumRelatedProductsW, MsiGetProductInfoW,
    MsiQueryProductStateW,
};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemServices::SERVICE_USERSERVICE_INSTANCE;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn string(data: &[u16]) -> Result<String> {
    let end = data
        .iter()
        .position(|v| *v == 0)
        .ok_or_else(|| fail("unterminated Win32 output"))?;
    String::from_utf16(&data[..end]).map_err(|_| fail("invalid UTF-16 output"))
}

pub(super) fn registered(code: &str, installed: bool) -> bool {
    // SAFETY: NUL-terminated product code is valid throughout the query.
    let state = unsafe { MsiQueryProductStateW(wide(code).as_ptr()) };
    state
        == if installed {
            INSTALLSTATE_DEFAULT
        } else {
            INSTALLSTATE_UNKNOWN
        }
}

pub(super) fn has_related(upgrade_code: &str) -> Result<bool> {
    let mut buffer = [0u16; 40];
    // SAFETY: this reads the first product in the family. The temporary
    // upgrade GUID lives through the call and the GUID buffer includes a NUL.
    match unsafe { MsiEnumRelatedProductsW(wide(upgrade_code).as_ptr(), 0, 0, buffer.as_mut_ptr()) }
    {
        ERROR_NO_MORE_ITEMS => Ok(false),
        0 => Ok(true),
        code => Err(fail(&format!("cannot enumerate related products ({code})"))),
    }
}

fn product_info(product: &str, property: &'static str) -> Result<String> {
    let key = match property {
        "version" => INSTALLPROPERTY_VERSIONSTRING,
        "icon" => INSTALLPROPERTY_PRODUCTICON,
        "name" => INSTALLPROPERTY_INSTALLEDPRODUCTNAME,
        "publisher" => INSTALLPROPERTY_PUBLISHER,
        "website" => INSTALLPROPERTY_URLINFOABOUT,
        "support" => INSTALLPROPERTY_HELPLINK,
        _ => return Err(fail("unexpected installer property")),
    };
    let mut value = [0u16; 1024];
    let mut len = value.len() as u32;
    // SAFETY: key is an SDK string, product is NUL terminated, len is a
    // count of WCHARs. The API only reads published product information.
    let code =
        unsafe { MsiGetProductInfoW(wide(product).as_ptr(), key, value.as_mut_ptr(), &mut len) };
    if code != 0 || len == 0 || len as usize >= value.len() {
        return Err(fail(&format!(
            "cannot inspect installed {property} ({code})"
        )));
    }
    string(&value)
}

pub(super) fn msi_version(product: &str) -> Result<String> {
    product_info(product, "version")
}

/// What Windows shows in its list of installed programs.
pub(super) fn product_details(code: &str, expected: &crate::Product) -> Result<()> {
    for (property, value) in [
        ("name", &expected.name),
        ("publisher", &expected.publisher),
        ("website", &expected.website),
        ("support", &expected.support),
    ] {
        if product_info(code, property)? != *value {
            return Err(fail(&format!(
                "registered product {property} differs from the approved plan"
            )));
        }
    }
    Ok(())
}

pub(super) fn product_icon(product: &str) -> Result<()> {
    let field = product_info(product, "icon")?;
    let icon = field.strip_suffix(",0").unwrap_or(&field).trim_matches('"');
    let cached = Path::new(icon);
    const CACHE: &str = r"C:\Windows\Installer\";
    // Never follow a network or redirected icon reference. Windows Installer
    // caches the primary product icon in the local installer directory.
    if !cached.is_absolute()
        || !icon
            .get(..CACHE.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(CACHE))
        || portable::read_local(cached, 2 * 1024 * 1024)?
            != include_bytes!("../../../../assets/brand/Bloatmark.ico")
    {
        return Err(fail(
            "registered product icon differs from the approved artwork",
        ));
    }
    Ok(())
}

pub(super) use advertised::check as shortcut;

pub(super) fn product_version() -> Result<Option<String>> {
    let mut buffer = [0u16; 64];
    let mut len = size_of_val(&buffer) as u32;
    // SAFETY: read-only lookup against a borrowed predefined key. Length is
    // measured in bytes. Access failure is never interpreted as absence.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(r"Software\Bloatmark\local.cedar").as_ptr(),
            wide("ProductVersion").as_ptr(),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut len,
        )
    };
    match status {
        ERROR_FILE_NOT_FOUND => Ok(None),
        0 => string(&buffer).map(Some),
        _ => Err(fail("cannot inspect the product registry value")),
    }
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns only a handle returned by RegOpenKeyExW.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

// A second interactive sign-in can start per-user service instances with
// a new LUID. Retain the persistent template and all other registrations.
// A suffix alone is never sufficient and unreadable keys are never ignored.
fn session_instance(name: &str) -> bool {
    let Some((template, id)) = name.rsplit_once('_') else {
        return false;
    };
    if template.is_empty() || id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let mut ty = 0u32;
    let mut len = size_of_val(&ty) as u32;
    // SAFETY: the two NUL-terminated strings outlive the fixed DWORD query.
    // The full HKLM key is used because the enumerator is open for names only.
    let code = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(&format!(r"SYSTEM\CurrentControlSet\Services\{name}")).as_ptr(),
            wide("Type").as_ptr(),
            RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY,
            null_mut(),
            (&mut ty as *mut u32).cast(),
            &mut len,
        )
    };
    code == 0 && len == 4 && ty & SERVICE_USERSERVICE_INSTANCE != 0
}

pub(super) fn service_fingerprint() -> Result<String> {
    let mut key = null_mut();
    // SAFETY: constant UTF-16 input outlives the read-only open. key points
    // to the output handle, immediately transferred into an owning wrapper.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide(r"SYSTEM\CurrentControlSet\Services").as_ptr(),
            0,
            KEY_ENUMERATE_SUB_KEYS | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if status != 0 {
        return Err(fail("cannot open the service inventory"));
    }
    let key = Key(key);
    let mut names = vec![];
    for index in 0..65_536 {
        let mut buffer = [0u16; 256];
        let mut size = buffer.len() as u32;
        // SAFETY: only the bounded name buffer is requested. Its length is
        // in WCHARs. No argument is kept past this synchronous enumeration.
        let status = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                buffer.as_mut_ptr(),
                &mut size,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            names.sort_unstable();
            return Ok(portable::digest(&serde_json::to_vec(&names)?));
        }
        if status != 0 {
            return Err(fail("incomplete service inventory"));
        }
        let name = string(&buffer)?;
        if !session_instance(&name) {
            names.push(name);
        }
    }
    Err(fail("service inventory limit"))
}

struct Token(HANDLE);
impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: the live process token is owned and closed exactly once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub(super) fn role(admin: bool) -> Result<()> {
    let mut token = null_mut();
    // SAFETY: GetCurrentProcess returns a borrowed pseudohandle. The real
    // token returned for TOKEN_QUERY is managed by the guard below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(fail("cannot inspect process token"));
    }
    let token = Token(token);
    let mut info = [0i32; 2];
    for (field, output) in [TokenElevation, TokenElevationType]
        .into_iter()
        .zip(&mut info)
    {
        let mut written = 0;
        // SAFETY: each output type is exactly one Win32 DWORD. Both output
        // buffers are local and the token has query-only access.
        let ok = unsafe {
            GetTokenInformation(token.0, field, (output as *mut i32).cast(), 4, &mut written)
        };
        if ok == 0 || written != 4 {
            return Err(fail("cannot establish the account privilege level"));
        }
    }
    if admin != (info[0] != 0) || (!admin && info[1] != TokenElevationTypeDefault) {
        return Err(fail(if admin {
            "run this stage in the dedicated administrator session"
        } else {
            "run this stage as a standard test user, not a filtered admin"
        }));
    }
    Ok(())
}
