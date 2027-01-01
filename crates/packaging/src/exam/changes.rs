//! Comparison of the computer before and after, and what its differences mean.
//!
//! Every path is absolute. Folders and registry keys end with `\`, and a
//! registry value is written as `key → name`.
use super::{
    expected::Own,
    noise,
    report::{MAX_ITEMS, Note, NoteCode},
};
use crate::names::fold;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub(crate) const VALUE: &str = " → ";

/// Files, folders and registry entries with a number that changes with them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Survey {
    pub entries: BTreeMap<String, u64>,
    /// Places that could not be read.
    pub unreadable: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Changed,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub kind: ChangeKind,
    pub path: String,
}

/// All differences in the order of their paths.
pub fn diff(before: &Survey, after: &Survey) -> Vec<Change> {
    let change = |kind, path: &String| Change {
        kind,
        path: path.clone(),
    };
    let (old, new) = (&before.entries, &after.entries);
    let gone = old.keys().filter(|path| !new.contains_key(*path));
    let gone = gone.map(|path| change(ChangeKind::Removed, path));
    let other = new.iter().filter_map(|(path, stamp)| match old.get(path) {
        None => Some(change(ChangeKind::Added, path)),
        Some(known) if known != stamp => Some(change(ChangeKind::Changed, path)),
        Some(_) => None,
    });
    let mut changes: Vec<_> = gone.chain(other).collect();
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    changes
}

/// The folder or key that holds this path.
pub(super) fn parent(path: &str) -> &str {
    if let Some((key, _)) = path.split_once(VALUE) {
        // A key itself is written with a separator, which this lacks.
        return key;
    }
    let inner = path.trim_end_matches('\\');
    inner.rfind('\\').map_or("", |at| &inner[..at])
}

/// Places that change without any package: what differs between two looks at
/// the same computer with a restart between them.
#[derive(Clone, Debug, Default)]
pub struct Drift {
    paths: HashSet<String>,
    places: HashSet<String>,
    /// Services that were there before the package.
    services: HashSet<String>,
}

impl Drift {
    pub fn new(changes: &[Change], before: &Survey) -> Self {
        let services = before.entries.keys().map(|path| fold(path));
        let mut drift = Self {
            services: services.filter(|path| noise::service(path)).collect(),
            ..Self::default()
        };
        for change in changes {
            let path = fold(&change.path);
            let place = parent(&path);
            // Windows keeps its own changes together in deep folders. A
            // place that programs share says nothing about the next change.
            if !noise::shared(place) {
                drift.places.insert(place.to_owned());
            }
            drift.paths.insert(path);
        }
        drift
    }

    /// Each sign-in makes copies of some services with a number at the end.
    fn copied(&self, path: &str) -> bool {
        noise::original(path).is_some_and(|service| self.services.contains(&service))
    }

    fn covers(&self, path: &str) -> bool {
        if self.paths.contains(path) {
            return true;
        }
        // A change next to it says nothing about a place of programs.
        if noise::never(path) {
            return false;
        }
        let mut place = parent(path);
        while !place.is_empty() {
            if self.places.contains(place) {
                return true;
            }
            place = parent(place);
        }
        false
    }
}

/// Keeps the outermost of several nested paths.
fn outermost(paths: Vec<&str>) -> Vec<String> {
    let all: HashSet<&str> = paths
        .iter()
        .filter_map(|path| path.strip_suffix('\\'))
        .collect();
    let nested = |path: &str| {
        let mut place = parent(path);
        while !place.is_empty() {
            if all.contains(place) {
                return true;
            }
            place = parent(place);
        }
        false
    };
    let kept = paths.iter().filter(|path| !nested(path));
    kept.map(|path| (*path).to_owned()).collect()
}

/// Whether a path lies in a folder or key, which ends with a separator.
fn inside(path: &str, place: &str) -> bool {
    let key = place.trim_end_matches('\\');
    path.strip_prefix(key)
        .is_some_and(|rest| rest.starts_with('\\') || rest.starts_with(VALUE))
}

fn in_profile(path: &str, profile: &str) -> bool {
    path.starts_with(r"hkcu\")
        || path
            .strip_prefix(profile)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// What one difference after the removal means.
fn meaning(change: &Change, own: &Own, drift: &Drift, profile: &str) -> NoteCode {
    use NoteCode as N;
    let path = fold(&change.path);
    let added = change.kind == ChangeKind::Added;
    if added && let Some(permanent) = own.owns(&path) {
        return match (permanent, path.starts_with("hk")) {
            (true, _) => N::PermanentLeft,
            (false, true) => N::OwnRegistryLeft,
            (false, false) => N::OwnFilesLeft,
        };
    }
    if noise::environment(&path) {
        return N::EnvironmentChanged;
    }
    if drift.covers(&path) || drift.copied(&path) || noise::windows(&path, profile) {
        return N::WindowsOwn;
    }
    if !added {
        return match (noise::matters(&path), change.kind) {
            (false, _) => N::WindowsOwn,
            (true, ChangeKind::Removed) => N::SystemRemoved,
            (true, _) => N::SystemChanged,
        };
    }
    if noise::service(&path) {
        return N::ServicesLeft;
    }
    if noise::task(&path) {
        return N::TasksLeft;
    }
    if path.ends_with(".lnk") {
        return N::ShortcutsLeft;
    }
    if in_profile(&path, profile) && !noise::active(&path) {
        return N::UserDataLeft;
    }
    match path.starts_with("hk") {
        true => N::RegistryLeft,
        false => N::FilesLeft,
    }
}

/// What remained, sorted by meaning. `profile` is the home folder.
pub fn leftovers(changes: &[Change], own: &Own, drift: &Drift, profile: &str) -> Vec<Note> {
    let profile = fold(profile);
    let mut groups: BTreeMap<NoteCode, Vec<&str>> = BTreeMap::new();
    for change in changes {
        let code = meaning(change, own, drift, &profile);
        groups.entry(code).or_default().push(&change.path);
    }
    let windows = groups.remove(&NoteCode::WindowsOwn).unwrap_or_default();
    // Settings of a service that stayed are part of it.
    let services = [NoteCode::ServicesLeft, NoteCode::OwnRegistryLeft];
    let services = services.iter().filter_map(|code| groups.get(code));
    let services: Vec<_> = services
        .flatten()
        .filter(|path| path.ends_with('\\'))
        .collect();
    let part = |path: &str| services.iter().any(|one| inside(path, one));
    let windows: Vec<_> = windows.into_iter().filter(|path| !part(path)).collect();
    let mut notes: Vec<_> = groups
        .into_iter()
        .map(|(code, paths)| match code {
            // A list of files is checked one by one on the stopped disk.
            NoteCode::OwnFilesLeft | NoteCode::OwnRegistryLeft => Note::new(code, paths),
            _ => Note::new(code, outermost(paths)),
        })
        .collect();
    if notes.is_empty() {
        notes.push(Note::plain(NoteCode::NothingLeft));
    }
    if !windows.is_empty() {
        let shown: BTreeSet<_> = outermost(windows).into_iter().collect();
        notes.push(Note::new(NoteCode::WindowsOwn, shown));
    }
    debug_assert!(notes.iter().all(|note| note.items.len() <= MAX_ITEMS));
    notes
}
