//! Values that the author asked Windows to keep out of its log, and
//! everything that is stored as a password.
use super::{
    actions::{HIDDEN_TARGET, SET_FOLDER, SET_PROPERTY, TYPE_MASK, names_function},
    read::{Cell, Table},
};
use std::collections::{BTreeMap, HashSet};

pub(super) fn hide_secrets(tables: &mut BTreeMap<String, Table>) {
    tables.values_mut().for_each(hide_passwords);
    let hidden = tables.get_mut("Property").map(hide_properties);
    let hidden = hidden.unwrap_or_default();
    if let Some(table) = tables.get_mut("CustomAction") {
        hide_targets(table, &hidden);
    }
    if !hidden.is_empty() {
        hide_window_values(tables, &hidden);
    }
}

fn hide_passwords(table: &mut Table) {
    let password = |name: &str| name.to_ascii_lowercase().ends_with("password");
    let columns: Vec<_> = table
        .columns
        .iter()
        .map(|column| !column.key && password(&column.name))
        .collect();
    if !columns.contains(&true) {
        return;
    }
    for row in &mut table.rows {
        let cells = row.iter_mut().zip(&columns);
        cells
            .filter(|(_, is_password)| **is_password)
            .for_each(|(cell, _)| hide(cell));
    }
}

fn hide(cell: &mut Cell) {
    if let Cell::Text(text) = cell
        && literal(text)
    {
        *cell = Cell::Secret(text.clone());
    }
}

/// A list of references to properties says nothing about their values.
fn literal(text: &str) -> bool {
    let mut rest = text;
    let mut references = 0;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((name, tail)) = after.split_once(']') else {
            return true;
        };
        // `[\x]` is the character itself.
        if name.is_empty() || name.starts_with('\\') || !separators(before) {
            return true;
        }
        references += 1;
        rest = tail;
    }
    references == 0 || !separators(rest)
}

fn separators(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ';' | ',' | '|' | ' '))
}

/// Hides the values and returns the names of the hidden properties.
fn hide_properties(table: &mut Table) -> HashSet<String> {
    let hidden: HashSet<String> = table
        .rows
        .iter()
        .filter_map(|row| match row.as_slice() {
            [Cell::Text(name), Cell::Text(value), ..] if &**name == "MsiHiddenProperties" => {
                Some(value)
            }
            _ => None,
        })
        .flat_map(|list| list.split(';').map(|name| name.trim().to_owned()))
        .filter(|name| !name.is_empty())
        .collect();
    for row in &mut table.rows {
        if let [Cell::Text(name), value, ..] = row.as_mut_slice()
            && hidden.contains(&**name)
            && let Cell::Text(text) = value
        {
            *value = Cell::Secret(text.clone());
        }
    }
    hidden
}

/// An action can assign a hidden property or have a hidden command line.
fn hide_targets(table: &mut Table, hidden: &HashSet<String>) {
    for row in &mut table.rows {
        // Action, Type, Source, Target.
        let [_, Cell::Int(kind), source, target, ..] = row.as_mut_slice() else {
            continue;
        };
        let assigns = matches!(source, Cell::Text(name)
            if matches!(*kind & TYPE_MASK, SET_PROPERTY | SET_FOLDER) && hidden.contains(&**name));
        if assigns || (*kind & HIDDEN_TARGET != 0 && !names_function(*kind)) {
            hide(target);
        }
    }
}

/// Buttons, lists and boxes of the setup window that fill a hidden property.
fn hide_window_values(tables: &mut BTreeMap<String, Table>, hidden: &HashSet<String>) {
    let own = |name: &str| hidden.contains(name);
    let assigned = |event: &str| {
        let name = event.strip_prefix('[').and_then(|e| e.strip_suffix(']'));
        name.is_some_and(own)
    };
    let mut cover = |table: &str, by: &str, of: &str, matches: &dyn Fn(&str) -> bool| {
        let Some(table) = tables.get_mut(table) else {
            return;
        };
        let at = |name: &str| table.columns.iter().position(|c| &*c.name == name);
        let (Some(by), Some(of)) = (at(by), at(of)) else {
            return;
        };
        for row in &mut table.rows {
            if matches!(row.get(by), Some(Cell::Text(name)) if matches(name))
                && let Some(cell) = row.get_mut(of)
            {
                hide(cell);
            }
        }
    };
    cover("ControlEvent", "Event", "Argument", &assigned);
    for table in ["CheckBox", "RadioButton", "ComboBox", "ListBox", "ListView"] {
        cover(table, "Property", "Value", &own);
    }
}
