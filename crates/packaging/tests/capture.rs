//! In-memory lab records exercise review boundaries without running an app.
use bloatmark_lab::{Change, Entry, Inspection, Snapshot, diff};
use bloatmark_packaging::{Decision, Plan, build, can_include, capture, export_msix, export_wix};

fn experiment() -> Inspection {
    Inspection {
        schema_version: 1,
        kind: "local".into(),
        run_id: "fixture-experiment".into(),
        pair_id: "fixture".into(),
        role: "experiment".into(),
        app_id: "lab.cedar".into(),
        version: "1.0.0".into(),
        artifact_sha256: "a".repeat(64),
        evidence_sha256: "b".repeat(64),
        image_sha256: "c".repeat(64),
        os_build: "test".into(),
        arch: "x64".into(),
        lab_profile: "fixture".into(),
        host_profile: "fixture".into(),
        scenario_id: "fixture".into(),
        method_id: "lab-v1".into(),
        collector_version: "test".into(),
        install_scope: "user".into(),
        channel: "offline-exe".into(),
        network: "offline".into(),
        login: "interactive".into(),
        started_utc: "2026-01-01T00:00:00Z".into(),
        status: "complete".into(),
        elapsed_ms: 100,
        phases: vec![],
        coverage: vec![],
        issues: vec![],
        metrics: Default::default(),
    }
}

fn snapshot(number: u8, paths: &[&str]) -> Snapshot {
    Snapshot {
        number,
        utc: "2026-01-01T00:00:00Z".into(),
        used_volume_bytes: None,
        issues: vec![],
        entries: paths
            .iter()
            .map(|path| Entry {
                category: path.split_once('/').unwrap().0.to_string(),
                path: (*path).to_string(),
                identity: format!("id-{path}"),
                logical_bytes: Some(123),
                allocated_bytes: Some(4096),
                modified_100ns: None,
                sha256: Some("a".repeat(64)),
                flags: vec![],
            })
            .collect(),
    }
}

fn created(paths: &[&str]) -> Vec<Change> {
    diff(&snapshot(0, &[]), &snapshot(1, paths)).unwrap()
}

#[test]
fn separate_layers_are_reviewable_without_supplying_build_inputs() {
    let info = experiment();
    let s0 = snapshot(0, &[]);
    let s1 = snapshot(
        1,
        &[
            "app/Cedar.exe",
            "registry/HKCU/64/Product",
            "shortcut/Cedar.lnk",
        ],
    );
    let s2 = snapshot(
        2,
        &[
            "app/Cedar.exe",
            "registry/HKCU/64/Product",
            "shortcut/Cedar.lnk",
            "profile/preferences.ini",
            "app/config.ini",
        ],
    );
    let install = diff(&s0, &s1).unwrap();
    let launch = diff(&s1, &s2).unwrap();
    let mut plan = capture(&info, &install, &launch).unwrap();
    assert_eq!(plan.kind, "capture");
    assert_eq!(plan.source_sha256, info.evidence_sha256);
    assert_eq!(plan.entries.len(), 5);
    assert_eq!(plan.scope, "user");
    let id = format!("s01-create-{}", install[0].evidence_id);
    assert_eq!(plan.lint().status, "review_required");
    for e in &plan.entries {
        if e.evidence_id == id {
            assert_eq!(e.source_ref, install[0].sha256);
            assert!(can_include(e, &plan.kind));
        } else {
            assert!(!can_include(e, &plan.kind));
            assert_eq!(e.decision, Decision::Exclude);
        }
        if e.evidence_id.starts_with("s12-") {
            assert_eq!(e.kind, "user_data");
            assert_eq!(e.reason, "first_launch");
            assert!(e.source_ref.is_none());
            assert!(!e.target.contains("preferences.ini"));
        }
    }
    plan.decide(&id, Decision::Include, "reviewer", "match original")
        .unwrap();
    let lint = plan.lint();
    assert_eq!(lint.status, "blocked");
    assert!(lint.blockers.iter().any(|b| b.code == "capture_no_payload"));
    assert!(
        !lint
            .blockers
            .iter()
            .any(|b| b.code == "source_digest_changed")
    );
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("capture.json");
    plan.save(&path).unwrap();
    let mut reviewed = Plan::load(&path).unwrap();
    assert_eq!(reviewed, plan);
    reviewed.scope = "machine".into();
    assert_eq!(reviewed.lint().blockers.len(), 1);
    let output = root.path().join("forbidden");
    for backend in ["native", "wix"] {
        assert_eq!(
            build(&reviewed, root.path(), &output, backend)
                .unwrap_err()
                .exit_code(),
            6
        );
    }
    assert!(export_msix(&reviewed, root.path(), &output, "app/Cedar.exe").is_err());
    assert!(export_wix(&reviewed, root.path(), &output).is_err());
    assert!(!output.exists());
    reviewed.kind = "portable".into();
    assert!(!reviewed.lint().build_allowed);
}

#[test]
fn controls_untrusted_paths_and_ambiguous_evidence_cannot_be_approved() {
    let mut info = experiment();
    let mut changes = created(&["app/Cedar.exe"]);
    info.role = "control".into();
    assert!(capture(&info, &changes, &[]).is_err());
    info.role = "experiment".into();
    info.kind = "public".into();
    assert!(capture(&info, &changes, &[]).is_err());
    info.kind = "local".into();
    info.status = "failed".into();
    assert!(capture(&info, &changes, &[]).is_err());
    info.status = "partial".into();
    assert!(capture(&info, &[], &[]).is_err());
    let mut corrupt = changes.clone();
    corrupt[0].path = "app/../Windows/other.dll".into();
    assert!(capture(&info, &corrupt, &[]).is_err());
    info.issues.push("unknown_attribution".into());
    let partial = capture(&info, &changes, &[]).unwrap();
    assert_eq!(partial.entries[0].reason, "ambiguous");
    assert!(!can_include(&partial.entries[0], &partial.kind));
    info.issues.clear();
    changes[0].attribution = "ambiguous".into();
    let mut plan = capture(&info, &changes, &[]).unwrap();
    let id = plan.entries[0].evidence_id.clone();
    assert_eq!(plan.entries[0].reason, "ambiguous");
    assert!(plan.decide(&id, Decision::Include, "test", "").is_err());
    assert!(plan.decide(&id, Decision::Exclude, "test", "").is_ok());
    let mut other = created(&[
        "app/state.db",
        "task/sync",
        "service/agent",
        "startup/helper.lnk",
        "app/no-hash",
    ]);
    other
        .iter_mut()
        .find(|c| c.path == "app/no-hash")
        .unwrap()
        .sha256 = None;
    let unsupported = capture(&info, &other, &[]).unwrap();
    assert_eq!(unsupported.entries.len(), 5);
    for e in &unsupported.entries {
        assert_eq!(e.decision, Decision::Exclude);
        assert!(!can_include(e, &unsupported.kind));
    }
}
