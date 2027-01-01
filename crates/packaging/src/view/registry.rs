//! Registry values that a package writes or removes itself. Values created by
//! `Class`, `ProgId` and similar tables are listed with those tables.
use super::{
    contents::{Item, Value},
    files::component_facts,
    paths::Paths,
    read::{Cell, Package, Row},
};
use crate::names::fold;
use std::sync::Arc;

pub(super) fn items(package: &Package, paths: &Paths) -> Vec<Item> {
    let scope = package.property_text("ALLUSERS");
    let written = package
        .rows("Registry")
        .map(|row| written(row, paths, scope));
    let removed = package.rows("RemoveRegistry");
    let removed = removed.map(|row| cleared(row, paths, scope));
    paths.counted(written.chain(removed)).collect()
}

/// Root -1 follows the kind of installation.
fn root(number: i32, scope: &str) -> &'static str {
    match (number, scope) {
        (-1, "1") => "HKLM",
        (-1, "") => "HKCU",
        (-1, _) => "HKLM/HKCU",
        (0, _) => "HKCR",
        (1, _) => "HKCU",
        (2, _) => "HKLM",
        (3, _) => "HKU",
        _ => "?",
    }
}

struct Place {
    /// The key as the computer has it: 32-bit programs see their own one.
    identity: String,
    /// The same row in a package for other users or another platform.
    alias: String,
    title: String,
}

impl Place {
    fn item(self, kind: &'static str, source: (&str, &str)) -> Item {
        Item {
            alias: Some(self.alias),
            ..Item::new(kind, self.identity, self.title, source)
        }
    }
}

fn place(row: Row, paths: &Paths, scope: &str, name: &str, operation: &str) -> Place {
    let component = paths.component(row.text("Component_"));
    let wide = component.is_some_and(|component| component.is_64_bit());
    let number = row.int("Root").unwrap_or(i32::MIN);
    let key = row.arc("Key").map(|key| paths.formatted(key));
    let key = key.as_deref().unwrap_or_default().trim_end_matches('\\');
    let shown = if name.is_empty() { "@" } else { name };
    let root = root(number, scope);
    // A key cannot contain a line break, so the parts never mix.
    let written = format!("{}\n{}", fold(key), fold(name));
    Place {
        identity: format!("{written}\n{root}\n{wide}\n{operation}"),
        alias: format!("{written}\n{number}\n{operation}"),
        title: match operation {
            "key" | "remove_key" => format!("{root}\\{key}"),
            _ => format!("{root}\\{key} → {shown}"),
        },
    }
}

fn written(row: Row, paths: &Paths, scope: &str) -> Item {
    let empty = matches!(row.cell("Value"), Cell::Null);
    let source = ("Registry", row.text("Registry"));
    let name = row.arc("Name").map(|name| paths.formatted(name));
    let name = name.as_deref().unwrap_or_default();
    let whole_key = match name {
        "+" => Some("create_key"),
        "-" => Some("remove_key_on_uninstall"),
        "*" => Some("create_and_remove_key"),
        _ => None,
    };
    let item = match whole_key.filter(|_| empty) {
        Some(kind) => {
            let place = place(row, paths, scope, "", "key");
            place.item(kind, source)
        }
        None => {
            let place = place(row, paths, scope, name, "value");
            let (kind, value) = value(row.arc("Value").map(|text| paths.formatted(text)));
            place
                .item("install", source)
                .fact("type", Value::Code(kind))
                .fact("value", &value)
        }
    };
    component_facts(item, paths, row.text("Component_"))
}

fn cleared(row: Row, paths: &Paths, scope: &str) -> Item {
    let source = ("RemoveRegistry", row.text("RemoveRegistry"));
    let name = row.arc("Name").map(|name| paths.formatted(name));
    let name = name.as_deref().unwrap_or_default();
    let item = if name == "-" {
        place(row, paths, scope, "", "remove_key").item("remove_key", source)
    } else {
        place(row, paths, scope, name, "remove").item("remove", source)
    };
    component_facts(item, paths, row.text("Component_"))
}

/// The type is written at the beginning of the text.
fn value(text: Option<Arc<str>>) -> (&'static str, Arc<str>) {
    let Some(text) = text else {
        return ("reg_sz", "".into());
    };
    if text.contains("[~]") {
        return ("reg_multi_sz", text);
    }
    let Some(rest) = text.strip_prefix('#') else {
        return ("reg_sz", text);
    };
    match rest.chars().next() {
        Some('x' | 'X') => ("reg_binary", rest[1..].into()),
        Some('%') => ("reg_expand_sz", rest[1..].into()),
        // A doubled sign stands for the sign itself.
        Some('#') => ("reg_sz", rest.into()),
        _ => ("reg_dword", rest.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prefix_of_a_value_selects_its_type() {
        for (stored, kind, shown) in [
            ("text", "reg_sz", "text"),
            ("##1", "reg_sz", "#1"),
            ("#1", "reg_dword", "1"),
            ("#-1", "reg_dword", "-1"),
            ("#x00FF", "reg_binary", "00FF"),
            ("#%%PATH%", "reg_expand_sz", "%PATH%"),
            ("a[~]b", "reg_multi_sz", "a[~]b"),
            ("[~]", "reg_multi_sz", "[~]"),
            ("#", "reg_dword", ""),
        ] {
            let (found, text) = value(Some(stored.into()));
            assert_eq!((found, &*text), (kind, shown), "{stored}");
        }
        assert_eq!(value(None).0, "reg_sz");
    }
}
