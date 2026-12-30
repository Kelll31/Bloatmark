//! Positive identity checks precede any I/O with side effects. Verifier and
//! desktop checks are stricter than the prerequisite for private diagnostics.
use crate::{
    desktop, files,
    protocol::{Marker, Result, Role},
};
use serde::Deserialize;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{HANDLE, LocalFree},
    Security::{self as sec, Authorization::ConvertSidToStringSidW},
    System::{
        Registry::*,
        RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
        Threading::{GetCurrentProcess, OpenProcessToken},
        WindowsProgramming::{GetComputerNameW, GetUserNameW},
    },
    UI::Shell::GetUserProfileDirectoryW,
};

pub fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

pub fn last(context: &str) -> String {
    format!("{context} ({})", std::io::Error::last_os_error())
}

pub fn string(buf: &[u16]) -> Result<String> {
    let n = buf
        .iter()
        .position(|v| *v == 0)
        .ok_or("truncated Win32 result")?;
    String::from_utf16(&buf[..n]).map_err(|_| "invalid Win32 string".into())
}

pub fn console(pid: u32) -> Result<u32> {
    let mut session = 0;
    // SAFETY: process is identified by its system PID. Output is a DWORD.
    if unsafe { ProcessIdToSessionId(pid, &mut session) } == 0 {
        return Err(last("read process session"));
    }
    // SAFETY: read-only system query, no handles returned.
    let active = unsafe { WTSGetActiveConsoleSessionId() };
    if session == 0 || active == u32::MAX || active != session {
        return Err(format!(
            "active console {active}, process session {session}"
        ));
    }
    Ok(session)
}

// A SID needs DWORD alignment. Keep its storage stable while using the SID.
type Sid = [u32; (sec::SECURITY_MAX_SID_SIZE / 4) as usize];
fn local_sid(role: Role) -> Result<Sid> {
    let mut machine = [0u16; 64];
    let mut domain = [0u16; 256];
    let mut sid = Sid::default();
    let mut len = machine.len() as u32;
    let mut domain_len = domain.len() as u32;
    let mut sid_size = size_of::<Sid>() as u32;
    let mut kind = 0;
    // SAFETY: local, fixed account names. Each output buffer has a bound
    // in the units required by its Win32 API and a valid pointer.
    unsafe {
        if GetComputerNameW(machine.as_mut_ptr(), &mut len) == 0 {
            return Err(last("read computer name"));
        }
        let name = string(&machine)?;
        let account = wide(&format!(r"{}\{}", name, role.name()));
        if sec::LookupAccountNameW(
            null(),
            account.as_ptr(),
            sid.as_mut_ptr().cast(),
            &mut sid_size,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        ) == 0
        {
            return Err(last("resolve local lab user"));
        }
        if kind != sec::SidTypeUser || !name.eq_ignore_ascii_case(&string(&domain)?) {
            return Err("a local user SID is required".into());
        }
    }
    Ok(sid)
}

pub fn reader_sid() -> Result<(Vec<u32>, String)> {
    let mut sid = local_sid(Role::Reader)?;
    let mut text = null_mut();
    // SAFETY: the SID came from LookupAccountNameW. ConvertSidToStringSidW
    // returns a NUL-terminated local allocation on success.
    unsafe {
        let raw = sid.as_mut_ptr().cast();
        if sec::IsValidSid(raw) == 0 {
            return Err("invalid local reader SID".into());
        }
        let bytes = sec::GetLengthSid(raw) as usize;
        if !(12..=size_of::<Sid>()).contains(&bytes) || !bytes.is_multiple_of(4) {
            return Err("unexpected local SID length".into());
        }
        if ConvertSidToStringSidW(raw, &mut text) == 0 {
            return Err(last("encode local reader SID"));
        }
        let mut len = 0;
        while *text.add(len) != 0 {
            len += 1;
        }
        let result = String::from_utf16(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        Ok((
            sid[..bytes / 4].to_vec(),
            result.map_err(|_| "invalid local SID text")?,
        ))
    }
}

fn token() -> Result<OwnedHandle> {
    let mut raw = null_mut();
    // SAFETY: process pseudohandle is borrowed. Wrap the returned token once.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), sec::TOKEN_QUERY, &mut raw) == 0 {
            return Err(last("open session token"));
        }
        Ok(OwnedHandle::from_raw_handle(raw))
    }
}

fn role(token: HANDLE) -> Result<Role> {
    let mut name = [0u16; 256];
    let mut len = name.len() as u32;
    let mut elevation = sec::TOKEN_ELEVATION::default();
    let mut kind: sec::TOKEN_ELEVATION_TYPE = 0;
    let mut admin_sid = Sid::default();
    let mut sid_size = size_of::<Sid>() as u32;
    let mut admin = 0;
    let mut user = [0usize; 32];
    // SAFETY: the process token remains open. The query buffers are correctly
    // aligned for their token classes. User.Sid points into the live buffer.
    unsafe {
        if GetUserNameW(name.as_mut_ptr(), &mut len) == 0
            || sec::GetTokenInformation(
                token,
                sec::TokenElevation,
                std::ptr::from_mut(&mut elevation).cast(),
                size_of_val(&elevation) as u32,
                &mut len,
            ) == 0
            || sec::GetTokenInformation(
                token,
                sec::TokenElevationType,
                std::ptr::from_mut(&mut kind).cast(),
                size_of_val(&kind) as u32,
                &mut len,
            ) == 0
            || sec::GetTokenInformation(
                token,
                sec::TokenUser,
                user.as_mut_ptr().cast(),
                size_of_val(&user) as u32,
                &mut len,
            ) == 0
            || sec::CreateWellKnownSid(
                sec::WinBuiltinAdministratorsSid,
                null_mut(),
                admin_sid.as_mut_ptr().cast(),
                &mut sid_size,
            ) == 0
            || sec::CheckTokenMembership(null_mut(), admin_sid.as_mut_ptr().cast(), &mut admin) == 0
        {
            return Err(last("inspect interactive token"));
        }
        if kind != sec::TokenElevationTypeDefault && kind != sec::TokenElevationTypeFull {
            return Err("limited administrator tokens are not accepted".into());
        }
        let role = Role::from_token(
            &string(&name)?,
            admin != 0,
            elevation.TokenIsElevated != 0,
            kind == sec::TokenElevationTypeFull,
        )?;
        let mut expected = local_sid(role)?;
        let actual = &*user.as_ptr().cast::<sec::TOKEN_USER>();
        if sec::EqualSid(actual.User.Sid, expected.as_mut_ptr().cast()) == 0 {
            return Err("token SID differs from the enrolled local account".into());
        }
        Ok(role)
    }
}

#[derive(Clone, Copy)]
pub struct Identity {
    pub role: Role,
    pub session: u32,
}

impl Identity {
    pub fn current() -> Result<Self> {
        if !cfg!(target_arch = "x86_64") {
            return Err("requires Windows x64".into());
        }
        let token = token()?;
        let role = role(token.as_raw_handle())?;
        let session = console(std::process::id())?;
        let expected = format!(r"C:\Users\{}", role.name());
        let mut actual = [0u16; 1024];
        let mut size = actual.len() as u32;
        // SAFETY: the token and sized UTF-16 output live through the call.
        if unsafe {
            GetUserProfileDirectoryW(token.as_raw_handle(), actual.as_mut_ptr(), &mut size)
        } == 0
        {
            return Err(last("read interactive profile"));
        }
        if !string(&actual)?.eq_ignore_ascii_case(&expected) {
            return Err("unexpected local lab profile".into());
        }
        Ok(Self { role, session })
    }

    pub fn environment(&self) -> Result<()> {
        let expected = format!(r"C:\Users\{}", self.role.name());
        for (variable, path) in [
            ("USERPROFILE", expected.clone()),
            ("LOCALAPPDATA", format!(r"{expected}\AppData\Local")),
            ("APPDATA", format!(r"{expected}\AppData\Roaming")),
            ("ProgramData", r"C:\ProgramData".to_string()),
            ("SystemRoot", r"C:\Windows".to_string()),
        ] {
            if !std::env::var(variable).is_ok_and(|v| v.eq_ignore_ascii_case(&path)) {
                return Err(format!("{variable} does not match the fixed guest profile"));
            }
            files::directory(Path::new(&path)).map_err(|e| format!("{variable}: {e}"))?;
        }
        Ok(())
    }

    pub fn check(&self, marker: &Marker) -> Result<()> {
        let now = Self::current()?;
        if self.session != now.session || self.role != now.role {
            return Err("interactive identity changed".into());
        }
        self.environment()?;
        machine(marker)?;
        desktop::ready()?;
        // Shared production guard includes UBR, locale, WMI memory, build,
        // boot identity, KVP VM UUID, active console and the pinned display.
        bloatmark_lab::require_guest().map_err(|e| format!("production lab guard: {e}"))
    }
}

fn kvp(marker: &Marker) -> Result<()> {
    let path = wide(r"SOFTWARE\Microsoft\Virtual Machine\Guest\Parameters");
    let value = wide("VirtualMachineId");
    let mut id = [0u16; 64];
    let mut n = size_of_val(&id) as u32;
    // SAFETY: read one fixed, 64-bit registry value into a bounded buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            path.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            null_mut(),
            id.as_mut_ptr().cast(),
            &mut n,
        )
    };
    if status != 0 {
        return Err(format!("Hyper-V KVP unavailable (Win32 {status})"));
    }
    if n < 2
        || n as usize > size_of_val(&id)
        || n % 2 != 0
        || !marker.matches_vm(&string(&id[..(n / 2) as usize])?)
    {
        return Err("Hyper-V KVP VM identity differs from guest.toml".into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Machine {
    manufacturer: String,
    model: String,
    number_of_logical_processors: u32,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Memory {
    capacity: u64,
}
#[derive(Deserialize)]
struct Os {
    #[serde(rename = "BuildNumber")]
    build: String,
    #[serde(rename = "ProductType")]
    product: u32,
}
#[derive(Deserialize)]
struct Adapter {
    #[serde(rename = "Index")]
    _index: Option<u32>,
}

/// Enough evidence to write a private boot log and, once the dedicated
/// interactive desktop is also ready, set a supported temporary video mode.
pub fn machine(marker: &Marker) -> Result<()> {
    kvp(marker)?;
    let conn = wmi::WMIConnection::new().map_err(|e| format!("WMI initialization: {e}"))?;
    let systems: Vec<Machine> = conn
        .raw_query("SELECT Manufacturer,Model,NumberOfLogicalProcessors FROM Win32_ComputerSystem")
        .map_err(|e| format!("WMI computer: {e}"))?;
    if !matches!(systems.as_slice(), [m] if m.manufacturer == "Microsoft Corporation"
        && m.model == "Virtual Machine" && m.number_of_logical_processors == 4)
    {
        return Err("expected a Microsoft Hyper-V VM with four vCPUs".into());
    }
    let adapters: Vec<Adapter> = conn
        .raw_query("SELECT Index FROM Win32_NetworkAdapterConfiguration WHERE IPEnabled = TRUE")
        .map_err(|e| format!("WMI IP configuration: {e}"))?;
    let devices: Vec<Adapter> = conn
        .raw_query("SELECT Index FROM Win32_NetworkAdapter WHERE PhysicalAdapter = TRUE")
        .map_err(|e| format!("WMI network devices: {e}"))?;
    if !adapters.is_empty() || !devices.is_empty() {
        return Err("guest has a physical or IP-enabled network adapter".into());
    }
    let memory: Vec<Memory> = conn
        .raw_query("SELECT Capacity FROM Win32_PhysicalMemory")
        .map_err(|e| format!("WMI physical memory: {e}"))?;
    if memory.iter().map(|m| u128::from(m.capacity)).sum::<u128>() != 8 * 1024 * 1024 * 1024 {
        return Err("expected exactly 8 GiB guest RAM".into());
    }
    let os: Vec<Os> = conn
        .raw_query("SELECT BuildNumber,ProductType FROM Win32_OperatingSystem")
        .map_err(|e| format!("WMI guest OS: {e}"))?;
    if !matches!(os.as_slice(), [os] if os.product == 1 && os.build.parse::<u32>().is_ok_and(|v| v >= 22000))
    {
        return Err("expected Windows 11 client".into());
    }
    Ok(())
}
