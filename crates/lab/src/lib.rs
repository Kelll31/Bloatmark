//! Local-only lab. An execution is always bound to an enrolled disposable guest.
//! Neither a recipe nor an evidence document contains an executable command.
mod config;
mod coordinator;
mod live;
pub use live::{Progress, RunControl};
mod evidence;
mod sampling;
pub mod self_profile;
mod snapshots;
#[cfg(windows)]
mod win;

use std::io::{self, Read};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub use config::{Job, Schedule, Validation, plan, validate};
pub use coordinator::{LabBackend, Reply, RunSummary, Segment, run, run_monitored};
pub use evidence::{Inspection, changes, inspect, inspect_layers};
pub use sampling::{ProcessKey, ResourceSampler, Sample, Tick, Window, summarize};
pub use snapshots::{Change, Entry, Snapshot, SnapshotProvider, diff};

#[derive(Debug, Error)]
pub enum LabError {
    #[error("Invalid lab input: {0}")]
    Invalid(String),
    #[error("Lab unavailable: {0}")]
    Unavailable(String),
    #[error("Incomplete lab run: {0}")]
    Incomplete(String),
    #[error(
        "Guest failed in {phase} ({reason}, guest code {guest_code}, installer exit {installer_exit_code:?})"
    )]
    Guest {
        phase: String,
        reason: String,
        guest_code: u8,
        installer_exit_code: Option<i32>,
    },
    #[error("Lab I/O: {0}")]
    Io(#[from] io::Error),
    #[error("Invalid lab document: {0}")]
    Document(#[from] serde_json::Error),
}

impl LabError {
    pub fn code(&self) -> u8 {
        match self {
            Self::Invalid(_) | Self::Document(_) => 2,
            Self::Unavailable(_) => 3,
            Self::Incomplete(_) | Self::Guest { .. } => 4,
            Self::Io(_) => 1,
        }
    }
}

#[cfg(any(windows, test))]
impl LabError {
    fn reason(&self) -> &str {
        match self {
            Self::Guest { reason, .. } => reason,
            Self::Io(_) => "io_error",
            Self::Invalid(_) | Self::Document(_) => "invalid_document",
            Self::Unavailable(_) => "missing_prerequisite",
            Self::Incomplete(message) if message == "noisy_baseline" => "noisy_baseline",
            Self::Incomplete(message)
                if message.contains("deadline") || message.contains("timed out") =>
            {
                "timeout"
            }
            Self::Incomplete(message) if message.contains("cancelled") => "cancelled",
            Self::Incomplete(message)
                if message.contains("connection") || message.contains("communication") =>
            {
                "connection_lost"
            }
            Self::Incomplete(_) => "incomplete",
        }
    }
}

pub type Result<T> = std::result::Result<T, LabError>;

fn invalid(reason: impl Into<String>) -> LabError {
    LabError::Invalid(reason.into())
}
fn unavailable(reason: impl Into<String>) -> LabError {
    LabError::Unavailable(reason.into())
}
fn incomplete(reason: impl Into<String>) -> LabError {
    LabError::Incomplete(reason.into())
}
fn bytes(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("a regular file is required"));
    }
    let mut buffer = Vec::new();
    file.take(limit + 1).read_to_end(&mut buffer)?;
    if buffer.len() as u64 > limit {
        return Err(invalid("input exceeds the size limit"));
    }
    Ok(buffer)
}
fn hex(input: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(input.len() * 2);
    for b in input {
        write!(out, "{b:02x}").expect("writing to a String is infallible");
    }
    out
}
fn digest(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}
#[cfg(any(windows, test))]
fn timestamp() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .expect("UTC timestamp in the RFC 3339 range")
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Doctor {
    pub platform: String,
    pub hyper_v_provider: bool,
    pub guest_service_registered: bool,
    pub enrollment_present: bool,
    pub lab_ready: bool,
    pub available_bytes: Option<u64>,
    pub affected_commands: Vec<String>,
    pub blockers: Vec<String>,
    pub pending_leases: usize,
}

pub fn doctor() -> Doctor {
    let mut report = Doctor {
        platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        hyper_v_provider: false,
        guest_service_registered: false,
        enrollment_present: false,
        lab_ready: false,
        available_bytes: None,
        affected_commands: vec!["lab run".into(), "package verify".into()],
        blockers: Vec::new(),
        pending_leases: 0,
    };
    #[cfg(windows)]
    win::diagnose(&mut report);
    #[cfg(not(windows))]
    report
        .blockers
        .push("requires Windows x64 with Hyper-V".into());
    report
}

pub fn require_guest() -> Result<()> {
    #[cfg(windows)]
    return win::guest_guard(None).map(|_| ());
    #[cfg(not(windows))]
    Err(unavailable("a dedicated Windows Hyper-V guest is required"))
}
pub fn require_verification_guest() -> Result<()> {
    #[cfg(windows)]
    return win::verification_cedar_hashes().map(|_| ());
    #[cfg(not(windows))]
    Err(unavailable(
        "a dedicated MSI verification guest is required",
    ))
}

/// For checks of any package. Returns the Windows build of the guest.
pub fn require_package_guest() -> Result<String> {
    #[cfg(windows)]
    return win::package_guest();
    #[cfg(not(windows))]
    Err(unavailable("a dedicated Windows Hyper-V guest is required"))
}

/// The same guest after a restart. A package can have added a network adapter
/// of its own, so only the identity of the guest is checked.
pub fn recognize_package_guest() -> Result<String> {
    #[cfg(windows)]
    return win::known_package_guest();
    #[cfg(not(windows))]
    Err(unavailable("a dedicated Windows Hyper-V guest is required"))
}

#[cfg(windows)]
pub use win::cedar::{cedar_close, cedar_main, cedar_ready, cedar_save};
#[cfg(windows)]
pub use win::guest::guest_main;

#[cfg(not(windows))]
pub fn cedar_ready(_pid: u32, _version: &str) -> bool {
    false
}
#[cfg(not(windows))]
pub fn cedar_save(_pid: u32, _version: &str) -> Result<std::path::PathBuf> {
    Err(unavailable("Cedar requires a dedicated Windows guest"))
}
#[cfg(not(windows))]
pub fn cedar_close(_pid: u32, _version: &str) -> Result<()> {
    require_guest()
}

#[cfg(not(windows))]
pub fn cedar_main(_version: &str) -> i32 {
    3
}
#[cfg(not(windows))]
pub fn guest_main() -> u8 {
    eprintln!("bloatmark-guest requires an enrolled Windows x64 Hyper-V guest");
    3
}

#[cfg(test)]
fn test_target() -> std::path::PathBuf {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/lab-tests");
    std::fs::create_dir_all(&target).unwrap();
    target
}

/// Both Cedar digests from the independently provisioned verification VM.
pub fn verification_cedar_hashes() -> Result<(String, String)> {
    #[cfg(windows)]
    return win::verification_cedar_hashes();
    #[cfg(not(windows))]
    Err(unavailable(
        "a dedicated MSI verification guest is required",
    ))
}
#[cfg(test)]
mod test_data;
