//! Where a component lands, and what a reference to it means. Folders that
//! Windows or the user chooses at install time stay in brackets, for example
//! `[ProgramFiles64Folder]`.
use super::{
    contents::Item,
    folders::{Folder, closed, folders, join, long, standard},
    formatted::{Part, formatted},
    read::Package,
};
use std::{cell::Cell, collections::HashMap, sync::Arc};

/// Paths of all rows together. Every row can repeat one long path, so the
/// size of the file does not limit them.
const MAX_PATHS: usize = 64 * 1024 * 1024;

/// Texts of all items together. Every row can repeat the condition of its
/// component, and each of them is written into a report. The largest of 351
/// real packages has 5 MiB.
const MAX_ITEMS: usize = 64 * 1024 * 1024;

/// Longer texts are shown as stored, without replacing references.
const MAX_FORMATTED: usize = 64 * 1024;

const COMPONENT_64_BIT: i32 = 256;

/// Where the folders of a package lie when nothing moves them. Empty when
/// their paths exceed the limit, which `Contents` refuses before.
pub(crate) fn directories(package: &Package) -> HashMap<&str, Arc<str>> {
    let folders = folders(package, MAX_PATHS).unwrap_or_default();
    let places = folders.into_iter();
    places.map(|(id, folder)| (id, folder.path)).collect()
}

pub(super) struct Component<'a> {
    pub directory: &'a str,
    pub attributes: i32,
    pub condition: Option<&'a Arc<str>>,
    pub code: Option<&'a Arc<str>>,
    pub key_path: &'a str,
}

impl Component<'_> {
    pub(super) fn is_64_bit(&self) -> bool {
        self.attributes & COMPONENT_64_BIT != 0
    }
}

pub(super) struct Paths<'a> {
    folders: HashMap<&'a str, Folder<'a>>,
    components: HashMap<&'a str, Component<'a>>,
    files: HashMap<&'a str, (&'a str, &'a str)>,
    /// Length of the paths that were handed out.
    spent: Cell<usize>,
    /// Length of the items that were made.
    shown: Cell<usize>,
}

impl<'a> Paths<'a> {
    /// `None` when the paths of the folders alone exceed the limit.
    pub(super) fn new(package: &'a Package) -> Option<Self> {
        let mut paths = Self {
            folders: folders(package, MAX_PATHS)?,
            components: HashMap::new(),
            files: HashMap::new(),
            spent: Cell::new(0),
            shown: Cell::new(0),
        };
        for row in package.rows("Component") {
            let component = Component {
                directory: row.text("Directory_"),
                attributes: row.bits("Attributes"),
                condition: row.arc("Condition"),
                code: row.arc("ComponentId"),
                key_path: row.text("KeyPath"),
            };
            paths.components.insert(row.text("Component"), component);
        }
        for row in package.rows("File") {
            let place = (row.text("Component_"), long(row.text("FileName")));
            paths.files.insert(row.text("File"), place);
        }
        Some(paths)
    }

    /// The texts take too much memory, and some of them were left out.
    pub(super) fn exceeded(&self) -> bool {
        self.spent.get() > MAX_PATHS || self.shown.get() > MAX_ITEMS
    }

    /// Ends the list when its texts exceed the limit.
    pub(super) fn counted(&self, items: impl Iterator<Item = Item>) -> impl Iterator<Item = Item> {
        items.take_while(|item| {
            let shown = self.shown.get().saturating_add(item.length());
            self.shown.set(shown);
            !self.exceeded()
        })
    }

    fn spend(&self, length: usize) -> bool {
        self.spent.set(self.spent.get().saturating_add(length));
        !self.exceeded()
    }

    pub(super) fn join(&self, folder: &str, name: &str) -> String {
        match self.spend(folder.len() + name.len()) {
            true => join(folder, name),
            false => String::new(),
        }
    }

    /// A copy of a path of its own.
    pub(super) fn copy(&self, path: &str) -> String {
        match self.spend(path.len()) {
            true => path.to_owned(),
            false => String::new(),
        }
    }

    pub(super) fn component(&self, id: &str) -> Option<&Component<'a>> {
        self.components.get(id)
    }

    /// A folder that is not in the table is a property set at install time.
    pub(super) fn directory(&self, id: &str) -> Arc<str> {
        match self.folders.get(id) {
            Some(folder) => folder.path.clone(),
            None => format!("[{id}]").into(),
        }
    }

    /// Action that can move this folder.
    pub(super) fn moved_by(&self, id: &str) -> Option<&'a str> {
        self.folders.get(id)?.moved_by
    }

    pub(super) fn component_moved_by(&self, id: &str) -> Option<&'a str> {
        self.moved_by(self.component(id)?.directory)
    }

    pub(super) fn component_directory(&self, id: &str) -> Arc<str> {
        match self.component(id) {
            Some(component) => self.directory(component.directory),
            None => "?".into(),
        }
    }

    pub(super) fn file(&self, id: &str) -> Option<String> {
        let (component, name) = self.files.get(id)?;
        Some(self.join(&self.component_directory(component), name))
    }

    /// The file or folder that represents a component.
    pub(super) fn key_file(&self, component: &str) -> Option<Arc<str>> {
        let found = self.component(component)?;
        if found.key_path.is_empty() {
            return Some(self.directory(found.directory));
        }
        self.file(found.key_path).map(Into::into)
    }

    /// Replaces references to files and folders of this package, because
    /// their generated names differ between two builds. Other properties
    /// are only known during installation and stay as they are.
    pub(super) fn formatted(&self, text: &Arc<str>) -> Arc<str> {
        if text.len() > MAX_FORMATTED || !text.contains(['[', '{']) {
            return text.clone();
        }
        let found = formatted(text, MAX_FORMATTED, |name| {
            match self.reference(name) {
                Some(text) => Part::Text(text),
                // One character, written as `[\\x]`.
                None if name.starts_with('\\') => Part::Filled,
                None => Part::Unknown,
            }
        });
        match found {
            Some(found) if self.spend(found.len()) => found.into(),
            _ => text.clone(),
        }
    }

    fn reference(&self, name: &str) -> Option<String> {
        let mut chars = name.chars();
        match chars.next()? {
            '#' | '!' => self.file(chars.as_str()),
            '$' => {
                let component = self.component(chars.as_str())?;
                Some(closed(&self.directory(component.directory)))
            }
            // The same text whether or not the package names the folder.
            _ => match (self.folders.get(name), standard(name)) {
                (Some(folder), _) => Some(closed(&folder.path)),
                (None, Some(name)) => Some(format!("[{name}]\\")),
                (None, None) => None,
            },
        }
    }
}
