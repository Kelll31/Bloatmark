use super::{
    changes::{Drift, leftovers},
    expected::{Expected, Folders, Own},
    job::Role,
    log::{decode, reasons},
    *,
};
use crate::view::{
    self,
    tests::{changed, two_versions},
};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const HOME: &str = r"C:\Users\BmOperator";

fn request<'a>(name: &'a str, files: &'a [PathBuf; 2], out: &'a Path) -> Request<'a> {
    Request {
        name,
        current: &files[1],
        previous: Some(&files[0]),
        parameters: &[],
        program: None,
        out,
    }
}

fn job() -> Job {
    let folder = TempDir::new().unwrap();
    let files = two_versions(&folder);
    prepare(&request("tool", &files, &folder.path().join("out"))).unwrap()
}

fn survey(entries: &[(&str, u64)]) -> Survey {
    let entries = entries.iter().map(|(path, stamp)| ((*path).into(), *stamp));
    Survey {
        entries: entries.collect(),
        unreadable: 0,
    }
}

/// Notes about things that appeared, as `code: first, second`.
fn left(added: &[&str], own: &Own, drift: &Drift) -> Vec<String> {
    let added: Vec<_> = added.iter().map(|path| (*path, 1)).collect();
    let changes = diff(&Survey::default(), &survey(&added));
    let notes = leftovers(&changes, own, drift, HOME);
    let line = |note: &Note| format!("{}: {}", note.code.code(), note.items.join(", "));
    notes.iter().map(line).collect()
}

#[test]
fn a_prepared_check_holds_both_packages_and_opens_again() {
    let folder = TempDir::new().unwrap();
    let files = two_versions(&folder);
    let out = folder.path().join("out");
    let parameters = ["INSTALLDIR=D:\\My tools\\".to_owned(), "LEVEL=2".into()];
    let request = Request {
        parameters: &parameters,
        program: Some(r"tool\main PROGRAM.exe"),
        ..request("my-tool-1", &files, &out)
    };
    let job = prepare(&request).unwrap();
    assert_eq!(job.current.version, "1.3.0");
    assert_eq!(job.current.file, "new.msi");
    assert_eq!(job.previous.as_ref().unwrap().version, "1.2.0");
    assert_eq!(
        job.arguments().unwrap(),
        [r#"INSTALLDIR="D:\My tools\""#, r#"LEVEL="2""#]
    );
    let place = out.join("my-tool-1");
    assert_eq!(load(&place).unwrap(), job);
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
    assert!(prepare(&request).is_err(), "the name is taken");

    // Windows Installer refuses an update whose file has another name.
    assert!(place.join(r"previous\old.msi").is_file());
    let current = place.join(job.package(Role::Current).unwrap());
    assert_eq!(current, place.join(r"current\new.msi"));
    let mut bytes = std::fs::read(&current).unwrap();
    bytes.push(0);
    std::fs::write(&current, bytes).unwrap();
    assert!(load(&place).is_err(), "another package");
}

#[test]
fn a_refused_check_leaves_nothing_behind() {
    let folder = TempDir::new().unwrap();
    let files = two_versions(&folder);
    let out = folder.path().join("out");
    for name in [
        "",
        "Tool",
        "a b",
        "..",
        r"a\b",
        "-a",
        "a-",
        "имя",
        &"a".repeat(41),
    ] {
        assert!(prepare(&request(name, &files, &out)).is_err(), "{name:?}");
    }
    let same = [files[1].clone(), files[1].clone()];
    assert!(prepare(&request("same", &same, &out)).is_err());
    for program in ["Main.exe", "program.exe", r"other\Main program.exe"] {
        let request = Request {
            program: Some(program),
            ..request("tool", &files, &out)
        };
        assert!(prepare(&request).is_err(), "{program}");
    }
    assert!(!out.exists());
}

#[test]
fn packages_that_the_guest_cannot_use_are_refused() {
    type Edit = fn(&mut view::tests::Db);
    let outside: Edit = |db| {
        view::tests::add(
            db,
            "Media",
            "DiskId*# LastSequence# Cabinet",
            &["1¦3¦data.cab"],
        );
    };
    let inside: Edit = |db| {
        view::tests::add(
            db,
            "Media",
            "DiskId*# LastSequence# Cabinet",
            &["1¦3¦#data.cab"],
        );
    };
    let loose: Edit = |db| db.summary_info_mut().set_word_count(0);
    let arm: Edit = |db| db.summary_info_mut().set_arch("Arm64");
    for (edit, accepted) in [
        (inside, true),
        (outside, false),
        (loose, false),
        (arm, false),
    ] {
        let folder = TempDir::new().unwrap();
        let file = changed(&folder, edit);
        let files = [file.clone(), file];
        let out = folder.path().join("out");
        let request = Request {
            previous: None,
            ..request("tool", &files, &out)
        };
        assert_eq!(prepare(&request).is_ok(), accepted);
    }
}

#[test]
fn parameters_cannot_change_what_the_check_does() {
    let with = |parameters: &[&str]| Job {
        parameters: parameters.iter().map(|p| (*p).into()).collect(),
        ..job()
    };
    for good in [
        "ALLUSERS=1",
        "MSIINSTALLPERUSER=",
        "A_1.B=c d=e",
        "NAME=Имя",
    ] {
        with(&[good]).validate().unwrap();
    }
    for bad in [
        "REMOVE=ALL",
        "REBOOT=Force",
        "TRANSFORMS=a.mst",
        "Level=1",
        "LEVEL",
        "=1",
        "1A=1",
        "/qb",
        "A B=1",
        "A=\"1\" REMOVE=\"ALL",
        "A=1\n2",
    ] {
        assert!(with(&[bad]).validate().is_err(), "{bad:?}");
    }
    assert!(with(&["A=1", "A=2"]).validate().is_err());
    for (program, good) in [
        ("app.exe", true),
        (r"bin\App.EXE", true),
        ("app.cmd", false),
        (r"C:\app.exe", false),
        ("app.exe\" /x", false),
    ] {
        let job = Job {
            program: Some(program.into()),
            ..job()
        };
        assert_eq!(job.validate().is_ok(), good, "{program}");
    }
}

#[test]
fn a_description_with_unknown_fields_is_refused() {
    let mut value = serde_json::to_value(job()).unwrap();
    assert!(serde_json::from_value::<Job>(value.clone()).is_ok());
    value["command"] = "cmd.exe".into();
    assert!(serde_json::from_value::<Job>(value).is_err());
}

#[test]
fn the_status_of_a_check_follows_from_its_notes() {
    use NoteCode as N;
    for (codes, status) in [
        (vec![], Status::Passed),
        (vec![N::ProgramClosed, N::RestartNeeded], Status::Attention),
        (vec![N::FilesLeft, N::OwnFilesLeft], Status::Failed),
        (vec![N::NothingToStart], Status::NotApplicable),
        (vec![N::NoFiles], Status::NotApplicable),
        (vec![N::FilesPresent, N::FilesUnresolved], Status::Attention),
        (vec![N::WindowShown, N::ShortcutMissing], Status::Attention),
        (vec![N::Interrupted], Status::NotRun),
        (vec![N::RestartNeeded, N::InstallerBusy], Status::NotRun),
    ] {
        let notes = codes.iter().map(|code| Note::plain(*code)).collect();
        assert_eq!(
            Check::done(CheckId::Install, notes).status,
            status,
            "{codes:?}"
        );
    }
    let mut report = Report::new(Scenario::Clean, job());
    report.validate().unwrap();
    assert_eq!(report.status(), Status::NotRun);
    report.checks[0] = Check::done(CheckId::Install, vec![Note::plain(N::Interrupted)]);
    report.validate().unwrap();
    assert_eq!(report.status(), Status::NotRun);
    for check in &mut report.checks {
        *check = Check::done(check.id, vec![]);
    }
    assert_eq!(report.status(), Status::Passed);
    report.checks[0].notes = vec![Note::plain(N::InstallerFailed)];
    assert!(
        report.validate().is_err(),
        "a failure cannot count as passed"
    );
    report.checks.swap(0, 1);
    assert!(report.validate().is_err());
}

#[test]
fn a_result_counts_only_with_every_guest_and_a_clean_disk() {
    let job = job();
    let guest = |scenario: Scenario| {
        let mut report = Report::new(scenario, job.clone());
        for check in &mut report.checks {
            *check = Check::done(check.id, vec![]);
        }
        GuestResult {
            scenario,
            report: Some(report),
            disk: Some(Disk::default()),
            problem: None,
        }
    };
    let exam = Exam {
        schema_version: 1,
        run_id: uuid::Uuid::new_v4().to_string(),
        job: job.clone(),
        guests: vec![guest(Scenario::Clean), guest(Scenario::Upgrade)],
    };
    exam.validate().unwrap();
    assert_eq!(exam.status(), Status::Passed);
    let change = |edit: fn(&mut Exam)| {
        let mut exam = exam.clone();
        edit(&mut exam);
        (exam.validate().is_ok(), exam.status())
    };
    assert_eq!(
        change(|e| e.guests[1].report = None),
        (true, Status::NotRun)
    );
    assert_eq!(change(|e| e.guests[0].disk = None), (true, Status::NotRun));
    let found = change(|e| {
        e.guests[0].disk = Some(Disk {
            looked_for: 1,
            still_there: vec![r"C:\a".into()],
            not_checked: 0,
        });
    });
    assert_eq!(found, (true, Status::Failed));
    let found = change(|e| {
        e.guests[0].disk = Some(Disk {
            not_checked: 1,
            ..Disk::default()
        });
    });
    assert_eq!(found, (true, Status::Attention));
    assert!(!change(|e| drop(e.guests.pop())).0);
    assert!(!change(|e| e.job.name = "other".into()).0);
}

#[test]
fn long_lists_and_texts_are_cut_and_counted() {
    let note = Note::new(NoteCode::FilesLeft, (0..1000).map(|n| n.to_string()));
    assert_eq!((note.items.len(), note.total), (200, 1000));
    let note = Note::new(NoteCode::FilesLeft, ["я".repeat(5000)]);
    assert!(note.items[0].len() <= 2048 && note.items[0].ends_with('…'));
}

#[test]
fn two_looks_differ_in_what_appeared_changed_and_vanished() {
    let before = survey(&[("a", 1), ("b", 1), ("c", 1)]);
    let after = survey(&[("b", 2), ("c", 1), ("d", 1)]);
    let found = diff(&before, &after);
    let line = |change: &Change| format!("{:?} {}", change.kind, change.path);
    let found: Vec<_> = found.iter().map(line).collect();
    assert_eq!(found, ["Removed a", "Changed b", "Added d"]);
}

#[test]
fn leftovers_are_grouped_by_what_they_mean() {
    let mut own = Own::default();
    own.add(r"C:\Program Files\Tool\tool.exe", false);
    own.add(r"C:\Program Files\Tool\keep.txt", true);
    own.add(r"HKLM\SOFTWARE\Tool → Port", false);
    let notes = left(
        &[
            r"C:\Program Files\Tool\",
            r"C:\Program Files\Tool\TOOL.EXE",
            r"C:\Program Files\Tool\keep.txt",
            r"C:\Program Files\Tool\cache\",
            r"C:\Program Files\Tool\cache\1.bin",
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Tool.lnk",
            r"C:\Users\BmOperator\AppData\Roaming\Tool\",
            r"C:\Users\BmOperator\AppData\Roaming\Tool\settings.ini",
            r"C:\Windows\Prefetch\TOOL.EXE-1.pf",
            r"C:\Windows\System32\Tasks\Tool update",
            r"HKCU\Software\Tool\",
            r"HKCU\Software\Microsoft\Office → last",
            r"HKLM\SOFTWARE\Tool → Port",
            r"HKLM\SOFTWARE\Tool\",
            r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment → TOOL",
            r"HKLM\SYSTEM\CurrentControlSet\Services\ToolSvc\",
            r"HKLM\SYSTEM\CurrentControlSet\Services\ToolSvc → Start",
            r"HKLM\SYSTEM\CurrentControlSet\Services\CDPUserSvc_4f2a1\",
            r"HKLM\SYSTEM\CurrentControlSet\Services\Updater_2026\",
            r"HKLM\SYSTEM\CurrentControlSet\Services\W32Time\Config → Last",
        ],
        &own,
        &Drift::new(
            &[],
            &survey(&[(r"HKLM\SYSTEM\CurrentControlSet\Services\CDPUserSvc\", 1)]),
        ),
    );
    assert_eq!(
        notes,
        [
            r"own_files_left: C:\Program Files\Tool\TOOL.EXE",
            r"own_registry_left: HKLM\SOFTWARE\Tool → Port",
            r"permanent_left: C:\Program Files\Tool\keep.txt",
            r"files_left: C:\Program Files\Tool\",
            r"registry_left: HKLM\SOFTWARE\Tool\",
            r"services_left: HKLM\SYSTEM\CurrentControlSet\Services\ToolSvc\, HKLM\SYSTEM\CurrentControlSet\Services\Updater_2026\",
            r"tasks_left: C:\Windows\System32\Tasks\Tool update",
            r"shortcuts_left: C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Tool.lnk",
            r"environment_changed: HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment → TOOL",
            r"user_data_left: C:\Users\BmOperator\AppData\Roaming\Tool\, HKCU\Software\Tool\",
            r"windows_own: C:\Windows\Prefetch\TOOL.EXE-1.pf, HKCU\Software\Microsoft\Office → last, HKLM\SYSTEM\CurrentControlSet\Services\CDPUserSvc_4f2a1\, HKLM\SYSTEM\CurrentControlSet\Services\W32Time\Config → Last",
        ]
    );
}

#[test]
fn what_starts_or_can_be_run_is_not_called_user_data() {
    let home = |rest: &str| format!(r"{HOME}\{rest}");
    let paths = [
        home(r"AppData\Local\Tool\settings.ini"),
        home(r"AppData\Local\Tool\tool.exe"),
        home(r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\tool.vbs"),
        home(r"Desktop\Tool.url"),
        r"HKCU\Software\Classes\.tool\".into(),
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run → Tool".into(),
        r"HKCU\Software\Tool\".into(),
    ];
    let paths: Vec<_> = paths.iter().map(String::as_str).collect();
    let notes = left(&paths, &Own::default(), &Drift::default());
    assert_eq!(
        notes,
        [
            format!(
                "files_left: {}, {}, {}",
                home(r"AppData\Local\Tool\tool.exe"),
                home(r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\tool.vbs"),
                home(r"Desktop\Tool.url")
            ),
            r"registry_left: HKCU\Software\Classes\.tool\, HKCU\Software\Microsoft\Windows\CurrentVersion\Run → Tool".into(),
            format!(
                r"user_data_left: {}, HKCU\Software\Tool\",
                home(r"AppData\Local\Tool\settings.ini")
            ),
        ]
    );
}

#[test]
fn a_clean_removal_still_shows_what_windows_changed() {
    let notes = left(
        &[r"C:\Windows\Temp\x.log"],
        &Own::default(),
        &Drift::default(),
    );
    assert_eq!(
        notes,
        ["nothing_left: ", r"windows_own: C:\Windows\Temp\x.log"]
    );
}

#[test]
fn work_folders_of_the_assembly_cache_belong_to_windows() {
    // Both Windows 11 guests showed the empty folder alongside NGEN activity.
    // Only the directory names are evidence of routine system activity.
    let notes = left(
        &[
            r"C:\Windows\assembly\temp\",
            r"C:\Windows\assembly\tmp\",
            r"C:\Windows\assembly\temp\vendor.dll",
            r"C:\Windows\assembly\tmp\setup.log",
            r"C:\Windows\assembly\GAC_MSIL\Tool\",
        ],
        &Own::default(),
        &Drift::default(),
    );

    assert_eq!(
        notes,
        [
            r"files_left: C:\Windows\assembly\GAC_MSIL\Tool\, C:\Windows\assembly\temp\vendor.dll, C:\Windows\assembly\tmp\setup.log",
            r"windows_own: C:\Windows\assembly\temp\, C:\Windows\assembly\tmp\",
        ]
    );
}

#[test]
fn places_that_change_on_their_own_are_learned_but_shared_ones_are_not() {
    let changed = |path: &str| Change {
        kind: ChangeKind::Changed,
        path: path.into(),
    };
    let changes = [
        changed(r"C:\Windows\System32\Vendor\State\a.dat"),
        changed(r"C:\ProgramData\log.txt"),
        changed(r"HKLM\SOFTWARE\Classes\.x\"),
        changed(r"C:\Program Files\Common Files\b.txt"),
    ];
    let drift = Drift::new(&changes, &Survey::default());
    let notes = left(
        &[
            r"C:\Windows\System32\Vendor\State\deeper\b.dat",
            r"C:\ProgramData\log.txt",
            r"C:\ProgramData\Tool\",
            r"C:\Program Files\Common Files\Tool\",
            r"HKLM\SOFTWARE\Classes\.tool\",
        ],
        &Own::default(),
        &drift,
    );
    assert_eq!(
        notes,
        [
            r"files_left: C:\Program Files\Common Files\Tool\, C:\ProgramData\Tool\",
            r"registry_left: HKLM\SOFTWARE\Classes\.tool\",
            r"windows_own: C:\ProgramData\log.txt, C:\Windows\System32\Vendor\State\deeper\b.dat",
        ]
    );
}

#[test]
fn changed_and_removed_things_count_only_where_programs_live() {
    let before = survey(&[
        (r"C:\Program Files\Other\data.bin", 1),
        (r"C:\Windows\System32\shared.dll", 1),
        (r"C:\Windows\System32\state.dat", 1),
        (
            r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment → Path",
            1,
        ),
        (r"HKLM\SOFTWARE\Classes\.zip → @", 1),
    ]);
    let after = survey(&[
        (r"C:\Windows\System32\shared.dll", 2),
        (r"C:\Windows\System32\state.dat", 2),
        (
            r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment → Path",
            2,
        ),
    ]);
    let notes = leftovers(
        &diff(&before, &after),
        &Own::default(),
        &Drift::default(),
        HOME,
    );
    let found: Vec<_> = notes.iter().map(|n| (n.code.code(), n.total)).collect();
    assert_eq!(
        found,
        [
            ("environment_changed", 1),
            ("system_changed", 1),
            ("system_removed", 2),
            ("windows_own", 1),
        ]
    );
}

fn program(expected: &Expected) -> &super::expected::Packed {
    let mut files = expected.files.iter();
    files.find(|file| file.path.ends_with(".exe")).unwrap()
}

#[test]
fn a_package_names_its_files_programs_and_registry() {
    let folder = TempDir::new().unwrap();
    let [old, _] = two_versions(&folder);
    let expected = Expected::new(&view::open(&old).unwrap(), &[]);
    let folders = Folders::new(HOME, true);
    let main = program(&expected);
    assert_eq!(
        folders.resolve(&main.path).unwrap(),
        r"C:\Program Files\Tool\Main program.exe"
    );
    assert_eq!(
        (main.size, main.conditional, main.permanent),
        (1000, true, false)
    );
    assert!(expected.files.iter().any(|file| file.permanent));
    let links: Vec<_> = expected
        .links
        .iter()
        .map(|link| folders.resolve(&link.path).unwrap())
        .collect();
    assert_eq!(
        links,
        [
            r"C:\Users\Public\Desktop\Advertised.lnk",
            r"C:\Users\Public\Desktop\Tool.lnk"
        ]
    );
    let keys: Vec<_> = expected
        .registry
        .iter()
        .map(|(path, _)| path.as_str())
        .collect();
    for path in [
        r"HKLM\SOFTWARE\Tool → Port",
        r"HKLM\SOFTWARE\WOW6432Node\Tool → Port",
        r"HKLM\SOFTWARE\Tool → Path",
        r"HKCU\Software\Tool\Empty\",
        r"HKLM\SYSTEM\CurrentControlSet\Services\ToolSvc\",
    ] {
        assert!(keys.contains(&path), "{path}: {keys:?}");
    }
    assert!(
        !keys.iter().any(|key| key.contains("Old")),
        "removed by the package"
    );
}

#[test]
fn a_shortcut_that_removes_the_program_is_never_opened() {
    let folder = TempDir::new().unwrap();
    let file = changed(&folder, |db| {
        view::tests::add(
            db,
            "FeatureComponents",
            "Feature_* Component_*",
            &["Main¦Main", "Extra¦Main"],
        );
        let row = [
            "bad",
            "DesktopFolder",
            "Uninstall",
            "Main",
            "[SystemFolder]msiexec.exe",
        ];
        let mut cells: Vec<_> = row
            .iter()
            .map(|text| msi::Value::Str((*text).into()))
            .collect();
        cells.resize(12, msi::Value::Null);
        db.insert_rows(msi::Insert::into("Shortcut").row(cells))
            .unwrap();
    });
    let expected = Expected::new(&view::open(&file).unwrap(), &[]);
    assert_eq!(expected.links.len(), 2);
    assert!(
        expected
            .links
            .iter()
            .all(|link| !link.path.contains("Uninstall"))
    );
    assert_eq!(program(&expected).features, ["Main", "Extra"]);
}

#[test]
fn folders_that_only_the_installer_knows_stay_unresolved() {
    let folders = Folders::new(HOME, false);
    assert_eq!(
        folders.resolve(r"[ProgramMenuFolder]\Tool").unwrap(),
        r"C:\Users\BmOperator\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Tool"
    );
    assert_eq!(folders.resolve(r"C:\Tool\a.txt").unwrap(), r"C:\Tool\a.txt");
    assert_eq!(folders.resolve(r"[CHOSEN]\a.txt"), None);
    assert_eq!(folders.resolve(r"[WindowsFolder]\[X]\a.txt"), None);
}

#[test]
fn the_log_says_why_an_installation_stopped() {
    let log = "\
Action start 10:00:01: InstallInitialize.\r\n\
MSI (s) (34:10) [10:00:02:000]: Note: 1: 1708 \r\n\
CustomAction Prepare returned actual error code 1603 (note this may not be 100% accurate)\r\n\
Action ended 10:00:02: Prepare. Return value 3.\r\n\
Action ended 10:00:02: INSTALL. Return value 3.\r\n\
MSI (s) (34:10) [10:00:02:010]: Product: Tool -- Error 1721. There is a problem with this package.\r\n\
\r\n\
Error 1721. There is a problem with this package.\r\n\
MSI (s) (34:10) [10:00:02:020]: Product: Tool -- Installation failed.\r\n\
Property(S): ErrorDialog = Error 12\r\n";
    let expected = [
        "CustomAction Prepare returned actual error code 1603 (note this may not be 100% accurate)",
        "INSTALL",
        "Error 1721. There is a problem with this package.",
    ];
    let wide: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(log.encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    assert_eq!(reasons(&decode(&wide)), expected);
    assert_eq!(reasons(&decode(log.as_bytes())), expected);
    let refused = "MSI (c) (1:2) [10:00:00:000]: Product: Tool -- A newer version is installed.";
    assert_eq!(reasons(refused), ["A newer version is installed."]);
    assert!(reasons("Action ended 10:00:02: INSTALL. Return value 1.").is_empty());
}

#[test]
fn every_code_is_written_once_and_read_back() {
    let mut seen = std::collections::HashSet::new();
    for code in NoteCode::ALL {
        assert!(seen.insert(code.code()));
        let text = serde_json::to_string(code).unwrap();
        assert_eq!(text, format!("\"{}\"", code.code()));
        assert_eq!(serde_json::from_str::<NoteCode>(&text).unwrap(), *code);
    }
    for scenario in Scenario::ALL {
        assert_eq!(Scenario::of_guest(scenario.guest()), Some(*scenario));
    }
}

mod files {
    use crate::exam::{
        expected::{Expected, Folders, Packed},
        placed::{Component, Found, MAX_PROGRAMS, Placed, Starts, file_notes, place, starts},
        {NoteCode, expected::Link},
    };
    use std::collections::HashMap;

    fn packed(path: &str, component: &str, features: &[&str]) -> Packed {
        Packed {
            path: path.into(),
            listed: path.into(),
            size: 10,
            component: component.into(),
            features: features.iter().map(|f| (*f).into()).collect(),
            conditional: false,
            permanent: false,
            cached: false,
            movable: false,
        }
    }

    fn component(key_path: &str) -> Component {
        Component {
            local: true,
            key_path: key_path.into(),
        }
    }

    #[test]
    fn files_are_found_in_the_folder_that_the_installer_chose() {
        let expected = Expected {
            files: vec![
                packed(r"[ProgramFiles64Folder]\Tool\tool.exe", "{A}", &[]),
                packed(r"[ProgramFiles64Folder]\Tool\lang\en.txt", "{B}", &[]),
                packed(r"[OTHER]\x.txt", "{C}", &[]),
                packed(r"[WindowsFolder]\tool.ini", "", &[]),
                packed(r"[UNKNOWN]\y.txt", "{D}", &[]),
            ],
            ..Expected::default()
        };
        let components = HashMap::from([
            ("{A}".to_owned(), component(r"D:\Chosen\Tool\tool.exe")),
            ("{B}".to_owned(), component(r"02:\SOFTWARE\Tool\Installed")),
            ("{C}".to_owned(), component(r"E:\Data\")),
            (
                "{D}".to_owned(),
                Component {
                    local: false,
                    key_path: String::new(),
                },
            ),
        ]);
        let placed = place(
            &expected,
            &components,
            &Folders::new(super::HOME, true),
            |_| false,
        );
        let paths: Vec<_> = placed.iter().map(|p| p.path.as_deref()).collect();
        assert_eq!(
            paths,
            [
                Some(r"D:\Chosen\Tool\tool.exe"),
                Some(r"D:\Chosen\Tool\lang\en.txt"),
                Some(r"E:\Data\x.txt"),
                Some(r"C:\Windows\tool.ini"),
                None,
            ]
        );
    }

    #[test]
    fn a_file_in_the_assembly_cache_does_not_move_the_others() {
        let library = Packed {
            cached: true,
            ..packed(r"[F]\Tool\lib.dll", "{L}", &[])
        };
        let lost = Packed {
            cached: true,
            ..packed(r"[F]\Tool\lost.dll", "{X}", &[])
        };
        let files = vec![
            packed(r"[F]\Tool\tool.exe", "{A}", &[]),
            library,
            lost,
            packed(r"[F]\Tool\lang\en.txt", "", &[]),
        ];
        let expected = Expected {
            files,
            ..Expected::default()
        };
        let cache = r"C:\Windows\Microsoft.NET\assembly\GAC_MSIL\lib\v4.0_1\lib.dll";
        let components = HashMap::from([
            ("{A}".to_owned(), component(r"D:\Tool\tool.exe")),
            ("{L}".to_owned(), component(cache)),
        ]);
        let placed = place(
            &expected,
            &components,
            &Folders::new(super::HOME, true),
            |_| false,
        );
        let paths: Vec<_> = placed.iter().map(|p| p.path.as_deref()).collect();
        assert_eq!(
            paths,
            [
                Some(r"D:\Tool\tool.exe"),
                Some(cache),
                None,
                Some(r"D:\Tool\lang\en.txt")
            ]
        );
    }

    fn link(name: &str, target: &str, component: &str) -> Link {
        Link {
            path: name.into(),
            target: target.into(),
            component: component.into(),
        }
    }

    fn start(links: Vec<Link>, chosen: Option<&str>) -> Starts {
        let expected = Expected {
            links,
            ..Expected::default()
        };
        let placed = [Placed {
            file: packed(r"[F]\Tool\tool.exe", "{A}", &[]),
            path: Some(r"D:\Tool\tool.exe".into()),
            sure: true,
            local: Some(true),
        }];
        let installed = |code: &str| Some(code != "{OFF}");
        let find = |path: &str| match path.starts_with("lost") {
            true => Found::Absent,
            false => Found::At(path.to_owned()),
        };
        starts(&expected, chosen, &placed, installed, find)
    }

    fn codes(starts: &Starts) -> Vec<(NoteCode, u64)> {
        let notes = starts.notes.iter();
        notes.map(|note| (note.code, note.total)).collect()
    }

    #[test]
    fn a_shortcut_that_is_not_opened_is_named() {
        let found = start(
            vec![
                link("a", "1.exe", "{A}"),
                link("same", "1.exe", "{A}"),
                link("lost", "2.exe", "{A}"),
                link("lost too", "3.exe", "{OFF}"),
            ],
            None,
        );
        assert_eq!(found.points, ["a"]);
        assert_eq!(codes(&found), [(NoteCode::ShortcutMissing, 1)]);

        let many = (0..MAX_PROGRAMS + 2).map(|n| link(&n.to_string(), &n.to_string(), "{A}"));
        let found = start(many.collect(), None);
        assert_eq!(found.points.len(), MAX_PROGRAMS);
        assert_eq!(codes(&found), [(NoteCode::ProgramsNotTried, 2)]);

        let found = start(vec![], None);
        assert_eq!(codes(&found), [(NoteCode::NothingToStart, 0)]);
    }

    #[test]
    fn an_unknown_program_gives_way_to_the_shortcuts() {
        let found = start(vec![link("a", "1.exe", "{A}")], Some(r"Tool\TOOL.exe"));
        assert_eq!(found.points, [r"D:\Tool\tool.exe"]);
        assert!(found.notes.is_empty());
        let found = start(vec![link("a", "1.exe", "{A}")], Some("ool.exe"));
        assert_eq!(found.points, ["a"]);
        assert_eq!(codes(&found), [(NoteCode::ProgramUnknown, 1)]);
    }

    #[test]
    fn a_check_without_any_file_says_so() {
        let notes = file_notes(&[], |_| true, |_| None);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].code, NoteCode::NoFiles);
    }

    #[test]
    fn one_of_two_alternative_files_is_enough() {
        let one = |local| Placed {
            file: packed("a", "{A}", &["Main"]),
            path: Some("a".into()),
            sure: true,
            local: Some(local),
        };
        let notes = file_notes(&[one(true), one(false)], |_| true, |_| Some(10));
        let found: Vec<_> = notes.iter().map(|n| (n.code, n.total)).collect();
        assert_eq!(
            found,
            [(NoteCode::FilesPresent, 1), (NoteCode::FilesOptional, 1)]
        );
    }

    #[test]
    fn a_missing_file_is_a_failure_only_when_it_should_be_there() {
        let one = |name: &str, local, features: &[&str]| Placed {
            file: packed(name, "{A}", features),
            path: Some(name.into()),
            sure: true,
            local,
        };
        let placed = [
            one("there", Some(true), &["Main"]),
            one("resized", Some(true), &["Main"]),
            one("missing", Some(true), &["Main"]),
            one("no code", None, &["Main"]),
            one("not chosen", Some(false), &["Extra"]),
            one("skipped", Some(false), &["Main"]),
            Placed {
                path: None,
                ..one("unknown", None, &[])
            },
        ];
        let notes = file_notes(
            &placed,
            |feature| feature == "Main",
            |path| match path {
                "there" => Some(10),
                "resized" => Some(11),
                _ => None,
            },
        );
        let found: Vec<_> = notes
            .iter()
            .map(|n| (n.code.code(), n.total, n.items.join(",")))
            .collect();
        assert_eq!(
            found,
            [
                ("files_present", 1, String::new()),
                ("files_missing", 2, "missing,no code".into()),
                ("files_changed", 1, "resized".into()),
                ("files_unexplained", 1, "skipped".into()),
                ("files_optional", 1, "not chosen".into()),
                ("files_unresolved", 1, "unknown".into()),
            ]
        );
    }
}

#[test]
fn parameters_on_one_line_are_separated_like_on_a_command_line() {
    let line = r#"A=1  DIR="C:\Program Files\Tool" EMPTY="" "#;
    let all = super::split(line).unwrap();
    assert_eq!(all, ["A=1", r"DIR=C:\Program Files\Tool", "EMPTY="]);
    assert!(super::split("  ").unwrap().is_empty());
    let double = r#"A="say ""yes"" now""#;
    for bad in ["A=\"1", "name=1", "A", "/qn", "REBOOT=Force", double] {
        assert!(super::split(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_change_of_windows_beside_a_place_of_programs_does_not_hide_it() {
    const EXPLORER: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer";
    let before = Survey::default();
    let changes = diff(&before, &survey(&[(&format!("{EXPLORER} → Counter"), 1)]));
    let drift = Drift::new(&changes, &before);
    let overlay = format!(r"{EXPLORER}\ShellIconOverlayIdentifiers\Tool\");
    let other = format!(r"{EXPLORER}\Other\");
    let notes = left(&[&overlay, &other], &Own::default(), &drift);
    assert!(
        notes.contains(&format!("registry_left: {overlay}")),
        "{notes:?}"
    );
    assert!(
        notes.contains(&format!("windows_own: {other}")),
        "{notes:?}"
    );
}
