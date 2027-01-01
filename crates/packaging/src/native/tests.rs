use super::*;

#[test]
fn guest_preflight_ties_tables_and_payload_to_the_enrolled_fixture() {
    let bytes = b"fixture bytes, never executed".to_vec();
    let hash = portable::digest(&bytes);
    let project = Project::expected_cedar("1.0.0", &hash, bytes).unwrap();
    let msi = assemble(&project).unwrap();
    let info = preflight_cedar(msi.clone(), "1.0.0", &hash).unwrap();
    assert_eq!(info.product_name, "local.cedar");
    assert_eq!(info.sha256, portable::digest(&msi));
    assert!(preflight_cedar(msi.clone(), "1.1.0", &hash).is_err());
    assert!(preflight_cedar(msi.clone(), "1.0.0", &"f".repeat(64)).is_err());
    let mut edited = Package::open(Cursor::new(msi)).unwrap();
    edited
        .insert_rows(msi::Insert::into("Property").row(vec![
            Value::Str("ADDITIONAL_SETTING".into()),
            Value::Str("1".into()),
        ]))
        .unwrap();
    let tampered = edited.into_inner().unwrap().into_inner();
    assert!(preflight_cedar(tampered, "1.0.0", &hash).is_err());
}

#[test]
fn native_compression_is_declared_once_and_matches_the_exact_profile() {
    let bytes = b"fixture bytes, never executed".to_vec();
    let hash = portable::digest(&bytes);
    let project = Project::expected_cedar("1.0.0", &hash, bytes).unwrap();
    let package = assemble(&project).unwrap();
    let mut db = Package::open(Cursor::new(package.clone())).unwrap();
    assert_eq!(db.summary_info().word_count(), Some(2));
    let file = db
        .select_rows(Select::table("File"))
        .unwrap()
        .next()
        .unwrap();
    assert_eq!(file["Attributes"], Value::Int(0));
    verify_bytes(package.clone(), &project).unwrap();
    preflight_cedar(package.clone(), "1.0.0", &hash).unwrap();

    // Redundant compression, explicit uncompressed media, unrelated flags
    // and a nullable value must all be rejected even with the approved CAB.
    for value in [
        Value::Int(0x4000),
        Value::Int(0x2000),
        Value::Int(512),
        Value::Null,
    ] {
        let mut changed = Package::open(Cursor::new(package.clone())).unwrap();
        changed
            .update_rows(msi::Update::table("File").set("Attributes", value))
            .unwrap();
        let tampered = changed.into_inner().unwrap().into_inner();
        assert!(verify_bytes(tampered.clone(), &project).is_err());
        assert!(preflight_cedar(tampered, "1.0.0", &hash).is_err());
    }

    for flags in [0, 3] {
        let mut changed = Package::open(Cursor::new(package.clone())).unwrap();
        changed.summary_info_mut().set_word_count(flags);
        let tampered = changed.into_inner().unwrap().into_inner();
        assert!(verify_bytes(tampered.clone(), &project).is_err());
        assert!(preflight_cedar(tampered, "1.0.0", &hash).is_err());
    }
}

#[test]
fn wix_keeps_its_own_file_attribute_policy() {
    let bytes = b"fixture bytes, never executed".to_vec();
    let hash = portable::digest(&bytes);
    let project = Project::expected_cedar("1.0.0", &hash, bytes).unwrap();
    let mut db = Package::open(Cursor::new(assemble(&project).unwrap())).unwrap();
    db.update_rows(msi::Update::table("File").set("Attributes", Value::Int(512)))
        .unwrap();
    let profile = db.into_inner().unwrap().into_inner();
    verify_wix_bytes(profile.clone(), &project).unwrap();
    assert!(verify_bytes(profile.clone(), &project).is_err());
    assert!(preflight_cedar(profile, "1.0.0", &hash).is_err());
}

#[test]
fn file_table_uses_the_pe_resource_and_rejects_rewrites() {
    let bytes = pe::fixture();
    let hash = portable::digest(&bytes);
    let project = Project::expected_bloatmark("0.1.1", &hash, bytes).unwrap();
    let package = assemble(&project).unwrap();
    let mut db = Package::open(Cursor::new(package.clone())).unwrap();
    let file = db
        .select_rows(Select::table("File"))
        .unwrap()
        .next()
        .unwrap();
    assert_eq!(file["Version"].as_str(), Some("7.12.345.6"));
    assert_eq!(file["Language"].as_str(), Some("1033"));
    verify_bytes(package.clone(), &project).unwrap();
    preflight_bloatmark(package.clone(), "0.1.1", &hash).unwrap();
    for (ver, lang) in [
        (Value::Null, Value::Null),
        (Value::Str("0.1.1.0".into()), Value::Str("1033".into())),
        (Value::Str("7.12.345.6".into()), Value::Str("1034".into())),
    ] {
        let mut changed = Package::open(Cursor::new(package.clone())).unwrap();
        changed
            .update_rows(
                msi::Update::table("File")
                    .set("Version", ver)
                    .set("Language", lang),
            )
            .unwrap();
        let tampered = changed.into_inner().unwrap().into_inner();
        assert!(verify_bytes(tampered.clone(), &project).is_err());
        assert!(preflight_bloatmark(tampered, "0.1.1", &hash).is_err());
    }
}

#[test]
fn unversioned_pe_keeps_both_columns_null() {
    let mut image = pe::fixture();
    // Clear the PE32+ resource data directory, leaving no version resource.
    image[280..288].fill(0);
    let hash = portable::digest(&image);
    let project = Project::expected_cedar("1.0.0", &hash, image).unwrap();
    let package = assemble(&project).unwrap();
    preflight_cedar(package.clone(), "1.0.0", &hash).unwrap();
    let mut db = Package::open(Cursor::new(package)).unwrap();
    let file = db
        .select_rows(Select::table("File"))
        .unwrap()
        .next()
        .unwrap();
    assert_eq!(file["Version"], Value::Null);
    assert_eq!(file["Language"], Value::Null);
}

#[test]
fn bloatmark_verification_requires_exact_versions_link_icon_and_executable() {
    let v1 = b"first harmless fixture".to_vec();
    let v2 = b"second harmless fixture".to_vec();
    let hash = portable::digest(&v1);
    let hash2 = portable::digest(&v2);
    let first = Project::expected_bloatmark("0.1.0", &hash, v1).unwrap();
    let next = Project::expected_bloatmark("0.1.1", &hash2, v2).unwrap();
    let bytes = assemble(&first).unwrap();
    let a = preflight_bloatmark(bytes.clone(), "0.1.0", &hash).unwrap();
    let b = preflight_bloatmark(assemble(&next).unwrap(), "0.1.1", &hash2).unwrap();
    assert_eq!(a.product_name, "Bloatmark");
    assert_eq!(a.upgrade_code, b.upgrade_code);
    assert_ne!(a.product_code, b.product_code);
    assert!(a.tables.iter().any(|t| t == "Icon"));
    assert!(!a.tables.iter().any(|t| t == "Registry"));
    assert!(preflight_bloatmark(bytes.clone(), "0.1.0", &hash2).is_err());
    assert!(preflight_bloatmark(bytes.clone(), "0.1.1", &hash).is_err());
    assert!(preflight_bloatmark(bytes.clone(), "0.1.2", &hash).is_err());
    assert!(preflight_cedar(bytes.clone(), "1.0.0", &hash).is_err());
    for stream in ["Icon.Bloatmark.ico", "unexpected.bin"] {
        let mut db = Package::open(Cursor::new(bytes.clone())).unwrap();
        db.write_stream(stream)
            .unwrap()
            .write_all(b"changed")
            .unwrap();
        assert!(
            preflight_bloatmark(db.into_inner().unwrap().into_inner(), "0.1.0", &hash).is_err()
        );
    }
    let mut no_menu = first;
    no_menu.files[0].shortcut = false;
    assert!(preflight_bloatmark(assemble(&no_menu).unwrap(), "0.1.0", &hash).is_err());
}
