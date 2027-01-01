//! What a package does with an old version that its upgrade rules describe.
//! Setup with a window and a silent one can end differently, so both are
//! followed step by step.
use super::{
    actions::{STOP_WITH_ERROR, TYPE_MASK},
    condition::{Defaults, Known, SILENT, WITH_WINDOW},
    read::{Package, Row},
    relation::{LAUNCH, Note, Outcome, WINDOW},
    upgrade::{DETECT_ONLY, EXECUTE, FIND, REMOVE, scheduled},
};
use std::{cell::Cell as StdCell, collections::HashSet};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stop {
    No,
    Possible,
    Certain,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Removal {
    /// No step removes anything after the search.
    Missing,
    /// The condition of the step is false.
    Never,
    Possible,
    Certain,
}

impl Removal {
    fn happens(self) -> bool {
        matches!(self, Self::Possible | Self::Certain)
    }
}

/// A standard action that can run in a first installation.
struct Step {
    at: i32,
    /// The computer decides whether it runs.
    doubtful: bool,
}

fn step<'a>(
    package: &'a Package,
    table: &str,
    action: &str,
    defaults: &Defaults<'a>,
) -> Option<Step> {
    let mut rows = package.rows(table);
    let row = rows.find(|row| row.text("Action") == action)?;
    let at = scheduled(row)?;
    let runs = defaults.holds(row.text("Condition"), |name| defaults.get(name));
    let doubtful = runs.is_none();
    (runs != Some(false)).then_some(Step { at, doubtful })
}

/// Names of the properties that hold the result of the search.
struct Seen<'a> {
    filled: HashSet<&'a str>,
    /// Filled in the window, but empty in the installation.
    lost: HashSet<&'a str>,
}

impl<'a> Seen<'a> {
    fn value(&self, name: &str, defaults: &Defaults<'a>) -> Known<'a> {
        if self.filled.contains(name) {
            Known::Filled
        } else if self.lost.contains(name) {
            Known::Text("")
        } else {
            defaults.get(name)
        }
    }
}

/// What a check does because the search has found something.
fn stop<'a>(text: &'a str, seen: &Seen<'a>, defaults: &Defaults<'a>, stops_when: bool) -> Stop {
    let used = StdCell::new(false);
    let answer = |found: bool| {
        defaults.holds(text, |name| {
            let filled = seen.filled.contains(name);
            used.set(used.get() || filled);
            match filled && !found {
                true => Known::Text(""),
                false => seen.value(name, defaults),
            }
        })
    };
    let stops = Some(stops_when);
    let with = answer(true);
    if !used.get() || with == Some(!stops_when) || answer(false) == stops {
        Stop::No
    } else if with == stops {
        Stop::Certain
    } else {
        Stop::Possible
    }
}

/// Whether a check of one sequence stops setup after the search.
fn stops<'a>(
    package: &'a Package,
    (table, search): (&str, i32),
    seen: &Seen<'a>,
    defaults: &Defaults<'a>,
) -> Stop {
    let errors: HashSet<_> = package
        .rows("CustomAction")
        .filter(|row| row.bits("Type") & TYPE_MASK == STOP_WITH_ERROR)
        .map(|row| row.text("Action"))
        .collect();
    let launch = package.rows("LaunchCondition");
    let launch = launch
        .map(|row| stop(row.text("Condition"), seen, defaults, false))
        .max()
        .unwrap_or(Stop::No);
    let launch = match step(package, table, LAUNCH, defaults) {
        Some(step) if step.at <= search => Stop::No,
        Some(step) if step.doubtful => launch.min(Stop::Possible),
        Some(_) => launch,
        None => Stop::No,
    };
    let rows = package.rows(table);
    let rows = rows.filter(|row| scheduled(*row).is_some_and(|at| at > search));
    rows.filter(|row| errors.contains(row.text("Action")))
        .map(|row| stop(row.text("Condition"), seen, defaults, true))
        .fold(launch, Stop::max)
}

/// Only these properties go from the window to the installation.
fn public(name: &str) -> bool {
    !name.chars().any(char::is_lowercase)
}

/// One way to start setup, up to the removal of the old version.
struct Run {
    /// The search happens in the window and not in the installation.
    in_window: bool,
    doubtful: bool,
    stop: Stop,
    removal: Removal,
    /// The old version is removed before it is searched for.
    late: bool,
    /// The removal fails only because the window keeps its result.
    lost: bool,
}

/// Where the installation learns about the old version. The window tells it
/// from the start.
const FROM_START: i32 = 0;

/// `None` when nothing is searched for.
fn run<'a>(package: &'a Package, found: &[Row<'a>], level: &'static str) -> Option<Run> {
    let defaults = Defaults::new(package).at_level(level);
    let installation = step(package, EXECUTE, FIND, &defaults);
    let window = match level {
        WITH_WINDOW => step(package, WINDOW, FIND, &defaults),
        _ => None,
    };
    let names = found.iter().map(|row| row.text("ActionProperty"));
    let names: HashSet<_> = names.filter(|name| !name.is_empty()).collect();
    let all = Seen {
        filled: names.clone(),
        lost: HashSet::new(),
    };
    let after = |at| removal(package, found, (at, &all), &defaults);
    // The installation searches when the window has not done it.
    let second = installation
        .as_ref()
        .is_some_and(|step| !after(step.at).late);
    let Some(window) = window else {
        let step = installation?;
        let Removes { removal, late } = after(step.at);
        return Some(Run {
            in_window: false,
            doubtful: step.doubtful,
            stop: stops(package, (EXECUTE, step.at), &all, &defaults),
            removal,
            late,
            lost: false,
        });
    };
    let (filled, lost) = names.into_iter().partition(|name| public(name));
    let passed = Seen { filled, lost };
    let kept = removal(package, found, (FROM_START, &passed), &defaults).removal;
    let shown = stops(package, (WINDOW, window.at), &all, &defaults);
    Some(Run {
        in_window: true,
        doubtful: window.doubtful && !second,
        stop: shown.max(stops(package, (EXECUTE, FROM_START), &passed, &defaults)),
        removal: kept,
        late: false,
        lost: !kept.happens() && after(FROM_START).removal.happens(),
    })
}

struct Removes {
    removal: Removal,
    late: bool,
}

/// Whether the installation removes what it knows about since `at`.
fn removal<'a>(
    package: &'a Package,
    found: &[Row<'a>],
    (at, seen): (i32, &Seen<'a>),
    defaults: &Defaults<'a>,
) -> Removes {
    let mut steps = package.rows(EXECUTE);
    let step = steps.find(|row| row.text("Action") == REMOVE && scheduled(*row).is_some());
    let step = step.filter(|_| found.iter().any(removable));
    let late = step.is_some_and(|row| row.int("Sequence") < Some(at));
    let known = |row: &Row| removable(row) && !seen.lost.contains(row.text("ActionProperty"));
    let removal = match step.filter(|_| !late) {
        None => Removal::Missing,
        Some(_) if !found.iter().any(known) => Removal::Never,
        Some(row) => {
            let runs = defaults.holds(row.text("Condition"), |name| seen.value(name, defaults));
            match runs {
                Some(true) => Removal::Certain,
                Some(false) => Removal::Never,
                None => Removal::Possible,
            }
        }
    };
    Removes { removal, late }
}

fn removable(row: &Row) -> bool {
    row.bits("Attributes") & DETECT_ONLY == 0
}

/// The run that decides about the old version, or `None` when no run gets
/// that far.
fn deciding<'r>(
    main: &'r Run,
    silent: Option<&'r Run>,
    only_window: bool,
    notes: &mut Vec<Note>,
) -> Option<&'r Run> {
    let silent_stop = silent.map_or(Stop::No, |run| run.stop);
    let note = match (main.stop, silent_stop) {
        (Stop::Certain, Stop::Certain) => return None,
        (Stop::Certain, _) if only_window => return None,
        (Stop::Possible, _) | (_, Stop::Possible) => Some(Note::StopPossible),
        (Stop::Certain, Stop::No) => Some(Note::StopInWindow),
        (Stop::No, Stop::Certain) => Some(Note::StopWithoutWindow),
        (Stop::No, Stop::No) => None,
    };
    notes.extend(note);
    match silent {
        Some(silent) if main.stop == Stop::Certain => Some(silent),
        _ => Some(main),
    }
}

pub(super) fn treated(package: &Package, found: &[Row], notes: &mut Vec<Note>) -> Outcome {
    let [shown, silent] = [WITH_WINDOW, SILENT].map(|level| run(package, found, level));
    let Some(main) = shown.as_ref().or(silent.as_ref()) else {
        notes.push(Note::SearchMissing);
        return Outcome::SideBySide;
    };
    // A silent installation learns about the old version too late or never.
    let late = silent.as_ref().is_none_or(|run| run.late);
    let only_window = shown.as_ref().is_some_and(|run| !run.late) && late;
    if only_window {
        notes.push(Note::SearchOnlyInWindow);
    }
    let runs = || [&shown, &silent].into_iter().flatten();
    if shown.is_none() || runs().any(|run| run.doubtful) {
        notes.push(Note::SearchConditional);
    }
    let Some(main) = deciding(main, silent.as_ref(), only_window, notes) else {
        return Outcome::Refuses;
    };
    if main.lost {
        notes.push(Note::PrivateResult);
        return Outcome::Detects;
    }
    if !found.iter().any(removable) {
        return Outcome::Detects;
    }
    if main.removal == Removal::Missing {
        notes.push(Note::RemovalMissing);
        return Outcome::Detects;
    }
    let mut going = runs().filter(|run| run.stop != Stop::Certain && !run.late);
    if going.any(|run| matches!(run.removal, Removal::Never | Removal::Possible)) {
        notes.push(Note::RemovalConditional);
    }
    if main.removal == Removal::Never {
        return Outcome::Detects;
    }
    removed(package, found, main, notes);
    Outcome::Replaces
}

/// Doubts about a removal that happens.
fn removed(package: &Package, found: &[Row], run: &Run, notes: &mut Vec<Note>) {
    let known = |row: &&Row| !run.in_window || public(row.text("ActionProperty"));
    let rules = || found.iter().filter(|row| removable(row)).filter(known);
    if !rules().any(|row| matches!(row.text("Remove"), "" | "ALL")) {
        notes.push(Note::RemovalPartial);
    }
    let listed = package.property_text("SecureCustomProperties");
    let listed: HashSet<_> = listed.split(';').map(str::trim).collect();
    // A user without administrator rights hands over only listed properties.
    let restricted = !package.property_text("ALLUSERS").is_empty()
        && package.property_text("EnableUserControl") != "1";
    let passes = |row: &Row| listed.contains(row.text("ActionProperty"));
    if run.in_window && restricted && !rules().any(passes) {
        notes.push(Note::UnlistedResult);
    }
}
