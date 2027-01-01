//! The check itself. It refuses to run anywhere but in an enrolled guest.
//!
//! Every step is saved before and after it runs. A step that was cut off by
//! a restart is reported and never repeated, because repeating it would
//! check another situation than the one that failed.
mod installer;
mod product;
mod program;
mod session;
mod steps;
mod survey;

use super::{
    Job,
    job::Role,
    load,
    report::{Check, CheckId, Note, NoteCode, Report, Scenario},
};
use crate::{Error, Result, portable};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const LAB: &str = r"C:\ProgramData\BloatmarkLab";
const ROOT: &str = r"C:\ProgramData\BloatmarkLab\verification";
const LOGS: &str = r"C:\ProgramData\BloatmarkLab\verification\logs";
const REPORTS: &str = r"C:\ProgramData\BloatmarkLab\verification\reports";
const PROFILE: &str = r"C:\Users\BmOperator";
/// The identity of the guest arrives from the host some time after a start.
const IDENTITY_LIMIT: Duration = Duration::from_secs(5 * 60);
const IDENTITY_PAUSE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Look,
    Baseline,
    InstallPrevious,
    Upgrade,
    Install,
    Inspect,
    Launch,
    Repair,
    Uninstall,
    Leftovers,
}

impl Step {
    fn of(scenario: Scenario) -> &'static [Self] {
        match scenario {
            Scenario::Clean => &[
                Self::Look,
                Self::Baseline,
                Self::Install,
                Self::Inspect,
                Self::Launch,
                Self::Repair,
                Self::Uninstall,
                Self::Leftovers,
            ],
            Scenario::Upgrade => &[
                Self::Look,
                Self::Baseline,
                Self::InstallPrevious,
                Self::Upgrade,
                Self::Inspect,
                Self::Launch,
                Self::Uninstall,
                Self::Leftovers,
            ],
        }
    }

    /// The check that an interruption belongs to.
    fn check(self) -> Option<CheckId> {
        Some(match self {
            Self::Look | Self::Baseline => return None,
            Self::InstallPrevious => CheckId::InstallPrevious,
            Self::Upgrade => CheckId::Upgrade,
            Self::Install => CheckId::Install,
            Self::Inspect => CheckId::Files,
            Self::Launch => CheckId::Launch,
            Self::Repair => CheckId::Repair,
            Self::Uninstall => CheckId::Uninstall,
            Self::Leftovers => CheckId::Leftovers,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Look => "look",
            Self::Baseline => "baseline",
            step => step.check().map_or("", CheckId::code),
        }
    }
}

/// What follows a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    Next,
    Restart,
    /// Nothing is installed, so only the search for leftovers remains.
    Leftovers,
    Stop,
}

#[derive(Debug, Serialize, Deserialize)]
struct State {
    next: usize,
    started: bool,
    report: Report,
    /// Installed files and whether they are meant to stay.
    owned: Vec<(String, bool)>,
    /// Files of the previous version.
    previous: Vec<String>,
}

impl State {
    fn open(scenario: Scenario, job: Job) -> Result<Self> {
        let path = session::state_file("state.json");
        if path.try_exists()? {
            let state: Self = session::read(&path)?;
            if state.report.scenario != scenario || state.report.job != job {
                return Err(Error::Blocked("the guest belongs to another check".into()));
            }
            return Ok(state);
        }
        let mut report = Report::new(scenario, job);
        report.system.started = now()?;
        Ok(Self {
            next: 0,
            started: false,
            report,
            owned: vec![],
            previous: vec![],
        })
    }

    fn save(&self) -> Result<()> {
        session::save(&session::state_file("state.json"), self)
    }

    fn record(&mut self, check: Check) {
        if let Some(place) = self.report.checks.iter_mut().find(|c| c.id == check.id) {
            *place = check;
        }
    }
}

fn now() -> Result<String> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|e| Error::Verification(e.to_string()))
}

/// The guard only reads, so it can be asked again while Windows starts.
fn windows_build(guard: fn() -> bloatmark_lab::Result<String>) -> Result<String> {
    let start = Instant::now();
    loop {
        match guard() {
            Ok(build) => return Ok(build),
            Err(error) if start.elapsed() >= IDENTITY_LIMIT => {
                return Err(Error::Unavailable(error.to_string()));
            }
            Err(_) => thread::sleep(IDENTITY_PAUSE),
        }
    }
}

fn scenario() -> Result<Scenario> {
    let text = portable::read_local(&Path::new(LAB).join("kind.txt"), 64)?;
    std::str::from_utf8(&text)
        .ok()
        .and_then(Scenario::of_guest)
        .ok_or_else(|| Error::Invalid("unknown kind of guest".into()))
}

/// Runs the remaining steps. Returns `true` when the guest restarts.
fn advance(state: &mut State) -> Result<bool> {
    let steps = Step::of(state.report.scenario);
    while let Some(step) = steps.get(state.next).copied() {
        if state.started {
            let id = step
                .check()
                .ok_or_else(|| Error::Verification("the first look was interrupted".into()))?;
            state.record(Check::done(id, vec![Note::plain(NoteCode::Interrupted)]));
            return Err(Error::Unavailable(format!(
                "the virtual machine stopped during the step {}",
                step.name()
            )));
        }
        state.started = true;
        state.save()?;
        session::save(&Path::new(REPORTS).join("phase.json"), &step.name())?;
        let flow = steps::run(step, state)?;
        state.started = false;
        state.next = match flow {
            Flow::Next | Flow::Restart => state.next + 1,
            Flow::Leftovers => steps.len() - 1,
            Flow::Stop => steps.len(),
        };
        if flow == Flow::Restart {
            state.report.system.restarts += 1;
        }
        state.save()?;
        if flow == Flow::Restart {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Serialize)]
struct Summary<'a> {
    schema_version: u32,
    /// Whether the check ran to its end, not whether the package is good.
    status: &'a str,
    reason: Option<String>,
    kind: &'a str,
    phase: &'a str,
}

fn write_report(state: &mut State) -> Result<()> {
    state.report.system.finished = now()?;
    state.report.validate()?;
    let text = serde_json::to_vec_pretty(&state.report)?;
    portable::write_new(&Path::new(REPORTS).join("exam.json"), &text)
}

/// Tells the host that nothing more will come from this guest.
fn finish(scenario: Scenario, state: Option<State>, result: Result<()>) -> Result<()> {
    // After an early failure the report of the steps before it still counts.
    let saved = || session::read(&session::state_file("state.json")).ok();
    let mut state = state.or_else(saved);
    let result = match state.as_mut() {
        Some(state) => result.and(write_report(state)),
        None => result,
    };
    let steps = Step::of(scenario);
    let next = state.as_ref().map_or(0, |state| state.next);
    let phase = steps.get(next).map_or("finished", |step| step.name());
    let summary = Summary {
        schema_version: 1,
        status: if result.is_ok() { "finished" } else { "failed" },
        reason: result.as_ref().err().map(Error::to_string),
        kind: scenario.guest(),
        phase,
    };
    // The host stops the guest as soon as it sees this file.
    session::save(&Path::new(LOGS).join("session.json"), &summary)?;
    result
}

/// Opens or continues the check. Returns `true` when the guest restarts.
fn proceed(scenario: Scenario, build: Option<String>, opened: &mut Option<State>) -> Result<bool> {
    let job = load(Path::new(ROOT))?;
    if scenario == Scenario::Upgrade && job.input(Role::Previous).is_none() {
        return Err(Error::Invalid("this check has no previous version".into()));
    }
    let state = opened.insert(State::open(scenario, job)?);
    state.report.system.windows = match build {
        Some(build) => build,
        // The package can have added a network adapter since the first look.
        None => {
            let build = windows_build(bloatmark_lab::recognize_package_guest)?;
            session::desktop()?;
            build
        }
    };
    product::silent();
    let restart = advance(state)?;
    if restart {
        session::restart()?;
    }
    Ok(restart)
}

/// Runs the prepared check of this guest, or continues it after a restart.
pub fn run() -> Result<()> {
    // Nothing is written before the guest has proved what it is. A check
    // that goes on proved it before, and can report when it fails to again.
    let build = match session::state_file("state.json").try_exists()? {
        true => None,
        false => Some(windows_build(bloatmark_lab::require_package_guest)?),
    };
    let _lock = session::lock()?;
    if Path::new(LOGS).join("session.json").try_exists()? {
        return Ok(());
    }
    let scenario = scenario()?;
    let mut state = None;
    match proceed(scenario, build, &mut state) {
        Ok(true) => Ok(()),
        Ok(false) => finish(scenario, state, Ok(())),
        Err(error) => finish(scenario, state, Err(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_of_a_guest_has_a_step() {
        for scenario in Scenario::ALL {
            let steps = Step::of(*scenario);
            assert_eq!(steps[..2], [Step::Look, Step::Baseline]);
            assert_eq!(steps.last(), Some(&Step::Leftovers));
            let together = [
                CheckId::Registered,
                CheckId::Replaced,
                CheckId::OpenPrevious,
            ];
            for check in scenario.checks() {
                let own = steps.iter().any(|step| step.check() == Some(*check));
                assert!(own || together.contains(check), "{check:?}");
            }
            for step in steps {
                assert!(!step.name().is_empty());
            }
        }
    }

    #[test]
    fn nothing_runs_outside_an_enrolled_guest() {
        assert!(bloatmark_lab::require_package_guest().is_err());
    }
}
