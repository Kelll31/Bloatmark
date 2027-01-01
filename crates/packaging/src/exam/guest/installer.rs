//! Runs Windows Installer without windows and reads its answer.
use super::{
    super::{
        log::{decode, reasons},
        report::{Check, CheckId, Note, NoteCode},
    },
    LOGS,
};
use crate::{Error, Result, portable};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(15 * 60);
/// Another installation is running. Nothing has been changed yet, so trying
/// again is safe.
const BUSY: i32 = 1618;
const BUSY_PAUSE: Duration = Duration::from_secs(30);
const BUSY_ATTEMPTS: usize = 10;
const RESTART_CODES: [i32; 2] = [3010, 1641];
const MAX_LOG: u64 = 512 * 1024 * 1024;

pub(super) struct Order<'a> {
    pub check: CheckId,
    /// Name of the log, usually that of the check.
    pub log: String,
    /// `/i`, `/fomus` or `/x`.
    pub mode: &'a str,
    /// Package file or product code.
    pub target: &'a str,
    /// Already quoted for the command line.
    pub arguments: Vec<String>,
}

pub(super) struct Answer {
    pub check: Check,
    pub succeeded: bool,
    pub restart: bool,
    /// It did not end or never began, so nothing else can be installed or
    /// removed either.
    pub stuck: bool,
}

fn wait(child: &mut Child) -> Result<Option<i32>> {
    let start = Instant::now();
    while start.elapsed() < LIMIT {
        if let Some(status) = child.try_wait()? {
            return status
                .code()
                .map(Some)
                .ok_or_else(|| Error::Verification("the installer has no exit code".into()));
        }
        thread::sleep(Duration::from_millis(200));
    }
    Ok(None)
}

fn once(order: &Order, log: &Path) -> Result<Option<i32>> {
    let mut command = Command::new(r"C:\Windows\System32\msiexec.exe");
    command
        .current_dir(r"C:\Windows\System32")
        .args([order.mode, order.target, "/qn", "/norestart", "/L*v"])
        .arg(log);
    for argument in &order.arguments {
        command.raw_arg(argument);
    }
    wait(&mut command.spawn()?)
}

/// A missing log is no reason to lose the answer itself.
fn explained(log: &Path) -> Vec<String> {
    let bounded = fs::metadata(log).is_ok_and(|data| data.len() <= MAX_LOG);
    match fs::read(log) {
        Ok(bytes) if bounded => reasons(&decode(&bytes)),
        _ => vec![],
    }
}

pub(super) fn run(order: &Order) -> Result<Answer> {
    let log: PathBuf = Path::new(LOGS).join(&order.log);
    portable::check_path(&log)?;
    let start = Instant::now();
    let mut code = once(order, &log)?;
    for _ in 1..BUSY_ATTEMPTS {
        if code != Some(BUSY) {
            break;
        }
        thread::sleep(BUSY_PAUSE);
        code = once(order, &log)?;
    }
    let restart = code.is_some_and(|code| RESTART_CODES.contains(&code));
    let succeeded = code == Some(0) || restart;
    let note = match code {
        None => Some(Note::plain(NoteCode::InstallerTimeout)),
        Some(_) if restart => Some(Note::plain(NoteCode::RestartNeeded)),
        Some(0) => None,
        // Another installation was in the way, which is not about the package.
        Some(BUSY) => Some(Note::plain(NoteCode::InstallerBusy)),
        Some(_) => Some(Note::new(NoteCode::InstallerFailed, explained(&log))),
    };
    let check = Check {
        exit_code: code,
        seconds: Some(start.elapsed().as_secs()),
        ..Check::done(order.check, note.into_iter().collect())
    };
    Ok(Answer {
        check,
        succeeded,
        restart,
        stuck: matches!(code, None | Some(BUSY)),
    })
}
