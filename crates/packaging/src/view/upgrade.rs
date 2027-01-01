//! Which installed versions a package looks for.
use super::{
    contents::{Item, Value},
    files::flags,
    paths::Paths,
    read::{Package, Row},
};

pub(super) const DETECT_ONLY: i32 = 0x2;
pub(super) const MIN_INCLUSIVE: i32 = 0x100;
pub(super) const MAX_INCLUSIVE: i32 = 0x200;
pub(super) const LANGUAGES_EXCLUDED: i32 = 0x400;
pub(super) const EXECUTE: &str = "InstallExecuteSequence";
pub(super) const REMOVE: &str = "RemoveExistingProducts";
pub(super) const FIND: &str = "FindRelatedProducts";

pub(super) fn position(package: &Package, table: &str, action: &str) -> Option<i32> {
    let mut rows = package.rows(table);
    let row = rows.find(|row| row.text("Action") == action)?;
    scheduled(row)
}

/// Negative numbers are the screens at the end of setup.
pub(super) fn scheduled(row: Row) -> Option<i32> {
    row.int("Sequence").filter(|n| *n > 0)
}

/// When the old version goes away, relative to the new files.
fn removal(package: &Package) -> &'static str {
    let at = |action| position(package, EXECUTE, action);
    let Some(remove) = at(REMOVE) else {
        return "never";
    };
    let after = |action| at(action).is_some_and(|n| remove > n);
    if after("InstallFinalize") {
        "after_new_installed"
    } else if after("InstallExecute") || after("InstallExecuteAgain") {
        "after_new_files"
    } else if after("InstallInitialize") {
        "before_new_files"
    } else if after("InstallValidate") {
        "before_transaction"
    } else {
        "unknown"
    }
}

fn range(row: Row) -> String {
    let bits = row.bits("Attributes");
    let bound = |column, inclusive, [closed, open]: [&str; 2]| match row.text(column) {
        "" => None,
        version if bits & inclusive != 0 => Some(format!("{closed} {version}")),
        version => Some(format!("{open} {version}")),
    };
    let low = bound("VersionMin", MIN_INCLUSIVE, ["≥", ">"]);
    let high = bound("VersionMax", MAX_INCLUSIVE, ["≤", "<"]);
    let text = [low, high].into_iter().flatten().collect::<Vec<_>>();
    if text.is_empty() {
        "*".into()
    } else {
        text.join(", ")
    }
}

pub(super) fn items(package: &Package, paths: &Paths) -> Vec<Item> {
    let own = package.property_text("UpgradeCode");
    let rules = package.rows("Upgrade").map(|row| {
        let bits = row.bits("Attributes");
        let code = row.text("UpgradeCode");
        let property = row.text("ActionProperty");
        let kind = if bits & DETECT_ONLY != 0 {
            "detect"
        } else {
            "replace"
        };
        let whose = if code.eq_ignore_ascii_case(own) {
            "this_product"
        } else {
            "other_product"
        };
        let languages = if bits & LANGUAGES_EXCLUDED != 0 {
            "except_languages"
        } else {
            "only_languages"
        };
        let rules = flags(
            bits,
            &[(0x1, "keeps_features"), (0x4, "ignores_removal_errors")],
        );
        let identity = format!("{}\n{property}", code.to_uppercase());
        Item::new(kind, identity, range(row), ("Upgrade", property))
            .fact("applies_to", Value::Code(whose))
            .fact("upgrade_code", code)
            .fact(languages, row.text("Language"))
            .fact("rules", rules)
            .fact("removes_features", row.text("Remove"))
            .fact("property", property)
    });
    let mut items: Vec<_> = paths.counted(rules).collect();
    if !items.is_empty() || position(package, EXECUTE, REMOVE).is_some() {
        let mut rows = package.rows(EXECUTE);
        let row = rows.find(|row| row.text("Action") == REMOVE);
        let title = Value::Code("old_version_removal");
        items.push(
            Item::new("schedule", REMOVE, title, (EXECUTE, REMOVE))
                .fact("when", Value::Code(removal(package)))
                .fact("condition", row.map_or("", |row| row.text("Condition"))),
        );
    }
    items
}
