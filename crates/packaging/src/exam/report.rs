//! Result of a check. Every outcome is a code with the things it is about,
//! and the status follows from the codes, so neither can contradict the other.
use super::{Job, job::Role};
use crate::{Error, Result, portable};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

/// Longer lists say how many more there are.
pub(crate) const MAX_ITEMS: usize = 200;
const MAX_TEXT: usize = 2048;
pub(crate) const MAX_FILES: usize = 65_536;
const MAX_RESULT: u64 = 64 * 1024 * 1024;

macro_rules! codes {
    ($(#[$doc:meta])* $name:ident { $($(#[$note:meta])* $variant:ident = $code:literal,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$note])* #[serde(rename = $code)] $variant,)*
        }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];
            pub fn code(self) -> &'static str {
                match self { $(Self::$variant => $code,)* }
            }
        }
    };
}

codes! {
    /// One virtual machine does one of these.
    Scenario {
        Clean = "clean",
        Upgrade = "upgrade",
    }
}

codes! {
    CheckId {
        InstallPrevious = "install_previous",
        OpenPrevious = "open_previous",
        Install = "install",
        Upgrade = "upgrade",
        Registered = "registered",
        Replaced = "replaced",
        Files = "files",
        Launch = "launch",
        Repair = "repair",
        Uninstall = "uninstall",
        Leftovers = "leftovers",
    }
}

codes! {
    Status {
        Passed = "passed",
        Attention = "attention",
        Failed = "failed",
        NotApplicable = "not_applicable",
        NotRun = "not_run",
    }
}

codes! {
    NoteCode {
        // Windows Installer
        InstallerFailed = "installer_failed",
        InstallerTimeout = "installer_timeout",
        InstallerBusy = "installer_busy",
        RestartNeeded = "restart_needed",
        ProgramClosed = "program_closed",
        ProgramStayedOpen = "program_stayed_open",
        // List of installed programs
        RegisteredAs = "registered_as",
        HiddenFromList = "hidden_from_list",
        NotRegistered = "not_registered",
        StillRegistered = "still_registered",
        VersionDiffers = "version_differs",
        PreviousStays = "previous_stays",
        PreviousFilesStay = "previous_files_stay",
        PredictionDiffers = "prediction_differs",
        PreviousRemoved = "previous_removed",
        PreviousNotRemoved = "previous_not_removed",
        // Files
        FilesPresent = "files_present",
        FilesMissing = "files_missing",
        FilesChanged = "files_changed",
        FilesOptional = "files_optional",
        FilesUnexplained = "files_unexplained",
        FilesUnresolved = "files_unresolved",
        NoFiles = "no_files",
        // Programs
        NothingToStart = "nothing_to_start",
        ProgramUnknown = "program_unknown",
        ShortcutMissing = "shortcut_missing",
        ShortcutUnresolved = "shortcut_unresolved",
        ShortcutForeign = "shortcut_foreign",
        ProgramsNotTried = "programs_not_tried",
        WindowShown = "window_shown",
        DialogShown = "dialog_shown",
        NoWindow = "no_window",
        WindowGone = "window_gone",
        AlreadyRunning = "already_running",
        ExitedEarly = "exited_early",
        Crashed = "crashed",
        NotStarted = "not_started",
        RanElevated = "ran_elevated",
        HadToStop = "had_to_stop",
        // Repair
        NothingToRepair = "nothing_to_repair",
        FileRestored = "file_restored",
        FileNotRestored = "file_not_restored",
        // Leftovers
        NothingLeft = "nothing_left",
        OwnFilesLeft = "own_files_left",
        OwnRegistryLeft = "own_registry_left",
        PermanentLeft = "permanent_left",
        FilesLeft = "files_left",
        RegistryLeft = "registry_left",
        ServicesLeft = "services_left",
        TasksLeft = "tasks_left",
        ShortcutsLeft = "shortcuts_left",
        EnvironmentChanged = "environment_changed",
        SystemChanged = "system_changed",
        SystemRemoved = "system_removed",
        UserDataLeft = "user_data_left",
        WindowsOwn = "windows_own",
        RegistryUnclear = "registry_unclear",
        Unreadable = "unreadable",
        // The check itself
        Interrupted = "interrupted",
    }
}

impl NoteCode {
    /// What this alone makes of a check.
    pub fn status(self) -> Status {
        use NoteCode as N;
        match self {
            N::InstallerFailed
            | N::InstallerTimeout
            | N::NotRegistered
            | N::StillRegistered
            | N::VersionDiffers
            | N::PreviousStays
            | N::FilesMissing
            | N::Crashed
            | N::FileNotRestored
            | N::OwnFilesLeft
            | N::OwnRegistryLeft => Status::Failed,
            // Neither says anything about the package.
            N::InstallerBusy | N::Interrupted => Status::NotRun,
            N::RestartNeeded
            | N::ProgramStayedOpen
            | N::PreviousFilesStay
            | N::PredictionDiffers
            | N::PreviousNotRemoved
            | N::FilesChanged
            | N::FilesUnexplained
            | N::FilesUnresolved
            | N::ProgramUnknown
            | N::ShortcutMissing
            | N::ShortcutUnresolved
            | N::ShortcutForeign
            | N::ProgramsNotTried
            | N::DialogShown
            | N::NoWindow
            | N::WindowGone
            | N::AlreadyRunning
            | N::ExitedEarly
            | N::NotStarted
            | N::HadToStop
            | N::FilesLeft
            | N::RegistryLeft
            | N::ServicesLeft
            | N::TasksLeft
            | N::ShortcutsLeft
            | N::EnvironmentChanged
            | N::SystemChanged
            | N::SystemRemoved
            | N::RegistryUnclear => Status::Attention,
            N::NoFiles | N::NothingToStart | N::NothingToRepair => Status::NotApplicable,
            N::ProgramClosed
            | N::RegisteredAs
            | N::HiddenFromList
            | N::FilesPresent
            | N::FilesOptional
            | N::PreviousRemoved
            | N::WindowShown
            | N::RanElevated
            | N::FileRestored
            | N::NothingLeft
            | N::PermanentLeft
            | N::UserDataLeft
            | N::WindowsOwn
            | N::Unreadable => Status::Passed,
        }
    }
}

impl Status {
    /// Problems win, then what could not be done.
    fn of(notes: &[Note]) -> Self {
        let statuses: BTreeSet<_> = notes.iter().map(|note| note.code.status()).collect();
        let order = [
            Self::Failed,
            Self::NotRun,
            Self::Attention,
            Self::NotApplicable,
        ];
        let found = order.into_iter().find(|status| statuses.contains(status));
        found.unwrap_or(Self::Passed)
    }
}

impl Scenario {
    pub fn guest(self) -> &'static str {
        match self {
            Self::Clean => "exam-clean",
            Self::Upgrade => "exam-upgrade",
        }
    }

    pub fn of_guest(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|s| s.guest() == name)
    }

    /// Guests that a job needs.
    pub fn needed(job: &Job) -> Vec<Self> {
        match job.input(Role::Previous) {
            Some(_) => vec![Self::Clean, Self::Upgrade],
            None => vec![Self::Clean],
        }
    }

    pub fn checks(self) -> &'static [CheckId] {
        use CheckId as C;
        match self {
            Self::Clean => &[
                C::Install,
                C::Registered,
                C::Files,
                C::Launch,
                C::Repair,
                C::Uninstall,
                C::Leftovers,
            ],
            Self::Upgrade => &[
                C::InstallPrevious,
                C::OpenPrevious,
                C::Upgrade,
                C::Registered,
                C::Replaced,
                C::Files,
                C::Launch,
                C::Uninstall,
                C::Leftovers,
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub code: NoteCode,
    /// Paths, names or codes, at most `MAX_ITEMS` of them.
    pub items: Vec<String>,
    /// How many there are together.
    pub total: u64,
}

impl Note {
    pub fn new<T: Into<String>>(code: NoteCode, items: impl IntoIterator<Item = T>) -> Self {
        let mut total = 0;
        let mut kept = vec![];
        for item in items {
            total += 1;
            if kept.len() < MAX_ITEMS {
                kept.push(shortened(item.into()));
            }
        }
        Self {
            code,
            items: kept,
            total,
        }
    }

    pub fn plain(code: NoteCode) -> Self {
        Self::new(code, [""; 0])
    }

    /// A number without a list.
    pub fn count(code: NoteCode, total: usize) -> Self {
        Self {
            total: total as u64,
            ..Self::plain(code)
        }
    }

    fn valid(&self) -> bool {
        self.items.len() <= MAX_ITEMS
            && self.total >= self.items.len() as u64
            && self.items.iter().all(|item| item.len() <= MAX_TEXT)
    }
}

fn shortened(text: String) -> String {
    const END: &str = "…";
    if text.len() <= MAX_TEXT {
        return text;
    }
    let cut = (0..=MAX_TEXT - END.len())
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0);
    format!("{}{END}", &text[..cut])
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub id: CheckId,
    pub status: Status,
    /// Of Windows Installer, where it ran.
    pub exit_code: Option<i32>,
    pub seconds: Option<u64>,
    pub notes: Vec<Note>,
}

impl Check {
    pub fn not_run(id: CheckId) -> Self {
        Self {
            id,
            status: Status::NotRun,
            exit_code: None,
            seconds: None,
            notes: vec![],
        }
    }

    pub fn done(id: CheckId, notes: Vec<Note>) -> Self {
        Self {
            status: Status::of(&notes),
            notes,
            ..Self::not_run(id)
        }
    }

    pub fn with(self, note: Note) -> Self {
        let mut notes = self.notes;
        notes.push(note);
        Self {
            status: Status::of(&notes),
            notes,
            ..self
        }
    }

    pub fn has(&self, code: NoteCode) -> bool {
        self.notes.iter().any(|note| note.code == code)
    }

    fn valid(&self) -> bool {
        let untouched = *self == Self::not_run(self.id);
        let expected = untouched || self.status == Status::of(&self.notes);
        expected && self.notes.len() <= NoteCode::ALL.len() && self.notes.iter().all(Note::valid)
    }
}

/// Where the check ran.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct System {
    pub windows: String,
    /// Times that the guest was restarted during the check.
    pub restarts: u32,
    pub started: String,
    pub finished: String,
}

/// What one guest wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema_version: u32,
    pub scenario: Scenario,
    pub job: Job,
    pub system: System,
    pub checks: Vec<Check>,
    /// Files that the guest saw disappear. The host looks for them again on
    /// the disk of the stopped guest.
    pub gone: Vec<String>,
}

impl Report {
    pub fn new(scenario: Scenario, job: Job) -> Self {
        Self {
            schema_version: 1,
            scenario,
            job,
            system: System::default(),
            checks: scenario
                .checks()
                .iter()
                .map(|id| Check::not_run(*id))
                .collect(),
            gone: vec![],
        }
    }

    pub fn status(&self) -> Status {
        overall(self.checks.iter().map(|check| check.status))
    }

    pub fn check(&self, id: CheckId) -> Option<&Check> {
        self.checks.iter().find(|check| check.id == id)
    }

    pub fn validate(&self) -> Result<()> {
        self.job.validate()?;
        let ids = self.checks.iter().map(|check| check.id);
        if self.schema_version != 1
            || !ids.eq(self.scenario.checks().iter().copied())
            || !self.checks.iter().all(Check::valid)
            || self.gone.len() > MAX_FILES
            || (self.scenario == Scenario::Upgrade && self.job.previous.is_none())
        {
            return Err(Error::Invalid("the report contradicts itself".into()));
        }
        Ok(())
    }
}

fn overall(statuses: impl Iterator<Item = Status>) -> Status {
    let found: BTreeSet<_> = statuses.collect();
    [Status::Failed, Status::NotRun, Status::Attention]
        .into_iter()
        .find(|status| found.contains(status))
        .unwrap_or(Status::Passed)
}

/// Second look at the disk of the stopped guest, read only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Disk {
    pub looked_for: u64,
    pub still_there: Vec<String>,
    /// Removed files that could not be looked for.
    pub not_checked: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestResult {
    pub scenario: Scenario,
    /// Missing when the guest stopped before it could write one.
    pub report: Option<Report>,
    pub disk: Option<Disk>,
    /// Why the guest did not finish its work. Never about the package.
    pub problem: Option<String>,
}

/// Written when the package left the previous version installed.
pub const PREVIOUS_LOG: &str = "uninstall-previous.log";

impl CheckId {
    /// Where Windows Installer writes its log for this step.
    pub fn log(self) -> String {
        format!("{}.log", self.code().replace('_', "-"))
    }
}

impl GuestResult {
    pub fn status(&self) -> Status {
        let found = self.report.iter().map(Report::status);
        let stays = self.disk.iter().filter(|disk| !disk.still_there.is_empty());
        let complete = self.report.is_some() && self.disk.is_some() && self.problem.is_none();
        let missing = (!complete).then_some(Status::NotRun);
        let skipped = self.disk.iter().filter(|disk| disk.not_checked > 0);
        let disk = stays.map(|_| Status::Failed);
        let disk = disk.chain(skipped.map(|_| Status::Attention));
        overall(found.chain(disk).chain(missing))
    }
}

/// Everything about one check, as the host saves it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exam {
    pub schema_version: u32,
    pub run_id: String,
    pub job: Job,
    pub guests: Vec<GuestResult>,
}

impl Exam {
    pub fn status(&self) -> Status {
        overall(self.guests.iter().map(GuestResult::status))
    }

    pub fn validate(&self) -> Result<()> {
        self.job.validate()?;
        let scenarios = self.guests.iter().map(|guest| guest.scenario);
        let agree = |guest: &GuestResult| match &guest.report {
            None => Ok(true),
            Some(report) => report
                .validate()
                .map(|()| report.scenario == guest.scenario && report.job == self.job),
        };
        let mut known = self.schema_version == 1
            && uuid::Uuid::parse_str(&self.run_id).is_ok()
            && scenarios.eq(Scenario::needed(&self.job));
        for guest in &self.guests {
            known &= agree(guest)?;
        }
        match known {
            true => Ok(()),
            false => Err(Error::Invalid("the result contradicts itself".into())),
        }
    }
}

/// Opens a result that the host saved.
pub fn read_result(path: &Path) -> Result<Exam> {
    let text = portable::read_local(path, MAX_RESULT)?;
    let exam: Exam = serde_json::from_slice(&text)?;
    exam.validate()?;
    Ok(exam)
}
