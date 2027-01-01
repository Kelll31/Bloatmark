//! Where a package puts its things when folders move and names depend on
//! properties.
use super::{
    NoteCode,
    expected::{Expected, Folders, Link, Packed},
    placed::{Component, Found, Learned, Placed, file_notes, place, shortcut, starts},
};
use crate::view::{self, tests::changed};
use std::collections::HashMap;
use tempfile::TempDir;

const HOME: &str = r"C:\Users\BmOperator";

fn insert(db: &mut view::tests::Db, table: &str, width: usize, cells: &[&str]) {
    let cells = cells.iter().map(|cell| match cell.parse::<i32>() {
        Ok(number) => msi::Value::Int(number),
        Err(_) => msi::Value::Str((*cell).into()),
    });
    let mut cells: Vec<_> = cells.collect();
    cells.resize(width, msi::Value::Null);
    db.insert_rows(msi::Insert::into(table).row(cells)).unwrap();
}

/// A package with names that depend on properties, read with parameters.
fn with_properties(parameters: &[&str]) -> Expected {
    let folder = TempDir::new().unwrap();
    let file = changed(&folder, |db| {
        insert(db, "Property", 2, &["Vendor", "Acme"]);
        insert(db, "Property", 2, &["EDITION", "changed by an action"]);
        insert(db, "CustomAction", 4, &["Choose", "51", "EDITION", "x"]);
        let link = |name: &str, target: &str| {
            [name, "DesktopFolder", name, "Main", target].map(String::from)
        };
        for row in [
            link("Double", r"[INSTALLDIR]\Main program.exe"),
            link("Vendor [Vendor]", "[INSTALLDIR]Main program.exe"),
            link("Other", "[SystemFolder]cmd.exe"),
            link("Unknown", "[SOMEWHERE]"),
            link("Manual", "[INSTALLDIR]manual.chm"),
        ] {
            insert(db, "Shortcut", 12, &row.each_ref().map(String::as_str));
        }
        for (id, key) in [
            ("p1", r"Software\[Vendor]\[ProductName]"),
            ("p2", r"Software\[EDITION]"),
            ("p3", r"Software\[LEVEL]"),
        ] {
            let row = [id, "2", key, "[INSTALLDIR]a.exe", "x", "Main"];
            insert(db, "Registry", 6, &row);
        }
    });
    let parameters: Vec<_> = parameters.iter().map(|one| (*one).to_owned()).collect();
    Expected::new(&view::open(&file).unwrap(), &parameters)
}

fn names(links: &[Link]) -> Vec<&str> {
    let names = links.iter().map(|link| link.path.rsplit('\\').next());
    let mut names: Vec<_> = names.flatten().collect();
    names.sort_unstable();
    names
}

#[test]
fn a_shortcut_is_recognised_however_its_target_is_written() {
    let expected = with_properties(&[]);
    assert_eq!(
        names(&expected.links),
        [
            "Advertised.lnk",
            "Double.lnk",
            "Tool.lnk",
            "Vendor Acme.lnk"
        ]
    );
    assert_eq!(names(&expected.foreign), ["Other.lnk", "Unknown.lnk"]);
}

#[test]
fn registry_entries_are_recognised_through_fixed_properties_only() {
    let expected = with_properties(&["LEVEL=7"]);
    let folders = Folders::new(HOME, true);
    let keys = expected.registry.iter();
    let keys: Vec<_> = keys.filter_map(|(path, _)| folders.fill(path)).collect();
    let name = "Tool";
    for key in [format!(r"Acme\{name}"), "7".into()] {
        let path = format!(r"HKLM\SOFTWARE\{key} → C:\Program Files\Tool\a.exe");
        assert!(keys.contains(&path), "{path}: {keys:?}");
    }
    let [unclear] = expected.unclear.as_slice() else {
        panic!("{:?}", expected.unclear);
    };
    assert!(unclear.contains("[EDITION]"));
}

#[test]
fn a_parameter_moves_a_folder_with_everything_in_it() {
    let expected = with_properties(&[r"INSTALLDIR=D:\T\"]);
    let paths: Vec<_> = expected.files.iter().map(|file| &*file.path).collect();
    assert!(paths.contains(&r"D:\T\Main program.exe"), "{paths:?}");
    assert!(paths.contains(&r"D:\T\data\readme.txt"), "{paths:?}");
    assert!(
        expected.files[0]
            .listed
            .starts_with("[ProgramFiles64Folder]")
    );
    assert_eq!(names(&expected.links).len(), 4);
    let mut keys = expected.registry.iter();
    assert!(keys.any(|(path, _)| path.ends_with(r" → D:\T\a.exe")));
}

fn packed(path: &str, component: &str) -> Packed {
    Packed {
        path: path.into(),
        listed: path.into(),
        size: 10,
        component: component.into(),
        features: vec![],
        conditional: false,
        permanent: false,
        cached: false,
        movable: false,
    }
}

fn at(key_path: &str) -> Component {
    Component {
        local: true,
        key_path: key_path.into(),
    }
}

fn expected(files: Vec<Packed>) -> Expected {
    Expected {
        files,
        ..Expected::default()
    }
}

#[test]
fn a_folder_is_learned_from_the_ones_inside_it() {
    let package = expected(vec![
        packed(r"[P]\T\bin\a.exe", "{A}"),
        packed(r"[P]\T\lic.txt", "{R}"),
    ]);
    let components = HashMap::from([
        ("{A}".to_owned(), at(r"D:\Chosen\T\bin\a.exe")),
        ("{R}".to_owned(), at(r"02:\SOFTWARE\T\x")),
    ]);
    let folders = Folders::new(HOME, true);
    let placed = place(&package, &components, &folders, |_| false);
    assert_eq!(placed[1].path.as_deref(), Some(r"D:\Chosen\T\lic.txt"));
    assert!(!placed[1].sure, "a neighbour is no proof");

    // The same folder in two places says nothing about a third file.
    let package = expected(vec![
        packed(r"C:\T\bin\a.exe", "{A}"),
        packed(r"C:\T\lib\b.dll", "{B}"),
        packed(r"C:\T\lic.txt", "{R}"),
    ]);
    let components = HashMap::from([
        ("{A}".to_owned(), at(r"D:\One\bin\a.exe")),
        ("{B}".to_owned(), at(r"D:\Two\lib\b.dll")),
    ]);
    let placed = place(&package, &components, &folders, |_| false);
    assert!(!placed[2].sure);
    let notes = file_notes(&placed[2..], |_| true, |_| None);
    assert_eq!(notes[0].code, NoteCode::FilesUnresolved);
}

#[test]
fn a_folder_that_an_action_can_move_is_no_proof_of_a_missing_file() {
    let movable = Packed {
        movable: true,
        ..packed(r"C:\T\a.txt", "{R}")
    };
    let placed = place(
        &expected(vec![movable]),
        &HashMap::new(),
        &Folders::new(HOME, true),
        |_| false,
    );
    let code = |size| file_notes(&placed, |_| true, |_| size)[0].code;
    assert_eq!(code(None), NoteCode::FilesUnresolved);
    assert_eq!(code(Some(10)), NoteCode::FilesPresent);
}

#[test]
fn files_of_parts_that_were_not_installed_need_no_folder() {
    let one = |conditional| Placed {
        file: Packed {
            conditional,
            ..packed(r"[TARGETDIR]\eula.txt", "{A}")
        },
        path: None,
        sure: false,
        local: Some(false),
    };
    let notes = file_notes(&[one(true), one(false)], |_| true, |_| None);
    let codes: Vec<_> = notes.iter().map(|note| note.code).collect();
    assert_eq!(codes, [NoteCode::FilesUnexplained, NoteCode::FilesOptional]);
}

#[test]
fn a_shortcut_without_a_known_folder_is_not_called_missing() {
    let package = expected(vec![packed(r"[P]\T\a.exe", "{A}")]);
    let components = HashMap::from([("{A}".to_owned(), at(r"D:\T\a.exe"))]);
    let learned = Learned::new(&package, &components);
    let places = [true, false].map(|machine| Folders::new(HOME, machine));
    let found = |path: &str, there: &str| shortcut(path, &learned, &places, |p| p == there);
    let own = format!(r"{HOME}\Desktop\a.lnk");
    assert_eq!(
        found(r"[DesktopFolder]\a.lnk", &own),
        Found::At(own.clone())
    );
    assert_eq!(found(r"[DesktopFolder]\a.lnk", ""), Found::Absent);
    let moved = r"D:\T\a.lnk";
    assert_eq!(found(r"[P]\T\a.lnk", moved), Found::At(moved.into()));
    assert_eq!(found(r"[ProgramMenuFolder]\[X]\a.lnk", ""), Found::Unknown);
}

#[test]
fn a_named_program_is_one_that_was_installed() {
    let one = |folder: &str, local| Placed {
        file: packed(&format!(r"[P]\{folder}\app.exe"), "{A}"),
        path: Some(format!(r"C:\{folder}\app.exe")),
        sure: true,
        local,
    };
    let points = |placed: &[Placed]| {
        let nowhere = |_: &str| Found::Unknown;
        starts(
            &Expected::default(),
            Some("app.exe"),
            placed,
            |_| None,
            nowhere,
        )
    };
    let both = [one("x86", Some(false)), one("x64", Some(true))];
    assert_eq!(points(&both).points, [r"C:\x64\app.exe"]);
    assert_eq!(points(&[one("any", None)]).points, [r"C:\any\app.exe"]);
    let none = points(&both[..1]);
    assert!(none.points.is_empty());
    assert_eq!(none.notes[0].code, NoteCode::ProgramUnknown);
}

#[test]
fn a_moved_program_does_not_move_the_folders_of_windows() {
    let package = expected(vec![
        packed(r"[ProgramFilesFolder]\Tool\a.exe", "{A}"),
        packed(r"[ProgramFilesFolder]\Shared\x.dll", "{R}"),
        packed(r"[ProgramFilesFolder]\Acme\Tool\b.exe", "{B}"),
        packed(r"[ProgramFilesFolder]\Acme\Shared\y.dll", "{R}"),
    ]);
    let components = HashMap::from([
        ("{A}".to_owned(), at(r"C:\Program Files\Tool\a.exe")),
        ("{B}".to_owned(), at(r"D:\Acme\Tool\b.exe")),
    ]);
    let usual = r"C:\Program Files (x86)\Acme\Shared\y.dll";
    let folders = Folders::new(HOME, true);
    let placed = place(&package, &components, &folders, |path| path == usual);
    let found = [&placed[1], &placed[3]].map(|one| (one.path.as_deref().unwrap(), one.sure));
    let shared = r"C:\Program Files (x86)\Shared\x.dll";
    assert_eq!(found, [(shared, true), (usual, false)]);
}

#[test]
fn a_parameter_moves_a_folder_that_is_named_by_properties() {
    let folder = TempDir::new().unwrap();
    let file = changed(&folder, |db| {
        insert(db, "Property", 2, &["Vendor", "Acme"]);
        let target = r"[ProgramFilesFolder][Vendor]\[ProductName]";
        let action = ["Place", "51", "INSTALLDIR", target];
        insert(db, "CustomAction", 4, &action);
        let step = ["Place", "NOT INSTALLDIR", "20"];
        insert(db, "InstallExecuteSequence", 3, &step);
        let row = ["p1", "2", r"Software\T", "[INSTALLDIR]a.exe", "x", "Main"];
        insert(db, "Registry", 6, &row);
    });
    let contents = view::open(&file).unwrap();
    let read = |parameters: &[String]| {
        let expected = Expected::new(&contents, parameters);
        let mut keys = expected.registry.into_iter().map(|(path, _)| path);
        let key = keys.find(|path| path.ends_with("a.exe")).unwrap();
        let mut files = expected.files.into_iter().map(|file| file.path);
        (files.find(|path| path.ends_with(".exe")).unwrap(), key)
    };
    let (path, key) = read(&[]);
    assert_eq!(path, r"[ProgramFilesFolder]\Acme\Tool\Main program.exe");
    assert!(
        key.ends_with(r" → [ProgramFilesFolder]\Acme\Tool\a.exe"),
        "{key}"
    );
    let (path, key) = read(&[r"INSTALLDIR=C:\T".into()]);
    assert_eq!(path, r"C:\T\Main program.exe");
    assert!(key.ends_with(r" → C:\T\a.exe"), "{key}");
}
