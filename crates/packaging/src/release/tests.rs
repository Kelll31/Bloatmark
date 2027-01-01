use super::*;

#[test]
fn the_only_profile_delta_is_the_main_executable_and_its_checksum_list() {
    let published = enrolled("0.1.0").unwrap();
    assert_eq!(published.sums, PUBLISHED_SUMS_SHA256);
    assert_eq!(published.file_count(), 295);
    for name in [
        "LICENSE",
        "THIRD-PARTY-NOTICES.txt",
        "assets/licenses/iced-icons-OFL.txt",
        "docs/LICENSING.md",
        "demo/demo.sqlite",
        "bloatmark.exe",
        "bloatmark-studio.exe",
        "bloatmark-community.exe",
    ] {
        assert!(published.files.contains_key(name), "{name}");
    }
    for (version, exe) in [("0.0.65535", PREVIOUS_SHA256), ("0.1.1", NEXT_SHA256)] {
        let lab = enrolled(version).unwrap();
        assert!(lab.files.keys().eq(published.files.keys()));
        let delta: Vec<_> = lab
            .files
            .iter()
            .filter(|(name, hash)| published.files[*name] != **hash)
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(delta, [SUMS, MAIN]);
        assert_eq!(lab.exe_sha256(), exe);
        assert_eq!(portable::digest(lab.manifest.as_bytes()), lab.files[SUMS]);
    }
    assert!(enrolled("0.1.0-alpha.1").is_err());
    assert!(enrolled("0.1.2").is_err());
    assert!(preflight(Vec::new(), "0.1.0", PREVIOUS_SHA256).is_err());
    assert!(preflight(Vec::new(), "0.1.1", ALPHA_SHA256).is_err());
}

#[test]
fn installer_versions_only_grow_and_start_above_the_published_alpha() {
    let order = [
        "0.1.0-alpha.1",
        "0.1.0-alpha.2",
        "0.1.0-alpha.3",
        "0.1.0-alpha.299",
        "0.1.0-beta.1",
        "0.1.0-beta.299",
        "0.1.0-rc.1",
        "0.1.0-rc.12",
        "0.1.0",
        "0.1.1-alpha.1",
        "0.1.1",
        "0.1.2",
        "0.2.0-alpha.1",
        "0.2.0",
        "1.0.0-rc.1",
        "1.0.0",
    ];
    let numbers: Vec<Vec<u32>> = order
        .iter()
        .map(|v| {
            let text = msi_version(v).unwrap();
            assert!(model::msi_version(&text), "{text}");
            text.split('.').map(|n| n.parse().unwrap()).collect()
        })
        .collect();
    assert!(numbers.is_sorted_by(|a, b| a < b), "{numbers:?}");
    assert_eq!(msi_version(PUBLISHED).unwrap(), "0.1.0");
    assert_eq!(msi_version("0.1.0-alpha.2").unwrap(), "0.1.2");
    assert_eq!(msi_version("0.1.0").unwrap(), "0.1.900");
    for bad in [
        "",
        "0.1",
        "0.1.0-",
        "0.1.0-dev",
        "0.1.0-alpha",
        "0.1.0-alpha.0",
        "0.1.0-alpha.02",
        "0.1.0-alpha.300",
        "0.1.0-beta.65535",
        "0.1.0-rc.65535",
        "0.1.0-rc.1.1",
        "0.1.0-alpha.2+build",
        "0.1.65",
        "256.0.0",
    ] {
        assert!(msi_version(bad).is_err(), "{bad}");
    }
}

/// A new identity would install next to Alpha 1 instead of replacing it. The
/// published package is the reference, so these literals must never change.
#[test]
fn the_current_release_replaces_the_published_alpha() {
    assert_eq!(
        project::upgrade_code(APP),
        "D61D7F19-661E-80D0-BE93-24B33B32D136"
    );
    let number = |v: &str| -> Vec<u32> {
        let v = msi_version(v).unwrap();
        v.split('.').map(|n| n.parse().unwrap()).collect()
    };
    assert!(CURRENT == PUBLISHED || number(CURRENT) > number(PUBLISHED));
    assert_eq!(product_name(PUBLISHED).unwrap(), "Bloatmark Alpha 1");
    assert_eq!(product_name("0.1.0-alpha.2").unwrap(), "Bloatmark Alpha 2");
    assert_eq!(product_name("0.1.0-rc.1").unwrap(), "Bloatmark RC 1");
    assert_eq!(product_name("0.1.0").unwrap(), "Bloatmark 0.1.0");
    assert_eq!(
        product_name("0.2.0-beta.3").unwrap(),
        "Bloatmark 0.2.0 Beta 3"
    );
    if let Ok(next) = lab_next() {
        assert!(number(&next) > number(CURRENT));
    }
}

/// Small stand-in for `xtask bundle`: every required file with fake contents.
fn tree(root: &Path) -> String {
    let mut sums = String::new();
    for name in PROGRAMS
        .iter()
        .chain(&NOTICES)
        .chain(&["site/v1/products.json"])
    {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("contents of {name}")).unwrap();
        let hash = portable::digest(format!("contents of {name}").as_bytes());
        sums.push_str(&format!("{hash}  {name}\n"));
    }
    std::fs::create_dir(root.join(CATALOG)).unwrap();
    std::fs::write(root.join(SUMS), &sums).unwrap();
    portable::digest(sums.as_bytes())
}

#[test]
fn a_release_takes_its_file_list_from_the_approved_checksums() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("portable");
    let approved = tree(&root);
    let text = std::fs::read_to_string(root.join(SUMS)).unwrap();
    let parse = |text: &str, sums: &str| {
        Release::parse("0.1.2".into(), "Bloatmark Alpha 2".into(), text, sums)
    };
    let release = parse(&text, &approved).unwrap();
    assert_eq!(release.file_count(), 7);
    let objects = read_tree(&root, &release.files, &[CATALOG]).unwrap();
    let project = desktop(&release, objects).unwrap();
    let bytes = native::assemble(&project).unwrap();
    let info = verify(bytes.clone(), &release).unwrap();
    assert_eq!(info.version, "0.1.2");
    assert_eq!(info.product_name, "Bloatmark Alpha 2");
    assert_eq!(info.manufacturer, APP);
    assert_eq!(info.file_count, 7);
    assert_eq!(info.component_count, 8);
    assert_eq!(info.custom_actions, 0);
    assert!(parse(&text, PUBLISHED_SUMS_SHA256).is_err());

    // The same package fails under any other approval, and Alpha 1 rules.
    let other = text.replace("LICENSE", "LICENCE");
    assert!(parse(&other, &portable::digest(other.as_bytes())).is_err());
    let changed = text.replacen("site/v1/products", "site/v1/product5", 1);
    let changed = parse(&changed, &portable::digest(changed.as_bytes())).unwrap();
    assert!(verify(bytes.clone(), &changed).is_err());
    assert!(verify(bytes.clone(), &enrolled("0.1.0").unwrap()).is_err());
    assert!(preflight_release(bytes.clone(), PUBLISHED, &approved).is_err());
    assert!(preflight_release(bytes.clone(), "0.1.0-alpha.2", &"0".repeat(64)).is_err());

    // Correct digests, but the fake programs carry no version resource.
    let error = preflight_release(bytes, "0.1.0-alpha.2", &approved).unwrap_err();
    assert!(error.to_string().contains("no version, expected 0.1.0.2"));
    let out = dir.path().join("out");
    let error = build_release(&root, "0.1.0-alpha.2", &approved, &out).unwrap_err();
    assert!(error.to_string().contains("no version, expected 0.1.0.2"));
    // The published version can only ever mean the published files.
    assert!(build_release(&root, PUBLISHED, &approved, &out).is_err());
    let upper = approved.to_uppercase();
    let error = build_release(&root, "0.1.0-alpha.2", &upper, &out).unwrap_err();
    assert!(error.to_string().contains("lowercase SHA-256"));
    assert!(!out.exists());
}

#[test]
fn ambiguous_checksum_lists_are_refused_even_when_approved() {
    let dir = tempfile::tempdir().unwrap();
    tree(dir.path());
    let text = std::fs::read_to_string(dir.path().join(SUMS)).unwrap();
    let hash = "a".repeat(64);
    for extra in [
        format!("{hash}  ../outside.txt\n"),
        format!("{hash}  C:/outside.txt\n"),
        format!("{hash}  license\n"),
        format!("{hash}  sha256sums\n"),
        format!("{hash}  site/v1/series/entry.json\n"),
        format!("{hash}  site/v1/Series/entry.json\n"),
        format!("{hash}  site/v1/series\n"),
        format!("{hash}  License/entry.txt\n"),
        format!("{hash} one-space.txt\n"),
        "short  file.txt\n".into(),
        "\n".into(),
    ] {
        let text = format!("{text}{extra}");
        let sums = portable::digest(text.as_bytes());
        assert!(
            Release::approved("0.1.0-alpha.2", text.as_bytes(), &sums).is_err(),
            "{extra}"
        );
    }
}

#[test]
fn tree_inspection_rejects_extras_missing_empty_folder_and_tampered_file() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = dir.path().join("site/v1/series");
    let file = dir.path().join("site/v1/products.json");
    std::fs::create_dir_all(&catalog).unwrap();
    std::fs::write(&file, b"[]").unwrap();
    let expected = Files::from([("site/v1/products.json".into(), portable::digest(b"[]"))]);
    read_tree(dir.path(), &expected, &[CATALOG]).unwrap();
    std::fs::remove_dir(&catalog).unwrap();
    assert!(read_tree(dir.path(), &expected, &[CATALOG]).is_err());
    std::fs::create_dir(&catalog).unwrap();
    std::fs::write(&file, b"{}").unwrap();
    assert!(read_tree(dir.path(), &expected, &[CATALOG]).is_err());
    std::fs::write(&file, b"[]").unwrap();
    std::fs::write(catalog.join("extra.txt"), b"").unwrap();
    assert!(read_tree(dir.path(), &expected, &[CATALOG]).is_err());
}

/// Optional end-to-end readback with the real ZIP (not stored in git). The
/// generated and tampered installer databases exist in memory only.
#[test]
#[ignore = "requires target/alpha1/hosted-unpacked from the published ZIP"]
fn published_release_preflight_rejects_modified_shortcuts_files_and_streams() {
    use std::io::Write;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target/alpha1/hosted-unpacked");
    let alpha = enrolled("0.1.0").unwrap();
    let mut project = desktop(&alpha, read_tree(&root, &alpha.files, &[CATALOG]).unwrap()).unwrap();
    let package = native::assemble(&project).unwrap();
    let inspection = preflight(package.clone(), alpha.version(), ALPHA_SHA256).unwrap();
    assert_eq!(inspection.file_count, 295);
    let (release, same) =
        preflight_release(package.clone(), PUBLISHED, PUBLISHED_SUMS_SHA256).unwrap();
    assert_eq!((release.file_count(), &same), (295, &inspection));
    // The real programs of Alpha 1 all carry the old fixed resource version.
    let mut stamped = alpha.clone();
    let objects = read_tree(&root, &alpha.files, &[CATALOG]).unwrap();
    stamped.resources = Some("0.1.0.0".into());
    check_programs(&stamped, &objects).unwrap();
    stamped.resources = Some("0.1.0.1".into());
    assert!(check_programs(&stamped, &objects).is_err());
    assert_eq!(inspection.component_count, 296);
    assert_eq!(inspection.product_name, alpha.product_name());
    assert_eq!(inspection.manufacturer, APP);
    // Identity of the MSI that users already have installed.
    assert_eq!(
        inspection.product_code,
        "{14D592BE-58EB-8C49-B903-7D041B6AFFC8}"
    );
    assert_ne!(
        inspection.upgrade_code,
        format!("{{{}}}", project::upgrade_code("local.bloatmark"))
    );
    assert!(preflight(package.clone(), "0.1.1", NEXT_SHA256).is_err());
    let mut db = msi::Package::open(Cursor::new(package.clone())).unwrap();
    let entries: Vec<_> = db
        .select_rows(msi::Select::table("Shortcut"))
        .unwrap()
        .collect();
    assert_eq!(entries.len(), 2);
    for (name, exe) in [
        ("Bloatmark", MAIN),
        ("Bloatmark Studio", "bloatmark-studio.exe"),
    ] {
        let expected = project.files.iter().find(|f| f.name == exe).unwrap();
        assert!(entries.iter().any(|r| {
            r["Name"].as_str().unwrap().split('|').next_back() == Some(name)
                && r["Component_"].as_str() == Some(&expected.component)
                && r["Directory_"].as_str() == Some("ProgramMenuFolder")
                && r["Target"].as_str() == Some("Application")
                && r["Arguments"] == msi::Value::Null
                && r["WkDir"].as_str() == Some("INSTALLFOLDER")
        }));
    }
    db.update_rows(
        msi::Update::table("Shortcut").set("Arguments", msi::Value::Str("extra".into())),
    )
    .unwrap();
    assert!(
        preflight(
            db.into_inner().unwrap().into_inner(),
            alpha.version(),
            ALPHA_SHA256
        )
        .is_err()
    );
    let mut db = msi::Package::open(Cursor::new(package)).unwrap();
    db.write_stream("extra.bin")
        .unwrap()
        .write_all(b"unexpected")
        .unwrap();
    assert!(
        preflight(
            db.into_inner().unwrap().into_inner(),
            alpha.version(),
            ALPHA_SHA256
        )
        .is_err()
    );
    // Repack with valid CAB checksums and same file length. A mere table or
    // main-EXE check could miss a substitution in this unsigned resource.
    let entry = project
        .files
        .iter_mut()
        .find(|f| f.target == "app/demo/demo.sqlite")
        .unwrap();
    entry.bytes[0] ^= 1;
    entry.digest = portable::digest(&entry.bytes);
    let corrupted = native::assemble(&project).unwrap();
    let error = preflight(corrupted, alpha.version(), ALPHA_SHA256).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("checksum mismatch for demo/demo.sqlite")
    );
}

/// The decompressor indexes the first data block without a bounds check, so a
/// crafted cabinet must be refused before any member is read.
#[test]
fn crafted_cabinets_are_refused_before_decompression() {
    let mut builder = cab::CabinetBuilder::new();
    for name in ["first", "second"] {
        builder
            .add_folder(cab::CompressionType::MsZip)
            .add_file(name);
    }
    let mut writer = builder.build(Cursor::new(Vec::new())).unwrap();
    while let Some(mut file) = writer.next_file().unwrap() {
        std::io::Write::write_all(&mut file, b"contents").unwrap();
    }
    let good = writer.finish().unwrap().into_inner();
    assert!(parse_cabinet(good.clone()).is_ok());
    let first = u32::from_le_bytes(good[16..20].try_into().unwrap()) as usize;
    let second = first + 16 + "first".len() + 1;
    for at in [first + 4, second + 4] {
        let mut moved = good.clone();
        moved[at] = 1;
        assert!(parse_cabinet(moved).is_err(), "{at}");
    }
    let mut empty = good.clone();
    empty[36 + 4..36 + 6].fill(0);
    assert!(parse_cabinet(empty).is_err());
    let mut reserved = good.clone();
    reserved[30] = 4;
    assert!(parse_cabinet(reserved).is_err());
    for length in [0, 20, 40, first + 3] {
        assert!(parse_cabinet(good[..length].to_vec()).is_err());
    }
}

#[test]
fn only_alpha_1_and_its_neighbours_have_the_original_demo() {
    for version in ["0.0.65535", "0.1.0", "0.1.1"] {
        assert!(enrolled(version).unwrap().original_demo());
    }
    let published = Release::approved(PUBLISHED, MANIFEST.as_bytes(), PUBLISHED_SUMS_SHA256);
    assert!(published.unwrap().original_demo());
    let dir = tempfile::tempdir().unwrap();
    let sums = tree(dir.path());
    let text = std::fs::read(dir.path().join(SUMS)).unwrap();
    let current = Release::approved("0.1.0-alpha.2", &text, &sums).unwrap();
    assert!(!current.original_demo());
}
