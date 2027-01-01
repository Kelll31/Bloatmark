//! What happens in each step, and what it means for the package.
use super::{
    super::{
        changes::{Change, Drift, Survey, diff, leftovers},
        expected::{Expected, Folders, Own},
        job::{Input, Role},
        placed::{Learned, Placed, Starts, file_notes, place, shortcut, starts},
        report::{Check, CheckId, MAX_FILES, Note, NoteCode, PREVIOUS_LOG, Scenario},
    },
    Flow, PROFILE, REPORTS, ROOT, State, Step, installer,
    installer::{Answer, Order},
    product,
    program::{self, Running},
    session::{self, state_file},
    survey,
};
use crate::{
    Error, Result,
    names::fold,
    view::{self, Contents, Outcome},
};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

/// Windows finishes its own work after a start and after an installation.
const SETTLE: Duration = Duration::from_secs(120);
/// A file can be in use, and then the next one is taken.
const MAX_REPAIR_ATTEMPTS: usize = 50;
/// The full list is for later analysis, and the report has the summary.
const MAX_CHANGES: usize = 100_000;

pub(super) fn run(step: Step, state: &mut State) -> Result<Flow> {
    match step {
        Step::Look => look(),
        Step::Baseline => baseline(),
        Step::InstallPrevious => install_previous(state),
        Step::Upgrade => upgrade(state),
        Step::Install => install(state),
        Step::Inspect => inspect(state),
        Step::Launch => launch(state),
        Step::Repair => repair(state),
        Step::Uninstall => uninstall(state),
        Step::Leftovers => remaining(state),
    }
}

/// A package of this check with its installed state.
struct Subject {
    input: Input,
    file: PathBuf,
    contents: Contents,
    expected: Expected,
}

impl Subject {
    fn open(state: &State, role: Role) -> Result<Self> {
        let input = state.report.job.input(role);
        let input = input
            .ok_or_else(|| Error::Invalid("the check has no such package".into()))?
            .clone();
        let file = state.report.job.package(role);
        let file = Path::new(ROOT).join(file.unwrap_or_default());
        let contents = view::open(&file)?;
        Ok(Self {
            expected: Expected::new(&contents, &state.report.job.parameters),
            input,
            file,
            contents,
        })
    }

    fn folders(&self) -> Folders {
        let machine = self.contents.package.property_text("ALLUSERS") == "1";
        Folders::new(PROFILE, machine)
    }

    fn placed(&self) -> Vec<Placed> {
        let codes = self.expected.files.iter().map(|file| &file.component);
        let components = product::components(&self.input.product_code, codes);
        place(&self.expected, &components, &self.folders(), |path| {
            size(path).is_some()
        })
    }

    /// Names of programs of the package, folded.
    fn programs(placed: &[Placed]) -> HashSet<String> {
        let paths = placed.iter().filter_map(|one| one.path.as_deref());
        let paths = paths.map(fold).filter(|path| path.ends_with(".exe"));
        paths.collect()
    }

    fn starts(&self, state: &State, placed: &[Placed]) -> Starts {
        let expected = &self.expected;
        let links = expected.links.iter().chain(&expected.foreign);
        let codes = links.map(|link| &link.component);
        let codes = codes.chain(expected.files.iter().map(|file| &file.component));
        let components = product::components(&self.input.product_code, codes);
        let learned = Learned::new(expected, &components);
        let installed = |code: &str| components.get(code).map(|one| one.local);
        // The installer decides whether all users get a shortcut.
        let places = [true, false].map(|machine| Folders::new(PROFILE, machine));
        let exists = |path: &str| Path::new(path).is_file();
        let find = |path: &str| shortcut(path, &learned, &places, exists);
        let chosen = state.report.job.program.as_deref();
        starts(expected, chosen, placed, installed, find)
    }
}

fn size(path: &str) -> Option<u64> {
    let data = fs::metadata(path).ok()?;
    data.is_file().then_some(data.len())
}

fn then(answer: &Answer) -> Flow {
    match answer.restart {
        true => Flow::Restart,
        false => Flow::Next,
    }
}

fn look() -> Result<Flow> {
    // Before the first look, so that neither is taken for a change.
    session::confirm_rights()?;
    session::continue_after_restart()?;
    thread::sleep(SETTLE);
    session::save(&state_file("before.json"), &survey::take()?)?;
    // Shows what Windows changes on its own, and that the check continues.
    Ok(Flow::Restart)
}

fn baseline() -> Result<Flow> {
    thread::sleep(SETTLE);
    session::save(&state_file("baseline.json"), &survey::take()?)?;
    Ok(Flow::Next)
}

fn order(state: &State, check: CheckId, subject: &Subject) -> Result<Answer> {
    installer::run(&Order {
        check,
        log: check.log(),
        mode: "/i",
        target: &subject.file.to_string_lossy(),
        arguments: state.report.job.arguments()?,
    })
}

fn install(state: &mut State) -> Result<Flow> {
    let subject = Subject::open(state, Role::Current)?;
    let answer = order(state, CheckId::Install, &subject)?;
    let flow = match (answer.succeeded, answer.stuck) {
        (true, _) => then(&answer),
        (false, true) => Flow::Stop,
        (false, false) => Flow::Leftovers,
    };
    state.record(answer.check);
    Ok(flow)
}

fn install_previous(state: &mut State) -> Result<Flow> {
    let subject = Subject::open(state, Role::Previous)?;
    let answer = order(state, CheckId::InstallPrevious, &subject)?;
    let mut flow = then(&answer);
    let mut check = answer.check.clone();
    if !answer.succeeded {
        flow = Flow::Stop;
    } else if !product::registered(&subject.input.product_code) {
        check = check.with(Note::plain(NoteCode::NotRegistered));
        flow = Flow::Stop;
    }
    state.record(check);
    let placed = subject.placed();
    let present = placed.iter().filter(|one| !one.file.permanent);
    let present = present.filter_map(|one| one.path.clone());
    state.previous = present.filter(|path| size(path).is_some()).collect();
    own(state, &placed);
    Ok(flow)
}

fn own(state: &mut State, placed: &[Placed]) {
    for one in placed {
        if let Some(path) = one.path.as_ref().filter(|path| size(path).is_some()) {
            let entry = (path.clone(), one.file.permanent);
            if !state.owned.contains(&entry) {
                state.owned.push(entry);
            }
        }
    }
}

/// Starts the previous version and leaves it open.
fn open_previous(state: &mut State) -> Result<Vec<Running>> {
    let subject = Subject::open(state, Role::Previous)?;
    let placed = subject.placed();
    let Starts { points, mut notes } = subject.starts(state, &placed);
    let mut open = vec![];
    // One open program is enough to be in the way of the upgrade.
    if let Some(point) = points.first() {
        let (running, found) = program::start(point, &Subject::programs(&placed))?;
        notes.extend(found);
        open.push(running);
    }
    state.record(Check::done(CheckId::OpenPrevious, notes));
    Ok(open)
}

fn upgrade(state: &mut State) -> Result<Flow> {
    let open = open_previous(state)?;
    let open: Vec<_> = open.into_iter().filter(Running::still_open).collect();
    let subject = Subject::open(state, Role::Current)?;
    let previous = state.report.job.input(Role::Previous);
    let same = previous.is_some_and(|p| p.product_code == subject.input.product_code);
    let mut arguments = state.report.job.arguments()?;
    if same {
        // A small update keeps the product code and replaces the files.
        arguments.extend(["REINSTALL=ALL", "REINSTALLMODE=vomus"].map(String::from));
    }
    let answer = installer::run(&Order {
        check: CheckId::Upgrade,
        log: CheckId::Upgrade.log(),
        mode: "/i",
        target: &subject.file.to_string_lossy(),
        arguments,
    })?;
    let mut check = answer.check.clone();
    for mut running in open {
        let code = match running.still_open() {
            true => NoteCode::ProgramStayedOpen,
            false => NoteCode::ProgramClosed,
        };
        check = check.with(Note::new(code, [running.name()]));
        // It would be in the way of the next steps. What the new version
        // started in the background stays.
        running.set_apart()?;
        if let Some(note) = running.close()? {
            check = check.with(note);
        }
    }
    state.record(check);
    Ok(match answer.succeeded {
        true => then(&answer),
        false => Flow::Stop,
    })
}

fn registered(subject: &Subject) -> Check {
    let code = &subject.input.product_code;
    if !product::registered(code) {
        let note = Note::plain(NoteCode::NotRegistered);
        return Check::done(CheckId::Registered, vec![note]);
    }
    let name = product::name(code).unwrap_or_default();
    let version = product::version(code).unwrap_or_default();
    let mut notes = vec![Note::new(
        NoteCode::RegisteredAs,
        [format!("{name} {version}")],
    )];
    if version != subject.input.version {
        let versions = [subject.input.version.clone(), version];
        notes.push(Note::new(NoteCode::VersionDiffers, versions));
    }
    if subject.contents.package.property_text("ARPSYSTEMCOMPONENT") == "1" {
        notes.push(Note::plain(NoteCode::HiddenFromList));
    }
    Check::done(CheckId::Registered, notes)
}

/// The previous version is gone, as the comparison of the packages said.
fn replaced(state: &State, subject: &Subject, placed: &[Placed]) -> Result<Check> {
    let previous = Subject::open(state, Role::Previous)?;
    let code = &previous.input.product_code;
    let same = *code == subject.input.product_code;
    let stays = !same && product::registered(code);
    let mut notes = vec![];
    if stays {
        notes.push(Note::new(
            NoteCode::PreviousStays,
            [&previous.input.version],
        ));
    }
    let predicted = view::compare(&previous.contents, &subject.contents)
        .relation
        .outcome;
    let expected = match predicted {
        Outcome::Replaces | Outcome::SameProduct => Some(false),
        Outcome::SideBySide | Outcome::Detects => Some(true),
        _ => None,
    };
    if expected.is_some_and(|expected| expected != stays) {
        notes.push(Note::new(NoteCode::PredictionDiffers, [predicted.code()]));
    }
    let current: HashSet<_> = placed
        .iter()
        .filter_map(|one| one.path.as_deref())
        .map(fold)
        .collect();
    let old = state.previous.iter();
    let old = old.filter(|path| !current.contains(&fold(path)) && size(path).is_some());
    let old: Vec<_> = old.cloned().collect();
    if !stays && !old.is_empty() {
        notes.push(Note::new(NoteCode::PreviousFilesStay, old));
    }
    Ok(Check::done(CheckId::Replaced, notes))
}

fn inspect(state: &mut State) -> Result<Flow> {
    let subject = Subject::open(state, Role::Current)?;
    let placed = subject.placed();
    let check = registered(&subject);
    let missing = check.has(NoteCode::NotRegistered);
    state.record(check);
    if state.report.scenario == Scenario::Upgrade {
        let check = replaced(state, &subject, &placed)?;
        state.record(check);
    }
    let code = &subject.input.product_code;
    let notes = file_notes(&placed, |feature| product::feature(code, feature), size);
    state.record(Check::done(CheckId::Files, notes));
    own(state, &placed);
    Ok(match missing {
        true => Flow::Leftovers,
        false => Flow::Next,
    })
}

fn launch(state: &mut State) -> Result<Flow> {
    let subject = Subject::open(state, Role::Current)?;
    let placed = subject.placed();
    let programs = Subject::programs(&placed);
    let Starts { points, mut notes } = subject.starts(state, &placed);
    for point in points {
        let (running, found) = program::start(&point, &programs)?;
        notes.extend(found);
        notes.extend(running.close()?);
    }
    state.record(Check::done(CheckId::Launch, merged(notes)));
    Ok(Flow::Next)
}

/// One note for each code, with the items of all.
fn merged(notes: Vec<Note>) -> Vec<Note> {
    let mut all: Vec<Note> = vec![];
    for note in notes {
        match all.iter_mut().find(|known| known.code == note.code) {
            Some(known) => {
                known.total += note.total;
                known.items.extend(note.items);
            }
            None => all.push(note),
        }
    }
    all
}

/// Removes one file that a repair has to bring back.
fn damage(placed: &[Placed]) -> Option<(String, String)> {
    let usable =
        |one: &&Placed| one.local == Some(true) && !one.file.permanent && one.file.size > 0;
    let paths = placed.iter().filter(usable);
    let paths: Vec<_> = paths.filter_map(|one| one.path.as_deref()).collect();
    let (programs, other): (Vec<_>, Vec<_>) = paths
        .into_iter()
        .partition(|path| fold(path).ends_with(".exe"));
    let candidates = programs.into_iter().chain(other).take(MAX_REPAIR_ATTEMPTS);
    for path in candidates {
        let Ok((_, digest)) = view::digest_file(Path::new(path)) else {
            continue;
        };
        if fs::remove_file(path).is_ok() {
            return Some((path.to_owned(), digest));
        }
    }
    None
}

fn repair(state: &mut State) -> Result<Flow> {
    let subject = Subject::open(state, Role::Current)?;
    let Some((path, digest)) = damage(&subject.placed()) else {
        let note = Note::plain(NoteCode::NothingToRepair);
        state.record(Check::done(CheckId::Repair, vec![note]));
        return Ok(Flow::Next);
    };
    let answer = installer::run(&Order {
        check: CheckId::Repair,
        log: CheckId::Repair.log(),
        mode: "/fomus",
        target: &subject.input.product_code,
        arguments: vec![],
    })?;
    let restored = view::digest_file(Path::new(&path)).is_ok_and(|(_, now)| now == digest);
    let code = match restored {
        true => NoteCode::FileRestored,
        false => NoteCode::FileNotRestored,
    };
    if answer.stuck {
        state.record(answer.check);
        return Ok(Flow::Stop);
    }
    let flow = then(&answer);
    state.record(answer.check.with(Note::new(code, [path])));
    Ok(flow)
}

fn remove(code: &str, log: String) -> Result<Answer> {
    installer::run(&Order {
        check: CheckId::Uninstall,
        log,
        mode: "/x",
        target: code,
        arguments: vec![],
    })
}

fn uninstall(state: &mut State) -> Result<Flow> {
    let subject = Subject::open(state, Role::Current)?;
    let code = &subject.input.product_code;
    let answer = remove(code, CheckId::Uninstall.log())?;
    let mut flow = match answer.succeeded {
        true => then(&answer),
        false => Flow::Stop,
    };
    let mut check = match answer.succeeded && product::registered(code) {
        true => answer.check.with(Note::plain(NoteCode::StillRegistered)),
        false => answer.check,
    };
    if answer.succeeded
        && let Some((note, next)) = uninstall_previous(state, code)?
    {
        check = check.with(note);
        flow = match (flow, next) {
            (_, Flow::Stop) => Flow::Stop,
            (Flow::Restart, _) => Flow::Restart,
            _ => next,
        };
    }
    state.record(check);
    Ok(flow)
}

/// An upgrade can leave the previous version installed. Its files would then
/// look like leftovers of the removed one.
fn uninstall_previous(state: &State, current: &str) -> Result<Option<(Note, Flow)>> {
    let previous = match state.report.scenario {
        Scenario::Upgrade => state.report.job.input(Role::Previous),
        Scenario::Clean => None,
    };
    let Some(previous) = previous.filter(|one| one.product_code != current) else {
        return Ok(None);
    };
    if !product::registered(&previous.product_code) {
        return Ok(None);
    }
    let answer = remove(&previous.product_code, PREVIOUS_LOG.into())?;
    let item = [previous.version.as_str()];
    Ok(Some(match answer.succeeded {
        true => (Note::new(NoteCode::PreviousRemoved, item), then(&answer)),
        false => (Note::new(NoteCode::PreviousNotRemoved, item), Flow::Stop),
    }))
}

/// Everything that the packages of this check name as their own, and the
/// registry entries that cannot be recognised.
fn all_own(state: &State) -> Result<(Own, Vec<String>)> {
    let (mut own, mut unclear) = (Own::default(), vec![]);
    for (path, permanent) in &state.owned {
        own.add(path, *permanent);
    }
    for role in [Role::Current, Role::Previous] {
        if role == Role::Previous && state.report.scenario != Scenario::Upgrade {
            continue;
        }
        let subject = Subject::open(state, role)?;
        for one in subject.placed() {
            if let Some(path) = one.path {
                own.add(&path, one.file.permanent);
            }
        }
        let folders = subject.folders();
        for (path, permanent) in &subject.expected.registry {
            own.add(folders.fill(path).as_ref().unwrap_or(path), *permanent);
        }
        unclear.extend(subject.expected.unclear);
    }
    unclear.sort();
    unclear.dedup();
    Ok((own, unclear))
}

#[derive(Serialize)]
struct Changes<'a> {
    total: usize,
    changes: &'a [Change],
}

fn remaining(state: &mut State) -> Result<Flow> {
    thread::sleep(SETTLE);
    let after = survey::take()?;
    let before: Survey = session::read(&state_file("before.json"))?;
    let baseline: Survey = session::read(&state_file("baseline.json"))?;
    let drift = Drift::new(&diff(&before, &baseline), &baseline);
    drop(before);
    let changes = diff(&baseline, &after);
    session::save(
        &Path::new(REPORTS).join("changes.json"),
        &Changes {
            total: changes.len(),
            changes: &changes[..changes.len().min(MAX_CHANGES)],
        },
    )?;
    let (own, unclear) = all_own(state)?;
    let mut notes = leftovers(&changes, &own, &drift, PROFILE);
    if !unclear.is_empty() {
        notes.push(Note::new(NoteCode::RegistryUnclear, unclear));
    }
    if after.unreadable > 0 {
        let unreadable = usize::try_from(after.unreadable).unwrap_or(usize::MAX);
        notes.push(Note::count(NoteCode::Unreadable, unreadable));
    }
    state.record(Check::done(CheckId::Leftovers, notes));
    let gone = state.owned.iter().map(|(path, _)| path);
    let gone = gone.filter(|path| size(path).is_none()).take(MAX_FILES);
    state.report.gone = gone.cloned().collect();
    Ok(Flow::Next)
}
