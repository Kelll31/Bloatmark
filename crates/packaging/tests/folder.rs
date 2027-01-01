//! Ordinary program folders: any Windows name, product data and shortcuts.
use bloatmark_packaging::*;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use tempfile::{TempDir, tempdir};

const PROGRAM: &str = "Мой редактор (x64)+.exe";

struct Folder {
    root: TempDir,
}

impl Folder {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let root = tempdir().unwrap();
        for (name, bytes) in files {
            let path = root.path().join("input").join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        Self { root }
    }

    fn real() -> Self {
        Self::new(&[
            (PROGRAM, b"harmless main program"),
            ("Second Tool & Co.exe", b"harmless second program"),
            ("Данные/Справка по работе.txt", "текст".as_bytes()),
            ("Docs/日本語 $(var.X) !(loc.Y) 'q'.txt", b"wide"),
            ("настройки.конфиг", b"non-ASCII extension"),
        ])
    }

    fn input(&self) -> PathBuf {
        self.root.path().join("input")
    }

    fn store(&self) -> PathBuf {
        self.root.path().join("store")
    }

    fn import(&self, version: &str) -> Result<Plan> {
        import(&Import {
            root: &self.input(),
            store: &self.store(),
            app_id: "local.editor",
            version,
            product: Product {
                name: "Мой редактор & Co".into(),
                publisher: "ООО «Пример»".into(),
                website: "https://example.org/about?a=1&b=2".into(),
                support: "https://example.org/help".into(),
                icon: None,
            },
            authorized: true,
        })
    }

    fn approved(&self) -> Plan {
        let mut plan = self.import("1.0.0").unwrap();
        include_files(&mut plan);
        plan
    }

    fn build(&self, plan: &Plan, name: &str) -> Result<Build> {
        build(plan, &self.store(), &self.root.path().join(name), "native")
    }
}

fn include_files(plan: &mut Plan) {
    let ids: Vec<_> = plan
        .entries
        .iter()
        .filter(|e| e.kind == "file")
        .map(|e| e.evidence_id.clone())
        .collect();
    plan.decide_batch(&ids, Decision::Include, "test", "")
        .unwrap();
}

fn shortcut(name: &str, target: &str, arguments: &str) -> Shortcut {
    Shortcut {
        name: name.into(),
        target: format!("app/{target}"),
        arguments: arguments.into(),
    }
}

fn database(path: &Path) -> msi::Package<Cursor<Vec<u8>>> {
    msi::Package::open(Cursor::new(fs::read(path).unwrap())).unwrap()
}

fn column(path: &Path, table: &str, name: &str) -> Vec<String> {
    let mut values: Vec<_> = database(path)
        .select_rows(msi::Select::table(table))
        .unwrap()
        .map(|row| row[name].as_str().unwrap_or_default().to_owned())
        .collect();
    values.sort();
    values
}

fn codes(plan: &Plan) -> Vec<String> {
    plan.lint().blockers.into_iter().map(|b| b.code).collect()
}

fn icon() -> Vec<u8> {
    include_bytes!("../../../assets/brand/Bloatmark.ico").to_vec()
}

#[test]
fn a_folder_with_spaces_and_cyrillic_names_becomes_a_checked_msi() {
    let folder = Folder::real();
    let mut plan = folder.approved();
    assert_eq!(plan.schema_version, 2);
    plan.shortcuts = vec![
        shortcut(
            "Мой редактор",
            PROGRAM,
            "--open \"C:\\Мои файлы\" [x] {y} a|b",
        ),
        shortcut("Second (tool)", "Second Tool & Co.exe", ""),
    ];
    let built = folder.build(&plan, "package").unwrap();
    assert_eq!(built.inspection.product_name, "Мой редактор & Co");
    assert_eq!(built.inspection.manufacturer, "ООО «Пример»");
    assert_eq!(built.inspection.file_count, 5);
    if cfg!(windows) {
        assert_eq!(built.database_api, "passed");
    }
    let path = folder.root.path().join("package/package.msi");
    let files = column(&path, "File", "FileName");
    for name in [
        PROGRAM,
        "日本語 $(var.X) !(loc.Y) 'q'.txt",
        "настройки.конфиг",
    ] {
        assert!(files.iter().any(|f| f.ends_with(name)), "{files:?}");
    }
    assert!(files.iter().all(|name| {
        name.split('|')
            .next()
            .unwrap()
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"~.".contains(&b))
    }));
    assert!(
        column(&path, "Directory", "DefaultDir")
            .iter()
            .any(|d| d.ends_with("|Данные"))
    );
    assert_eq!(column(&path, "Shortcut", "Name").len(), 2);
    assert_eq!(
        column(&path, "Shortcut", "Arguments"),
        ["", "--open \"C:\\Мои файлы\" [\\[]x[\\]] [\\{]y[\\}] a|b"]
    );
    let properties = column(&path, "Property", "Value");
    assert!(properties.contains(&"https://example.org/about?a=1&b=2".into()));
    assert!(properties.contains(&"https://example.org/help".into()));
}

#[test]
fn western_text_keeps_the_verified_code_page() {
    let folder = Folder::new(&[("My App (x64)+ é.exe", b"program")]);
    let mut plan = folder.approved();
    let product = plan.product.as_mut().unwrap();
    product.name = "Café".into();
    product.publisher = "Example".into();
    plan.shortcuts[0].name = "Café".into();
    folder.build(&plan, "package").unwrap();
    let db = database(&folder.root.path().join("package/package.msi"));
    assert_eq!(db.database_codepage(), msi::CodePage::Windows1252);
}

#[test]
fn single_script_text_uses_its_own_code_page() {
    for (name, page) in [
        ("Мой редактор ёлка (x64)+.exe", msi::CodePage::Windows1251),
        ("Zażółć gęślą.exe", msi::CodePage::Windows1250),
        ("Ελληνικά.exe", msi::CodePage::Windows1253),
        ("Привет é 日本.exe", msi::CodePage::Utf8),
    ] {
        let folder = Folder::new(&[(name, b"program")]);
        let mut plan = folder.approved();
        let title = name.trim_end_matches(".exe").to_owned();
        *plan.product.as_mut().unwrap() = Product {
            name: title.clone(),
            publisher: title.clone(),
            ..Default::default()
        };
        plan.shortcuts[0].name = title;
        folder.build(&plan, "package").unwrap();
        let db = database(&folder.root.path().join("package/package.msi"));
        assert_eq!(db.database_codepage(), page, "{name}");
    }
}

#[test]
fn wix_source_escapes_names_and_product_data() {
    let folder = Folder::real();
    let plan = folder.approved();
    let out = folder.root.path().join("wix");
    export_wix(&plan, &folder.store(), &out).unwrap();
    let source = fs::read_to_string(out.join("Package.wxs")).unwrap();
    for expected in [
        "Codepage=\"65001\"",
        "Name=\"Мой редактор &amp; Co\"",
        "Manufacturer=\"ООО «Пример»\"",
        "Name=\"Second Tool &amp; Co.exe\"",
        "$$(var.X) !!(loc.Y) &apos;q&apos;.txt",
    ] {
        assert!(source.contains(expected), "{expected}\n{source}");
    }
}

#[test]
fn package_summary_always_uses_an_ansi_code_page() {
    let folder = Folder::real();
    for (i, (name, publisher, page, subject, author)) in [
        (
            "Editor",
            "Example",
            msi::CodePage::Windows1252,
            "Editor",
            "Example",
        ),
        (
            "Guía ñ",
            "Peña",
            msi::CodePage::Windows1252,
            "Guía ñ",
            "Peña",
        ),
        (
            "Учёт — проверка",
            "ООО «Пример»",
            msi::CodePage::Windows1251,
            "Учёт — проверка",
            "ООО «Пример»",
        ),
        // No ANSI page keeps both, the database still holds the full name.
        (
            "Редактор 日本語 ñ",
            "Пример",
            msi::CodePage::Windows1252,
            "local.editor",
            "local.editor",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut plan = folder.approved();
        let product = plan.product.as_mut().unwrap();
        product.name = name.into();
        product.publisher = publisher.into();
        let out = format!("package {i}");
        let build = folder.build(&plan, &out).unwrap();
        assert_eq!(build.inspection.product_name, name);
        let db = database(&folder.root.path().join(out).join("package.msi"));
        let summary = db.summary_info();
        assert_eq!(summary.codepage(), page, "{name}");
        assert_eq!(summary.subject(), Some(subject));
        assert_eq!(summary.author(), Some(author));
    }
}

#[test]
fn wix_source_escapes_every_dollar_sign() {
    let folder = Folder::new(&[("a$$(env.X).txt", b"1"), ("price$$.txt", b"2")]);
    let out = folder.root.path().join("wix");
    export_wix(&folder.approved(), &folder.store(), &out).unwrap();
    let source = fs::read_to_string(out.join("Package.wxs")).unwrap();
    for expected in ["a$$$$(env.X).txt", "price$$$$.txt"] {
        assert!(source.contains(expected), "{expected}\n{source}");
    }
}

#[test]
fn one_program_suggests_one_shortcut_and_several_suggest_none() {
    let single = Folder::new(&[("bin/My App.exe", b"program"), ("a.txt", b"text")]);
    let plan = single.import("1.0.0").unwrap();
    assert_eq!(
        plan.shortcuts,
        [shortcut("Мой редактор & Co", "bin/My App.exe", "")]
    );
    assert!(plan.entries.iter().all(|e| e.kind != "shortcut"));
    assert!(Folder::real().import("1.0.0").unwrap().shortcuts.is_empty());
}

#[test]
fn import_names_every_rejected_file() {
    let folder = Folder::new(&[
        ("ok.txt", b"1"),
        ("bad\u{202e}gpj.exe", b"2"),
        ("Папка/\u{2066}two.txt", b"3"),
        ("Папка/F~00001.txt", b"4"),
    ]);
    let error = folder.import("1.0.0").unwrap_err();
    assert_eq!(error.exit_code(), 6);
    let Error::Files(rejected) = &error else {
        panic!("{error}")
    };
    assert_eq!(rejected.len(), 3);
    assert!(rejected.iter().any(|r| r.path == "Папка/F~00001.txt"));
    assert!(rejected.iter().all(|r| r.reason == Reason::Name));
    assert!(error.to_string().contains("Папка/F~00001.txt"));
    assert!(!folder.store().exists());
}

#[test]
fn import_reports_paths_that_would_not_fit_after_installation() {
    let long = "я".repeat(120);
    let folder = Folder::new(&[("ok.txt", b"1")]);
    let deep = folder.input().join(&long);
    let file = deep.join(format!("{long}.txt"));
    let verbatim = PathBuf::from(format!(r"\\?\{}", file.display()));
    let (dir, file) = if cfg!(windows) {
        (verbatim.parent().unwrap().to_owned(), verbatim)
    } else {
        (deep, file)
    };
    fs::create_dir_all(dir).unwrap();
    fs::write(file, b"2").unwrap();
    let Error::Files(rejected) = folder.import("1.0.0").unwrap_err() else {
        panic!("expected a file list")
    };
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].reason, Reason::TooLong);
}

#[test]
fn a_plan_round_trip_keeps_product_and_shortcuts() {
    let folder = Folder::real();
    let mut plan = folder.approved();
    plan.shortcuts = vec![shortcut("Editor", PROGRAM, "--new")];
    let path = folder.root.path().join("plan.json");
    plan.save(&path).unwrap();
    let loaded = Plan::load(&path).unwrap();
    assert_eq!(loaded.product, plan.product);
    assert_eq!(loaded.shortcuts, plan.shortcuts);
    assert!(loaded.lint().build_allowed, "{:?}", loaded.lint());
}

#[test]
fn version_one_plans_open_as_before_and_reject_new_fields() {
    let folder = Folder::new(&[("Cedar.exe", b"program")]);
    let plan = portable(
        &folder.input(),
        &folder.store(),
        "local.editor",
        "1.0.0",
        true,
    )
    .unwrap();
    let text = serde_json::to_string(&plan).unwrap();
    assert_eq!(plan.schema_version, 1);
    assert!(!text.contains("product\"") && !text.contains("shortcuts"));
    assert_eq!(Plan::parse(text.as_bytes()).unwrap(), plan);
    let mut value = serde_json::to_value(&plan).unwrap();
    value["product"] = serde_json::to_value(Product::default()).unwrap();
    assert!(Plan::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    // A version 1 plan never gains the wider name grammar.
    let mut value = serde_json::to_value(&plan).unwrap();
    value["entries"][0]["target"] = "app/My App.exe".into();
    let edited = Plan::parse(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(codes(&edited).contains(&"unsafe_target".to_owned()));
}

#[test]
fn product_and_shortcut_mistakes_block_the_build() {
    let folder = Folder::real();
    let ready = folder.approved();
    assert!(ready.lint().build_allowed, "{:?}", ready.lint());
    type Edit = fn(&mut Plan);
    let cases: [(&str, Edit); 14] = [
        ("product_name", |p| {
            p.product.as_mut().unwrap().name = " ".into()
        }),
        ("product_name", |p| {
            p.product.as_mut().unwrap().name = "x".repeat(64)
        }),
        ("shortcut_name", |p| {
            p.shortcuts = vec![shortcut("Editor.LNK", PROGRAM, "")]
        }),
        ("product_publisher", |p| {
            p.product.as_mut().unwrap().publisher.clear()
        }),
        ("product_publisher", |p| {
            p.product.as_mut().unwrap().publisher = "a\u{202e}b".into()
        }),
        ("product_link", |p| {
            p.product.as_mut().unwrap().website = "javascript:alert(1)".into()
        }),
        ("product_link", |p| {
            p.product.as_mut().unwrap().support = "https://".into()
        }),
        ("shortcut_name", |p| {
            p.shortcuts = vec![shortcut("a/b", PROGRAM, "")]
        }),
        ("shortcut_name", |p| {
            p.shortcuts = vec![shortcut("Имя", PROGRAM, ""), shortcut("ИМЯ", PROGRAM, "")]
        }),
        ("shortcut_target", |p| {
            p.shortcuts = vec![shortcut("a", "настройки.конфиг", "")]
        }),
        ("shortcut_target", |p| {
            p.shortcuts = vec![shortcut("a", "missing.exe", "")]
        }),
        ("shortcut_arguments", |p| {
            p.shortcuts = vec![shortcut("a", PROGRAM, "one\ntwo")]
        }),
        ("shortcut_arguments", |p| {
            p.shortcuts = vec![shortcut("a", PROGRAM, &"x".repeat(256))]
        }),
        ("shortcut_target", |p| {
            p.shortcuts = vec![shortcut("a", PROGRAM, "")];
            let id = p
                .entries
                .iter()
                .find(|e| e.target.ends_with(PROGRAM))
                .unwrap()
                .evidence_id
                .clone();
            p.decide(&id, Decision::Exclude, "test", "").unwrap();
        }),
    ];
    for (code, edit) in cases {
        let mut plan = ready.clone();
        edit(&mut plan);
        assert!(codes(&plan).contains(&code.to_owned()), "{code}");
        assert!(folder.build(&plan, "blocked").is_err());
    }
}

#[test]
fn names_that_windows_treats_as_equal_are_a_conflict() {
    let folder = Folder::new(&[("Файл.txt", b"1"), ("other.txt", b"2")]);
    let plan = folder.approved();
    let mut value = serde_json::to_value(&plan).unwrap();
    for entry in value["entries"].as_array_mut().unwrap() {
        if entry["target"] == "app/other.txt" {
            entry["target"] = "app/фАЙЛ.TXT".into();
        }
    }
    let mut plan = Plan::parse(&serde_json::to_vec(&value).unwrap()).unwrap();
    include_files(&mut plan);
    assert!(codes(&plan).contains(&"path_conflict".to_owned()));
}

#[test]
fn a_chosen_icon_is_stored_and_reaches_the_package() {
    let folder = Folder::real();
    let source = folder.root.path().join("app.ico");
    fs::write(&source, icon()).unwrap();
    let mut plan = folder.approved();
    let hash = store_icon(&folder.store(), &source).unwrap();
    plan.product.as_mut().unwrap().icon = Some(hash);
    folder.build(&plan, "package").unwrap();
    let mut db = database(&folder.root.path().join("package/package.msi"));
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut db.read_stream("Icon.Product.ico").unwrap(), &mut bytes)
        .unwrap();
    assert_eq!(bytes, icon());

    for bad in [b"not an icon".to_vec(), icon()[..200].to_vec(), vec![]] {
        fs::write(&source, bad).unwrap();
        let error = store_icon(&folder.store(), &source).unwrap_err();
        assert_eq!(error.exit_code(), 2);
    }
}

#[test]
fn product_code_follows_the_contents_and_upgrade_code_the_product() {
    let folder = Folder::real();
    let first = folder.approved();
    let mut renamed = first.clone();
    renamed.product.as_mut().unwrap().publisher = "Other".into();
    let mut next = folder.import("1.1.0").unwrap();
    include_files(&mut next);
    let a = folder.build(&first, "a").unwrap().inspection;
    let again = folder.build(&first, "again").unwrap().inspection;
    let b = folder.build(&renamed, "b").unwrap().inspection;
    let c = folder.build(&next, "c").unwrap().inspection;
    assert_eq!(a.product_code, again.product_code);
    assert_ne!(a.product_code, b.product_code);
    assert_ne!(a.product_code, c.product_code);
    assert!([&b, &c].iter().all(|i| i.upgrade_code == a.upgrade_code));
}

#[test]
fn reuse_carries_product_and_shortcuts_whose_program_remains() {
    let folder = Folder::real();
    let mut old = folder.approved();
    old.product.as_mut().unwrap().publisher = "Chosen earlier".into();
    old.shortcuts = vec![
        shortcut("Editor", PROGRAM, "--new"),
        shortcut("Second", "Second Tool & Co.exe", ""),
    ];
    fs::remove_file(folder.input().join("Second Tool & Co.exe")).unwrap();
    let mut next = folder.import("1.1.0").unwrap();
    assert_eq!(next.reapply(&old, "test").unwrap(), 4);
    assert_eq!(next.product, old.product);
    assert_eq!(next.shortcuts, old.shortcuts[..1]);
    assert!(next.lint().build_allowed, "{:?}", next.lint());
}

#[test]
fn reuse_keeps_a_shortcut_when_the_program_is_renamed() {
    let folder = Folder::new(&[("Editor.exe", b"program")]);
    let mut old = folder.approved();
    old.shortcuts = vec![shortcut("Chosen", "Editor.exe", "--new")];
    for (from, to, name) in [
        // Only the case differs: the operator's shortcut follows the program.
        ("Editor.exe", "EDITOR.exe", "Chosen"),
        // Another program: the suggestion of the import stays.
        ("EDITOR.exe", "Writer.exe", "Мой редактор & Co"),
    ] {
        fs::rename(folder.input().join(from), folder.input().join(to)).unwrap();
        let mut next = folder.import("1.1.0").unwrap();
        next.reapply(&old, "test").unwrap();
        assert_eq!(next.shortcuts.len(), 1, "{to}");
        assert_eq!(next.shortcuts[0].name, name);
        assert_eq!(next.shortcuts[0].target, format!("app/{to}"));
    }
}

#[cfg(windows)]
#[test]
fn an_unreadable_folder_is_named_with_the_other_problems() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let folder = Folder::new(&[("sub/a.txt", b"1"), ("z\u{202e}.txt", b"2")]);
    let _locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(folder.input().join("sub"))
        .unwrap();
    let Err(Error::Files(mut files)) = folder.import("1.0.0") else {
        panic!("the import must list its problems");
    };
    files.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(files.len(), 2, "{files:?}");
    assert_eq!(
        (files[0].path.as_str(), files[0].reason),
        ("sub", Reason::Unreadable)
    );
    assert_eq!(files[1].reason, Reason::Name);
}

#[cfg(windows)]
#[test]
fn a_locked_file_is_named_with_the_other_problems() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = Folder::new(&[("a.dat", b"1"), ("z\u{202e}.txt", b"2")]);
    let _locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(folder.input().join("a.dat"))
        .unwrap();
    let Err(Error::Files(files)) = folder.import("1.0.0") else {
        panic!("the import must list its problems");
    };
    let reasons: Vec<_> = files.iter().map(|f| f.reason).collect();
    assert_eq!(reasons, [Reason::Unreadable, Reason::Name], "{files:?}");
}

#[test]
fn a_product_id_must_also_be_a_valid_folder_name() {
    for id in ["my.editor", "a-1"] {
        assert!(bloatmark_packaging::valid_product_id(id), "{id}");
    }
    for id in ["my-app.", "aux", "con.app", "My-app", "a"] {
        assert!(!bloatmark_packaging::valid_product_id(id), "{id}");
    }
}

#[test]
fn a_missing_icon_is_named_in_the_error() {
    let folder = Folder::real();
    let mut plan = folder.approved();
    plan.product.as_mut().unwrap().icon = Some("a".repeat(64));
    let error = folder.build(&plan, "package").unwrap_err().to_string();
    assert!(error.contains("product icon"), "{error}");
}

#[test]
fn every_packaged_file_gets_its_own_cabinet_folder() {
    let folder = Folder::real();
    folder.build(&folder.approved(), "package").unwrap();
    let mut db = database(&folder.root.path().join("package/package.msi"));
    let name = db
        .streams()
        .find(|name| name.ends_with(".cab"))
        .expect("embedded cabinet");
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut db.read_stream(&name).unwrap(), &mut bytes).unwrap();
    let cabinet = cab::Cabinet::new(Cursor::new(bytes)).unwrap();
    assert_eq!(cabinet.folder_entries().count(), 5);
}

#[test]
fn the_default_store_belongs_to_the_user_profile() {
    let profile = Path::new("profile");
    assert_eq!(
        store_in(Some(profile)),
        profile.join("Bloatmark").join("objects")
    );
    assert_eq!(store_in(None), Path::new(".bloatmark").join("objects"));
}

#[test]
fn a_plan_whose_objects_sit_in_the_old_folder_still_finds_them() {
    let folder = Folder::real();
    let plan = folder.approved();
    let project = folder.root.path();
    let current = project.join("profile store");
    let old = project.join(".bloatmark/objects");
    fs::create_dir_all(&old).unwrap();
    fs::copy(
        folder.store().join(&plan.source_sha256),
        old.join(&plan.source_sha256),
    )
    .unwrap();
    let stores = Stores::shared(current.clone(), project);
    assert_eq!(stores.locate(&plan), old);
    assert_eq!(stores.main(), current);
    assert_eq!(Stores::chosen(current.clone()).locate(&plan), current);
    fs::create_dir_all(&current).unwrap();
    fs::copy(
        old.join(&plan.source_sha256),
        current.join(&plan.source_sha256),
    )
    .unwrap();
    assert_eq!(stores.locate(&plan), current);
}
