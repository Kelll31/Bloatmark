//! Test-only adversarial inputs for the private evidence importer.
//! Never linked into the guest, CLI or a release artifact.
use crate::{
    Entry, Job, ProcessKey, Sample, Snapshot, Tick,
    config::{PHASES, Recipe, Scenario},
    digest,
    evidence::{Binding, Evidence, Phase},
    plan,
};
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(crate) fn fixture(recipe: Recipe, job: Job, slot: u16) -> Evidence {
    let second = recipe.version == "1.1.0";
    let experiment = job.role == "experiment";
    let reboot = recipe.scenario == Scenario::Reboot;
    let rejected = experiment && recipe.scenario == Scenario::Reject;
    let installed = experiment && !rejected;
    let time = |millis: u64| {
        let unix_ms = 1_767_312_000_000u64 + u64::from(slot) * 900_000 + millis;
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(unix_ms) * 1_000_000)
            .unwrap()
            .format(&Rfc3339)
            .unwrap()
    };
    let hash = digest(format!("test-only-{}", recipe.artifact_id).as_bytes());
    let boot = |phase: usize| {
        digest(format!("test-boot-{slot}-{}-{}", phase >= 7, reboot && phase >= 3).as_bytes())
    };
    let installed_code = if rejected {
        42
    } else if reboot {
        3010
    } else {
        0
    };
    let starts = [
        0,
        1_000,
        91_100,
        if reboot { 125_000 } else { 95_000 },
        126_000,
        277_000,
        278_000,
        460_000,
        491_000,
        493_000,
        524_000,
    ];
    let durations = [
        1_000, 90_000, 1_500, 1_000, 150_100, 100, 150_200, 30_100, 1_000, 30_100, 50,
    ];
    let phases = PHASES
        .iter()
        .enumerate()
        .map(|(i, name)| Phase {
            name: (*name).into(),
            started_utc: time(starts[i]),
            duration_ms: durations[i],
            boot_id: boot(i),
            exit_code: match i {
                2 if experiment => Some(installed_code),
                8 if installed => Some(0),
                _ => None,
            },
        })
        .collect();
    let snapshots = (0..=6)
        .map(|number| {
            let mut entries = Vec::new();
            let mut add = |category: &str, name: &str, size: u64| {
                let path = format!("{category}/{name}");
                let entry_hash = if name == "Cedar.exe" {
                    hash.clone()
                } else {
                    digest(path.as_bytes())
                };
                entries.push(Entry {
                    category: category.into(),
                    identity: format!("test-only-{entry_hash}"),
                    path,
                    logical_bytes: Some(size),
                    allocated_bytes: Some(size),
                    modified_100ns: Some(1000),
                    sha256: Some(entry_hash),
                    flags: Vec::new(),
                });
            };
            if installed {
                if (1..=4).contains(&number) {
                    add("app", "Cedar.exe", 512 * 1024);
                    add("shortcut", "Bloatmark Cedar.lnk", 4096);
                    if second {
                        add("startup", "Bloatmark Cedar Helper.lnk", 4096);
                        add("app", "cache.bin", 16 * 1024 * 1024);
                    }
                }
                if second && number >= 1 {
                    add("app", "leftover.bin", 3 * 1024 * 1024);
                }
                if number >= 2 {
                    add("profile", "preferences.ini", 4096);
                }
                if number >= 3 {
                    add("profile", "project.txt", 4096);
                }
            }
            let instant = [
                91_000,
                if reboot { 124_950 } else { 92_500 },
                starts[3] + 950,
                428_100,
                490_000,
                491_900,
                523_000,
            ][number as usize];
            Snapshot {
                number,
                utc: time(instant),
                entries,
                issues: Vec::new(),
                used_volume_bytes: Some(16 * 1024 * 1024 * 1024),
            }
        })
        .collect();
    let observations = |idle: bool| {
        (0..=120)
            .map(|i| {
                let processes = if idle && installed {
                    vec![Sample {
                        key: ProcessKey {
                            boot_id: boot(4),
                            pid: 100 + u32::from(slot),
                            started_100ns: 1_000_000,
                        },
                        attribution: "direct".into(),
                        reason: "test_only".into(),
                        exited: false,
                        born_in_window: false,
                        private_commit_bytes: Some((if second { 76 } else { 52 }) * 1024 * 1024),
                        private_ws_bytes: Some((if second { 72 } else { 48 }) * 1024 * 1024),
                        cpu_100ns: 120_000 * i,
                        read_bytes: i * 4096,
                        write_bytes: i * 1024,
                    }]
                } else {
                    Vec::new()
                };
                Tick {
                    offset_ms: i * 1000,
                    utc: time((if idle { 156_000 } else { 308_000 }) + i * 1000),
                    processes,
                    issues: Vec::new(),
                }
            })
            .collect()
    };
    Evidence {
        schema_version: 1,
        kind: "local".into(),
        binding: Binding {
            job,
            recipe,
            vm_id: format!("d0000000-0000-4000-8000-{slot:012x}"),
            owner_id: "d1000000-0000-4000-8000-000000000001".into(),
            artifact_sha256: hash,
            agent_sha256: digest(b"test-only-agent"),
            image_sha256: digest(b"test-only-image"),
            host_profile: "test-only-host".into(),
            os_build: "win11-test-only".into(),
            nonce: digest(format!("test-only-nonce-{slot}").as_bytes()),
        },
        started_utc: time(0),
        elapsed_ms: 525_000,
        collector_version: env!("CARGO_PKG_VERSION").into(),
        artifact_bytes: 512 * 1024,
        phases,
        snapshots,
        baseline_cpu_bp: vec![100; 60],
        first_launch_ms: installed.then_some(if second { 900 } else { 800 }),
        idle: observations(true),
        closed: observations(false),
        helper_started: installed && second,
        issues: Vec::new(),
    }
}

pub(crate) fn schedule(name: &str, repeat: u16) -> crate::Schedule {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    plan(
        &root.join(format!("recipes/cedar-{name}.toml")),
        &root.join("labs/win11.toml"),
        repeat,
    )
    .unwrap()
}

#[test]
#[ignore = "writes private test data only to a new target/test-lab-fixtures directory"]
fn write_test_fixtures() {
    use std::fs;
    let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-lab-fixtures");
    fs::create_dir(&output).unwrap();
    let mut slot = 0;
    for version in ["v1", "v2"] {
        let schedule = schedule(version, 3);
        let folder = output.join(version);
        fs::create_dir(&folder).unwrap();
        for job in schedule.jobs {
            slot += 1;
            let file = folder.join(format!("{}.json", job.run_id));
            let evidence = fixture(schedule.recipe.clone(), job, slot);
            let serialized = serde_json::to_vec(&evidence).unwrap();
            fs::write(&file, serialized).unwrap();
            let result = crate::inspect(&file).unwrap();
            assert_eq!(result.host_profile, "test-only-host");
            assert_eq!(result.status, "complete");
        }
    }
}

#[test]
fn private_inspection_uses_raw_counters_and_keeps_scope_gaps() {
    let schedule = schedule("v2", 1);
    let mut evidence = fixture(schedule.recipe, schedule.jobs[1].clone(), 7);
    let dir = tempfile::tempdir_in(crate::test_target()).unwrap();
    let path = dir.path().join("test-only.json");
    std::fs::write(&path, serde_json::to_vec(&evidence).unwrap()).unwrap();
    let (observed, first, second) = crate::inspect_layers(&path).unwrap();
    assert_eq!(observed.metrics["idle_cpu_bp"], Some(30));
    assert_eq!(
        observed.metrics["residual_program_bytes"],
        Some(3 * 1024 * 1024)
    );
    assert_eq!(observed.metrics["residual_user_bytes"], Some(8192));
    assert_eq!(observed.metrics["services_added"], None);
    assert_eq!(observed.metrics["autoruns_added"], Some(1));
    assert_eq!(observed.status, "complete");
    assert_eq!(first.len(), 5);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].path, "profile/preferences.ini");
    assert!(crate::changes(&path, 2, 1).is_err());
    let mut external_link = evidence.clone();
    external_link.snapshots[1].entries[0]
        .flags
        .push("links_2".into());
    let partial = external_link.inspect("only-for-test".into()).unwrap();
    assert_eq!(partial.status, "partial");
    assert_eq!(partial.metrics["installed_allocated_bytes"], None);
    assert!(partial.issues.iter().any(|issue| issue == "snapshot_gap"));
    evidence.idle[50].issues.push("collector_gap".into());
    let partial = evidence.inspect("only-for-test".into()).unwrap();
    assert_eq!(partial.status, "partial");
    assert_eq!(partial.metrics["idle_private_ws_bytes"], None);
    assert_eq!(partial.metrics["autoruns_added"], Some(1));
}

#[test]
fn refuses_phase_reordering_restart_replay_and_privilege_labels() {
    let s = schedule("reboot", 1);
    let mut evidence = fixture(s.recipe, s.jobs[1].clone(), 8);
    evidence.validate().unwrap();
    evidence.phases.swap(1, 2);
    assert!(evidence.validate().is_err());
    evidence.phases.swap(1, 2);
    evidence.phases[3].boot_id = evidence.phases[2].boot_id.clone();
    assert!(evidence.validate().is_err());
    evidence.kind = "lab_verified".into();
    assert_eq!(evidence.validate().unwrap_err().code(), 2);
}

#[test]
fn checks_rejected_and_unattributed_scenarios() {
    for (name, status) in [("reject", "failed"), ("unattributed", "partial")] {
        let s = schedule(name, 1);
        let observed = fixture(s.recipe, s.jobs[1].clone(), 1)
            .inspect("test".into())
            .unwrap();
        assert_eq!(observed.status, status);
    }
}

#[test]
fn rejects_short_windows_clock_drift_and_missing_ticks() {
    let s = schedule("v1", 1);
    let observed = fixture(s.recipe, s.jobs[1].clone(), 2);
    let mut short = observed.clone();
    short.phases[4].duration_ms = 1000;
    assert!(short.inspect("test".into()).is_err());
    let mut changed_boot = observed.clone();
    changed_boot.idle[12].processes[0].key.boot_id = digest(b"unexpected");
    assert!(changed_boot.inspect("test".into()).is_err());
    let mut missing = observed.clone();
    missing.closed.remove(66);
    assert!(missing.inspect("test".into()).is_err());
    let mut clock = observed.clone();
    clock.closed[20].utc = observed.closed[25].utc.clone();
    assert!(clock.inspect("test".into()).is_err());
    let mut repeated_utc = observed.clone();
    repeated_utc.idle[30].utc = observed.idle[29].utc.clone();
    assert!(repeated_utc.inspect("test".into()).is_err());
    let mut early_baseline = observed.clone();
    early_baseline.snapshots[0].utc = observed.phases[1].started_utc.clone();
    assert!(early_baseline.inspect("test".into()).is_err());
    let mut impossible_launch = observed.clone();
    impossible_launch.first_launch_ms = Some(45_000);
    assert!(impossible_launch.inspect("test".into()).is_err());
    let mut jitter = observed;
    jitter.idle[2].offset_ms = 2700;
    let summary = jitter.inspect("test".into()).unwrap();
    assert_eq!(summary.status, "partial");
    assert_eq!(summary.metrics["idle_cpu_bp"], None);
    assert!(summary.issues.iter().any(|issue| issue == "idle_gap"));
}
