//! Where the files of a package landed, whether they are all there, and how
//! its programs are started.
use super::{
    changes::parent,
    expected::{Expected, Folders, Link, Packed},
    job::ends_with,
    report::{Note, NoteCode},
};
use crate::names::fold;
use std::collections::{HashMap, HashSet};

/// Each one can take a minute and a half.
pub(super) const MAX_PROGRAMS: usize = 10;

/// What Windows Installer says about a component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Component {
    pub local: bool,
    /// A file, a folder with `\` at the end, or a registry key.
    pub key_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Placed {
    pub file: Packed,
    pub path: Option<String>,
    /// Whether the folder can be relied on.
    pub sure: bool,
    /// Unknown for a component without a code.
    pub local: Option<bool>,
}

fn name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// The folder that Windows Installer chose for a component.
fn folder(component: &Component) -> Option<&str> {
    let path = component.key_path.as_str();
    let drive = path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && path.as_bytes().get(1) == Some(&b':');
    if !component.local || !drive {
        return None;
    }
    path.strip_suffix('\\').or_else(|| Some(parent(path)))
}

/// Folders of the package, folded, with the real ones that the key paths of
/// its components tell.
pub(super) struct Learned {
    known: HashMap<String, String>,
    /// Folders around those. `None` stands for one that two components place
    /// differently.
    above: HashMap<String, Option<String>>,
}

enum Lesson {
    At(String),
    /// A folder next to it is there, which is no proof.
    Likely(String),
    Unclear,
    Nothing,
}

impl Learned {
    pub fn new(expected: &Expected, components: &HashMap<String, Component>) -> Self {
        let files = expected.files.iter().filter(|file| !file.cached);
        let real = |file: &Packed| components.get(&file.component).and_then(folder);
        let told = files.filter_map(|file| Some((parent(&file.path), real(file)?)));
        let told: Vec<_> = told.collect();
        let known = told.iter();
        let known = known.map(|(place, real)| (fold(place), (*real).to_owned()));
        let known = known.collect();
        // A folder that kept its name probably moved with the one around it,
        // but a program never moves a folder of Windows.
        let mut above: HashMap<String, Option<String>> = HashMap::new();
        for (mut place, mut real) in told {
            while fold(name(place)) == fold(name(real)) {
                (place, real) = (parent(place), parent(real));
                if !place.contains('\\') || real.is_empty() {
                    break;
                }
                let kept = above.entry(fold(place));
                let kept = kept.or_insert_with(|| Some(real.to_owned()));
                if kept.as_deref().map(fold) != Some(fold(real)) {
                    *kept = None;
                }
            }
        }
        Self { known, above }
    }

    fn find(&self, path: &str) -> Lesson {
        let mut above = parent(path);
        while !above.is_empty() {
            let key = fold(above);
            let inside = |real: &String| format!("{real}{}", &path[above.len()..]);
            if let Some(real) = self.known.get(&key) {
                return Lesson::At(inside(real));
            }
            match self.above.get(&key) {
                Some(Some(real)) => return Lesson::Likely(inside(real)),
                Some(None) => return Lesson::Unclear,
                None => above = parent(above),
            }
        }
        Lesson::Nothing
    }
}

/// Every component has one folder, so its key path tells where all of its
/// files are, even when a parameter moved the program. Files of a component
/// without such a path are looked for next to the other ones.
pub(super) fn place(
    expected: &Expected,
    components: &HashMap<String, Component>,
    folders: &Folders,
    exists: impl Fn(&str) -> bool,
) -> Vec<Placed> {
    let learned = Learned::new(expected, components);
    let locate = |file: &Packed| {
        let path = file.path.as_str();
        if let Some(real) = components.get(&file.component).and_then(folder) {
            return (Some(format!(r"{real}\{}", name(path))), true);
        }
        if file.cached {
            return (None, false);
        }
        match learned.find(path) {
            Lesson::At(real) => (Some(real), true),
            Lesson::Likely(real) => match folders.resolve(path) {
                Some(usual) if fold(&usual) == fold(&real) => (Some(real), true),
                Some(usual) if !exists(&real) && exists(&usual) => (Some(usual), false),
                _ => (Some(real), false),
            },
            Lesson::Unclear => (folders.resolve(path), false),
            Lesson::Nothing => (folders.resolve(path), !file.movable),
        }
    };
    let placed = |file: &Packed| {
        let (path, sure) = locate(file);
        Placed {
            path,
            sure,
            local: components.get(&file.component).map(|c| c.local),
            file: file.clone(),
        }
    };
    expected.files.iter().map(placed).collect()
}

/// Where a shortcut is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Found {
    At(String),
    Absent,
    /// Nobody knows where to look.
    Unknown,
}

/// The installer decides whether all users get a shortcut, so `places` can
/// have the folders of both kinds.
pub(super) fn shortcut(
    path: &str,
    learned: &Learned,
    places: &[Folders],
    exists: impl Fn(&str) -> bool,
) -> Found {
    let told = match learned.find(path) {
        Lesson::At(path) | Lesson::Likely(path) => Some(path),
        Lesson::Unclear | Lesson::Nothing => None,
    };
    let usual = places.iter().filter_map(|folders| folders.resolve(path));
    let all: Vec<_> = told.into_iter().chain(usual).collect();
    let nowhere = match all.is_empty() {
        true => Found::Unknown,
        false => Found::Absent,
    };
    all.into_iter()
        .find(|path| exists(path))
        .map_or(nowhere, Found::At)
}

/// Compares the files with the package. `size` is `None` for a missing file,
/// and `chosen` tells whether a feature is installed.
pub(super) fn file_notes(
    placed: &[Placed],
    chosen: impl Fn(&str) -> bool,
    size: impl Fn(&str) -> Option<u64>,
) -> Vec<Note> {
    use NoteCode as N;
    let mut groups: HashMap<NoteCode, Vec<&str>> = HashMap::new();
    // Two components can offer one file for different computers.
    let taken = placed.iter().filter(|one| one.local == Some(true));
    let taken: HashSet<_> = taken
        .filter_map(|one| one.path.as_deref().map(fold))
        .collect();
    for one in placed {
        let file = &one.file;
        let path = one.path.as_deref();
        let feature = file.features.is_empty() || file.features.iter().any(|f| chosen(f));
        let optional = file.conditional || !feature;
        let other =
            one.local == Some(false) && path.is_some_and(|path| taken.contains(&fold(path)));
        let code = match (path.and_then(&size), one.local) {
            _ if other => N::FilesOptional,
            (Some(size), _) if size == file.size => N::FilesPresent,
            (Some(_), _) => N::FilesChanged,
            (None, Some(false)) if optional => N::FilesOptional,
            (None, Some(false)) => N::FilesUnexplained,
            _ if path.is_none() => N::FilesUnresolved,
            (None, None) if optional => N::FilesOptional,
            _ if !one.sure => N::FilesUnresolved,
            (None, _) => N::FilesMissing,
        };
        groups
            .entry(code)
            .or_default()
            .push(path.unwrap_or(&file.path));
    }
    let order = [
        N::FilesPresent,
        N::FilesMissing,
        N::FilesChanged,
        N::FilesUnexplained,
        N::FilesOptional,
        N::FilesUnresolved,
    ];
    let note = |code| {
        let paths = groups.get(&code)?;
        Some(match code {
            N::FilesPresent => Note::count(code, paths.len()),
            _ => Note::new(code, paths.iter().copied()),
        })
    };
    let compared = [
        N::FilesPresent,
        N::FilesMissing,
        N::FilesChanged,
        N::FilesUnexplained,
    ];
    let nothing = !compared.iter().any(|code| groups.contains_key(code));
    let nothing = nothing.then(|| Note::plain(N::NoFiles));
    order.into_iter().filter_map(note).chain(nothing).collect()
}

/// What is opened to start the programs, and what has to be said about it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Starts {
    pub points: Vec<String>,
    pub notes: Vec<Note>,
}

/// Installed programs with this name. A package can carry the same one for
/// different computers.
fn named(placed: &[Placed], chosen: &str) -> Vec<String> {
    let all = || {
        let all = placed
            .iter()
            .filter(|one| ends_with(&one.file.listed, chosen));
        all.filter_map(|one| Some((one.local, one.path.clone()?)))
    };
    let with = |local| -> Vec<_> {
        let found = all().filter(|(state, _)| *state == local);
        found.map(|(_, path)| path).collect()
    };
    match with(Some(true)) {
        found if found.is_empty() => with(None),
        found => found,
    }
}

/// The chosen program, or one shortcut to each program. `installed` tells
/// about a component, and `find` looks for a shortcut.
pub(super) fn starts(
    expected: &Expected,
    chosen: Option<&str>,
    placed: &[Placed],
    installed: impl Fn(&str) -> Option<bool>,
    find: impl Fn(&str) -> Found,
) -> Starts {
    let mut notes = vec![];
    let mut points = chosen.map_or_else(Vec::new, |chosen| named(placed, chosen));
    if points.is_empty() {
        if let Some(chosen) = chosen {
            notes.push(Note::new(NoteCode::ProgramUnknown, [chosen]));
        }
        let (found, more) = linked(expected, installed, find);
        points = found;
        notes.extend(more);
    }
    let rest = points.split_off(points.len().min(MAX_PROGRAMS));
    if !rest.is_empty() {
        notes.push(Note::new(NoteCode::ProgramsNotTried, rest));
    }
    if points.is_empty() && notes.is_empty() {
        notes.push(Note::plain(NoteCode::NothingToStart));
    }
    Starts { points, notes }
}

/// One shortcut to each program, and notes about the ones that stay closed.
fn linked(
    expected: &Expected,
    installed: impl Fn(&str) -> Option<bool>,
    find: impl Fn(&str) -> Found,
) -> (Vec<String>, Vec<Note>) {
    let wanted = |link: &&Link| installed(&link.component) != Some(false);
    let (mut points, mut targets) = (vec![], HashSet::new());
    let (mut missing, mut unknown) = (vec![], vec![]);
    for link in expected.links.iter().filter(wanted) {
        match find(&link.path) {
            Found::Absent => missing.push(link.path.as_str()),
            Found::Unknown => unknown.push(link.path.as_str()),
            Found::At(path) if targets.insert(fold(&link.target)) => points.push(path),
            Found::At(_) => {}
        }
    }
    let foreign = expected.foreign.iter().filter(wanted);
    let foreign = foreign.map(|link| link.path.as_str()).collect();
    let notes = [
        (NoteCode::ShortcutMissing, missing),
        (NoteCode::ShortcutUnresolved, unknown),
        (NoteCode::ShortcutForeign, foreign),
    ];
    let notes = notes.into_iter().filter(|(_, paths)| !paths.is_empty());
    let notes = notes.map(|(code, paths)| Note::new(code, paths)).collect();
    (points, notes)
}
