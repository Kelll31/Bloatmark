use bloatmark_core::{
    projection::{Catalog, PublicSeries, Publisher},
    *,
};
use serde_json::{Value, json};

fn demo() -> (Series, Series) {
    (
        Series::parse_demo(DEMO_A).unwrap(),
        Series::parse_demo(DEMO_B).unwrap(),
    )
}
const M: f64 = 1048576.;

#[test]
fn vectors_are_exact() {
    let (a, b) = demo();
    let c = compare(&a, &b);
    assert!(c.complete && c.compatible);
    assert_eq!(c.metrics.len(), 11);
    for (metric, left, right, delta, pct) in [
        (Metric::Installed, 100. * M, 125. * M, 25. * M, Some(25.)),
        (Metric::Commit, 120. * M, 144. * M, 24. * M, Some(20.)),
        (Metric::Resident, 80. * M, 88. * M, 8. * M, Some(10.)),
        (Metric::Launch, 800., 900., 100., Some(12.5)),
        (Metric::Autoruns, 0., 1., 1., None),
        (Metric::Program, 0., 3. * M, 3. * M, None),
        (Metric::User, 2. * M, 2. * M, 0., Some(0.)),
        (Metric::Unknown, 0., 0., 0., None),
    ] {
        let r = &c.metrics[&metric];
        assert_eq!(
            (r.base.median, r.candidate.median, r.delta, r.percent),
            (Some(left), Some(right), Some(delta), pct)
        );
        assert_eq!((r.base.n, r.candidate.n), (3, 3));
    }
    assert_eq!(c.metrics[&Metric::Cpu].percentage_points, Some(0.05));
    assert_eq!(
        compare(&b, &a).metrics[&Metric::Installed].delta,
        Some(-25. * M)
    );
}

#[test]
fn wrong_method_or_image_disables_changes() {
    let (a, mut b) = demo();
    b.environment.method_id = "lab-v2".into();
    let c = compare(&a, &b);
    assert!(!c.compatible);
    assert!(c.metrics.values().all(|r| r.delta.is_none()));
    assert_eq!(c.differences[0].field, "method_id");
    assert!(!compare(&b, &b).compatible);
    b.environment.lab_profile = "slower".into();
    assert_eq!(differences(&a, &b).len(), 2);
}

#[test]
fn incomplete_metric_and_failed_run_are_visible() {
    let (a, mut b) = demo();
    b.runs[0].metrics.insert(Metric::Installed, None);
    let c = compare(&a, &b);
    let row = &c.metrics[&Metric::Installed];
    assert_eq!((row.candidate.n, row.delta), (2, None));
    assert_eq!(row.candidate.exclusions["not_measured"], 1);
    assert_eq!(c.metrics[&Metric::Commit].candidate.n, 3);
    b.runs[1].status = Status::Failed;
    b.runs[2].status = Status::Partial;
    let s = summarize(&b, Metric::Installed);
    assert_eq!(s.median, None);
    assert_eq!(s.n, 0);
}

#[test]
fn even_and_safe_upper_bound() {
    let (_, mut b) = demo();
    let mut r = b.runs[0].clone();
    r.run_id = "trial-extra".into();
    r.baseline_id = "control-extra".into();
    b.runs.push(r);
    for (idx, r) in b.runs.iter_mut().enumerate() {
        r.metrics
            .insert(Metric::Launch, Some(MAX_SAFE - idx as i64));
    }
    b.validate().unwrap();
    let s = summarize(&b, Metric::Launch);
    assert_eq!(s.n, 4);
    assert_eq!(s.min, Some(MAX_SAFE - 3));
    assert_eq!(s.max, Some(MAX_SAFE));
    for (idx, r) in b.runs.iter_mut().enumerate() {
        r.metrics.insert(Metric::Launch, Some(idx as i64));
    }
    assert_eq!(summarize(&b, Metric::Launch).median, Some(1.5));
}

#[test]
fn strict_import_rejects_relabelled_synthetic_and_bad_fields() {
    for (pointer, value) in [
        ("/kind", json!("verified")),
        ("/kind", json!("local")),
        ("/schema_version", json!(2)),
        ("/app_id", json!("<img onerror=alert()>")),
        ("/environment/arch", json!("power")),
        ("/runs/0/status", json!("bad")),
        ("/runs/0/metrics/idle_cpu_bp", json!(10001)),
        ("/runs/0/metrics/residual_program_bytes", json!(-1)),
        ("/runs/0/metrics/first_launch_ms", json!(MAX_SAFE + 1)),
        ("/runs/0/metrics/first_launch_ms", json!(3.5)),
        ("/runs/0/run_id", json!("run-v2-2")),
        ("/runs/0/baseline_id", json!("control-v2-2")),
        ("/runs/0/issues", json!(["timeout", "timeout"])),
    ] {
        let mut d: Value = serde_json::from_slice(DEMO_B).unwrap();
        *d.pointer_mut(pointer).unwrap() = value;
        assert!(
            Series::parse_demo(&serde_json::to_vec(&d).unwrap()).is_err(),
            "{pointer}"
        );
    }
    for field in ["raw_path", "context"] {
        let mut d: Value = serde_json::from_slice(DEMO_A).unwrap();
        d[field] = Value::Null;
        assert!(Series::parse_demo(&serde_json::to_vec(&d).unwrap()).is_err());
    }
    let dup = std::str::from_utf8(DEMO_A).unwrap().replacen(
        "\"idle_cpu_bp\":",
        "\"idle_cpu_bp\":1,\"idle_cpu_bp\":",
        1,
    );
    assert!(Series::parse_demo(dup.as_bytes()).is_err());
}

#[test]
fn budget_is_conjunctive_and_strict() {
    let (a, mut b) = demo();
    let rules = Budget::parse(include_str!("../../../budgets.toml")).unwrap();
    let result = rules.check(&compare(&a, &b)).unwrap();
    assert!(!result.passed);
    assert_eq!(
        result
            .findings
            .iter()
            .filter(|x| x.outcome == Policy::Fail)
            .count(),
        2
    );
    for r in &mut b.runs {
        r.metrics.insert(Metric::Installed, Some(120 * 1048576));
        r.metrics.insert(Metric::Autoruns, Some(0));
    }
    assert!(rules.check(&compare(&a, &b)).unwrap().passed);
    b.runs[0].metrics.insert(Metric::Installed, None);
    assert!(!rules.check(&compare(&a, &b)).unwrap().passed);
}

#[test]
fn projection_has_no_private_keys_or_text() {
    let (mut a, b) = demo();
    a.runs[0].run_id = "private-marker".into();
    a.environment.os_build = "private-marker".into();
    let public = Catalog.project(&a).unwrap();
    let text = serde_json::to_string(&public).unwrap();
    for banned in [
        "private-marker",
        "run_id",
        "baseline_id",
        "private_path",
        "image_sha256",
    ] {
        assert!(!text.contains(banned))
    }
    assert!(
        serde_json::from_str::<PublicSeries>(&text)
            .unwrap()
            .validate()
            .is_ok()
    );
    let mut v = Catalog.project(&b).unwrap();
    v.app_id = "private-marker".into();
    assert!(v.validate().is_err());
    let mut bad: Value = serde_json::from_str(&text).unwrap();
    bad["raw_path"] = json!("private-marker");
    assert!(serde_json::from_value::<PublicSeries>(bad).is_err());
}
