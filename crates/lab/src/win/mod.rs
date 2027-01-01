//! Windows-only boundaries. Errors in guest identity checks are fatal; this
//! library never provisions a VM, account, startup task or host service.
use crate::{
    Doctor, Result,
    config::{Purpose, is_sha, toml_file},
    digest,
    evidence::guid,
    unavailable,
};
use serde::Deserialize;
use std::path::Path;
use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
use windows_sys::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTSGetActiveConsoleSessionId,
};
use windows_sys::Win32::UI::{
    HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetThreadDpiAwarenessContext,
    },
    WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN},
};

pub mod cedar;
pub mod guest;
pub mod host;
mod hyperv;
mod registry;

pub(super) const GUEST_ROOT: &str = r"C:\ProgramData\BloatmarkLab";
const SERVICE_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Virtualization\GuestCommunicationServices\73BAFF9F-5FD1-4DC5-9CFB-4A68E9198B5C";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    schema_version: u32,
    owner_id: String,
    vm_id: String,
    #[serde(deserialize_with = "crate::config::scalar_enum")]
    purpose: Purpose,
    image_sha256: String,
    agent_sha256: String,
    cedar_v1_sha256: Option<String>,
    cedar_v2_sha256: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Guest {
    marker: Marker,
    os_build: String,
    boot_id: String,
}

#[derive(Deserialize)]
struct Machine {
    #[serde(rename = "Manufacturer")]
    manufacturer: String,
    #[serde(rename = "Model")]
    model: String,
    #[serde(rename = "NumberOfLogicalProcessors")]
    vcpus: u32,
}
#[derive(Deserialize)]
struct Os {
    #[serde(rename = "LastBootUpTime")]
    last_boot: String,
    #[serde(rename = "BuildNumber")]
    build: String,
}

#[derive(Deserialize)]
struct Adapter {
    #[serde(rename = "InterfaceIndex")]
    _index: Option<u32>,
}
#[derive(Deserialize)]
struct PhysicalMemory {
    #[serde(rename = "Capacity")]
    capacity: u64,
}

fn elevated() -> Result<bool> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let mut raw = std::ptr::null_mut();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut n = 0;
    // SAFETY: the process pseudohandle is borrowed. The token handle from
    // OpenProcessToken is closed on every return. Query a fixed-size buffer.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) == 0 {
            return Err(unavailable("cannot read test account token"));
        }
        let token = OwnedHandle::from_raw_handle(raw);
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            std::ptr::addr_of_mut!(elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut n,
        ) == 0
        {
            return Err(unavailable("cannot determine test account elevation"));
        }
    }
    Ok(elevation.TokenIsElevated != 0)
}

/// Measurements depend on the size of the desktop, other checks do not.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Desktop {
    Pinned,
    AnySize,
}

/// A guest starts without a network. Only a package under test can add an
/// adapter of its own later.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Network {
    Absent,
    Any,
}

pub(crate) fn guest_guard(purpose: Option<Purpose>) -> Result<Guest> {
    guard(purpose, Desktop::Pinned, Network::Absent)
}

fn guard(purpose: Option<Purpose>, desktop: Desktop, network: Network) -> Result<Guest> {
    let deny = || {
        unavailable(
            "requires an enrolled offline Windows 11 x64 Hyper-V guest with an interactive lab account",
        )
    };
    let path = Path::new(GUEST_ROOT).join("guest.toml");
    if !cfg!(target_arch = "x86_64") || !path.is_file() {
        return Err(deny());
    }
    cedar::guard_path(&path).map_err(|_| deny())?;
    let marker: Marker = toml_file(&path).map_err(|_| deny())?;
    if marker.schema_version != 1
        || !guid(&marker.owner_id)
        || !guid(&marker.vm_id)
        || !is_sha(&marker.image_sha256)
        || !is_sha(&marker.agent_sha256)
        || purpose.is_some_and(|p| p != marker.purpose)
    {
        return Err(deny());
    }
    let machine_id = registry::machine_string(
        r"SOFTWARE\Microsoft\Virtual Machine\Guest\Parameters",
        "VirtualMachineId",
    )?
    .ok_or_else(deny)?;
    if !marker
        .vm_id
        .eq_ignore_ascii_case(machine_id.trim_matches(['{', '}']))
    {
        return Err(deny());
    }
    if marker.purpose == Purpose::Measurement && elevated()? {
        return Err(unavailable("measurement requires a standard test account"));
    }
    let mut session = 0;
    let mut locale = [0u16; 85];
    // SAFETY: system queries only. Session/locale outputs are scoped stack
    // buffers. Service sessions, detached consoles and unknown values fail closed.
    let console = unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if old.is_null() {
            return Err(deny());
        }
        let valid = ProcessIdToSessionId(std::process::id(), &mut session) != 0
            && session != 0
            && WTSGetActiveConsoleSessionId() == session
            && (desktop == Desktop::AnySize
                || (GetSystemMetrics(SM_CXSCREEN) == 1920
                    && GetSystemMetrics(SM_CYSCREEN) == 1080
                    && GetDpiForSystem() == 96))
            && GetUserDefaultLocaleName(locale.as_mut_ptr(), locale.len() as i32) == 6;
        SetThreadDpiAwarenessContext(old);
        valid
    };
    if !console || locale[..6] != wide("en-US") {
        return Err(deny());
    }
    let conn = wmi::WMIConnection::new().map_err(|_| deny())?;
    let machines: Vec<Machine> = conn
        .raw_query("SELECT Manufacturer,Model,NumberOfLogicalProcessors FROM Win32_ComputerSystem")
        .map_err(|_| deny())?;
    if !matches!(machines.as_slice(),[m] if m.manufacturer=="Microsoft Corporation" && m.model=="Virtual Machine" && m.vcpus==4)
    {
        return Err(deny());
    }
    let adapters: Vec<Adapter> = conn
        .raw_query(
            "SELECT InterfaceIndex FROM Win32_NetworkAdapterConfiguration WHERE IPEnabled = TRUE",
        )
        .map_err(|_| deny())?;
    if network == Network::Absent && !adapters.is_empty() {
        return Err(unavailable("lab guest has an IP-enabled adapter"));
    }
    let memory: Vec<PhysicalMemory> = conn
        .raw_query("SELECT Capacity FROM Win32_PhysicalMemory")
        .map_err(|_| deny())?;
    if memory.iter().map(|m| u128::from(m.capacity)).sum::<u128>() != 8 * 1024 * 1024 * 1024 {
        return Err(unavailable("expected 8 GiB guest RAM"));
    }
    let rows: Vec<Os> = conn
        .raw_query("SELECT BuildNumber,LastBootUpTime FROM Win32_OperatingSystem")
        .map_err(|_| deny())?;
    let [os] = rows.as_slice() else {
        return Err(deny());
    };
    if os.build.parse::<u32>().unwrap_or_default() < 22000 || os.last_boot.is_empty() {
        return Err(deny());
    }
    let revision = registry::machine_dword(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "UBR")?
        .ok_or_else(deny)?;
    Ok(Guest {
        marker,
        os_build: format!("win11-{}-{revision}", os.build),
        boot_id: digest(os.last_boot.as_bytes()),
    })
}

pub(crate) fn diagnose(report: &mut Doctor) {
    report.enrollment_present =
        crate::config::lab_home().is_ok_and(|p| p.join("enrollment.toml").is_file());
    report.hyper_v_provider =
        wmi::WMIConnection::with_namespace_path(r"ROOT\virtualization\v2").is_ok();
    report.guest_service_registered = registry::machine_string(SERVICE_KEY, "ElementName")
        .is_ok_and(|s| s.as_deref() == Some("Bloatmark Lab"));
    if !report.enrollment_present {
        report
            .blockers
            .push("no BLOATMARK_LAB_HOME enrollment".into());
    }
    if !report.hyper_v_provider {
        report
            .blockers
            .push("Hyper-V WMI provider absent or access denied".into());
    }
    if !report.guest_service_registered {
        report
            .blockers
            .push("Bloatmark Lab Hyper-V socket service not registered".into());
    }
    host::diagnose(report);
}
mod files;

mod process;

/// The running program is the one that the host approved for this guest.
fn approved_program(marker: &Marker) -> Result<()> {
    if files::file_hash(&std::env::current_exe()?)? != marker.agent_sha256 {
        return Err(unavailable(
            "the verification executable does not match guest enrollment",
        ));
    }
    Ok(())
}

pub(crate) fn package_guest() -> Result<String> {
    checked_package_guest(Network::Absent)
}

pub(crate) fn known_package_guest() -> Result<String> {
    checked_package_guest(Network::Any)
}

fn checked_package_guest(network: Network) -> Result<String> {
    let guest = guard(Some(Purpose::Verification), Desktop::AnySize, network)?;
    approved_program(&guest.marker)?;
    if !elevated()? {
        return Err(unavailable("package checks need the lab administrator"));
    }
    Ok(guest.os_build)
}

pub(crate) fn verification_cedar_hashes() -> Result<(String, String)> {
    let marker = guest_guard(Some(Purpose::Verification))?.marker;
    approved_program(&marker)?;
    match (marker.cedar_v1_sha256, marker.cedar_v2_sha256) {
        (Some(a), Some(b)) if is_sha(&a) && is_sha(&b) && a != b => Ok((a, b)),
        _ => Err(unavailable(
            "verification guest requires two distinct pinned Cedar SHA-256 digests",
        )),
    }
}
mod channel;
