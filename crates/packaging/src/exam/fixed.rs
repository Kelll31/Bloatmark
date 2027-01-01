//! What is known about the values in a package before it is installed: its
//! own properties that nothing changes, and the installer parameters.
use crate::view::{Contents, directories, tidy};
use std::collections::{HashMap, HashSet};

pub(super) struct Fixed {
    values: HashMap<String, String>,
    /// Folders of the package that a parameter moved, with a separator at
    /// the end. A folder comes before the one that it lies in.
    moved: Vec<(String, String)>,
}

/// Properties that get their values during the installation.
fn changing(contents: &Contents) -> HashSet<&str> {
    let package = &contents.package;
    let set = package.pairs("CustomAction", "Source", "Action");
    let found = package.pairs("AppSearch", "Property", "Signature_");
    set.chain(found).map(|(name, _)| name).collect()
}

/// Replaces the references in square brackets that have a value.
pub(super) fn fill<'a>(text: &str, value: impl Fn(&str) -> Option<&'a str>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('[') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(']').unwrap_or(0);
        match rest.get(1..end).and_then(&value) {
            Some(value) => {
                out.push_str(value);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('[');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

fn closed(path: &str) -> String {
    format!("{}\\", tidy(path).trim_end_matches('\\'))
}

impl Fixed {
    /// Parameters are written as `NAME=value`.
    pub fn new(contents: &Contents, parameters: &[String]) -> Self {
        let changing = changing(contents);
        let own = contents.package.pairs("Property", "Property", "Value");
        let own = own.filter(|(name, value)| !changing.contains(name) && !value.is_empty());
        let given = || parameters.iter().filter_map(|one| one.split_once('='));
        let values: HashMap<_, _> = own.chain(given()).collect();
        let places = match parameters.is_empty() {
            true => HashMap::new(),
            false => directories(&contents.package),
        };
        // The old path is compared with texts that were filled before.
        let known = |name: &str| values.get(name).filter(|_| !places.contains_key(name));
        let old = |path: &str| closed(&fill(path, |name| known(name).copied()));
        let moved = given().filter(|(_, value)| !value.is_empty());
        let moved = moved.filter_map(|(name, value)| Some((places.get(name)?, value)));
        let mut moved: Vec<_> = moved.map(|(path, new)| (old(path), closed(new))).collect();
        moved.sort_by_key(|(old, _)| std::cmp::Reverse(old.len()));
        let values = values.into_iter();
        Self {
            values: values
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            moved,
        }
    }

    fn fill(&self, text: &str) -> String {
        fill(text, |name| self.values.get(name).map(String::as_str))
    }

    /// A text that can mention folders, such as the name of a registry value.
    pub fn text(&self, text: &str) -> String {
        let moved = self.moved.iter();
        moved.fold(self.fill(text), |text, (old, new)| text.replace(old, new))
    }

    pub fn path(&self, path: &str) -> String {
        let path = tidy(&self.fill(path));
        let mut moved = self.moved.iter();
        let found = moved.find_map(|(old, new)| Some(format!("{new}{}", path.strip_prefix(old)?)));
        found.unwrap_or(path)
    }
}
