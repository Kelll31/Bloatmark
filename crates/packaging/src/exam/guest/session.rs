//! Restarts of the guest and the files that survive them.
use super::{LAB, ROOT};
use crate::{Error, Result, portable};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetShellWindow;

const TASK: &str = "Bloatmark Lab package check";
pub(super) const SESSION: &str = "bloatmark-lab-session.exe";

pub(super) fn state_file(name: &str) -> PathBuf {
    Path::new(ROOT).join("state").join(name)
}

/// Replaces the file in one step, so a restart never leaves half of it.
pub(super) fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    portable::check_path(path)?;
    let draft = path.with_extension("new");
    let mut file = BufWriter::new(File::create(&draft)?);
    serde_json::to_writer(&mut file, value)?;
    file.flush()?;
    file.get_ref().sync_all()?;
    drop(file);
    fs::rename(&draft, path)?;
    Ok(())
}

pub(super) fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    portable::check_path(path)?;
    Ok(serde_json::from_reader(BufReader::new(File::open(path)?))?)
}

/// Held for the whole run: two sessions would install at the same time.
pub(super) fn lock() -> Result<File> {
    let path = state_file("lock");
    portable::ensure_dir(&Path::new(ROOT).join("state"))?;
    File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
        .map_err(|_| Error::Blocked("another session is already running".into()))
}

fn system(program: &str, arguments: &[&str]) -> Result<()> {
    let path = Path::new(r"C:\Windows\System32").join(program);
    let output = Command::new(path).args(arguments).output()?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    Err(Error::Unavailable(format!("{program}: {}", text.trim())))
}

/// Programs are opened through the desktop, which appears after the sign-in
/// and is busy for a while.
pub(super) fn desktop() -> Result<()> {
    const LIMIT: Duration = Duration::from_secs(5 * 60);
    const PAUSE: Duration = Duration::from_secs(30);
    let start = Instant::now();
    // SAFETY: the question has no arguments, and the answer is only compared.
    while unsafe { GetShellWindow() }.is_null() {
        if start.elapsed() >= LIMIT {
            return Err(Error::Unavailable(
                "the desktop of the virtual machine did not appear".into(),
            ));
        }
        thread::sleep(Duration::from_secs(1));
    }
    thread::sleep(PAUSE);
    Ok(())
}

/// Continues after each restart, with the same rights as now.
pub(super) fn continue_after_restart() -> Result<()> {
    let program = Path::new(LAB).join(SESSION);
    let program = program.to_string_lossy();
    system(
        "schtasks.exe",
        &[
            "/Create", "/F", "/TN", TASK, "/SC", "ONLOGON", "/RL", "HIGHEST", "/TR", &program,
        ],
    )
}

/// The check starts programs as a person does, and nobody is there to confirm
/// administrator rights. This guest grants them without the question.
pub(super) fn confirm_rights() -> Result<()> {
    const POLICIES: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
    system(
        "reg.exe",
        &[
            "add",
            POLICIES,
            "/v",
            "ConsentPromptBehaviorAdmin",
            "/t",
            "REG_DWORD",
            "/d",
            "0",
            "/f",
        ],
    )
}

pub(super) fn restart() -> Result<()> {
    system("shutdown.exe", &["/r", "/f", "/t", "0"])?;
    thread::sleep(Duration::from_secs(10 * 60));
    Err(Error::Unavailable("the guest did not restart".into()))
}
