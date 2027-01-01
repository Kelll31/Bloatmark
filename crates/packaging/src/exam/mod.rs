//! Check of any Windows Installer package in a disposable virtual machine:
//! install, start, repair, upgrade, uninstall and search for leftovers.
//!
//! `prepare` only copies packages on this computer. They are installed by
//! `bloatmark-exam-guest`, which refuses to run outside an enrolled guest.
mod changes;
mod expected;
mod fixed;
#[cfg(windows)]
mod guest;
mod job;
mod log;
mod noise;
mod placed;
mod report;

#[cfg(test)]
mod path_tests;
#[cfg(test)]
mod tests;

pub use changes::{Change, ChangeKind, Survey, diff};
#[cfg(windows)]
pub use guest::run as run_exam;
pub use job::{
    Input, JOB_FILE, Job, MAX_PARAMETERS, Request, Role, load, prepare, split, valid_name,
};
pub use report::{
    Check, CheckId, Disk, Exam, GuestResult, Note, NoteCode, PREVIOUS_LOG, Report, Scenario,
    Status, System, read_result,
};
