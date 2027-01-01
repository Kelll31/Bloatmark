//! Synthetic, in-memory protocol tests only. No account, MSI, executable,
//! registry, service, network or VM is accessed by these tests.
use super::*;
use serde_json::json;

const KINDS: [Kind; 8] = [
    Kind::Cedar,
    Kind::Bloatmark,
    Kind::AlphaInstall,
    Kind::AlphaUpgrade,
    Kind::ReleaseUpgrade,
    Kind::ReleaseNext,
    Kind::FolderCyrillic,
    Kind::FolderMixed,
];

fn job_bytes(kind: Kind) -> Vec<u8> {
    let mut value = json!({
        "schema_version": 1,
        "baseline_sha256": "a".repeat(64),
        "candidate_sha256": "b".repeat(64),
    });
    let pins = match kind {
        Kind::Cedar => return value.to_string().into_bytes(),
        Kind::Bloatmark | Kind::FolderCyrillic | Kind::FolderMixed => {
            ("c".repeat(64), "d".repeat(64))
        }
        Kind::AlphaInstall => (ALPHA_SHA256.into(), NEXT_SHA256.into()),
        Kind::AlphaUpgrade => (PREVIOUS_SHA256.into(), ALPHA_SHA256.into()),
        Kind::ReleaseUpgrade => (PUBLISHED_SUMS_SHA256.into(), "c".repeat(64)),
        Kind::ReleaseNext => ("c".repeat(64), "d".repeat(64)),
    };
    let field = match kind {
        Kind::ReleaseUpgrade | Kind::ReleaseNext => "sums",
        _ => "exe",
    };
    value[format!("baseline_{field}_sha256")] = json!(pins.0);
    value[format!("candidate_{field}_sha256")] = json!(pins.1);
    value.to_string().into_bytes()
}

fn job() -> Job {
    Job::parse(Kind::Cedar, &job_bytes(Kind::Cedar)).unwrap()
}

fn synthetic(job: &Job, stage: Stage) -> Verification {
    let mut report = Verification::pending(&job.candidate_sha256);
    report.baseline_sha256 = Some(job.baseline_sha256.clone());
    report.status = if stage.end == MATRIX.len() {
        "passed"
    } else {
        "incomplete"
    }
    .into();
    for check in &mut report.checks[..stage.end] {
        check.status = "passed".into();
        check.message = format!("test {}", check.id);
        check.exit_code = match check.id.as_str() {
            "clean_install" | "repair" | "upgrade" | "uninstall" => Some(0),
            "reject_downgrade" => Some(1603),
            _ => None,
        };
    }
    report
}

#[test]
fn selectors_are_closed() {
    for kind in KINDS {
        for suffix in ["", "\n", "\r\n"] {
            let text = format!("{}{suffix}", kind.name());
            assert_eq!(Kind::read(text.as_bytes()).unwrap(), kind);
        }
    }
    for text in [
        "",
        "Cedar",
        "cedar ",
        "cedar\nbloatmark",
        "bloatmark --help",
        "alpha",
        "alpha-install relaunch",
        "alpha-upgrade\nalpha-install",
        "release",
        "release-install",
        "Release-next",
        "release-next residue",
        "folder",
        "folder-mixed\nfolder-cyrillic",
        "release-upgrade\nrelease-next",
        "cedar\n\n",
        "\u{feff}cedar",
        "../app.exe",
        "cedar\0",
    ] {
        assert!(Kind::read(text.as_bytes()).is_err());
    }
}

#[test]
fn exact_stage_arguments_and_roles() {
    let names = [
        "install",
        "launch",
        "upgrade",
        "relaunch",
        "uninstall",
        "residue",
    ];
    let mut end = 0;
    for (i, stage) in STAGES.into_iter().enumerate() {
        assert_eq!(Kind::Cedar.args(stage), [names[i]]);
        assert_eq!(Kind::Bloatmark.args(stage), ["bloatmark", names[i]]);
        assert_eq!(Kind::AlphaInstall.args(stage), ["alpha-install", names[i]]);
        assert_eq!(Kind::AlphaUpgrade.args(stage), ["alpha-upgrade", names[i]]);
        assert_eq!(
            Kind::ReleaseUpgrade.args(stage),
            ["release-upgrade", names[i]]
        );
        assert_eq!(Kind::ReleaseNext.args(stage), ["release-next", names[i]]);
        assert_eq!(
            Kind::FolderCyrillic.args(stage),
            ["folder-cyrillic", names[i]]
        );
        assert_eq!(Kind::FolderMixed.args(stage), ["folder-mixed", names[i]]);
        assert_eq!(
            stage.role,
            if i % 2 == 0 {
                Role::Operator
            } else {
                Role::Reader
            }
        );
        assert_eq!(stage.start, end);
        assert!(stage.end > stage.start);
        end = stage.end;
    }
    assert_eq!(end, MATRIX.len());
}

#[test]
fn only_two_exact_token_combinations() {
    let mut accepted = vec![];
    for name in ["BmOperator", "BmReader", "Administrator", "SYSTEM", "other"] {
        for bits in 0..8 {
            if let Ok(role) = Role::from_token(name, bits & 1 != 0, bits & 2 != 0, bits & 4 != 0) {
                accepted.push((role.name(), bits));
            }
        }
    }
    assert_eq!(accepted, [("BmOperator", 7), ("BmReader", 0)]);
}

#[test]
fn credential_bounds_no_echo_or_extra_lines() {
    for n in 0..=50 {
        let data = vec![b'x'; n];
        assert_eq!(credential(&data).is_ok(), (30..=45).contains(&n));
    }
    let mut valid = vec![b'x'; 45];
    valid.extend(b"\r\n");
    assert_eq!(credential(&valid).unwrap().len(), 45);
    for invalid in [0, b' ', b'\t', b'\n', 127, 255] {
        let mut data = vec![b'x'; 32];
        data[8] = invalid;
        let err = credential(&data).unwrap_err();
        assert_eq!(err, "invalid one-use reader credential format");
    }
}

#[test]
fn pin_schema_bound_to_product() {
    for kind in KINDS {
        let bytes = job_bytes(kind);
        assert!(Job::parse(kind, &bytes).is_ok());
        let other = if kind == Kind::Cedar {
            Kind::Bloatmark
        } else {
            Kind::Cedar
        };
        assert!(Job::parse(other, &bytes).is_err());
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        for (field, replacement) in [
            ("schema_version", json!(2)),
            ("candidate_sha256", json!("a".repeat(64))),
            ("baseline_sha256", json!("B".repeat(64))),
            ("command", json!("unsupported")),
            ("candidate_exe_sha256", serde_json::Value::Null),
            ("candidate_exe_sha256", json!("c".repeat(64))),
        ] {
            let mut bad = value.clone();
            bad[field] = replacement;
            assert!(Job::parse(kind, bad.to_string().as_bytes()).is_err());
        }
    }
}

#[test]
fn alpha_jobs_require_the_exact_pinned_pair_in_order() {
    for (kind, other) in [
        (Kind::AlphaInstall, Kind::AlphaUpgrade),
        (Kind::AlphaUpgrade, Kind::AlphaInstall),
    ] {
        assert!(Job::parse(kind, &job_bytes(other)).is_err());
        assert!(Job::parse(kind, &job_bytes(Kind::Bloatmark)).is_err());
        let value: serde_json::Value = serde_json::from_slice(&job_bytes(kind)).unwrap();
        for field in ["baseline_exe_sha256", "candidate_exe_sha256"] {
            let mut changed = value.clone();
            changed[field] = json!("e".repeat(64));
            assert!(Job::parse(kind, &serde_json::to_vec(&changed).unwrap()).is_err());
        }
        let mut reversed = value.clone();
        reversed["candidate_exe_sha256"] = value["baseline_exe_sha256"].clone();
        reversed["baseline_exe_sha256"] = value["candidate_exe_sha256"].clone();
        assert!(Job::parse(kind, &serde_json::to_vec(&reversed).unwrap()).is_err());
    }
}

fn accepts(kind: Kind, value: &serde_json::Value) -> bool {
    Job::parse(kind, value.to_string().as_bytes()).is_ok()
}

#[test]
fn release_jobs_carry_two_file_lists_and_keep_their_direction() {
    let load = |kind| serde_json::from_slice::<serde_json::Value>(&job_bytes(kind)).unwrap();
    let upgrade = load(Kind::ReleaseUpgrade);
    let next = load(Kind::ReleaseNext);
    assert_eq!(upgrade.as_object().unwrap().len(), 5);
    assert_eq!(next.as_object().unwrap().len(), 5);
    assert!(!accepts(Kind::ReleaseUpgrade, &next) && !accepts(Kind::ReleaseNext, &upgrade));
    let swap = |value: &serde_json::Value| {
        let mut reversed = value.clone();
        reversed["baseline_sums_sha256"] = value["candidate_sums_sha256"].clone();
        reversed["candidate_sums_sha256"] = value["baseline_sums_sha256"].clone();
        reversed
    };
    // Reversing the first job would install Alpha 1 over the current release.
    for kind in [Kind::ReleaseUpgrade, Kind::ReleaseNext] {
        assert!(!accepts(kind, &swap(&upgrade)));
    }
    for (kind, good) in [(Kind::ReleaseUpgrade, upgrade), (Kind::ReleaseNext, next)] {
        for field in ["baseline_sums_sha256", "candidate_sums_sha256"] {
            for bad in [
                json!("C".repeat(64)),
                json!("e".repeat(63)),
                json!(""),
                json!(null),
            ] {
                let mut changed = good.clone();
                changed[field] = bad;
                assert!(!accepts(kind, &changed), "{field}");
            }
            let mut missing = good.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(!accepts(kind, &missing));
        }
        let mut same = good.clone();
        same["candidate_sums_sha256"] = good["baseline_sums_sha256"].clone();
        assert!(!accepts(kind, &same));
        let mut published = good.clone();
        published["candidate_sums_sha256"] = json!(PUBLISHED_SUMS_SHA256);
        assert!(!accepts(kind, &published));
    }
}

#[test]
fn executable_and_file_list_pins_never_mix() {
    for kind in KINDS {
        let good: serde_json::Value = serde_json::from_slice(&job_bytes(kind)).unwrap();
        for field in [
            "baseline_exe_sha256",
            "candidate_exe_sha256",
            "baseline_sums_sha256",
            "candidate_sums_sha256",
        ] {
            if good.get(field).is_some() {
                continue;
            }
            // A null would vanish in an Option without the field count.
            for extra in [json!("9".repeat(64)), json!(null)] {
                let mut bad = good.clone();
                bad[field] = extra;
                assert!(!accepts(kind, &bad), "{} {field}", kind.name());
            }
        }
    }
}

#[test]
fn marker_rejects_stray_fields_measurement_and_invalid_guids() {
    let vm_id = "bbbbbbbb-1111-2222-3333-444444444444";
    let marker = format!(
        r#"
schema_version=1
owner_id="aaaaaaaa-1111-2222-3333-444444444444"
vm_id="{vm_id}"
purpose="verification"
image_sha256="{}"
agent_sha256="{}"
cedar_v1_sha256="{}"
cedar_v2_sha256="{}"
"#,
        "a".repeat(64),
        "b".repeat(64),
        "c".repeat(64),
        "d".repeat(64)
    );
    let good = Marker::parse(marker.as_bytes()).unwrap();
    assert!(good.matches_vm(vm_id));
    assert!(good.matches_vm(&format!("{{{}}}", vm_id.to_uppercase())));
    for invalid in [
        format!("{vm_id}}}"),
        format!("{{{vm_id}"),
        good.owner_id.clone(),
    ] {
        assert!(!good.matches_vm(&invalid));
    }
    for bad in [
        marker.replace("verification", "measurement"),
        marker.replace(vm_id, "00000000-0000-0000-0000-000000000000"),
        marker.replace(vm_id, "bad"),
        marker.replace(&"c".repeat(64), &"d".repeat(64)),
        marker.replace(&"b".repeat(64), "unknown"),
        format!("{marker}extra=true"),
    ] {
        assert!(Marker::parse(bad.as_bytes()).is_err());
    }
}

#[test]
fn all_six_transitions_and_downgrade_codes() {
    for kind in KINDS {
        let job = Job::parse(kind, &job_bytes(kind)).unwrap();
        for refused in [1603, 1638] {
            let mut previous = None;
            for stage in STAGES {
                let mut report = synthetic(&job, stage);
                if stage.end >= 8 {
                    report.checks[7].exit_code = Some(refused);
                }
                stage.check(&job, previous.as_ref(), &report).unwrap();
                previous = Some(report);
            }
            assert_eq!(previous.unwrap().status, "passed");
        }
    }
}

#[test]
fn cannot_change_history_or_future_before_admin_stage() {
    let job = job();
    let previous = synthetic(&job, STAGES[0]);
    let launch = STAGES[1];
    let report = synthetic(&job, launch);
    for index in [0, 1, 2, 5, 6, 11] {
        let mut changed = report.clone();
        changed.checks[index].message = "edited by a different stage".into();
        assert!(launch.check(&job, Some(&previous), &changed).is_err());
    }
    assert!(launch.check(&job, None, &report).is_err());
    assert!(
        launch
            .check(&job, Some(&previous), &synthetic(&job, STAGES[2]))
            .is_err()
    );
    assert!(
        STAGES[2]
            .check(&job, Some(&previous), &synthetic(&job, STAGES[2]))
            .is_err()
    );
}

#[test]
fn intermediate_prefix_requires_valid_exit_codes_and_both_pins() {
    let job = job();
    let previous = synthetic(&job, STAGES[1]);
    let stage = STAGES[2];
    let report = synthetic(&job, stage);
    for (index, code) in [(5, 3010), (6, 1641), (7, 0), (7, 42), (10, 0)] {
        let mut bad = report.clone();
        bad.checks[index].exit_code = Some(code);
        assert!(stage.check(&job, Some(&previous), &bad).is_err());
    }
    for field in ["baseline_sha256", "sha256", "status"] {
        let mut bad = serde_json::to_value(&report).unwrap();
        bad[field] = json!("e".repeat(64));
        let bad = serde_json::from_value(bad).unwrap();
        assert!(stage.check(&job, Some(&previous), &bad).is_err());
    }
}

#[test]
fn malformed_or_incomplete_histories_fail_cleanly() {
    let job = job();
    let stage = STAGES[5];
    let previous = synthetic(&job, STAGES[4]);
    let mut malformed = previous.clone();
    malformed.checks.clear();
    let report = synthetic(&job, stage);
    assert!(stage.check(&job, Some(&malformed), &report).is_err());
    let mut bad = report.clone();
    bad.checks.pop();
    assert!(stage.check(&job, Some(&previous), &bad).is_err());
    for state in ["skipped", "failed", "pending", "reboot_required"] {
        let mut bad = report.clone();
        bad.checks[11].status = state.into();
        assert!(stage.check(&job, Some(&previous), &bad).is_err());
    }
}
