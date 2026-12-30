use super::*;

#[test]
fn the_only_profile_delta_is_the_main_executable_and_its_checksum_list() {
    let (published, sums) = manifest(ALPHA).unwrap();
    assert_eq!(sums, MANIFEST.as_bytes());
    assert_eq!(published.len(), 295);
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
        assert!(published.contains_key(name), "{name}");
    }
    for version in ["0.0.65535", "0.1.1"] {
        let p = profile(version).unwrap();
        let (files, sums) = manifest(p).unwrap();
        assert_eq!(
            files.keys().collect::<Vec<_>>(),
            published.keys().collect::<Vec<_>>()
        );
        let delta: Vec<_> = files
            .keys()
            .copied()
            .filter(|f| files[*f] != published[*f])
            .collect();
        assert_eq!(delta, [SUMS, MAIN]);
        assert_eq!(files[MAIN], p.exe);
        assert_eq!(portable::digest(&sums), files[SUMS]);
    }
    assert!(profile("0.1.0-alpha.1").is_err());
    assert!(preflight(Vec::new(), "0.1.0", PREVIOUS_SHA256).is_err());
    assert!(preflight(Vec::new(), "0.1.1", ALPHA_SHA256).is_err());
}

#[test]
fn tree_inspection_rejects_extras_missing_empty_folder_and_tampered_file() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = dir.path().join("site/v1/series");
    let file = dir.path().join("site/v1/products.json");
    std::fs::create_dir_all(&catalog).unwrap();
    std::fs::write(&file, b"[]").unwrap();
    let expected = Files::from([("site/v1/products.json", portable::digest(b"[]"))]);
    read_tree(dir.path(), &expected).unwrap();
    std::fs::remove_dir(&catalog).unwrap();
    assert!(read_tree(dir.path(), &expected).is_err());
    std::fs::create_dir(&catalog).unwrap();
    std::fs::write(&file, b"{}").unwrap();
    assert!(read_tree(dir.path(), &expected).is_err());
    std::fs::write(&file, b"[]").unwrap();
    std::fs::write(catalog.join("extra.txt"), b"").unwrap();
    assert!(read_tree(dir.path(), &expected).is_err());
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
    let (files, _) = manifest(ALPHA).unwrap();
    let mut project = desktop(ALPHA, &files, read_tree(&root, &files).unwrap()).unwrap();
    let package = native::assemble(&project).unwrap();
    let inspection = preflight(package.clone(), ALPHA.version, ALPHA.exe).unwrap();
    assert_eq!(inspection.file_count, COUNT);
    assert_eq!(inspection.component_count, COUNT + 1);
    assert_eq!(inspection.product_name, ALPHA.display);
    assert_eq!(inspection.manufacturer, APP);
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
            ALPHA.version,
            ALPHA.exe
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
            ALPHA.version,
            ALPHA.exe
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
    let error = preflight(corrupted, ALPHA.version, ALPHA.exe).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("checksum mismatch for demo/demo.sqlite")
    );
}
