//! What a package runs during installation besides copying files, and what
//! can stop or restart it.
use super::{
    contents::{Item, Value},
    files::flags,
    paths::Paths,
    read::{Cell, Package, Row},
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Table, label of the position, label of the condition.
const SEQUENCES: [(&str, &str, &str); 5] = [
    ("InstallUISequence", "ui_sequence", "ui_condition"),
    (
        "InstallExecuteSequence",
        "install_sequence",
        "install_condition",
    ),
    ("AdminUISequence", "admin_ui_sequence", "admin_ui_condition"),
    ("AdminExecuteSequence", "admin_sequence", "admin_condition"),
    (
        "AdvtExecuteSequence",
        "advertise_sequence",
        "advertise_condition",
    ),
];
/// Built-in actions that change how the whole installation behaves.
const NOTABLE: [&str; 3] = ["ScheduleReboot", "ForceReboot", "DisableRollback"];

/// The lower bits tell what an action does.
pub(super) const TYPE_MASK: i32 = 0x3F;
pub(super) const STOP_WITH_ERROR: i32 = 19;
pub(super) const SET_FOLDER: i32 = 35;
pub(super) const SET_PROPERTY: i32 = 51;
pub(super) const HIDDEN_TARGET: i32 = 0x2000;

const IGNORE_EXIT: i32 = 0x40;
const ASYNC: i32 = 0x80;
const ROLLBACK: i32 = 0x100;
const COMMIT: i32 = 0x200;
/// Both bits together have a meaning of their own.
const CLIENT_REPEAT: i32 = ROLLBACK | COMMIT;
const IN_SCRIPT: i32 = 0x400;
const NO_IMPERSONATE: i32 = 0x800;
const USER_ON_TERMINAL_SERVER: i32 = 0x4000;

type Places<'a> = HashMap<&'a str, Vec<(usize, Row<'a>)>>;

fn places(package: &Package) -> Places<'_> {
    let mut places = Places::new();
    for (i, (table, ..)) in SEQUENCES.iter().enumerate() {
        for row in package.rows(table) {
            // The name is the key of the table, so a second row is damage.
            let found = places.entry(row.text("Action")).or_default();
            if found.last().is_none_or(|(table, _)| *table != i) {
                found.push((i, row));
            }
        }
    }
    places
}

pub(super) fn items(package: &Package, paths: &Paths) -> Vec<Item> {
    let places = places(package);
    let buttons: HashSet<_> = package
        .rows("ControlEvent")
        .filter(|row| row.text("Event") == "DoAction")
        .map(|row| row.text("Argument"))
        .collect();
    let position = |name: &str| {
        let found = places.get(name).into_iter().flatten();
        found
            .filter_map(|(i, row)| (SEQUENCES[*i].0 == "InstallExecuteSequence").then_some(*row))
            .find_map(|row| row.int("Sequence"))
            .unwrap_or(i32::MAX)
    };
    let checks = package.rows("LaunchCondition").map(|row| {
        let condition = row.text("Condition");
        Item::new(
            "check",
            condition,
            condition,
            ("LaunchCondition", condition),
        )
        .maybe("message", row.arc("Description"))
    });
    let custom = package.rows("CustomAction").map(|row| {
        let name = row.text("Action");
        let item = scheduled(custom(row, package, paths), places.get(name));
        match (places.contains_key(name), buttons.contains(name)) {
            (_, true) => item.fact("started_by", Value::Code("button")),
            (false, false) => item.fact("started_by", Value::Code("not_scheduled")),
            (true, false) => item,
        }
    });
    let built_in = NOTABLE.iter().filter_map(|name| {
        let found = places.get(name)?;
        let source = (SEQUENCES[found.first()?.0].0, *name);
        let item = Item::new("built_in", *name, *name, source);
        Some(scheduled(item, Some(found)))
    });
    let mut items: Vec<_> = paths
        .counted(checks.chain(custom).chain(built_in))
        .collect();
    let position = |item: &Item| match item.kind {
        "check" => i32::MIN,
        _ => position(&item.identity),
    };
    items.sort_by_cached_key(|item| (position(item), item.identity.clone()));
    items
}

fn scheduled(item: Item, places: Option<&Vec<(usize, Row)>>) -> Item {
    places.into_iter().flatten().fold(item, |item, (i, row)| {
        let (_, position, condition) = SEQUENCES[*i];
        // A negative number runs when the installation ends, not in order.
        let number = match row.int("Sequence") {
            Some(-1) => Value::Code("after_success"),
            Some(-2) => Value::Code("after_cancel"),
            Some(-3) => Value::Code("after_error"),
            Some(-4) => Value::Code("after_suspend"),
            // An empty or zero number switches the action off.
            None | Some(0) => Value::Code("disabled"),
            Some(n) => n.to_string().into(),
        };
        item.fact(position, number)
            .maybe(condition, row.arc("Condition"))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum From {
    Binary,
    File,
    Directory,
    Property,
    Inline,
}

/// Meaning of the lower six bits of the type.
fn decode(kind: i32) -> Option<(&'static str, From)> {
    Some(match kind & TYPE_MASK {
        1 => ("run_library", From::Binary),
        2 => ("run_program", From::Binary),
        5 => ("run_jscript", From::Binary),
        6 => ("run_vbscript", From::Binary),
        7 => ("nested_install", From::Inline),
        17 => ("run_library", From::File),
        18 => ("run_program", From::File),
        STOP_WITH_ERROR => ("stop_with_error", From::Inline),
        21 => ("run_jscript", From::File),
        22 => ("run_vbscript", From::File),
        23 | 39 => ("nested_install", From::Inline),
        34 => ("run_program", From::Directory),
        SET_FOLDER => ("set_folder", From::Directory),
        37 => ("run_jscript", From::Inline),
        38 => ("run_vbscript", From::Inline),
        50 => ("run_program", From::Property),
        SET_PROPERTY => ("set_property", From::Property),
        53 => ("run_jscript", From::Property),
        54 => ("run_vbscript", From::Property),
        _ => return None,
    })
}

/// The target is the name of a function and not a value.
pub(super) fn names_function(kind: i32) -> bool {
    matches!(kind & TYPE_MASK, 1 | 5 | 6 | 17 | 21 | 22 | 53 | 54)
}

/// Code that runs outside the script can assign any property.
pub(super) fn runs_code(kind: i32) -> bool {
    let code =
        |(name, _): (&str, _)| matches!(name, "run_library" | "run_jscript" | "run_vbscript");
    kind & IN_SCRIPT == 0 && decode(kind).is_some_and(code)
}

fn custom(row: Row, package: &Package, paths: &Paths) -> Item {
    let name = row.text("Action");
    let number = row.bits("Type");
    let source = ("CustomAction", name);
    let Some((kind, from)) = decode(number) else {
        return Item::new("unknown_action", name, name, source)
            .fact("action_type", number.to_string())
            .fact("source", row.text("Source"))
            .maybe("target", row.arc("Target"));
    };
    let item = origin(
        Item::new(kind, name, name, source),
        row,
        from,
        package,
        paths,
    );
    let item = match row.cell("Target") {
        Cell::Secret(text) => item.fact("target", Value::Secret(text.clone())),
        _ => item.maybe("target", target(row, kind, paths).as_ref()),
    };
    // These two only set a value, so nothing runs with other rights.
    if matches!(kind, "set_property" | "set_folder" | "stop_with_error") {
        return item.fact("action_type", number.to_string());
    }
    item.fact("runs", Value::Code(moment(number)))
        .fact("action_flags", action_flags(number))
        .fact("action_type", number.to_string())
}

/// Scripts are shown as written, everything else is formatted text.
fn target(row: Row, kind: &str, paths: &Paths) -> Option<Arc<str>> {
    let text = row.arc("Target")?;
    Some(match kind {
        "run_jscript" | "run_vbscript" => text.clone(),
        _ => paths.formatted(text),
    })
}

fn origin(item: Item, row: Row, from: From, package: &Package, paths: &Paths) -> Item {
    let source = row.text("Source");
    match from {
        From::Binary => {
            let stream = package.streams.get(&format!("Binary.{source}"));
            item.fact("embedded", source)
                .maybe("embedded_sha256", stream.map(|stream| &stream.sha256))
        }
        From::File => item.fact(
            "program",
            paths.file(source).unwrap_or_else(|| source.to_owned()),
        ),
        From::Directory => item.fact("folder", &paths.directory(source)),
        From::Property => item.fact("property", source),
        From::Inline => item.fact("source", source),
    }
}

fn moment(kind: i32) -> &'static str {
    if kind & IN_SCRIPT == 0 {
        "immediate"
    } else if kind & ROLLBACK != 0 {
        "rollback"
    } else if kind & COMMIT != 0 {
        "commit"
    } else {
        "deferred"
    }
}

fn action_flags(kind: i32) -> Value {
    let mut known = vec![
        (IGNORE_EXIT, "ignores_errors"),
        (
            ASYNC,
            // Windows checks the result at the end, unless it ignores it.
            if kind & IGNORE_EXIT == 0 {
                "waits_at_end"
            } else {
                "does_not_wait"
            },
        ),
        (0x1000, "script_64"),
        (HIDDEN_TARGET, "hidden_in_log"),
    ];
    // The same bits mean something else for an action outside the script.
    if kind & IN_SCRIPT != 0 {
        // Without impersonation, the flag for terminal servers does nothing.
        known.push(match kind & NO_IMPERSONATE {
            0 => (USER_ON_TERMINAL_SERVER, "terminal_server"),
            _ => (NO_IMPERSONATE, "installer_rights"),
        });
    } else if kind & CLIENT_REPEAT == CLIENT_REPEAT {
        known.push((CLIENT_REPEAT, "only_after_window"));
    } else {
        known.push((ROLLBACK, "first_sequence_only"));
        known.push((COMMIT, "once_per_process"));
    }
    flags(kind, &known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_type_tells_what_runs_when_and_with_which_rights() {
        // Values from the Windows Installer reference.
        for (number, kind, runs, flags) in [
            (1, "run_library", "immediate", vec![]),
            (51, "set_property", "immediate", vec![]),
            (3073, "run_library", "deferred", vec!["installer_rights"]),
            (
                3393,
                "run_library",
                "rollback",
                vec!["ignores_errors", "installer_rights"],
            ),
            (3585, "run_library", "commit", vec!["installer_rights"]),
            (1042, "run_program", "deferred", vec![]),
            (17409, "run_library", "deferred", vec!["terminal_server"]),
            (19457, "run_library", "deferred", vec!["installer_rights"]),
            (
                226,
                "run_program",
                "immediate",
                vec!["ignores_errors", "does_not_wait"],
            ),
            (162, "run_program", "immediate", vec!["waits_at_end"]),
            (257, "run_library", "immediate", vec!["first_sequence_only"]),
            (513, "run_library", "immediate", vec!["once_per_process"]),
            (769, "run_library", "immediate", vec!["only_after_window"]),
        ] {
            assert_eq!(decode(number).map(|found| found.0), Some(kind), "{number}");
            assert_eq!(moment(number), runs, "{number}");
            assert_eq!(action_flags(number), Value::Codes(flags), "{number}");
        }
        assert!(decode(0).is_none());
    }
}
