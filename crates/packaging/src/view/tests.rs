use super::*;
use msi::{Column as Spec, Insert, PackageType, Value as Raw};
use std::{
    io::{Cursor, Write},
    path::PathBuf,
};
use tempfile::TempDir;

mod input;

pub(crate) type Db = msi::Package<Cursor<Vec<u8>>>;

fn text(s: &str) -> Raw {
    if s.is_empty() {
        Raw::Null
    } else {
        Raw::Str(s.into())
    }
}

/// `*` marks a key, `#` a number and `@` a stream. Cells are divided by `¦`.
pub(crate) fn add(db: &mut Db, table: &str, columns: &str, rows: &[&str]) {
    let columns: Vec<_> = columns
        .split_whitespace()
        .map(|name| {
            let clean = name.trim_end_matches(['*', '#', '@']);
            let spec = if name.contains('*') {
                Spec::build(clean).primary_key()
            } else {
                Spec::build(clean).nullable()
            };
            match name {
                name if name.contains('#') => (spec.int32(), '#'),
                name if name.contains('@') => (spec.binary(), '@'),
                _ => (spec.string(0), ' '),
            }
        })
        .collect();
    let kinds: Vec<_> = columns.iter().map(|(_, kind)| *kind).collect();
    db.create_table(table, columns.into_iter().map(|(spec, _)| spec).collect())
        .unwrap();
    for row in rows {
        let cells: Vec<_> = row.split('¦').map(str::trim).collect();
        assert_eq!(cells.len(), kinds.len(), "{table}: {row}");
        let cells = cells.iter().zip(&kinds).map(|(cell, kind)| match kind {
            '#' if !cell.is_empty() => Raw::Int(cell.parse().unwrap()),
            '@' => Raw::Binary,
            _ => text(cell),
        });
        db.insert_rows(Insert::into(table).row(cells.collect()))
            .unwrap();
    }
}

struct Sample {
    version: &'static str,
    product: &'static str,
    scope: &'static str,
    folder: &'static str,
    file_id: &'static str,
    file_version: &'static str,
    port: &'static str,
    remove_at: &'static str,
    extra: bool,
}

const OLD: Sample = Sample {
    version: "1.2.0",
    product: "{11111111-1111-1111-1111-111111111111}",
    scope: "1",
    folder: "Tool",
    file_id: "main.exe",
    file_version: "1.2.0.0",
    port: "#8080",
    remove_at: "1450",
    extra: false,
};
const NEW: Sample = Sample {
    version: "1.3.0",
    product: "{22222222-2222-2222-2222-222222222222}",
    file_version: "1.3.0.0",
    port: "#9090",
    extra: true,
    ..OLD
};

fn product(db: &mut Db, s: &Sample) {
    add(
        db,
        "Property",
        "Property* Value",
        &[
            "ProductName¦Tool",
            "Manufacturer¦Example",
            &format!("ProductVersion¦{}", s.version),
            &format!("ProductCode¦{}", s.product),
            "UpgradeCode¦{AAAAAAAA-0000-0000-0000-000000000001}",
            "ProductLanguage¦1033",
            &format!("ALLUSERS¦{}", s.scope),
            "MsiHiddenProperties¦TOKEN;OTHER",
            "TOKEN¦open sesame",
            "ARPNOMODIFY¦1",
        ],
    );
    let older = format!(
        "{{aaaaaaaa-0000-0000-0000-000000000001}}¦0.0.1¦{}¦1033¦257¦¦OLDER",
        s.version
    );
    let newer = format!(
        "{{AAAAAAAA-0000-0000-0000-000000000001}}¦{}¦99.0¦1033¦2¦¦NEWER",
        s.version
    );
    add(
        db,
        "Upgrade",
        "UpgradeCode* VersionMin* VersionMax* Language* Attributes*# Remove ActionProperty",
        &[&older, &newer],
    );
    add(
        db,
        "LaunchCondition",
        "Condition* Description",
        &["NOT NEWER¦A newer version is installed."],
    );
}

fn file_tables(db: &mut Db, s: &Sample) {
    add(
        db,
        "Directory",
        "Directory* Directory_Parent DefaultDir",
        &[
            "TARGETDIR¦¦SourceDir",
            "ProgramFiles64Folder¦TARGETDIR¦.",
            &format!("INSTALLDIR¦ProgramFiles64Folder¦TOOL~1|{}:src", s.folder),
            "DATA¦INSTALLDIR¦data",
            "SAME¦DATA¦.",
            "DesktopFolder¦TARGETDIR¦Desktop",
            "LOOP_A¦LOOP_B¦a",
            "LOOP_B¦LOOP_A¦b",
        ],
    );
    add(
        db,
        "Component",
        "Component* ComponentId Directory_ Attributes# Condition KeyPath",
        &[
            &format!(
                "Main¦{{33333333-3333-3333-3333-333333333333}}¦INSTALLDIR¦256¦VersionNT64¦{}",
                s.file_id
            ),
            "Data¦¦SAME¦16¦¦read.me",
        ],
    );
    let last = if s.extra { "new" } else { "old" };
    add(
        db,
        "File",
        "File* Component_ FileName FileSize# Version Language Attributes# Sequence#",
        &[
            &format!(
                "{}¦Main¦MAIN~1.EXE|Main program.exe¦1000¦{}¦1033¦512¦1",
                s.file_id, s.file_version
            ),
            "read.me¦Data¦readme.txt¦20¦¦¦0¦2",
            &format!("{last}.txt¦Data¦{last}.txt¦5¦¦¦0¦3"),
        ],
    );
    add(
        db,
        "MsiFileHash",
        "File_* Options# HashPart1# HashPart2# HashPart3# HashPart4#",
        &["read.me¦0¦67305985¦-1¦0¦1"],
    );
    add(
        db,
        "RemoveFile",
        "FileKey* Component_ FileName DirProperty InstallMode#",
        &["r1¦Main¦*.log¦INSTALLDIR¦2", "r2¦Main¦¦DATA¦3"],
    );
    add(
        db,
        "Shortcut",
        "Shortcut* Directory_ Name Component_ Target Arguments Description Hotkey# Icon_ \
         IconIndex# ShowCmd# WkDir",
        &[
            &format!(
                "s1¦DesktopFolder¦TOOL|Tool¦Main¦[#{}]¦--open¦¦¦¦¦3¦INSTALLDIR",
                s.file_id
            ),
            "s2¦DesktopFolder¦Advertised¦Main¦Feature¦¦¦¦¦¦¦",
        ],
    );
}

fn system_tables(db: &mut Db, s: &Sample) {
    add(
        db,
        "Registry",
        "Registry* Root# Key Name Value Component_",
        &[
            &format!("g1¦-1¦Software\\Tool¦Port¦{}¦Main", s.port),
            &format!(
                "g2¦2¦Software\\Tool¦Path¦[INSTALLDIR]bin;[#{}]¦Main",
                s.file_id
            ),
            "g3¦1¦Software\\Tool\\Empty¦-¦¦Main",
            "g4¦2¦Software\\Tool¦¦default¦Main",
        ],
    );
    add(
        db,
        "RemoveRegistry",
        "RemoveRegistry* Root# Key Name Component_",
        &["x1¦2¦Software\\Tool¦Port¦Main", "x2¦2¦Software\\Old¦-¦Main"],
    );
    add(
        db,
        "ServiceInstall",
        "ServiceInstall* Name DisplayName ServiceType# StartType# ErrorControl# LoadOrderGroup \
         Dependencies StartName Password Arguments Component_ Description",
        &["svc¦ToolSvc¦Tool service¦16¦2¦32769¦¦RpcSs[~]Tcpip[~][~]¦.\\user¦hunter2¦-run¦Main¦"],
    );
    add(
        db,
        "ServiceControl",
        "ServiceControl* Name Event# Arguments Wait# Component_",
        &["ctl¦ToolSvc¦163¦¦1¦Main"],
    );
    actions(db, s);
}

fn actions(db: &mut Db, s: &Sample) {
    add(
        db,
        "CustomAction",
        "Action* Type# Source Target",
        &[
            "Prepare¦3073¦Helper¦Entry",
            "SetToken¦51¦TOKEN¦literal",
            "PassToken¦51¦OTHER¦[TOKEN];[INSTALLDIR]",
            "Orphan¦50¦RUN¦/x",
        ],
    );
    add(db, "Binary", "Name* Data@", &["Helper¦"]);
    let mut stream = db.write_stream("Binary.Helper").unwrap();
    stream.write_all(b"helper code").unwrap();
    drop(stream);
    add(
        db,
        "InstallExecuteSequence",
        "Action* Condition Sequence#",
        &[
            "FindRelatedProducts¦¦25",
            "LaunchConditions¦¦100",
            "SetToken¦¦30",
            "InstallValidate¦¦1400",
            &format!("RemoveExistingProducts¦¦{}", s.remove_at),
            "InstallInitialize¦¦1500",
            "Prepare¦NOT Installed¦1501",
            "InstallFinalize¦¦6600",
            "ScheduleReboot¦REBOOT_NEEDED¦6700",
        ],
    );
}

fn database(s: &Sample) -> Db {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
    db.summary_info_mut().set_arch("x64");
    db.summary_info_mut().set_word_count(2);
    let code = uuid::Uuid::parse_str(s.product.trim_matches(['{', '}'])).unwrap();
    db.summary_info_mut().set_uuid(code);
    product(&mut db, s);
    file_tables(&mut db, s);
    system_tables(&mut db, s);
    db
}

fn save(folder: &TempDir, name: &str, db: Db) -> PathBuf {
    let path = folder.path().join(name);
    std::fs::write(&path, db.into_inner().unwrap().into_inner()).unwrap();
    path
}

/// The older and the newer version of one small package, for other tests.
pub(crate) fn two_versions(folder: &TempDir) -> [PathBuf; 2] {
    [("old.msi", &OLD), ("new.msi", &NEW)].map(|(name, s)| save(folder, name, database(s)))
}

/// One package with changed tables.
pub(crate) fn changed(folder: &TempDir, change: impl FnOnce(&mut Db)) -> PathBuf {
    let mut db = database(&OLD);
    change(&mut db);
    save(folder, "changed.msi", db)
}

fn contents(s: &Sample) -> Contents {
    let folder = TempDir::new().unwrap();
    open(&save(&folder, "tool.msi", database(s))).unwrap()
}

fn find<'a>(contents: &'a Contents, id: SectionId, key: &str) -> &'a Item {
    let mut items = contents.section(id).iter();
    items
        .find(|item| item.source.key == key)
        .unwrap_or_else(|| panic!("no {key} in {id:?}"))
}

fn fact<'a>(item: &'a Item, label: &str) -> Option<&'a Value> {
    let mut facts = item.facts.iter();
    let fact = facts.find(|fact| fact.label.code() == label)?;
    Some(&fact.value)
}

fn shown(value: &Value) -> String {
    match value {
        Value::Text(text) => text.to_string(),
        Value::Code(code) => (*code).into(),
        Value::Codes(codes) => codes.join(" "),
        Value::Bytes(n) => n.to_string(),
        Value::Time(n) => n.to_string(),
        Value::Secret(_) => "***".into(),
    }
}

/// Values of these facts, `-` for a missing one.
fn facts(item: &Item, labels: &[&str]) -> Vec<String> {
    let value = |label: &&str| fact(item, label).map_or("-".into(), shown);
    labels.iter().map(value).collect()
}

#[test]
fn files_are_listed_with_the_folder_they_land_in() {
    let tool = contents(&OLD);
    let main = find(&tool, SectionId::Files, "main.exe");
    assert_eq!(
        shown(&main.title),
        "[ProgramFiles64Folder]\\Tool\\Main program.exe"
    );
    let labels = [
        "size",
        "version",
        "language",
        "attributes",
        "condition",
        "view",
    ];
    assert_eq!(
        facts(main, &labels),
        ["1000", "1.2.0.0", "1033", "vital", "VersionNT64", "bits_64"]
    );
    let data = find(&tool, SectionId::Files, "read.me");
    assert_eq!(
        shown(&data.title),
        "[ProgramFiles64Folder]\\Tool\\data\\readme.txt"
    );
    assert_eq!(
        facts(data, &["md5", "component_rules", "view", "version"]),
        [
            "01020304ffffffff0000000001000000",
            "permanent",
            "bits_32",
            "-"
        ]
    );
    let removed = find(&tool, SectionId::Files, "r2");
    assert_eq!(removed.kind, "remove_folder");
    assert_eq!(facts(removed, &["when"]), ["on_install on_uninstall"]);
}

#[test]
fn a_property_moves_a_folder_and_a_loop_has_no_path() {
    let mut db = database(&OLD);
    let row = vec![text("INSTALLDIR"), text("D:\\Fixed\\")];
    db.insert_rows(Insert::into("Property").row(row)).unwrap();
    let row = vec![
        text("LOOPED"),
        text("Loop"),
        text("x.txt"),
        Raw::Int(1),
        Raw::Null,
        Raw::Null,
        Raw::Int(0),
        Raw::Int(9),
    ];
    db.insert_rows(Insert::into("File").row(row)).unwrap();
    let row = vec![
        text("Loop"),
        Raw::Null,
        text("LOOP_A"),
        Raw::Int(0),
        Raw::Null,
        Raw::Null,
    ];
    db.insert_rows(Insert::into("Component").row(row)).unwrap();
    let folder = TempDir::new().unwrap();
    let tool = open(&save(&folder, "a.msi", db)).unwrap();
    let title = |key| shown(&find(&tool, SectionId::Files, key).title);
    assert_eq!(title("main.exe"), "D:\\Fixed\\Main program.exe");
    assert_eq!(title("LOOPED"), "[LOOP_A]\\x.txt");
}

#[test]
fn registry_values_show_their_type_and_resolved_paths() {
    let tool = contents(&OLD);
    let item = |key| find(&tool, SectionId::Registry, key);
    assert_eq!(shown(&item("g1").title), "HKLM\\Software\\Tool → Port");
    assert_eq!(facts(item("g1"), &["type", "value"]), ["reg_dword", "8080"]);
    assert_eq!(
        facts(item("g2"), &["value"]),
        ["[ProgramFiles64Folder]\\Tool\\bin;[ProgramFiles64Folder]\\Tool\\Main program.exe"]
    );
    assert_eq!(item("g3").kind, "remove_key_on_uninstall");
    assert_eq!(shown(&item("g3").title), "HKCU\\Software\\Tool\\Empty");
    assert_eq!(shown(&item("g4").title), "HKLM\\Software\\Tool → @");
    assert_eq!((item("x1").kind, item("x2").kind), ("remove", "remove_key"));
}

#[test]
fn services_show_their_program_and_hide_the_password() {
    let tool = contents(&OLD);
    let service = find(&tool, SectionId::Services, "svc");
    let labels = [
        "program",
        "start",
        "service_type",
        "on_error",
        "account",
        "password",
        "depends_on",
    ];
    assert_eq!(
        facts(service, &labels),
        [
            "[ProgramFiles64Folder]\\Tool\\Main program.exe",
            "start_auto",
            "own_process",
            "error_message",
            ".\\user",
            "***",
            "RpcSs, Tcpip"
        ]
    );
    let control = find(&tool, SectionId::Services, "ctl");
    assert_eq!(facts(service, &["vital_service"]), ["yes"]);
    assert_eq!(
        facts(control, &["on_install", "on_uninstall", "waits"]),
        ["start stop", "stop delete", "yes"]
    );
}

#[test]
fn shortcuts_show_what_they_open() {
    let tool = contents(&OLD);
    let program = "[ProgramFiles64Folder]\\Tool\\Main program.exe";
    let plain = find(&tool, SectionId::Shortcuts, "s1");
    assert_eq!(shown(&plain.title), "[DesktopFolder]\\Tool");
    assert_eq!(
        facts(
            plain,
            &["target", "arguments", "folder", "window", "advertised"]
        ),
        [
            program,
            "--open",
            "[ProgramFiles64Folder]\\Tool",
            "maximized",
            "-"
        ]
    );
    let advertised = find(&tool, SectionId::Shortcuts, "s2");
    assert_eq!(
        facts(advertised, &["target", "advertised"]),
        [program, "Feature"]
    );
}

#[test]
fn actions_show_their_code_moment_and_condition() {
    let tool = contents(&OLD);
    let action = |key| find(&tool, SectionId::Actions, key);
    let digest = shown(fact(action("Prepare"), "embedded_sha256").unwrap());
    assert_eq!(digest, *tool.package.streams["Binary.Helper"].sha256);
    let labels = [
        "runs",
        "action_flags",
        "target",
        "install_sequence",
        "install_condition",
    ];
    assert_eq!(
        facts(action("Prepare"), &labels),
        [
            "deferred",
            "installer_rights",
            "Entry",
            "1501",
            "NOT Installed"
        ]
    );
    assert_eq!(facts(action("Orphan"), &["started_by"]), ["not_scheduled"]);
    assert_eq!(action("ScheduleReboot").kind, "built_in");
    let items = tool.section(SectionId::Actions).iter();
    let order: Vec<_> = items.map(|item| item.source.key.as_str()).collect();
    assert_eq!(
        order,
        [
            "NOT NEWER",
            "SetToken",
            "Prepare",
            "ScheduleReboot",
            "Orphan",
            "PassToken"
        ]
    );
}

#[test]
fn hidden_values_never_leave_the_reader() {
    let tool = contents(&OLD);
    let token = find(&tool, SectionId::Properties, "TOKEN");
    assert_eq!(facts(token, &["value"]), ["***"]);
    let action = |key| find(&tool, SectionId::Actions, key);
    assert_eq!(facts(action("SetToken"), &["target"]), ["***"]);
    // References say where a value comes from, not what it is.
    assert_eq!(
        facts(action("PassToken"), &["target"]),
        ["[TOKEN];[ProgramFiles64Folder]\\Tool\\"]
    );
    let raw: Vec<_> = tool
        .tables()
        .iter()
        .flat_map(|(name, _)| tool.table(name))
        .collect();
    let json = serde_json::to_string(&(&tool.sections, raw)).unwrap();
    for secret in ["open sesame", "hunter2", "literal"] {
        assert!(!json.contains(secret), "{secret}");
    }
}

#[test]
fn comparison_finds_exactly_what_was_changed() {
    let (old, new) = (contents(&OLD), contents(&NEW));
    let result = compare(&old, &new);
    let differences = |id| {
        let key = |items: &[Item], at: Option<usize>| at.map(|i| items[i].source.key.clone());
        let mut found: Vec<_> = result
            .section(id)
            .iter()
            .filter(|pair| pair.state != State::Same)
            .map(|pair| {
                let before = key(old.section(id), pair.before);
                let key = before.or(key(new.section(id), pair.after)).unwrap();
                (key, pair.state)
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    };
    let changed = |key: &str| (key.to_owned(), State::Changed);
    assert_eq!(
        differences(SectionId::Files),
        [
            changed("main.exe"),
            ("new.txt".into(), State::Added),
            ("old.txt".into(), State::Removed),
        ]
    );
    assert_eq!(differences(SectionId::Registry), [changed("g1")]);
    assert_eq!(differences(SectionId::Services), []);
    assert_eq!(differences(SectionId::Shortcuts), []);
    assert_eq!(differences(SectionId::Actions), []);
    assert_eq!(
        differences(SectionId::Upgrade),
        [changed("NEWER"), changed("OLDER")]
    );
    let mut tables = result.tables.iter();
    let table = tables.find(|table| table.name == "File").unwrap();
    let expected = Counts {
        added: 1,
        removed: 1,
        changed: 1,
        same: 1,
    };
    assert_eq!(Counts::of(&table.pairs), expected);
}

#[test]
fn a_changed_value_is_shown_before_and_after() {
    let (old, new) = (contents(&OLD), contents(&NEW));
    let change = Change {
        label: Label::Code("value"),
        before: Some("8080".into()),
        after: Some("9090".into()),
    };
    let before = find(&old, SectionId::Registry, "g1");
    let after = find(&new, SectionId::Registry, "g1");
    assert_eq!(changes(before, after), [change]);
}

#[test]
fn a_new_folder_moves_files_and_new_ids_change_nothing() {
    let old = contents(&OLD);
    let moved = contents(&Sample {
        folder: "Tool 2",
        ..OLD
    });
    let result = compare(&old, &moved);
    let kept = result.section(SectionId::Files).iter().filter(|pair| {
        let before = pair.before.map(|i| &old.section(SectionId::Files)[i]);
        pair.after.is_some() && before.is_some_and(|item| item.kind == "install")
    });
    assert_eq!(kept.count(), 3);
    let renamed = contents(&Sample {
        file_id: "fil00042",
        ..OLD
    });
    let result = compare(&old, &renamed);
    for id in [
        SectionId::Files,
        SectionId::Registry,
        SectionId::Shortcuts,
        SectionId::Services,
    ] {
        let counts = Counts::of(result.section(id));
        assert_eq!(counts.differences(), 0, "{id:?}");
    }
}

#[test]
fn repeated_identities_pair_equal_items_first() {
    let item = |value: &str| Item::new("install", "same", "same", ("T", "k")).fact("value", value);
    let before = [item("a"), item("b"), item("c")];
    let after = [item("c"), item("x"), item("a")];
    let found: Vec<_> = pairs(&before, &after)
        .iter()
        .map(|pair| (pair.state, pair.before, pair.after))
        .collect();
    assert_eq!(
        found,
        [
            (State::Same, Some(0), Some(2)),
            (State::Changed, Some(1), Some(1)),
            (State::Same, Some(2), Some(0)),
        ]
    );
}

#[test]
fn the_outcome_of_installing_over_follows_the_upgrade_rules() {
    let old = contents(&OLD);
    let check = |sample: &Sample| {
        let found = compare(&old, &contents(sample)).relation;
        (found.outcome, found.notes)
    };
    assert_eq!(check(&NEW), (Outcome::Replaces, vec![]));
    let lower = Sample {
        version: "1.1.0",
        ..NEW
    };
    assert_eq!(check(&lower), (Outcome::Refuses, vec![Note::OlderVersion]));
    let kept = Sample {
        remove_at: "0",
        ..NEW
    };
    assert_eq!(check(&kept), (Outcome::Detects, vec![Note::RemovalMissing]));
    // The same first three numbers match neither rule.
    let fourth = Sample {
        version: "1.2.0.7",
        ..NEW
    };
    assert_eq!(
        check(&fourth),
        (Outcome::SideBySide, vec![Note::FourthNumber])
    );
    let rebuilt = Sample { port: "#1", ..OLD };
    assert_eq!(check(&rebuilt).0, Outcome::SamePackage);
    assert_eq!(check(&OLD).0, Outcome::Identical);
}

#[test]
fn a_lower_file_version_and_another_scope_are_reported() {
    let new = contents(&Sample {
        scope: "",
        file_version: "1.0.0.0",
        ..NEW
    });
    let found = compare(&contents(&OLD), &new).relation;
    // Windows does not see a product of another scope.
    assert_eq!(found.outcome, Outcome::SideBySide);
    assert_eq!(found.notes, [Note::ScopeDiffers]);
    assert_eq!(
        found.lower_files,
        ["[ProgramFiles64Folder]\\Tool\\Main program.exe"]
    );
}

/// Two installed files with the listed keys, attributes and cabinet.
fn packed(keys: [&str; 2], attributes: &str, cabinet: &str, inside: &[u8]) -> Contents {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
    db.summary_info_mut().set_word_count(2);
    let folders = "Directory* Directory_Parent DefaultDir";
    add(&mut db, "Directory", folders, &["TARGETDIR¦¦SourceDir"]);
    let columns = "Component* ComponentId Directory_ Attributes# Condition KeyPath";
    add(&mut db, "Component", columns, &["C¦¦TARGETDIR¦0¦¦"]);
    let files = [("a.txt", keys[0]), ("b.txt", keys[1])]
        .map(|(name, key)| format!("{key}¦C¦{name}¦5¦¦¦{attributes}¦1"));
    let columns = "File* Component_ FileName FileSize# Version Language Attributes# Sequence#";
    add(&mut db, "File", columns, &[&files[0], &files[1]]);
    let media = format!("1¦2¦¦{cabinet}¦¦");
    let columns = "DiskId*# LastSequence# DiskPrompt Cabinet VolumeLabel Source";
    add(&mut db, "Media", columns, &[&media]);
    db.write_stream("one.cab")
        .unwrap()
        .write_all(inside)
        .unwrap();
    let folder = TempDir::new().unwrap();
    open(&save(&folder, "packed.msi", db)).unwrap()
}

#[test]
fn equal_rows_are_verified_only_by_an_equal_cabinet() {
    let keys = ["x", "y"];
    let base = packed(keys, "0", "#one.cab", b"same");
    let count = |other: &Contents| compare(&base, other).unverified_files;
    assert_eq!(count(&packed(keys, "0", "#one.cab", b"same")), 0);
    assert_eq!(count(&packed(keys, "0", "#one.cab", b"else")), 2);
    // The cabinet is a file beside the package.
    assert_eq!(count(&packed(keys, "0", "one.cab", b"same")), 2);
    // A cabinet names its files by their keys.
    assert_eq!(count(&packed(["y", "x"], "0", "#one.cab", b"same")), 2);
    // These files lie beside the package, whatever its cabinet holds.
    let [a, b] = [(); 2].map(|()| packed(keys, "8192", "#one.cab", b"same"));
    assert_eq!(compare(&a, &b).unverified_files, 2);
}

#[test]
fn copied_and_moved_files_show_where_they_come_from() {
    let mut db = database(&OLD);
    add(
        &mut db,
        "DuplicateFile",
        "FileKey* Component_ File_ DestName DestFolder",
        &[
            "d1¦Data¦main.exe¦COPY~1.EXE|Copy of it.exe¦DATA",
            "d2¦Data¦main.exe¦¦",
        ],
    );
    add(
        &mut db,
        "MoveFile",
        "FileKey* Component_ SourceName DestName SourceFolder DestFolder Options#",
        &[
            "m1¦Main¦*.cfg¦¦DATA¦INSTALLDIR¦1",
            "m2¦Main¦a.txt¦b.txt¦DATA¦INSTALLDIR¦0",
        ],
    );
    let folder = TempDir::new().unwrap();
    let contents = open(&save(&folder, "tool.msi", db)).unwrap();
    let main = "[ProgramFiles64Folder]\\Tool";
    for (key, kind, to, from) in [
        ("d1", "copy", "\\data\\Copy of it.exe", "\\Main program.exe"),
        (
            "d2",
            "copy",
            "\\data\\Main program.exe",
            "\\Main program.exe",
        ),
        ("m1", "move", "\\*.cfg", "\\data\\*.cfg"),
        ("m2", "copy", "\\b.txt", "\\data\\a.txt"),
    ] {
        let item = find(&contents, SectionId::Files, key);
        assert_eq!(item.kind, kind, "{key}");
        assert_eq!(shown(&item.title), format!("{main}{to}"), "{key}");
        assert_eq!(facts(item, &["from"]), [format!("{main}{from}")], "{key}");
    }
}

/// Parts of the second package that decide about the upgrade.
#[derive(Default)]
struct Rules<'a> {
    /// Rows of `Upgrade` after the code of the old product.
    upgrade: &'a [&'a str],
    launch: &'a [&'a str],
    actions: &'a [&'a str],
    execute: &'a [&'a str],
    window: &'a [&'a str],
    scope: &'a str,
    secure: &'a str,
    /// Rows of `ControlEvent`.
    events: &'a [&'a str],
}

const FOUND: &[&str] = &["1.0.0¦2.0.0¦¦256¦¦OLD"];
const STEPS: &[&str] = &[
    "FindRelatedProducts¦¦25",
    "LaunchConditions¦¦100",
    "RemoveExistingProducts¦¦1450",
];

fn ruled(rules: &Rules) -> Contents {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
    let scope = format!("ALLUSERS¦{}", rules.scope);
    let secure = format!("SecureCustomProperties¦{}", rules.secure);
    let properties = [
        "ProductVersion¦2.0.0",
        "ProductCode¦{22222222-2222-2222-2222-222222222222}",
        "UpgradeCode¦{AAAAAAAA-0000-0000-0000-000000000001}",
        &scope,
        &secure,
    ];
    add(&mut db, "Property", "Property* Value", &properties);
    let code = "{AAAAAAAA-0000-0000-0000-000000000001}";
    let upgrade: Vec<_> = rules
        .upgrade
        .iter()
        .map(|r| format!("{code}¦{r}"))
        .collect();
    let upgrade: Vec<_> = upgrade.iter().map(String::as_str).collect();
    let columns =
        "UpgradeCode* VersionMin* VersionMax* Language Attributes*# Remove ActionProperty";
    add(&mut db, "Upgrade", columns, &upgrade);
    add(
        &mut db,
        "LaunchCondition",
        "Condition* Description",
        rules.launch,
    );
    let columns = "Action* Type# Source Target";
    add(&mut db, "CustomAction", columns, rules.actions);
    let steps = "Action* Condition Sequence#";
    add(&mut db, "InstallExecuteSequence", steps, rules.execute);
    add(&mut db, "InstallUISequence", steps, rules.window);
    let columns = "Dialog_* Control_* Event* Argument* Condition* Ordering#";
    add(&mut db, "ControlEvent", columns, rules.events);
    let folder = TempDir::new().unwrap();
    open(&save(&folder, "rules.msi", db)).unwrap()
}

#[test]
fn files_with_one_path_are_matched_before_their_versions_are_compared() {
    let two = |a: &str, b: &str| {
        let mut db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
        let columns = "Directory* Directory_Parent DefaultDir";
        add(&mut db, "Directory", columns, &["TARGETDIR¦¦SourceDir"]);
        let columns = "Component* Directory_ Condition";
        let rows = &[
            "C1¦TARGETDIR¦VersionNT < 603",
            "C2¦TARGETDIR¦VersionNT >= 603",
        ];
        add(&mut db, "Component", columns, rows);
        let columns = "File* Component_ FileName FileSize# Version Sequence#";
        let rows = [("f1", "C1", a), ("f2", "C2", b)];
        let rows = rows.map(|(key, c, version)| format!("{key}¦{c}¦a.dll¦10¦{version}¦1"));
        add(&mut db, "File", columns, &[&rows[0], &rows[1]]);
        let folder = TempDir::new().unwrap();
        open(&save(&folder, "two.msi", db)).unwrap()
    };
    let old = two("2.0", "1.0");
    let lower = |a, b| compare(&old, &two(a, b)).relation.lower_files.len();
    assert_eq!(
        [
            lower("1.5", "1.0"),
            lower("2.1", "1.0"),
            lower("2.1", "1.1")
        ],
        [1, 0, 0]
    );
}

#[test]
fn files_with_one_path_are_told_apart_by_their_keys() {
    let build = |files: &[(&str, &str)]| {
        let mut db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
        let columns = "Directory* Directory_Parent DefaultDir";
        add(&mut db, "Directory", columns, &["TARGETDIR¦¦SourceDir"]);
        let rows: Vec<_> = files
            .iter()
            .map(|(key, _)| format!("C{key}¦TARGETDIR"))
            .collect();
        let rows: Vec<_> = rows.iter().map(String::as_str).collect();
        add(&mut db, "Component", "Component* Directory_", &rows);
        let row = |(key, version): &(&str, &str)| format!("{key}¦C{key}¦a.dll¦10¦{version}¦1");
        let rows: Vec<_> = files.iter().map(row).collect();
        let rows: Vec<_> = rows.iter().map(String::as_str).collect();
        let columns = "File* Component_ FileName FileSize# Version Sequence#";
        add(&mut db, "File", columns, &rows);
        let folder = TempDir::new().unwrap();
        open(&save(&folder, "keys.msi", db)).unwrap()
    };
    let old = build(&[("f1", "1.0"), ("f2", "2.0")]);
    let lower = |files: &[_]| compare(&old, &build(files)).relation.lower_files.len();
    assert_eq!(lower(&[("f2", "2.1"), ("f1", "1.1")]), 0);
    assert_eq!(lower(&[("f0", "0.5"), ("f1", "1.1"), ("f2", "2.1")]), 0);
    assert_eq!(lower(&[("f2", "2.1")]), 0);
    assert_eq!(lower(&[("f2", "1.5"), ("f1", "2.5")]), 1);
}

/// The old package is 1.2.0 for all users.
#[test]
fn every_way_to_treat_the_old_version_is_told_apart() {
    use Note::*;
    use Outcome::*;
    let old = contents(&OLD);
    let base = Rules {
        upgrade: FOUND,
        execute: STEPS,
        scope: "1",
        secure: "OTHER;OLD",
        ..Rules::default()
    };
    let check = |name: &str, rules: Rules, outcome: Outcome, notes: &[Note]| {
        let found = compare(&old, &ruled(&rules)).relation;
        let notes = [&[PlatformDiffers], notes].concat();
        assert_eq!((found.outcome, found.notes), (outcome, notes), "{name}");
    };
    macro_rules! case {
        ($name:literal, $outcome:expr, $notes:expr, $($field:ident: $value:expr),*) => {
            check($name, Rules { $($field: $value,)* ..base }, $outcome, &$notes)
        };
    }
    case!("plain", Replaces, [], upgrade: FOUND);
    case!("only detects", Detects, [], upgrade: &["1.0.0¦2.0.0¦¦258¦¦OLD"]);
    case!("no such rule", SideBySide, [], upgrade: &[]);
    case!("other versions", SideBySide, [], upgrade: &["1.3.0¦2.0.0¦¦256¦¦OLD"]);
    case!("open lower bound", SideBySide, [], upgrade: &["1.2.0¦2.0.0¦¦0¦¦OLD"]);
    case!("other language", SideBySide, [], upgrade: &["1.0.0¦2.0.0¦1049¦256¦¦OLD"]);
    case!("all but Russian", Replaces, [], upgrade: &["1.0.0¦2.0.0¦1049¦1280¦¦OLD"]);
    case!("all but English", SideBySide, [], upgrade: &["1.0.0¦2.0.0¦1033¦1280¦¦OLD"]);
    case!("some features", Replaces, [RemovalPartial], upgrade: &["1.0.0¦2.0.0¦¦256¦Docs¦OLD"]);
    case!("all features", Replaces, [], upgrade: &["1.0.0¦2.0.0¦¦256¦ALL¦OLD"]);
    case!("scope is a choice", Replaces, [ScopeChosen], scope: "2");
    case!("another scope", SideBySide, [], upgrade: &[]);
    case!("an action sets the scope", Replaces, [ScopeChosen],
        actions: &["All¦51¦ALLUSERS¦1"], scope: "",
        execute: &["All¦¦10", STEPS[0], STEPS[2]]);
    case!("no search", SideBySide, [SearchMissing], execute: &STEPS[1..]);
    case!("search in the window", Replaces, [SearchOnlyInWindow],
        execute: &STEPS[1..], window: &STEPS[..1]);
    case!("the window sets the scope", Replaces, [ScopeChosen],
        events: &["Scope¦All¦[ALLUSERS]¦1¦1¦1"], scope: "");
    case!("no search in a first installation", SideBySide, [SearchMissing],
        execute: &["FindRelatedProducts¦Installed¦25", STEPS[1], STEPS[2]]);
    case!("the computer decides about the search", Replaces, [SearchConditional],
        execute: &["FindRelatedProducts¦VersionNT >= 603¦25", STEPS[1], STEPS[2]]);
    let early = &["RemoveExistingProducts¦¦20", STEPS[0], STEPS[1]];
    case!("removal before the search", Detects, [RemovalMissing], execute: early);
    case!("removal before the second search", Replaces, [SearchOnlyInWindow],
        execute: early, window: &STEPS[..1]);
    case!("no removal", Detects, [RemovalMissing], execute: &STEPS[..2]);
    case!("removal is a question", Replaces, [RemovalConditional],
        execute: &[STEPS[0], "RemoveExistingProducts¦VersionNT >= 603¦1450"]);
    case!("removal follows the search", Replaces, [],
        execute: &[STEPS[0], "RemoveExistingProducts¦OLD AND NOT Installed¦1450"]);
    case!("removal never runs", Detects, [RemovalConditional],
        execute: &[STEPS[0], "RemoveExistingProducts¦Installed¦1450"]);
    case!("a condition refuses", Refuses, [], launch: &["NOT OLD¦Remove it"]);
    case!("a condition refuses first installs", Refuses, [], launch: &["Installed OR NOT OLD¦-"]);
    case!("a condition asks for the old version", Replaces, [], launch: &["OLD¦Needs it"]);
    case!("a similar name", Replaces, [], launch: &["NOT OLDER¦-"]);
    case!("the computer decides", Replaces, [StopPossible],
        launch: &["NOT OLD OR VersionNT >= 603¦-"]);
    case!("conditions come before the search", Replaces, [], launch: &["NOT OLD¦-"],
        execute: &[STEPS[0], "LaunchConditions¦¦20", STEPS[2]]);
    let stop = &["Stop¦19¦¦Remove it"];
    case!("an action refuses", Refuses, [], actions: stop,
        execute: &[STEPS[0], "Stop¦OLD AND NOT Installed¦30", STEPS[2]]);
    case!("an action for updates", Replaces, [], actions: stop,
        execute: &[STEPS[0], "Stop¦OLD AND Installed¦30", STEPS[2]]);
    let checks = &["FindRelatedProducts¦¦25", "LaunchConditions¦¦100"];
    let late = &["LaunchConditions¦¦10", STEPS[0], STEPS[2]];
    case!("both sequences refuse", Refuses, [], launch: &["NOT OLD¦-"], window: checks);
    case!("only the window refuses", Replaces, [StopInWindow], launch: &["NOT OLD¦-"],
        window: checks, execute: &[STEPS[0], STEPS[2]]);
    case!("the check knows only what the window found", Replaces, [StopInWindow],
        launch: &["NOT OLD¦-"], window: checks, execute: late);
    case!("the window searches and the installation checks", Refuses, [SearchOnlyInWindow],
        launch: &["NOT OLD¦-"], window: &STEPS[..1], execute: &["LaunchConditions¦¦10", STEPS[2]]);
    case!("the checks do not run", Replaces, [], launch: &["NOT OLD¦-"],
        execute: &[STEPS[0], "LaunchConditions¦Installed¦100", STEPS[2]]);
    case!("the computer decides about the checks", Replaces, [StopPossible],
        launch: &["NOT OLD¦-"],
        execute: &[STEPS[0], "LaunchConditions¦VersionNT >= 603¦100", STEPS[2]]);
    case!("the window refuses and nothing else searches", Refuses, [SearchOnlyInWindow],
        launch: &["NOT OLD¦-"], window: checks, execute: &[STEPS[2]]);
    case!("the window refuses and the installation searches too late", Refuses,
        [SearchOnlyInWindow], launch: &["NOT OLD¦-"], window: checks, execute: &early[..2]);
    case!("the window refuses and nothing removes", Detects, [StopInWindow, RemovalMissing],
        launch: &["NOT OLD¦-"], window: checks, execute: &STEPS[..1]);
    case!("only the search of the window has a condition", Replaces, [],
        window: &["FindRelatedProducts¦VersionNT >= 603¦25"]);
    case!("a silent installation may stop too", Replaces, [StopPossible], actions: stop,
        window: &[STEPS[0], "Stop¦OLD¦30"],
        execute: &[STEPS[0], "Stop¦OLD AND VersionNT < 603¦30", STEPS[2]]);
    let private = &["1.0.0¦2.0.0¦¦256¦¦Old"];
    case!("a private result without a window", Replaces, [], upgrade: private);
    case!("a private result", Detects, [PrivateResult], upgrade: private, window: checks);
    case!("a private result of the window alone", Detects, [SearchOnlyInWindow, PrivateResult],
        upgrade: private, window: checks, execute: &STEPS[1..]);
    case!("a private result in a check", Detects, [StopWithoutWindow, PrivateResult], upgrade: private,
        window: checks, actions: stop, execute: &[STEPS[0], "Stop¦Old¦30", STEPS[2]]);
    let both = &[FOUND[0], "1.0.0¦3.0.0¦¦258¦¦Any"];
    case!("a second private result in a check", Replaces, [StopWithoutWindow], upgrade: both,
        window: checks, actions: stop, execute: &[STEPS[0], "Stop¦Any¦30", STEPS[2]]);
    case!("a second private result decides about the removal", Detects, [PrivateResult],
        upgrade: both, window: checks,
        execute: &[STEPS[0], "RemoveExistingProducts¦Any¦1450"]);
    case!("only a silent installation refuses", Replaces, [StopWithoutWindow], actions: stop,
        execute: &[STEPS[0], "Stop¦OLD AND UILevel < 5¦30", STEPS[2]]);
    case!("only setup with a window refuses", Replaces, [StopInWindow], actions: stop,
        execute: &[STEPS[0], "Stop¦OLD AND UILevel = 5¦30", STEPS[2]]);
    case!("only setup with a window removes", Replaces, [RemovalConditional],
        execute: &[STEPS[0], "RemoveExistingProducts¦UILevel = 5¦1450"]);
    case!("only a silent installation removes", Detects, [RemovalConditional],
        execute: &[STEPS[0], "RemoveExistingProducts¦UILevel < 5¦1450"]);
    case!("only a silent installation searches", Replaces, [SearchConditional],
        execute: &["FindRelatedProducts¦UILevel < 5¦25", STEPS[2]]);
    case!("only setup with a window searches", Replaces, [SearchOnlyInWindow],
        execute: &["FindRelatedProducts¦UILevel = 5¦25", STEPS[2]]);
    case!("an unlisted result without a window", Replaces, [], secure: "");
    case!("an unlisted result", Replaces, [UnlistedResult], secure: "OLDER", window: checks);
    case!("an action without a place", Replaces, [], actions: stop,
        execute: &[STEPS[0], "Stop¦OLD¦0", STEPS[2]]);
}

#[test]
fn an_action_for_updates_does_not_set_the_scope() {
    let scoped = |condition: &str| {
        let steps = [&format!("All¦{condition}¦10"), STEPS[0], STEPS[2]];
        let new = ruled(&Rules {
            upgrade: FOUND,
            actions: &["All¦51¦ALLUSERS¦1"],
            execute: &steps,
            ..Rules::default()
        });
        compare(&contents(&OLD), &new).relation
    };
    let found = scoped("NOT Installed");
    assert_eq!(found.outcome, Outcome::Replaces);
    assert!(found.notes.contains(&Note::ScopeChosen));
    let found = scoped("Installed");
    assert_eq!(found.outcome, Outcome::SideBySide);
    assert!(found.notes.contains(&Note::ScopeDiffers));
}

#[test]
fn an_unreadable_old_version_has_no_answer() {
    let old = Sample {
        version: "1.2-beta",
        ..OLD
    };
    let old = Contents::new(Package {
        tables: contents(&old).package.tables,
        ..contents(&OLD).package
    });
    let new = ruled(&Rules {
        upgrade: FOUND,
        execute: STEPS,
        scope: "1",
        ..Rules::default()
    });
    let mut old = old.unwrap();
    old.package.sha256 = "other".into();
    let found = compare(&old, &new).relation;
    assert_eq!(found.outcome, Outcome::Undetermined);
    assert!(found.notes.contains(&Note::UnreadableVersion));
}

#[test]
fn a_file_without_a_version_is_lower_but_missing_numbers_are_not() {
    let old = contents(&OLD);
    let lower = |file_version| {
        let new = contents(&Sample {
            file_version,
            ..NEW
        });
        compare(&old, &new).relation.lower_files.len()
    };
    assert_eq!(["1.0.0.0", "", "1.2", "1.2.0.0.0"].map(lower), [1, 1, 0, 0]);
    // This mode writes the file anyway.
    let new = Sample {
        file_version: "1.0.0.0",
        ..NEW
    };
    let note = |package: Package| {
        let found = compare(&old, &Contents::new(package).unwrap()).relation;
        found.notes.contains(&Note::LowerFileVersions)
    };
    assert!(note(contents(&new).package));
    for (mode, warned) in [("omus", true), ("amus", false), ("dmus", false)] {
        let mut package = contents(&new).package;
        let table = package.tables.get_mut("Property").unwrap();
        let cell = |text: &str| Cell::Text(text.into());
        table.rows.push(vec![cell("REINSTALLMODE"), cell(mode)]);
        assert_eq!(note(package), warned, "{mode}");
    }
    // The version of a companion file decides instead.
    assert_eq!(lower("read.me"), 0);
}

fn placed(folders: &[&str], actions: &[&str], execute: &[&str]) -> Vec<(String, String)> {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
    add(
        &mut db,
        "Property",
        "Property* Value",
        &["BASE¦D:\\Base", "EMPTY_ONE¦"],
    );
    let columns = "Directory* Directory_Parent DefaultDir";
    add(&mut db, "Directory", columns, folders);
    add(
        &mut db,
        "CustomAction",
        "Action* Type# Source Target",
        actions,
    );
    let steps = "Action* Condition Sequence#";
    add(&mut db, "InstallExecuteSequence", steps, execute);
    let folder = TempDir::new().unwrap();
    let package = read(&save(&folder, "folders.msi", db)).unwrap();
    let found = super::folders::folders(&package, 1 << 20).unwrap();
    let mut found: Vec<_> = found
        .into_iter()
        .map(|(id, folder)| {
            let moved = folder.moved_by.map(|by| format!(" ({by})"));
            (
                id.to_owned(),
                folder.path.to_string() + &moved.unwrap_or_default(),
            )
        })
        .collect();
    found.sort();
    found
}

#[test]
fn actions_that_assign_a_folder_decide_where_it_is() {
    const FOLDERS: &[&str] = &["TARGETDIR¦¦SourceDir", "APP¦TARGETDIR¦App", "BIN¦APP¦bin"];
    let check = |name: &str, actions: &[&str], execute: &[&str], app: &str, bin: &str| {
        let found = placed(FOLDERS, actions, execute);
        let expected = [("APP", app), ("BIN", bin)].map(|(a, b)| (a.to_owned(), b.to_owned()));
        assert_eq!(found[..2], expected, "{name}");
    };
    let set = &["Set¦51¦APP¦[ProgramFiles64Folder]Tool\\"];
    let tool = "[ProgramFiles64Folder]\\Tool";
    let default = "[TARGETDIR]\\App";
    let below = |path: &str| format!("{path}\\bin");
    check("no actions", &[], &[], default, &below(default));
    check("plain", set, &["Set¦¦10"], tool, &below(tool));
    check("not scheduled", set, &["Set¦¦0"], default, &below(default));
    check(
        "only at removal",
        set,
        &["Set¦Installed¦10"],
        default,
        &below(default),
    );
    check("empty before", set, &["Set¦NOT APP¦10"], tool, &below(tool));
    check(
        "too late",
        set,
        &["CostFinalize¦¦5", "Set¦¦10"],
        default,
        &below(default),
    );
    // The answer depends on the computer, and the folder has no usual place.
    let unknown = "[APP] (Set)";
    check(
        "unknown",
        set,
        &["Set¦VersionNT >= 603¦10"],
        unknown,
        "[APP]\\bin (Set)",
    );
    let two = &["Set¦51¦APP¦[BASE]", "Late¦35¦APP¦[ProgramMenuFolder]Late"];
    let steps = &["Set¦¦10", "CostFinalize¦¦20", "Late¦¦30"];
    let late = "[ProgramMenuFolder]\\Late";
    check("the last one wins", two, steps, late, &below(late));
    check(
        "a property stays",
        two,
        &steps[..1],
        "[BASE]",
        "[BASE]\\bin",
    );
    let twice = &["Set¦51¦APP¦D:\\One", "Again¦51¦APP¦D:\\Two"];
    let steps = &["Set¦¦10", "Again¦NOT APP¦11"];
    check("filled before", twice, steps, "D:\\One", "D:\\One\\bin");
    let empty = &["Set¦51¦APP¦D:\\One", "Again¦51¦APP¦"];
    let steps = &["Set¦¦10", "Again¦¦11"];
    check("emptied again", empty, steps, default, &below(default));
    let steps = &["CostFinalize¦¦5", "Late¦NOT APP¦10"];
    check(
        "folders are filled later",
        &two[1..],
        steps,
        default,
        &below(default),
    );
    let raw = &[
        "Set¦51¦APP¦[ProgramFiles64Folder]Vendor",
        "Bin¦51¦BIN¦[APP]Tool",
    ];
    let steps = &["Set¦¦10", "Bin¦¦11"];
    let vendor = "[ProgramFiles64Folder]\\Vendor";
    let joined = "[ProgramFiles64Folder]\\VendorTool";
    check(
        "no separator is added before costing",
        raw,
        steps,
        vendor,
        joined,
    );
    let raw = &[
        "Set¦51¦APP¦[ProgramFiles64Folder]\\Vendor\\",
        "Bin¦51¦BIN¦[APP]\\Tool",
    ];
    check(
        "double separators",
        raw,
        steps,
        vendor,
        &format!("{vendor}\\Tool"),
    );
    let own = &["Late¦35¦APP¦[APP]Tool"];
    let steps = &["CostFinalize¦¦20", "Late¦¦30"];
    let tool = "[TARGETDIR]\\App\\Tool";
    check("a place inside the old one", own, steps, tool, &below(tool));
    let order = &["Late¦35¦BIN¦[APP]a", "After¦35¦APP¦D:\\New"];
    let steps = &["CostFinalize¦¦20", "Late¦¦30", "After¦¦31"];
    check(
        "values at that moment",
        order,
        steps,
        "D:\\New",
        "[TARGETDIR]\\App\\a",
    );
    let server = &["Set¦51¦APP¦\\\\server\\\\share"];
    check(
        "a server",
        server,
        &["Set¦¦10"],
        "\\\\server\\share",
        "\\\\server\\share\\bin",
    );
    let braces = &["Set¦51¦APP¦{[EMPTY_ONE]\\x}[ProgramMenuFolder]{[BASE]}"];
    check(
        "braces",
        braces,
        &["Set¦¦10"],
        "[ProgramMenuFolder]\\[BASE]",
        "[ProgramMenuFolder]\\[BASE]\\bin",
    );
    let own = &["Set¦51¦APP¦[BIN]x"];
    check(
        "folders have no values yet",
        own,
        &["Set¦¦10"],
        "x",
        "x\\bin",
    );
    let root = &["Set¦51¦APP¦D:\\"];
    check("a root", root, &["Set¦¦10"], "D:\\", "D:\\bin");
    // Only properties are empty when nothing has filled them.
    for name in ["%HOME", "#main.exe", "!main.exe", "$Main", "~"] {
        let text = format!("Set¦51¦APP¦D:\\[{name}]x");
        let shown = format!("D:\\[{name}]x");
        check(name, &[&text], &["Set¦¦10"], &shown, &below(&shown));
    }
    let escaped = &["Set¦51¦APP¦D:\\[\\[]x[\\]]"];
    check("brackets", escaped, &["Set¦¦10"], "D:\\[x]", "D:\\[x]\\bin");
    let code = &["Code¦1¦Lib¦Entry", "Set¦51¦APP¦D:\\[BIN]"];
    let filled = "D:\\[BIN]";
    check(
        "a library may fill it",
        code,
        &["Set¦¦10"],
        filled,
        &below(filled),
    );
}

#[test]
fn a_reference_to_a_component_is_its_folder() {
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
    let columns = "Directory* Directory_Parent DefaultDir";
    let rows = &[
        "TARGETDIR¦¦SourceDir",
        "APP¦TARGETDIR¦App",
        "BIN¦TARGETDIR¦x",
    ];
    add(&mut db, "Directory", columns, rows);
    add(&mut db, "Component", "Component* Directory_", &["Main¦APP"]);
    let columns = "Action* Type# Source Target";
    add(
        &mut db,
        "CustomAction",
        columns,
        &["Late¦35¦BIN¦[$Main]bin"],
    );
    let steps = "Action* Condition Sequence#";
    let rows = &["CostFinalize¦¦5", "Late¦¦10"];
    add(&mut db, "InstallExecuteSequence", steps, rows);
    let folder = TempDir::new().unwrap();
    let package = read(&save(&folder, "component.msi", db)).unwrap();
    let found = super::folders::folders(&package, 1 << 20).unwrap();
    assert_eq!(&*found["BIN"].path, "[TARGETDIR]\\App\\bin");
}

#[test]
fn a_reference_reads_the_same_with_and_without_a_row_for_the_folder() {
    let command = |folders: &[&str]| {
        let mut db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
        let columns = "Directory* Directory_Parent DefaultDir";
        add(&mut db, "Directory", columns, folders);
        add(
            &mut db,
            "Component",
            "Component* Directory_",
            &["C¦TARGETDIR"],
        );
        let columns = "Registry* Root# Key Name Value Component_";
        let rows = &["r¦2¦Software\\Tool¦Run¦{\"[SystemFolder]cmd.exe\" }{[OTHER]}/c¦C"];
        add(&mut db, "Registry", columns, rows);
        let folder = TempDir::new().unwrap();
        let contents = open(&save(&folder, "run.msi", db)).unwrap();
        facts(find(&contents, SectionId::Registry, "r"), &["value"])
    };
    let without = command(&["TARGETDIR¦¦SourceDir"]);
    assert_eq!(without, ["\"[SystemFolder]\\cmd.exe\" {[OTHER]}/c"]);
    let row = "SystemFolder¦TARGETDIR¦Sys";
    assert_eq!(command(&["TARGETDIR¦¦SourceDir", row]), without);
}

#[test]
fn folders_assigned_through_each_other_end() {
    let ids: Vec<_> = (0..200).map(|i| format!("D{i:03}")).collect();
    let folders: Vec<_> = ids.iter().map(|id| format!("{id}¦¦{id}")).collect();
    let actions: Vec<_> = (0..200)
        .map(|i| {
            format!(
                "A{i}¦51¦{}¦[{}][{}]",
                ids[i],
                ids[(i + 1) % 200],
                ids[(i + 7) % 200]
            )
        })
        .collect();
    let steps: Vec<_> = (0..200).map(|i| format!("A{i}¦¦{}", i + 1)).collect();
    let [folders, actions, steps] =
        [&folders, &actions, &steps].map(|v| v.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(placed(&folders, &actions, &steps).len(), 200);
}

#[test]
fn passwords_and_hidden_targets_are_secret_wherever_they_are() {
    let mut db = database(&OLD);
    let rows = &["1¦hunter3¦[PWD]", "2¦[A]b¦[A"];
    add(&mut db, "User", "User* Password AdminPassword", rows);
    let hidden = &[
        "Run¦8242¦TOOL¦--key hunter4",
        "Folder¦8227¦APP¦D:\\hunter5",
        "Call¦8193¦Helper¦Entry",
    ];
    for row in hidden {
        let cells: Vec<_> = row.split('¦').collect();
        let cells = vec![
            text(cells[0]),
            Raw::Int(cells[1].parse().unwrap()),
            text(cells[2]),
            text(cells[3]),
        ];
        db.insert_rows(Insert::into("CustomAction").row(cells))
            .unwrap();
    }
    let folder = TempDir::new().unwrap();
    let package = read(&save(&folder, "secret.msi", db)).unwrap();
    let secret = |table: &str, column: &str| -> Vec<bool> {
        let cells = package.rows(table).map(|row| row.cell(column));
        cells.map(|cell| matches!(cell, Cell::Secret(_))).collect()
    };
    assert_eq!(secret("User", "Password"), [true, true]);
    assert_eq!(secret("User", "AdminPassword"), [false, true]);
    let target = |name: &str| {
        let mut rows = package.rows("CustomAction");
        rows.find(|row| row.text("Action") == name)
            .unwrap()
            .cell("Target")
    };
    assert!(matches!(target("Run"), Cell::Secret(_)));
    assert!(matches!(target("Folder"), Cell::Secret(_)));
    assert!(matches!(target("Call"), Cell::Text(_)));
}

#[test]
fn an_embedded_transform_is_compared_by_its_contents() {
    let folder = TempDir::new().unwrap();
    let package = |name: &str, inside: &[u8]| {
        let path = save(&folder, name, database(&OLD));
        let mut file = cfb::open_rw(&path).unwrap();
        file.create_storage("/ru").unwrap();
        file.create_stream("/ru/data")
            .unwrap()
            .write_all(inside)
            .unwrap();
        file.flush().unwrap();
        drop(file);
        open(&path).unwrap()
    };
    let [a, b, c] = [("a", b"one"), ("b", b"two"), ("c", b"one")].map(|(n, d)| package(n, d));
    let state = |x: &Contents, y: &Contents| pairs(&x.table(STORAGES), &y.table(STORAGES))[0].state;
    assert_eq!(state(&a, &b), State::Changed);
    assert_eq!(state(&a, &c), State::Same);
}

#[test]
fn a_registry_key_of_another_scope_or_platform_is_another_place() {
    let user = contents(&Sample { scope: "", ..OLD });
    let found = compare(&contents(&OLD), &user);
    let moved = found.section(SectionId::Registry).iter();
    // The root -1 follows the scope of the package. Everything else stays.
    assert_eq!(moved.filter(|pair| pair.state == State::Changed).count(), 1);
}

#[test]
fn paths_that_would_fill_the_memory_are_refused() {
    let long = "x".repeat(4000);
    let folder = format!("APP¦TARGETDIR¦{long}");
    let mut db = msi::Package::create(PackageType::Installer, Cursor::new(vec![])).unwrap();
    let columns = "Directory* Directory_Parent DefaultDir";
    add(&mut db, "Directory", columns, &["TARGETDIR¦¦.", &folder]);
    add(&mut db, "Component", "Component* Directory_", &["C¦APP"]);
    let columns = vec![
        Spec::build("File").primary_key().int32(),
        Spec::build("Component_").string(0),
        Spec::build("FileName").string(0),
    ];
    db.create_table("File", columns).unwrap();
    let row = |i| vec![Raw::Int(i), text("C"), text("f")];
    db.insert_rows(Insert::into("File").rows((0..20_000).map(row).collect()))
        .unwrap();
    let place = TempDir::new().unwrap();
    let found = open(&save(&place, "long.msi", db));
    assert!(matches!(found, Err(ReadError::TooLarge)));
}

#[test]
fn other_files_are_refused_with_a_reason() {
    let folder = TempDir::new().unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let path = folder.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        open(&path)
    };
    assert!(matches!(write("empty.msi", b""), Err(ReadError::NotMsi)));
    assert!(matches!(
        write("text.msi", b"just some text"),
        Err(ReadError::NotMsi)
    ));
    let missing = open(&folder.path().join("none.msi"));
    assert!(matches!(missing, Err(ReadError::Io(_))));
    assert!(open(folder.path()).is_err());
    let patch = msi::Package::create(PackageType::Patch, Cursor::new(vec![])).unwrap();
    let bytes = patch.into_inner().unwrap().into_inner();
    assert!(matches!(
        write("patch.msp", &bytes),
        Err(ReadError::NotPackage)
    ));
}

/// Damage comes from a fixed sequence, so a failure can be repeated.
#[test]
fn a_damaged_package_is_an_error_and_not_a_crash() {
    let folder = TempDir::new().unwrap();
    let good = database(&OLD).into_inner().unwrap().into_inner();
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit as u64) as usize
    };
    let path = folder.path().join("damaged.msi");
    let mut refused = 0;
    for round in 0..300 {
        let mut bytes = good.clone();
        for _ in 0..=round % 12 {
            let at = 8 + next(bytes.len() - 8);
            bytes[at] = next(256) as u8;
        }
        if round % 5 == 0 {
            bytes.truncate(8 + next(good.len() - 8));
        }
        std::fs::write(&path, &bytes).unwrap();
        match open(&path) {
            Ok(contents) => drop(compare(&contents, &contents)),
            Err(e) => {
                assert!(!e.to_string().is_empty());
                refused += 1;
            }
        }
    }
    assert!(refused > 0);
}

#[cfg(windows)]
#[test]
fn a_sample_reads_as_windows_installer_reads_it() {
    let folder = TempDir::new().unwrap();
    let path = save(&folder, "tool.msi", database(&OLD));
    let (cells, wrong) = oracle::disagreements(&path).unwrap();
    assert!(cells > 200, "{cells}");
    assert_eq!(wrong, Vec::<String>::new());
}
