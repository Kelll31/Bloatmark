//! Files and shortcuts that a package creates, copies or removes.
use super::{
    contents::{Item, Value},
    folders::long,
    paths::Paths,
    read::{Cell, Package, Row},
};
use crate::names::fold;
use std::collections::{HashMap, HashSet};

const ON_INSTALL: i32 = 1;
const ON_UNINSTALL: i32 = 2;

pub(super) fn flags(bits: i32, names: &[(i32, &'static str)]) -> Value {
    let found = names.iter().filter(|(bit, _)| bits & bit != 0);
    Value::Codes(found.map(|(_, name)| *name).collect())
}

/// Facts that every installed thing takes from its component.
pub(super) fn component_facts(item: Item, paths: &Paths, id: &str) -> Item {
    let Some(component) = paths.component(id) else {
        return item;
    };
    let rules = flags(
        component.attributes,
        &[
            (0x8, "shared"),
            (0x10, "permanent"),
            (0x40, "transitive"),
            (0x80, "never_overwrite"),
        ],
    );
    item.maybe("condition", component.condition)
        .fact("component_rules", rules)
        .fact(
            "view",
            Value::Code(if component.is_64_bit() {
                "bits_64"
            } else {
                "bits_32"
            }),
        )
        .maybe("component_code", component.code)
}

/// The four numbers are the bytes of an MD5 digest.
fn hashes(package: &Package) -> HashMap<&str, String> {
    let digest = |row: Row| {
        ["HashPart1", "HashPart2", "HashPart3", "HashPart4"]
            .iter()
            .flat_map(|part| row.bits(part).to_le_bytes())
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    package
        .rows("MsiFileHash")
        .map(|row| (row.text("File_"), digest(row)))
        .collect()
}

pub(super) fn items(package: &Package, paths: &Paths) -> Vec<Item> {
    let hashes = hashes(package);
    let known: HashSet<_> = package.rows("File").map(|row| row.text("File")).collect();
    let files = package.rows("File");
    let files = files.map(|row| installed(row, paths, &hashes, &known));
    let copied = package.rows("DuplicateFile").map(|row| copied(row, paths));
    let moved = package.rows("MoveFile").map(|row| moved(row, paths));
    let removed = package.rows("RemoveFile").map(|row| removed(row, paths));
    let items = files.chain(copied).chain(moved).chain(removed);
    paths.counted(items).collect()
}

fn installed(
    row: Row,
    paths: &Paths,
    hashes: &HashMap<&str, String>,
    known: &HashSet<&str>,
) -> Item {
    let id = row.text("File");
    let name = long(row.text("FileName"));
    let path = paths.join(&paths.component_directory(row.text("Component_")), name);
    let version = row.text("Version");
    let attributes = flags(
        row.bits("Attributes"),
        &[
            (0x1, "read_only"),
            (0x2, "hidden"),
            (0x4, "system"),
            (0x200, "vital"),
            (0x2000, "not_compressed"),
            (0x4000, "compressed"),
        ],
    );
    let item = Item::new("install", fold(&path), path, ("File", id));
    // A folder named after the version changes the path of the same file.
    let item = Item {
        alias: Some(format!("{id}|{}", fold(name))),
        ..item
    };
    let size = row.int("FileSize").and_then(|n| u64::try_from(n).ok());
    // The version column can name another file whose version decides.
    let item = if known.contains(version) {
        item.maybe("size", size.map(Value::Bytes))
            .maybe("version_of", paths.file(version))
    } else {
        item.maybe("size", size.map(Value::Bytes))
            .fact("version", version)
    };
    let item = item
        .fact("language", row.text("Language"))
        .maybe("md5", hashes.get(id).map(String::as_str))
        .fact("attributes", attributes)
        .maybe("moved_by", paths.component_moved_by(row.text("Component_")));
    component_facts(item, paths, row.text("Component_"))
}

fn copied(row: Row, paths: &Paths) -> Item {
    let source = paths.file(row.text("File_")).unwrap_or_else(|| "?".into());
    let component = row.text("Component_");
    let folder = match row.text("DestFolder") {
        "" => paths.component_directory(component),
        id => paths.directory(id),
    };
    let name = match long(row.text("DestName")) {
        "" => source.rsplit('\\').next().unwrap_or_default(),
        name => name,
    };
    let path = paths.join(&folder, name);
    let key = ("DuplicateFile", row.text("FileKey"));
    let item = Item::new("copy", format!("copy|{}", fold(&path)), path, key).fact("from", source);
    component_facts(item, paths, component)
}

fn moved(row: Row, paths: &Paths) -> Item {
    let source = paths.join(
        &paths.directory(row.text("SourceFolder")),
        row.text("SourceName"),
    );
    let name = match long(row.text("DestName")) {
        "" => row.text("SourceName"),
        name => name,
    };
    let path = paths.join(&paths.directory(row.text("DestFolder")), name);
    let kind = if row.bits("Options") & 1 != 0 {
        "move"
    } else {
        "copy"
    };
    let key = ("MoveFile", row.text("FileKey"));
    let item = Item::new(kind, format!("move|{}", fold(&path)), path, key).fact("from", source);
    component_facts(item, paths, row.text("Component_"))
}

fn removed(row: Row, paths: &Paths) -> Item {
    let folder = paths.directory(row.text("DirProperty"));
    let (kind, path) = match long(row.text("FileName")) {
        "" => ("remove_folder", paths.copy(&folder)),
        name => ("remove", paths.join(&folder, name)),
    };
    let key = ("RemoveFile", row.text("FileKey"));
    let item = Item::new(kind, format!("remove|{}", fold(&path)), path, key);
    let when = flags(
        row.bits("InstallMode"),
        &[(ON_INSTALL, "on_install"), (ON_UNINSTALL, "on_uninstall")],
    );
    component_facts(item.fact("when", when), paths, row.text("Component_"))
}

pub(super) fn shortcuts(package: &Package, paths: &Paths) -> Vec<Item> {
    let items = package.rows("Shortcut").map(|row| shortcut(row, paths));
    paths.counted(items).collect()
}

fn shortcut(row: Row, paths: &Paths) -> Item {
    let component = row.text("Component_");
    let path = paths.join(
        &paths.directory(row.text("Directory_")),
        long(row.text("Name")),
    );
    let key = ("Shortcut", row.text("Shortcut"));
    let item = Item::new("install", fold(&path), path, key);
    let item = match row.arc("Target") {
        Some(target) if target.contains('[') => item.fact("target", &paths.formatted(target)),
        // The name of a feature marks an advertised shortcut.
        Some(feature) => item
            .maybe("target", paths.key_file(component).as_ref())
            .fact("advertised", feature),
        None => item,
    };
    let folder = match row.text("WkDir") {
        "" => None,
        id => Some(paths.directory(id)),
    };
    let window = match row.int("ShowCmd") {
        Some(3) => Some(Value::Code("maximized")),
        Some(7) => Some(Value::Code("minimized")),
        _ => None,
    };
    let number = |column| match row.cell(column) {
        Cell::Int(n) if *n != 0 => Some(n.to_string()),
        _ => None,
    };
    let formatted = |column| row.arc(column).map(|text| paths.formatted(text));
    let item = item
        .maybe("arguments", formatted("Arguments").as_ref())
        .fact("description", row.text("Description"))
        .maybe("folder", folder.as_ref())
        .fact("icon", row.text("Icon_"))
        .maybe("icon_index", number("IconIndex"))
        .maybe("hotkey", number("Hotkey"))
        .maybe("window", window)
        .maybe("moved_by", paths.moved_by(row.text("Directory_")));
    component_facts(item, paths, component)
}
