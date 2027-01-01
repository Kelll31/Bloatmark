//! Where the folders of a package are. Windows and the user choose some of
//! them at install time, and these stay in brackets.
use super::{
    actions::{SET_FOLDER, SET_PROPERTY, TYPE_MASK},
    condition::{Defaults, Known},
    formatted::{Part, formatted},
    read::{Cell, Package, Row},
    upgrade::{EXECUTE, scheduled},
};
use std::{collections::HashMap, sync::Arc};

const MAX_DEPTH: usize = 128;
const MAX_PATH: usize = 4096;

/// Folder properties that Windows Installer sets by itself.
const STANDARD: [&str; 28] = [
    "AdminToolsFolder",
    "AppDataFolder",
    "CommonAppDataFolder",
    "CommonFiles64Folder",
    "CommonFilesFolder",
    "DesktopFolder",
    "FavoritesFolder",
    "FontsFolder",
    "LocalAppDataFolder",
    "MyPicturesFolder",
    "NetHoodFolder",
    "PersonalFolder",
    "PrimaryVolumePath",
    "PrintHoodFolder",
    "ProgramFiles64Folder",
    "ProgramFilesFolder",
    "ProgramMenuFolder",
    "RecentFolder",
    "SendToFolder",
    "StartMenuFolder",
    "StartupFolder",
    "System16Folder",
    "System64Folder",
    "SystemFolder",
    "TempFolder",
    "TemplateFolder",
    "WindowsFolder",
    "WindowsVolume",
];

/// `short|long` holds the same name twice.
pub(super) fn long(name: &str) -> &str {
    name.rsplit('|').next().unwrap_or(name)
}

pub(super) fn join(folder: &str, name: &str) -> String {
    format!("{}\\{name}", folder.trim_end_matches('\\'))
}

/// A merged module adds its own number to the names of standard folders.
pub(super) fn standard(id: &str) -> Option<&str> {
    let name = match id.split_once('.') {
        Some((name, module)) if module.len() == 32 + 4 => name,
        _ => id,
    };
    STANDARD.contains(&name).then_some(name)
}

#[derive(Clone, Debug)]
pub(super) struct Folder<'a> {
    pub path: Arc<str>,
    /// Action that moves the folder under a condition of the computer.
    pub moved_by: Option<&'a str>,
}

/// What the actions have done with one folder so far.
#[derive(Clone)]
struct Place<'a> {
    /// `None` is the default place. Until the folders are fixed this is the
    /// assigned text itself.
    path: Option<Arc<str>>,
    /// Ends in a folder that has a meaning outside the package.
    anchored: bool,
    moved_by: Option<&'a str>,
}

enum Referred<'a> {
    Folder(&'a str),
    Other(Part),
}

/// Walks through the actions of a first installation in their order.
struct Resolver<'a> {
    package: &'a Package,
    /// Parent and own name.
    rows: HashMap<&'a str, (&'a str, &'a str)>,
    places: HashMap<&'a str, Place<'a>>,
    /// Folders of the components.
    components: HashMap<&'a str, &'a str>,
    defaults: Defaults<'a>,
    /// Folders have their places, and actions 35 count instead of 51.
    fixed: bool,
    /// Length of all paths.
    spent: usize,
}

/// Folders of a package, or `None` when their paths exceed the limit.
pub(super) fn folders(package: &Package, limit: usize) -> Option<HashMap<&str, Folder<'_>>> {
    let mut resolver = Resolver::new(package);
    resolver.follow(limit)?;
    let mut out = HashMap::new();
    for row in package.rows("Directory") {
        let id = row.text("Directory");
        let place = resolver.place(id);
        let path = place.path.unwrap_or_else(|| bracketed(id));
        resolver.spend(path.len(), limit)?;
        let moved_by = place.moved_by;
        out.insert(id, Folder { path, moved_by });
    }
    Some(out)
}

fn bracketed(id: &str) -> Arc<str> {
    format!("[{id}]").into()
}

/// One separator between two names and none at the end. Two at the beginning
/// belong to the name of a server.
pub(crate) fn tidy(path: &str) -> String {
    let server = path.starts_with(r"\\") && !path.starts_with(r"\\\");
    let names: Vec<_> = path.split('\\').filter(|name| !name.is_empty()).collect();
    match names.as_slice() {
        // Without the separator it is the current folder of the drive.
        [drive] if !server && drive.len() == 2 && drive.ends_with(':') => format!("{drive}\\"),
        names if server => format!(r"\\{}", names.join("\\")),
        names => names.join("\\"),
    }
}

/// The value of a folder property ends with a separator.
pub(super) fn closed(path: &str) -> String {
    format!("{}\\", path.trim_end_matches('\\'))
}

impl<'a> Resolver<'a> {
    fn new(package: &'a Package) -> Self {
        let rows: HashMap<_, _> = package
            .rows("Directory")
            .map(|row| {
                let place = (row.text("Directory_Parent"), row.text("DefaultDir"));
                (row.text("Directory"), place)
            })
            .collect();
        // A property with the name of a folder replaces its default place.
        let own = |row: &Row| {
            let name = row.text("Property");
            rows.contains_key(name) && standard(name).is_none()
        };
        let places = package.rows("Property").filter(own);
        let places = places.filter_map(|row| {
            let name = row.text("Property");
            let (path, anchored) = match row.cell("Value") {
                Cell::Text(text) if !text.is_empty() => (text.clone(), true),
                Cell::Secret(_) => (bracketed(name), false),
                _ => return None,
            };
            let place = Place {
                path: Some(path),
                anchored,
                moved_by: None,
            };
            Some((name, place))
        });
        Self {
            places: places.collect(),
            rows,
            components: package
                .rows("Component")
                .map(|row| (row.text("Component"), row.text("Directory_")))
                .collect(),
            package,
            defaults: Defaults::new(package),
            fixed: false,
            spent: 0,
        }
    }

    fn spend(&mut self, length: usize, limit: usize) -> Option<()> {
        self.spent += length;
        (self.spent <= limit).then_some(())
    }

    fn follow(&mut self, limit: usize) -> Option<()> {
        let package = self.package;
        let actions: HashMap<_, _> = package
            .rows("CustomAction")
            .filter(|row| matches!(row.bits("Type") & TYPE_MASK, SET_FOLDER | SET_PROPERTY))
            .filter(|row| self.rows.contains_key(row.text("Source")))
            .map(|row| (row.text("Action"), row))
            .collect();
        let mut steps: Vec<_> = package
            .rows(EXECUTE)
            .filter_map(|row| Some((scheduled(row)?, row)))
            .collect();
        steps.sort_by_key(|(n, _)| *n);
        for (_, step) in steps {
            let name = step.text("Action");
            if name == "CostFinalize" {
                self.fix();
            } else if let Some(action) = actions.get(name) {
                self.act(name, *action, step.text("Condition"), limit)?;
            }
        }
        self.fix();
        Some(())
    }

    fn act(&mut self, name: &'a str, action: Row<'a>, when: &'a str, limit: usize) -> Option<()> {
        if (action.bits("Type") & TYPE_MASK == SET_FOLDER) != self.fixed {
            return Some(());
        }
        let folder = action.text("Source");
        let place = match self.defaults.holds(when, |name| self.known(name, folder)) {
            Some(false) => return Some(()),
            Some(true) => match action.cell("Target") {
                Cell::Secret(_) => Self::nameless(folder, Some(name)),
                Cell::Text(target) => self.expanded(folder, target),
                _ => Self::default_place(),
            },
            None => Place {
                moved_by: Some(name),
                ..self
                    .places
                    .get(folder)
                    .cloned()
                    .unwrap_or(Self::default_place())
            },
        };
        self.spend(place.path.as_ref().map_or(0, |path| path.len()), limit)?;
        self.places.insert(folder, place);
        Some(())
    }

    fn default_place() -> Place<'a> {
        Place {
            path: None,
            anchored: false,
            moved_by: None,
        }
    }

    /// Texts become paths, and an empty one leaves the folder where it was.
    fn fix(&mut self) {
        if self.fixed {
            return;
        }
        self.fixed = true;
        for place in self.places.values_mut() {
            let path = place.path.as_deref().map(tidy);
            place.path = path.filter(|path| !path.is_empty()).map(Into::into);
        }
    }

    /// What a condition of an action knows about a property. The action that
    /// moves a folder often asks first whether it has a place.
    fn known(&self, name: &str, moved: &str) -> Known<'a> {
        if !self.rows.contains_key(name) {
            return self.defaults.get(name);
        }
        if self.fixed || standard(name).is_some() {
            return Known::Filled;
        }
        match self.places.get(name) {
            Some(place) => match (&place.path, place.moved_by) {
                (Some(path), _) if !path.is_empty() => Known::Filled,
                (_, Some(_)) => Known::Unknown,
                _ => Known::Text(""),
            },
            None if name == moved => Known::Text(""),
            None => self.defaults.get(name),
        }
    }

    /// The target of an action. Other properties stay as they are written.
    fn expanded(&self, id: &str, target: &'a str) -> Place<'a> {
        let mut moved_by = None;
        let text = formatted(target, MAX_PATH, |name| {
            let name = match self.referred(name) {
                Referred::Folder(name) => name,
                Referred::Other(part) => return part,
            };
            let Some((text, by)) = self.value(name) else {
                return Part::Unknown;
            };
            moved_by = moved_by.or(by);
            Part::Text(text)
        });
        let path = match text {
            Some(text) if self.fixed => tidy(&text),
            Some(text) => text,
            None => return Self::nameless(id, moved_by),
        };
        // An empty text cancels the property and leaves the default place.
        let empty = self.fixed && path.is_empty();
        Place {
            path: (!empty).then(|| path.into()),
            anchored: true,
            moved_by,
        }
    }

    /// What stands in brackets: a folder, one character, or something else
    /// that keeps its brackets unless it is empty.
    fn referred(&self, name: &'a str) -> Referred<'a> {
        let mut chars = name.chars();
        let component = |id| self.components.get(id).filter(|_| self.fixed);
        match (chars.next(), chars.as_str()) {
            (Some('\\'), character) if character.chars().count() == 1 => {
                Referred::Other(Part::Text(character.to_owned()))
            }
            (Some('$'), id) if let Some(folder) = component(id) => Referred::Folder(folder),
            (Some(first), _) if first.is_ascii_alphabetic() || first == '_' => {
                if self.rows.contains_key(name) || standard(name).is_some() {
                    return Referred::Folder(name);
                }
                Referred::Other(match self.defaults.get(name) {
                    // The value itself says less than the name it has here.
                    Known::Text("") => Part::Text(String::new()),
                    Known::Text(_) | Known::Filled => Part::Filled,
                    Known::Unknown => Part::Unknown,
                })
            }
            // Variables of the environment, files and separators.
            _ => Referred::Other(Part::Unknown),
        }
    }

    /// Only the name of the folder is known.
    fn nameless(id: &str, moved_by: Option<&'a str>) -> Place<'a> {
        Place {
            path: Some(bracketed(id)),
            anchored: false,
            moved_by,
        }
    }

    /// The property of a folder at this moment, unless it can be anything.
    fn value(&self, name: &'a str) -> Option<(String, Option<&'a str>)> {
        if self.fixed {
            let place = self.place(name);
            let path = place.path.unwrap_or_else(|| bracketed(name));
            return Some((closed(&path), place.moved_by));
        }
        match self.places.get(name) {
            Some(place) => match (&place.path, place.moved_by) {
                (Some(path), by) => Some((path.to_string(), by)),
                (None, Some(by)) => Some((format!("[{name}]"), Some(by))),
                (None, None) => Some((String::new(), None)),
            },
            None => match (standard(name), self.defaults.get(name)) {
                (Some(name), _) => Some((format!("[{name}]\\"), None)),
                // A search or a library may have filled it by now.
                (None, Known::Text(text)) => Some((text.to_owned(), None)),
                (None, _) => None,
            },
        }
    }

    /// Walks up to a folder with a known place. The path is `None` only when
    /// no folder on the way has one.
    fn place(&self, id: &'a str) -> Place<'a> {
        let mut names = vec![];
        let mut length = 0;
        let mut current = id;
        // The nearest folder that an action may have moved.
        let mut doubt: Option<(&str, usize, &str)> = None;
        let root = loop {
            let place = self.places.get(current);
            if let Some(Place {
                path: Some(path),
                anchored,
                moved_by,
            }) = place
            {
                break Place {
                    path: Some(path.clone()),
                    anchored: *anchored,
                    moved_by: *moved_by,
                };
            }
            if let (Some(by), None) = (place.and_then(|place| place.moved_by), doubt) {
                doubt = Some((current, names.len(), by));
            }
            if let Some(name) = standard(current) {
                break Place {
                    path: Some(bracketed(name)),
                    anchored: true,
                    moved_by: None,
                };
            }
            let Some(&(parent, name)) = self.rows.get(current) else {
                break Self::nameless(current, None);
            };
            if parent.is_empty() || parent == current {
                break Self::nameless(current, None);
            }
            if !descend(name, &mut names, &mut length) {
                // A folder inside itself has no path.
                return Self::nameless(id, None);
            }
            current = parent;
        };
        let moved_by = doubt.map(|(.., by)| by).or(root.moved_by);
        let root_path = root.path.unwrap_or_else(|| bracketed(id));
        // Without a usual place only the name of the folder is known.
        let (root_path, names) = match doubt {
            Some((folder, depth, _)) if !root.anchored => (bracketed(folder), &names[..depth]),
            _ => (root_path, &names[..]),
        };
        if root_path.len() + length > MAX_PATH {
            return Self::nameless(id, moved_by);
        }
        Place {
            path: Some(joined(&root_path, names)),
            anchored: root.anchored,
            moved_by,
        }
    }
}

/// Adds the name of a folder and tells whether the path is still sane.
fn descend<'a>(name: &'a str, names: &mut Vec<&'a str>, length: &mut usize) -> bool {
    // `target:source` describes the installed name and the media name.
    let name = long(name.split(':').next().unwrap_or(name));
    *length += name.len() + 1;
    // A dot keeps the folder of the parent.
    names.push(if name == "." { "" } else { name });
    names.len() <= MAX_DEPTH && *length <= MAX_PATH
}

/// Names go from the deepest folder up.
fn joined(root: &Arc<str>, names: &[&str]) -> Arc<str> {
    let mut names = names
        .iter()
        .rev()
        .filter(|name| !name.is_empty())
        .peekable();
    if names.peek().is_none() {
        return root.clone();
    }
    let path = names.fold(root.to_string(), |path, name| join(&path, name));
    path.into()
}
