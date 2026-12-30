use bloatmark_packaging::*;
use std::fs;
use std::path::Path;
use tempfile::tempdir;
const DEMO: &[u8] = include_bytes!("../../../tests/vectors/v1/examples/plan.json");

#[test]
fn synthetic_review_roundtrip_and_permanent_build_block() {
    let root = tempdir().unwrap();
    let mut plan = Plan::parse(DEMO).unwrap();
    let lint = plan.lint();
    assert_eq!(lint.status, "review_required");
    assert!(
        lint.blockers
            .iter()
            .any(|b| b.evidence_id.as_deref() == Some("f03"))
    );
    assert!(!lint.build_allowed);
    assert!(plan.decide("f02", Decision::Include, "test", "").is_err());
    plan.decide("f03", Decision::Exclude, "Alex", "optional")
        .unwrap();
    assert_eq!(plan.lint().status, "synthetic_only");
    let file = root.path().join("plan.json");
    plan.save(&file).unwrap();
    assert!(plan.save(&file).is_err());
    assert_eq!(Plan::load(&file).unwrap(), plan);
    for backend in ["native", "wix"] {
        let out = root.path().join(backend);
        assert_eq!(
            build(&plan, root.path(), &out, backend)
                .unwrap_err()
                .exit_code(),
            6
        );
        assert!(!out.exists());
    }
    assert!(export_wix(&plan, root.path(), &root.path().join("xml")).is_err());
    assert!(
        export_msix(
            &plan,
            root.path(),
            &root.path().join("msix"),
            "app/Cedar.exe"
        )
        .is_err()
    );
    plan.kind = "portable".into();
    assert!(!plan.lint().build_allowed);
}

#[test]
fn strict_contract_and_stale_review() {
    let mut value: serde_json::Value = serde_json::from_slice(DEMO).unwrap();
    value["schema_version"] = 2.into();
    assert!(Plan::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    value["schema_version"] = 1.into();
    value["extra"] = "unknown".into();
    assert!(Plan::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    value.as_object_mut().unwrap().remove("extra");
    value["entries"][0]
        .as_object_mut()
        .unwrap()
        .remove("source_ref");
    assert!(Plan::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    let mut plan = Plan::parse(DEMO).unwrap();
    plan.decide("f03", Decision::Include, "operator", "")
        .unwrap();
    plan.entries[2].source_ref = Some("c".repeat(64));
    let reopened = Plan::parse(&serde_json::to_vec(&plan).unwrap()).unwrap();
    assert_eq!(reopened.entries[2].decision, Decision::Review);
    assert_eq!(reopened.history.len(), 1);
}

#[test]
fn unsafe_targets_and_empty_payload_are_blocked() {
    let mut plan = Plan::parse(DEMO).unwrap();
    plan.decide("f03", Decision::Include, "tester", "").unwrap();
    for target in [
        "app/../a",
        "app//a",
        "app/CON.txt",
        "app/CON",
        "app/a.",
        "app/lpt1.db",
        "app/AUX.txt",
        "app/./file",
        "app/a:meta",
        "app\\x",
        "//host/file",
        "C:/data",
        "app/COM0",
        "profile/out",
        "app/CeDaR.exe",
        "app/Cedar.exe/child",
        "app/Windows/win.ini",
        "app/private/key",
        "app/token",
        "app/test.sys",
        "app/old.lnk",
    ] {
        plan.entries[2].target = target.into();
        let lint = plan.lint();
        assert_eq!(lint.status, "blocked", "{target}");
    }
    plan.entries[2].target = "app/preset.json".into();
    plan.decide_batch(
        &["f01".into(), "f03".into()],
        Decision::Exclude,
        "operator",
        "batch",
    )
    .unwrap();
    assert!(
        plan.lint()
            .blockers
            .iter()
            .any(|b| b.code == "empty_payload")
    );
}

#[test]
fn invalid_batch_is_atomic() {
    let mut plan = Plan::parse(DEMO).unwrap();
    let original = plan.clone();
    for ids in [
        vec!["f03".into(), "f02".into()],
        vec!["f03".into(), "missing".into()],
        vec!["f03".into(), "f03".into()],
    ] {
        assert!(
            plan.decide_batch(&ids, Decision::Include, "operator", "batch")
                .is_err()
        );
        assert_eq!(plan, original);
    }
}

#[test]
fn an_upgrade_result_needs_a_complete_matching_non_rebooted_matrix() {
    let digest = "1".repeat(64);
    let mut report = Verification::pending(&digest);
    assert!(report.validate(&digest).is_ok());
    report.status = "passed".into();
    for check in &mut report.checks {
        check.status = "passed".into();
        check.exit_code = match check.id.as_str() {
            "clean_install" | "repair" | "upgrade" | "uninstall" => Some(0),
            "reject_downgrade" => Some(1603),
            _ => None,
        };
    }
    assert!(report.validate(&digest).is_err());
    report.baseline_sha256 = Some(digest.clone());
    assert!(report.validate(&digest).is_err());
    report.baseline_sha256 = Some("2".repeat(64));
    assert!(report.validate(&digest).is_ok());
    assert!(report.validate(&"3".repeat(64)).is_err());
    for code in [3010, 1641] {
        let mut reboot = report.clone();
        reboot.checks[0].exit_code = Some(code);
        assert!(reboot.validate(&digest).is_err());
    }
    let mut out_of_order = report.clone();
    out_of_order.checks.swap(0, 1);
    assert!(out_of_order.validate(&digest).is_err());
    report.checks[7].exit_code = Some(0);
    assert!(report.validate(&digest).is_err());
}

#[test]
fn driver_or_sensitive_material_never_becomes_an_approved_package() {
    let tmp = tempdir().unwrap();
    let (source, store) = input(tmp.path());
    fs::write(source.join("test.sys"), b"test data").unwrap();
    fs::write(source.join(".env.local"), b"private test data").unwrap();
    let mut plan = portable(&source, &store, "local.cedar", "1.0.0", true).unwrap();
    let approved: Vec<_> = plan
        .entries
        .iter()
        .filter(|e| can_include(e, &plan.kind))
        .map(|e| e.evidence_id.clone())
        .collect();
    plan.decide_batch(&approved, Decision::Include, "operator", "test")
        .unwrap();
    assert!(
        plan.lint()
            .blockers
            .iter()
            .any(|b| b.code == "unsupported_action")
    );
    for target in ["app/test.sys", "app/.env.local"] {
        let e = plan.entries.iter().find(|e| e.target == target).unwrap();
        assert!(e.source_ref.is_none());
        assert!(!can_include(e, &plan.kind));
    }
    assert!(build(&plan, &store, &tmp.path().join("blocked"), "native").is_err());
}

fn input(root: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let source = root.join("source");
    fs::create_dir_all(source.join("docs")).unwrap();
    fs::write(source.join("Cedar.exe"), b"fixture, not an executable").unwrap();
    fs::write(source.join("docs/readme.txt"), b"A small readme").unwrap();
    fs::write(source.join("cache.db"), b"private marker").unwrap();
    (source, root.join("store"))
}

fn approve(plan: &mut Plan) {
    let ids: Vec<_> = plan
        .entries
        .iter()
        .filter(|e| can_include(e, &plan.kind))
        .map(|e| e.evidence_id.clone())
        .collect();
    plan.decide_batch(&ids, Decision::Include, "engineer", "approved fixture")
        .unwrap();
    assert!(plan.lint().build_allowed, "{:?}", plan.lint());
}

#[test]
fn portable_authorization_exclusion_and_object_integrity() {
    let tmp = tempdir().unwrap();
    let (source, store) = input(tmp.path());
    assert!(portable(&source, &store, "local.cedar", "1.0.0", false).is_err());
    assert!(!store.exists());
    for version in ["1.0.0.1", "01.0.0", "999.1.1", "1.1.65536", "1.0"] {
        assert!(portable(&source, &store, "local.cedar", version, true).is_err());
    }
    assert!(
        portable(
            &source,
            &source.join("nested"),
            "local.cedar",
            "1.0.0",
            true
        )
        .is_err()
    );
    let mut plan = portable(&source, &store, "local.cedar", "1.0.0", true).unwrap();
    assert!(!plan.lint().build_allowed);
    assert!(plan.entries.iter().any(|e| e.target.ends_with("cache.db")
        && e.source_ref.is_none()
        && e.decision == Decision::Exclude));
    for f in fs::read_dir(&store).unwrap() {
        assert!(
            !fs::read(f.unwrap().path())
                .unwrap()
                .windows(14)
                .any(|s| s == b"private marker")
        );
    }
    for e in plan.entries.iter_mut().filter(|e| e.kind == "file") {
        e.decision = Decision::Include;
    }
    assert!(
        !plan.lint().build_allowed,
        "JSON edits cannot replace approval"
    );
    approve(&mut plan);
    let mut changed = plan.clone();
    changed.source_sha256 = "9".repeat(64);
    assert!(!changed.lint().build_allowed);
    let blob = plan
        .entries
        .iter()
        .find(|e| e.kind == "file")
        .unwrap()
        .source_ref
        .as_ref()
        .unwrap();
    fs::write(store.join(blob), b"unexpected change").unwrap();
    let output = tmp.path().join("bad");
    assert_eq!(
        build(&plan, &store, &output, "native")
            .unwrap_err()
            .exit_code(),
        6
    );
    assert!(!output.exists());
}

#[test]
fn reapply_preserves_only_matching_files() {
    let tmp = tempdir().unwrap();
    let (source, store) = input(tmp.path());
    let mut old = portable(&source, &store, "local.cedar", "1.0.0", true).unwrap();
    approve(&mut old);
    fs::write(source.join("Cedar.exe"), b"changed content").unwrap();
    let mut new = portable(&source, &store, "local.cedar", "1.1.0", true).unwrap();
    assert_eq!(new.reapply(&old, "engineer").unwrap(), 1);
    assert_eq!(
        new.entries
            .iter()
            .find(|e| e.target.ends_with("Cedar.exe"))
            .unwrap()
            .decision,
        Decision::Review
    );
    assert_eq!(
        new.entries
            .iter()
            .find(|e| e.target.ends_with("readme.txt"))
            .unwrap()
            .decision,
        Decision::Include
    );
}

fn attribute(line: &str, name: &str) -> String {
    line.split_once(&format!("{name}=\""))
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
        .into()
}

#[test]
fn wix_and_native_share_codes_and_validate_a_pair() {
    let tmp = tempdir().unwrap();
    let (source, store) = input(tmp.path());
    let mut versions = vec![];
    for version in ["1.0.0", "1.1.0"] {
        fs::write(
            source.join("Cedar.exe"),
            format!("Non-executable fixture for {version}"),
        )
        .unwrap();
        let mut plan = portable(&source, &store, "local.cedar", version, true).unwrap();
        approve(&mut plan);
        let source_a = tmp.path().join(format!("wix-{version}"));
        let source_b = tmp.path().join(format!("rebuild-{version}"));
        let export = export_wix(&plan, &store, &source_a).unwrap();
        plan.entries.reverse();
        export_wix(&plan, &store, &source_b).unwrap();
        let xml = fs::read_to_string(source_a.join("Package.wxs")).unwrap();
        assert_eq!(
            xml,
            fs::read_to_string(source_b.join("Package.wxs")).unwrap()
        );
        assert!(!xml.contains("private marker"));
        assert!(!xml.contains("cache.db"));
        assert!(!xml.contains("AcceptEula"));
        assert!(!xml.contains("CustomAction"));
        assert!(xml.contains("RegistryValue") && xml.contains("Shortcut"));
        assert!(!xml.contains(store.to_str().unwrap()));
        assert!(export_wix(&plan, &store, &source_a).is_err());
        let guids: Vec<_> = xml
            .lines()
            .filter(|l| l.contains("<Component "))
            .map(|l| attribute(l, "Guid"))
            .collect();
        assert_ne!(guids[0], guids[1]);
        let out = tmp.path().join(format!("msi-{version}"));
        let package = build(&plan, &store, &out, "native").unwrap();
        assert_eq!(package.status, "built_unverified");
        assert_eq!(
            package.inspection.product_code,
            format!("{{{}}}", export.product_code)
        );
        assert_eq!(
            package.inspection.upgrade_code,
            format!("{{{}}}", export.upgrade_code)
        );
        assert_eq!(package.inspection.file_count, 2);
        assert_eq!(package.inspection.component_count, 3);
        assert_eq!(package.inspection.custom_actions, 0);
        #[cfg(windows)]
        assert_eq!(package.database_api, "passed");
        let msi = out.join("package.msi");
        assert_eq!(inspect(&msi).unwrap(), package.inspection);
        let mut result = verification(&out).unwrap();
        assert_eq!(result.status, "not_run");
        result.status = "passed".into();
        fs::write(
            out.join("verification.json"),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
        assert!(verification(&out).is_err());
        let material = export_intune(&msi, &out.join("intune")).unwrap();
        assert_eq!(material.sha256, package.sha256);
        assert!(
            material
                .uninstall
                .contains(&package.inspection.product_code)
        );
        assert_eq!(material.return_codes.get(&3010).unwrap(), "reboot_required");
        versions.push((package.inspection, guids));
    }
    let (first, a) = &versions[0];
    let (second, b) = &versions[1];
    assert_eq!(first.upgrade_code, second.upgrade_code);
    assert_ne!(first.product_code, second.product_code);
    assert_ne!(first.package_code, second.package_code);
    assert_eq!(a, b, "component identities survive major upgrades");
}

#[cfg(windows)]
#[test]
fn mst_is_applied_to_an_independent_copy() {
    let tmp = tempdir().unwrap();
    let (source, store) = input(tmp.path());
    let mut plan = portable(&source, &store, "local.cedar", "1.0.0", true).unwrap();
    approve(&mut plan);
    let out = tmp.path().join("build");
    let package = build(&plan, &store, &out, "native").unwrap();
    let file = out.join("package.msi");
    let original = fs::read(&file).unwrap();
    let mst = out.join("mst");
    assert!(transform(&file, &mst, "ProductCode", "abc").is_err());
    assert!(transform(&file, &mst, "ARPCOMMENTS", "[SystemFolder]").is_err());
    let result = transform(&file, &mst, "ARPCOMMENTS", "Internal build").unwrap();
    assert_eq!(result.status, "applied_to_copy");
    assert_eq!(result.input_sha256, package.sha256);
    assert!(mst.join("change.mst").metadata().unwrap().len() > 0);
    assert_eq!(original, fs::read(file).unwrap());
}

#[cfg(unix)]
#[test]
fn symlink_in_source_is_rejected() {
    let tmp = tempdir().unwrap();
    let (source, store) = input(tmp.path());
    std::os::unix::fs::symlink(tmp.path(), source.join("loop")).unwrap();
    assert!(portable(&source, &store, "local.cedar", "1.0.0", true).is_err());
}

#[test]
fn product_icon_survives_wix_export_and_msi_database_round_trip() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("input");
    let store = dir.path().join("store");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("bloatmark.exe"), b"inert fixture").unwrap();
    let mut plan = portable(&source, &store, "local.bloatmark", "1.0.0", true).unwrap();
    plan.decide("f00001", Decision::Include, "reviewer", "test")
        .unwrap();
    plan.decide("menu", Decision::Include, "reviewer", "Start menu")
        .unwrap();
    let wix = dir.path().join("wix");
    export_wix(&plan, &store, &wix).unwrap();
    assert_eq!(
        fs::read(wix.join("Bloatmark.ico")).unwrap(),
        include_bytes!("../../../assets/brand/Bloatmark.ico")
    );
    let xml = fs::read_to_string(wix.join("Package.wxs")).unwrap();
    assert!(xml.contains(r#"<Property Id="ARPPRODUCTICON" Value="Bloatmark.ico" />"#));
    assert!(xml.contains(r#"<Shortcut Id="StartLink" Name="Bloatmark""#));
    let built = build(&plan, &store, &dir.path().join("native"), "native").unwrap();
    assert_eq!(built.inspection.product_name, "Bloatmark");
    assert!(
        built
            .inspection
            .tables
            .iter()
            .any(|name| name == "Shortcut")
    );
    assert!(built.inspection.tables.iter().any(|name| name == "Icon"));
    #[cfg(windows)]
    assert_eq!(built.database_api, "passed");
}
