use super::*;
use crate::{
    Budget, Change, DEMO_A, MAX_SAFE, compare, differences,
    projection::{Catalog, Publisher},
    stats::compare_fixture,
    summarize,
};
use serde_json::{Value, json};

// No example values are linked into a non-test build. The checked-in marker
// remains unavailable until the offline controller has finished both arms.
fn sample() -> Value {
    let versions = MSI
        .iter()
        .enumerate()
        .map(|(i, (version, sha, size))| {
            let runs = (1..=3)
                .map(|pair| {
                    json!({
                        "pair":pair,
                        "installed_allocated_bytes":(1_000+i)*4096,
                        "first_launch_us":99_499+pair*1000+i,
                        "idle_cpu_bp":2+6*i,
                        "idle_private_commit_bytes":8_192_000,
                        "idle_private_ws_bytes":4_096_000,
                        "idle_read_bytes":i*17,
                        "idle_write_bytes":0,
                    })
                })
                .collect::<Vec<_>>();
            json!({"version":version,"msi_sha256":sha,"download_bytes":size,"runs":runs})
        })
        .collect::<Vec<_>>();
    json!({"schema_version":1,"method":METHOD,"profile":PROFILE,"date":"2026-01-02","versions":versions})
}

fn parse(v: &Value) -> Result<Embedded> {
    let bytes = serde_json::to_vec(v)?;
    Embedded::load(&bytes, &digest(&bytes))?
        .ok_or_else(|| crate::Error::Invalid("empty fixture".into()))
}

fn check_closed(rows: &[PublicSeries; 2], views: &[Series; 2]) {
    for (p, s) in rows.iter().zip(views) {
        assert!(p.validate().is_err());
        assert!(s.validate().is_err());
        assert!(Catalog.project(s).is_err());
        assert!(Series::parse_demo(&serde_json::to_vec(s).unwrap()).is_err());
        assert!(s.context.is_none());
        assert!(p.trials.iter().all(|t| t.trace.is_none()));
        assert!(
            s.runs
                .iter()
                .all(|r| r.evidence.is_none() && r.trace.is_none())
        );
        let mut edited = p.clone();
        edited.trials[0].metrics.insert(Metric::ClosedCpu, Some(0));
        assert!(!is_pilot(&edited));
        assert!(!is_view(&edited.view()));
        assert!(
            differences(s, &edited.view())
                .iter()
                .any(|d| d.field == "unsupported_method")
        );
        let mut replacement = s.clone();
        replacement.environment.method_id = "lab-v1".to_owned();
        assert!(!is_view(&replacement));
        assert!(!summarize(&replacement, Metric::Download).eligible);
        assert!(
            compare(&replacement, &replacement)
                .metrics
                .values()
                .all(|r| r.delta.is_none())
        );
        assert!(!compare(s, s).compatible);
    }
}

#[test]
fn shipped_data_must_match_its_pin_and_remain_display_only() {
    match Embedded::load(DATA, PIN).expect("invalid bundled pilot file or checksum") {
        None => {
            assert!(seven_zip().is_none());
            assert!(DATA == b"null\n" || DATA == b"null");
        }
        Some(data) => {
            assert_eq!(seven_zip(), Some(&data.rows));
            assert!(data.rows.iter().all(is_pilot));
            assert!(data.views.iter().all(is_view));
            check_closed(&data.rows, &data.views);
            let [a, b] = &data.views;
            assert!(differences(a, b).is_empty());
            let forward = compare(a, b);
            let reverse = compare(b, a);
            assert!(forward.compatible && reverse.compatible);
            assert_eq!(forward.metrics[&Metric::Download].delta, Some(3072.));
            assert_eq!(reverse.metrics[&Metric::Download].delta, Some(-3072.));
        }
    }
}

#[test]
fn integrity_and_strict_scalar_format() {
    let doc = sample();
    let bytes = serde_json::to_vec(&doc).unwrap();
    let pin = digest(&bytes);
    assert!(Embedded::load(&bytes, &format!("{pin}\n")).is_ok());
    assert!(Embedded::load(&bytes, &"0".repeat(64)).is_err());
    assert!(Embedded::load(&bytes, &format!("{pin}  7zip.json")).is_err());
    assert!(Embedded::load(b"null\n", &pin).is_err());
    let mut dirty = bytes.clone();
    dirty.push(b' ');
    assert!(Embedded::load(&dirty, &pin).is_err());
    let dupe = String::from_utf8(bytes)
        .unwrap()
        .replacen("\"pair\":1", "\"pair\":1,\"pair\":1", 1);
    assert!(Embedded::load(dupe.as_bytes(), &digest(dupe.as_bytes())).is_err());
    for (key, value) in [
        ("/schema_version", json!(2)),
        ("/profile", json!("different")),
        ("/method", json!("lab-v1")),
        ("/date", json!("2026-02-29")),
        ("/date", json!("2026-01-02T00:00:00Z")),
        ("/versions/0/version", json!("26.07")),
        ("/versions/0/download_bytes", json!(2_006_528)),
        ("/versions/1/msi_sha256", json!(MSI[0].1)),
        ("/versions/1/runs/0/pair", json!(2)),
        ("/versions/0/runs/0/installed_allocated_bytes", json!(0)),
        ("/versions/0/runs/0/first_launch_us", json!(61_000_000)),
        ("/versions/0/runs/0/first_launch_us", json!(1.4)),
        ("/versions/0/runs/0/idle_cpu_bp", json!(10001)),
        ("/versions/0/runs/0/idle_private_commit_bytes", json!(0)),
        ("/versions/0/runs/0/idle_private_ws_bytes", json!(-1)),
        ("/versions/0/runs/0/idle_read_bytes", json!(MAX_SAFE + 1)),
        ("/versions/0/runs/0/idle_write_bytes", Value::Null),
    ] {
        let mut bad = doc.clone();
        *bad.pointer_mut(key).unwrap() = value;
        assert!(parse(&bad).is_err(), "{key}");
    }
    for key in ["pid", "vm_id", "path", "trace"] {
        let mut bad = doc.clone();
        bad["versions"][1]["runs"][2][key] = json!("example");
        assert!(parse(&bad).is_err());
    }
    let mut bad = doc.clone();
    bad["versions"][0]["runs"].as_array_mut().unwrap().pop();
    assert!(parse(&bad).is_err());
    let mut bad = doc;
    bad["versions"][1]["runs"][2]
        .as_object_mut()
        .unwrap()
        .retain(|k, _| !k.starts_with("idle_"));
    assert!(parse(&bad).is_err());
}

#[test]
fn only_opposite_exact_members_can_show_pilot_deltas() {
    let data = parse(&sample()).unwrap();
    let [a, b] = &data.views;
    check_closed(&data.rows, &data.views);
    let forward = compare_fixture(a, b, &data.views);
    let reverse = compare_fixture(b, a, &data.views);
    assert!(forward.compatible && reverse.compatible);
    assert!(!forward.complete);
    assert_eq!(
        forward
            .metrics
            .values()
            .filter(|r| r.delta.is_some())
            .count(),
        8
    );
    assert_eq!(forward.metrics[&Metric::Launch].base.median, Some(101.));
    assert_eq!(forward.metrics[&Metric::Launch].delta, Some(1.));
    assert_eq!(
        launch_ranges(&forward, Lang::En).as_deref(),
        Some("First launch · A 100–102 ms · B 101–103 ms")
    );
    assert_eq!(
        launch_ranges(&reverse, Lang::Ru).as_deref(),
        Some("Первый запуск · A 101–103 мс · B 100–102 мс")
    );
    assert_eq!(forward.metrics[&Metric::Installed].delta, Some(4096.));
    assert_eq!(forward.metrics[&Metric::Cpu].percentage_points, Some(0.06));
    assert_eq!(forward.metrics[&Metric::Read].percent, None);
    assert!(matches!(
        forward.metrics[&Metric::Read].change,
        Change::Appeared
    ));
    for (metric, row) in &forward.metrics {
        assert_eq!(reverse.metrics[metric].delta, row.delta.map(|d| -d));
    }
    for m in [
        Metric::ClosedCpu,
        Metric::Services,
        Metric::Autoruns,
        Metric::Program,
        Metric::User,
        Metric::Unknown,
    ] {
        assert_eq!(forward.metrics[&m].base.n, 0);
        assert_eq!(forward.metrics[&m].delta, None);
        assert_eq!(a.runs[0].metrics[&m], None);
    }
    assert!(
        Budget {
            schema_version: 1,
            rules: vec![]
        }
        .check(&forward)
        .is_err()
    );
    let demo = Series::parse_demo(DEMO_A).unwrap();
    let mut edited = b.clone();
    edited.runs[0].metrics.insert(Metric::Cpu, Some(i64::MAX));
    let mut changed_id = b.clone();
    changed_id.runs[0].run_id = "external".into();
    for other in [a, &demo, &edited, &changed_id] {
        let out = compare_fixture(a, other, &data.views);
        assert!(!out.compatible);
        assert!(out.metrics.values().all(|row| row.delta.is_none()));
    }
    assert!(!compare(a, b).compatible);
    assert!(!is_pilot(&data.rows[0]));
    assert!(!is_view(a));
}

#[test]
fn rejected_idle_window_preserves_independent_install_and_readiness_values() {
    let mut doc = sample();
    let run = doc["versions"][0]["runs"][1].as_object_mut().unwrap();
    for (k, v) in run {
        if k.starts_with("idle_") {
            *v = Value::Null;
        }
    }
    let data = parse(&doc).unwrap();
    let [a, b] = &data.views;
    let c = compare_fixture(a, b, &data.views);
    assert!(c.compatible);
    for m in [
        Metric::Resident,
        Metric::Cpu,
        Metric::Commit,
        Metric::Read,
        Metric::Write,
    ] {
        let row = &c.metrics[&m];
        assert_eq!((row.base.n, row.candidate.n), (2, 3));
        assert!(!row.base.eligible);
        assert_eq!(row.delta, None);
        assert_eq!(row.base.exclusions["not_measured"], 1);
    }
    for m in [Metric::Launch, Metric::Installed, Metric::Download] {
        assert!(c.metrics[&m].delta.is_some());
    }
}
