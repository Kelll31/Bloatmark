use super::{model::MIB, *};
use Message as M;
use bloatmark_core::{
    Change, DEMO_A, Point, Series, Status, Trace,
    projection::{Catalog, Publisher},
};
use bloatmark_i18n::Lang;
use iced::keyboard::{Key, Modifiers, key::Named};
use std::path::Path;

/// In-memory coverage for public projections. These synthetic test records
/// never enter the production catalog, the demo or the screenshot tool.
fn fixture(version: &str) -> PublicSeries {
    let mut row = Catalog
        .project(&Series::parse_demo(DEMO_A).unwrap())
        .unwrap();
    row.kind = Origin::Local;
    row.app_id = "lab.cedar".into();
    row.scenario_id = "cedar-normal-v1".into();
    row.date = Some("2026-12-29".into());
    row.version = version.to_owned();
    for trial in &mut row.trials {
        for metric in Metric::ALL {
            trial.metrics.entry(metric).or_insert(None);
        }
    }
    row.validate().unwrap();
    row
}

fn ui() -> Ui {
    Ui::new(1440., 900., Lang::En, true)
}

fn dispatch(state: &mut State, m: M) {
    let (_task, route) = state.update(m, ui());
    if let Some(route) = route {
        state.open_route(route);
    }
}

fn key(state: &mut State, k: Named) {
    let message = state
        .key(&Key::Named(k), Modifiers::default(), ui())
        .expect("key handled");
    dispatch(state, message);
}

#[test]
fn separates_local_and_demo_and_swaps_the_baseline() {
    let demo = Collection::demo();
    assert!(Collection::new(vec![demo.rows[0].series.clone()], Origin::Local).is_err());
    let mut app = State::new(vec![], None);
    assert!(!app.is_demo() && app.local.rows.is_empty() && app.local.chosen.is_empty());
    assert!(app.data().comparison.is_none());
    dispatch(&mut app, M::Workspace(Workspace::Cedar));
    assert!(app.is_demo());
    assert_eq!(app.data().chosen, [0, 1]);
    let cmp = app.data().comparison.as_ref().unwrap();
    assert!(cmp.compatible && cmp.complete);
    assert_eq!(cmp.metrics[&Metric::Installed].percent, Some(25.));
    assert_eq!(cmp.metrics[&Metric::Cpu].percentage_points, Some(0.05));
    assert_eq!(
        format::relative(&cmp.metrics[&Metric::Autoruns], Lang::En),
        "New"
    );
    assert_eq!(app.data().rows[0].mib(Metric::Resident), Some(80.));
    assert_eq!(app.data().rows[1].mib(Metric::Resident), Some(88.));
    app.open_route(Route::Compare);
    let swap = app
        .key(&Key::Character("x".into()), Modifiers::default(), ui())
        .unwrap();
    dispatch(&mut app, swap);
    assert_eq!(app.data().chosen, [1, 0]);
    let cmp = app.data().comparison.as_ref().unwrap();
    assert_eq!(cmp.metrics[&Metric::Installed].percent, Some(-20.));
    assert_eq!(cmp.metrics[&Metric::Installed].delta, Some(-25. * MIB));
    dispatch(&mut app, M::Select(0));
    assert!(app.data().comparison.is_none());
    dispatch(&mut app, M::Select(0));
    assert_eq!(app.data().chosen, [1, 0]);
    dispatch(&mut app, M::Workspace(Workspace::Local));
    assert!(!app.is_demo() && app.local.rows.is_empty());
    dispatch(&mut app, M::Workspace(Workspace::Cedar));
    assert_eq!(app.data().chosen, [1, 0]);
}

#[test]
fn unavailable_pilot_never_substitutes_an_exercise_or_a_local_pair() {
    let mut state = State::new(vec![fixture("1.0.0"), fixture("1.1.0")], None);
    state.pilot = None;
    dispatch(&mut state, M::Select(1));
    dispatch(&mut state, M::Search("1.0.0".into()));
    assert_eq!(state.workspace_target(), None);
    dispatch(&mut state, M::Workspace(Workspace::Pilot));
    assert_eq!(state.route, Route::Index);
    assert_eq!(state.workspace, Workspace::Local);
    assert_eq!(state.data().chosen, [0, 1]);
    assert_eq!(state.data().visible, [0]);
    state.demo_report(false);
    assert!(state.is_demo());
    assert!(!state.open_pilot());
    assert!(state.is_demo());
    assert_eq!(state.data().active().unwrap().series.app_id, "demo.cedar");
    dispatch(&mut state, M::Workspace(Workspace::Local));
    assert_eq!(state.local.query, "1.0.0");
    assert_eq!(state.local.chosen, [0, 1]);
}

#[test]
fn a_pilot_label_can_neither_bypass_import_nor_authorize_an_export() {
    let mut impostor = fixture("1.0.0");
    impostor.app_id = bloatmark_core::pilot::APP_ID.into();
    impostor.method_id = bloatmark_core::pilot::METHOD.into();
    impostor.version = "26.06".into();
    impostor.channel = "offline-msi".into();
    assert!(!bloatmark_core::pilot::is_pilot(&impostor));
    assert!(Collection::new(vec![impostor.clone()], Origin::Local).is_err());
    let dir = tempfile::tempdir().unwrap();
    assert!(files::export(&impostor, dir.path()).is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[test]
fn bundled_pair_matches_core_data_and_keeps_each_workspace_separate() {
    let mut state = State::new(vec![fixture("1.0.0")], None);
    let Some(pair) = bloatmark_core::pilot::seven_zip() else {
        assert!(!state.pilot_available() && !state.open_pilot());
        return;
    };
    assert!(Collection::new(pair.to_vec(), Origin::Local).is_err());
    dispatch(&mut state, M::Search("1.0.0".into()));
    dispatch(&mut state, M::Scrolled(Workspace::Local, 81.));
    dispatch(&mut state, M::Workspace(Workspace::Pilot));
    assert!(state.is_pilot() && !state.is_demo());
    assert_eq!(state.route, Route::Compare);
    assert_eq!(state.data().chosen, [0, 1]);
    assert_eq!(state.data().rows[0].caption(), "7-Zip 26.06");
    assert_eq!(state.data().rows[1].caption(), "7-Zip 26.07");
    assert_eq!(state.data().metric_keys(), model::PILOT_METRICS);
    let cmp = state.data().comparison.as_ref().unwrap();
    assert!(cmp.compatible);
    let expected = bloatmark_core::compare(&pair[0].view(), &pair[1].view());
    for metric in model::PILOT_METRICS {
        let actual = &cmp.metrics[&metric];
        let from_core = &expected.metrics[&metric];
        assert_eq!(actual.base.median, from_core.base.median);
        assert_eq!(actual.candidate.median, from_core.candidate.median);
        assert_eq!(actual.delta, from_core.delta);
        assert_eq!(
            actual.delta.is_some(),
            actual.base.n >= 3 && actual.candidate.n >= 3
        );
    }
    assert_eq!(cmp.leading_change(), Some(Metric::Download));
    let reverse = state
        .key(&Key::Character("x".into()), Modifiers::default(), ui())
        .unwrap();
    dispatch(&mut state, reverse);
    assert_eq!(state.data().chosen, [1, 0]);
    let reversed = state.data().comparison.as_ref().unwrap();
    assert_eq!(
        reversed.metrics[&Metric::Download].delta,
        expected.metrics[&Metric::Download].delta.map(|n| -n)
    );
    assert_eq!(reversed.leading_change(), Some(Metric::Download));
    dispatch(&mut state, M::Changes(Changes::Largest));
    let ranked = state.data().metric_keys();
    assert_eq!(ranked[..2], [Metric::Download, Metric::Installed]);
    assert_eq!(ranked.len(), model::PILOT_METRICS.len());
    dispatch(&mut state, M::Changes(Changes::All));
    dispatch(&mut state, M::Report(1));
    assert_eq!(state.data().active().unwrap().series, pair[1]);
    key(&mut state, Named::End);
    key(&mut state, Named::Enter);
    assert_eq!(state.data().report, Metric::Resident);
    key(&mut state, Named::ArrowRight);
    key(&mut state, Named::Enter);
    assert_eq!(state.data().report, Metric::Download);
    key(&mut state, Named::Escape);
    assert_eq!(state.route, Route::Index);
    dispatch(&mut state, M::Search("7-ZIP 26.07".into()));
    assert_eq!(state.data().visible, [1]);
    dispatch(&mut state, M::Workspace(Workspace::Local));
    assert_eq!(state.local.query, "1.0.0");
    assert_eq!(state.local.chosen, [0]);
    assert_eq!(state.scroll_y[Workspace::Local as usize], 81.);
    state.demo_report(true);
    assert!(state.is_demo() && !state.is_pilot());
    assert_eq!(state.data().active().unwrap().name(), "Cedar");
    assert!(state.open_pilot());
    assert_eq!(state.data().chosen, [0, 1]);
}

#[test]
fn pilot_report_only_exports_the_exact_embedded_observations() {
    let Some(pair) = bloatmark_core::pilot::seven_zip() else {
        assert!(Collection::pilot().is_none());
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    for record in pair {
        let file = files::export(record, dir.path()).unwrap();
        let bytes = std::fs::read(dir.path().join(file)).unwrap();
        let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data["report_only"], true);
        assert_eq!(data["provenance"], "bundled-pilot");
        assert_eq!(data["method_id"], bloatmark_core::pilot::METHOD);
        assert_eq!(data["projection_id"], record.id());
        assert_eq!(data["series"], serde_json::to_value(record).unwrap());
        assert_eq!(
            data["metrics"].as_array().unwrap().len(),
            model::PILOT_METRICS.len()
        );
        let mut modified = record.clone();
        modified.trials[0].metrics.insert(Metric::Launch, None);
        assert!(files::export(&modified, dir.path()).is_err());
    }
}

#[test]
fn search_preserves_pinned_versions_and_handles_missing_data() {
    let row = fixture("1.0.0");
    let mut short = fixture("1.1.0");
    short.trials[0].quality_issue = true;
    short.trials[1].metrics.insert(Metric::Installed, None);
    short.trials[2].status = Status::Failed;
    let mut incompatible = fixture("1.2.0");
    incompatible.profile_sha256 = "b".repeat(64);
    incompatible.scenario_id = "cedar-reboot-v1".into();
    let mut app = State::new(vec![row.clone(), row, short, incompatible], None);
    assert_eq!(app.local.rows.len(), 3);
    assert_eq!(app.local.chosen, [0]);
    dispatch(&mut app, M::Select(1));
    let cmp = app.local.comparison.as_ref().unwrap();
    assert!(cmp.compatible && !cmp.complete);
    let disk = &cmp.metrics[&Metric::Installed];
    assert!(matches!(disk.change, Change::Insufficient));
    assert_eq!(disk.candidate.median, None);
    assert_eq!(disk.candidate.n, 0);
    assert_eq!(disk.delta, None);
    dispatch(&mut app, M::Search("CeDAr 1.1.0".into()));
    assert_eq!(app.local.visible, [1]);
    dispatch(&mut app, M::Eligible);
    assert!(app.local.visible.is_empty());
    assert_eq!(app.local.chosen, [0, 1]);
    dispatch(&mut app, M::Clear);
    dispatch(&mut app, M::Metric(Metric::Installed));
    assert_eq!(app.local.visible, [0, 2, 1]);
    dispatch(&mut app, M::Sort(Sort::Value(Metric::Installed)));
    assert_eq!(app.local.visible, [0, 2, 1]);
    dispatch(&mut app, M::Scenario(Some("cedar-reboot-v1".into())));
    assert_eq!(app.local.visible, [2]);
    let profile = app.local.rows[0].series.profile_sha256.clone();
    dispatch(&mut app, M::Profile(Some(profile)));
    assert!(app.local.visible.is_empty());
    dispatch(&mut app, M::Clear);
    dispatch(&mut app, M::Select(2));
    assert!(matches!(app.dialog, Some(Dialog::Replace(2))));
    assert_eq!(
        app.local.chosen,
        [0, 1],
        "the third item has to be confirmed"
    );
    key(&mut app, Named::ArrowRight);
    key(&mut app, Named::Enter);
    assert_eq!(app.local.chosen, [0, 2]);
    let cmp = app.local.comparison.as_ref().unwrap();
    assert!(!cmp.compatible && !cmp.differences.is_empty());
    assert!(
        cmp.metrics
            .values()
            .all(|r| r.delta.is_none() && r.percent.is_none())
    );
    assert!(cmp.leading_change().is_none());
    let _ = app.view(ui(), Route::Compare);
}

#[test]
fn missing_is_not_zero_and_fractional_cpu_uses_percentage_points() {
    let fmt = |k, v, delta| format::display(k, v, Lang::Ru, delta);
    assert_eq!(fmt(Metric::Installed, None, false), "—");
    assert_eq!(fmt(Metric::Installed, Some(0.), false), "0 MiB");
    assert_eq!(fmt(Metric::Cpu, Some(5.), true), "+0,05 п.п.");
    assert_eq!(fmt(Metric::Cpu, Some(0.5), true), "+0,005 п.п.");
    assert_eq!(fmt(Metric::Installed, Some(-1048576.), true), "-1 MiB");
    assert_eq!(fmt(Metric::Program, Some(1024.), false), "1 KiB");
    let demo = Collection::demo();
    assert_eq!(demo.rows[0].median(Metric::Program), Some(0.));
    assert_eq!(demo.rows[0].median(Metric::ClosedResident), None);
    assert!(demo.rows[0].trace(Metric::Resident).is_none());
    assert!(demo.rows[0].trace(Metric::ClosedResident).is_none());
    assert!(demo.rows[0].fish_mib(Metric::ClosedCpu).is_none());
}

#[test]
fn small_msi_sizes_and_page_deltas_remain_distinct_in_both_directions() {
    for (lang, a, b) in [
        (Lang::En, "1.911 MiB", "1.914 MiB"),
        (Lang::Ru, "1,911 MiB", "1,914 MiB"),
        (Lang::Es, "1,911 MiB", "1,914 MiB"),
    ] {
        let fmt = |k, v, delta| format::display(k, Some(v), lang, delta);
        assert_eq!(fmt(Metric::Download, 2_003_456., false), a);
        assert_eq!(fmt(Metric::Download, 2_006_528., false), b);
        assert_eq!(fmt(Metric::Download, 3072., true), "+3 KiB");
        assert_eq!(fmt(Metric::Download, -3072., true), "-3 KiB");
        assert_eq!(fmt(Metric::Installed, 4096., true), "+4 KiB");
        assert_eq!(fmt(Metric::Resident, -4096., true), "-4 KiB");
        assert_ne!(
            fmt(Metric::Installed, 7_340_032., false),
            fmt(Metric::Installed, 7_344_128., false)
        );
    }
}

#[test]
fn negative_disk_change_uses_a_signed_scale_and_iec_units() {
    let mut a = fixture("1.0.0");
    let mut b = fixture("1.1.0");
    let gib = 1024_i64.pow(3);
    for trial in &mut a.trials {
        trial.metrics.insert(Metric::Installed, Some(-gib));
    }
    for trial in &mut b.trials {
        trial.metrics.insert(Metric::Installed, Some(2 * gib));
    }
    let mut app = State::new(vec![a, b], None);
    dispatch(&mut app, M::Metric(Metric::Installed));
    dispatch(&mut app, M::Select(1));
    let scale = app.data().scale;
    assert!(scale.signed);
    assert_eq!(scale.ratio(-(gib as f64)), -0.5);
    assert_eq!(scale.ratio(2. * gib as f64), 1.);
    assert_eq!(scale.ratio(0.), 0.);
    let row = &app.data().comparison.as_ref().unwrap().metrics[&Metric::Installed];
    assert_eq!(row.percent, None);
    assert_eq!(
        format::display(Metric::Installed, row.delta, Lang::En, true),
        "+3 GiB"
    );
    assert_eq!(
        format::display(Metric::Installed, row.base.median, Lang::Es, false),
        "-1 GiB"
    );
    dispatch(&mut app, M::Search("1.1.0".into()));
    assert_eq!(app.data().scale, scale, "filtering keeps the common zero");
    let _ = app.view(ui(), Route::Index);
    let _ = app.view(ui(), Route::Compare);
}

#[test]
fn filters_changes_without_ranking_missing_values_or_cpu_against_percentage_growth() {
    let mut demo = Collection::demo();
    demo.changes = Changes::New;
    let keys = demo.metric_keys();
    assert_eq!(keys, [Metric::Autoruns, Metric::Program]);
    demo.changes = Changes::Largest;
    let sorted = demo.metric_keys();
    assert_eq!(sorted[0], Metric::Installed);
    assert_eq!(
        demo.comparison.as_ref().unwrap().leading_change(),
        Some(Metric::Installed)
    );
    assert!(
        sorted.iter().position(|k| *k == Metric::Cpu)
            > sorted.iter().position(|k| *k == Metric::Resident)
    );
    demo.changes = Changes::Decrease;
    assert!(demo.metric_keys().is_empty());
    demo.swap();
    assert!(demo.metric_keys().contains(&Metric::Installed));
    demo.phase = Some(Stage::Closed);
    assert!(demo.metric_keys().is_empty());
    demo.changes = Changes::Missing;
    assert_eq!(demo.metric_keys(), [Metric::ClosedResident]);
    demo.phase = None;
    demo.changes = Changes::All;
    assert_eq!(demo.metric_keys().len(), 12);
    for metric in Metric::ALL {
        assert_eq!(
            Stage::ALL
                .iter()
                .filter(|s| s.metrics().contains(&metric))
                .count(),
            1
        );
    }
}

#[test]
fn background_folder_validation_is_atomic_and_never_imports_the_demo() {
    let loader: crate::IndexLoader = |_: &Path| Err("bad catalog".into());
    let mut app = State::new(vec![fixture("1.0.0"), fixture("1.1.0")], Some(loader));
    app.local.query = "Cedar".into();
    app.local.swap();
    let id = app.local.rows[0].id.clone();
    dispatch(&mut app, M::Load(Some("fixture".into())));
    assert!(app.reading);
    let first = app.generation;
    dispatch(&mut app, M::StopLoad);
    dispatch(&mut app, M::Load(Some("another".into())));
    let second = app.generation;
    let blank = Arc::new(Collection::new(vec![], Origin::Local).unwrap());
    assert!(app.apply_load(first, Ok(Some(blank))).is_none());
    assert!(app.reading);
    assert!(app.apply_load(second, Err(())).is_none());
    assert!(!app.reading);
    assert!(matches!(app.notice, Some(Notice::LoadFailed)));
    assert_eq!(app.local.rows[0].id, id);
    assert_eq!(app.local.query, "Cedar");
    assert_eq!(app.local.chosen, [0]);
    assert_eq!(app.demo.chosen, [0, 1]);
    dispatch(&mut app, M::Load(Some("new".into())));
    let fresh = Collection::new(vec![fixture("1.1.0"), fixture("1.0.0")], Origin::Local).unwrap();
    assert_eq!(
        app.apply_load(app.generation, Ok(Some(Arc::new(fresh)))),
        Some(Route::Index)
    );
    assert_eq!(app.local.chosen, [1]);
    assert_eq!(app.local.current, Some(0));
    assert_eq!(app.local.query, "Cedar");
    assert!(app.notice.is_none());
}

#[test]
fn keyboard_path_runs_index_report_confirm_compare_and_returns_to_row() {
    let mut app = State::new(vec![], None);
    app.open_demo();
    let command = app
        .key(&Key::Character("/".into()), Modifiers::default(), ui())
        .unwrap();
    dispatch(&mut app, command);
    assert_eq!(app.focus, Focus::Query);
    let old_scale = app.data().scale;
    dispatch(&mut app, M::Search("CEDAR 1.0.0".into()));
    dispatch(&mut app, M::Scrolled(Workspace::Cedar, 72.));
    assert_eq!(app.data().visible, [0]);
    assert_eq!(app.data().scale, old_scale);
    key(&mut app, Named::ArrowDown);
    key(&mut app, Named::Space);
    assert_eq!(app.data().chosen, [1]);
    key(&mut app, Named::Space);
    key(&mut app, Named::Enter);
    assert_eq!(app.route, Route::Report);
    assert_eq!(app.data().current, Some(0));
    assert!(!app.animated());
    dispatch(&mut app, M::InView(0, true));
    assert!(app.animated());
    dispatch(&mut app, M::InView(0, false));
    assert!(!app.animated());
    dispatch(&mut app, M::InView(0, true));
    key(&mut app, Named::ArrowRight);
    key(&mut app, Named::Enter);
    assert_eq!(app.data().report, Metric::ClosedResident);
    assert!(!app.animated());
    key(&mut app, Named::End);
    key(&mut app, Named::Enter);
    assert_eq!(app.data().report, Metric::Program);
    key(&mut app, Named::Home);
    key(&mut app, Named::Enter);
    assert_eq!(app.data().report, Metric::Download);
    dispatch(&mut app, M::CompareCurrent);
    assert!(matches!(app.dialog, Some(Dialog::Confirm(1, 0))));
    key(&mut app, Named::Enter);
    assert_eq!(app.route, Route::Compare);
    assert_eq!(app.data().chosen, [1, 0]);
    dispatch(&mut app, M::InView(2, true));
    assert!(app.animated());
    dispatch(&mut app, M::Side(1));
    assert!(!app.animated());
    assert_eq!(app.candidates(1), [0]);
    dispatch(&mut app, M::Choose(1));
    assert_eq!(
        app.data().chosen,
        [1, 0],
        "no selecting the same series twice"
    );
    key(&mut app, Named::Escape);
    assert_eq!(app.route, Route::Index);
    assert_eq!(app.focus, Focus::Row(0));
    assert_eq!(app.data().query, "CEDAR 1.0.0");
    assert_eq!(app.scroll_y, [0., 72., 0.]);
    let _ = app.restore_scroll(Route::Index, ui());
    key(&mut app, Named::Escape);
    assert_eq!(app.data().query, "");
    key(&mut app, Named::Escape);
    assert_eq!(app.focus, Focus::Row(0));
}

#[test]
fn keyboard_controls_filters_columns_pages_and_both_compare_selectors() {
    let mut records = (0..41)
        .map(|id| fixture(&format!("1.0.{id}")))
        .collect::<Vec<_>>();
    records[40].scenario_id = "cedar-reboot-v1".into();
    records[40].profile_sha256 = "b".repeat(64);
    let mut app = State::new(records, None);
    key(&mut app, Named::Tab);
    assert_eq!(app.focus, Focus::Query);
    key(&mut app, Named::Tab);
    assert_eq!(app.focus, Focus::Metric);
    key(&mut app, Named::ArrowRight);
    assert_eq!(app.data().metric, Metric::Installed);
    key(&mut app, Named::ArrowLeft);
    assert_eq!(app.data().metric, Metric::Resident);
    let descending = app.data().descending;
    key(&mut app, Named::Tab);
    key(&mut app, Named::Enter);
    assert_ne!(app.data().descending, descending);
    key(&mut app, Named::Tab);
    key(&mut app, Named::Enter);
    assert!(app.filters_open);
    key(&mut app, Named::Tab);
    assert_eq!(app.focus, Focus::Profile);
    key(&mut app, Named::ArrowRight);
    assert!(app.data().profile.is_some());
    key(&mut app, Named::ArrowLeft);
    assert!(app.data().profile.is_none());
    key(&mut app, Named::Tab);
    key(&mut app, Named::ArrowLeft);
    assert_eq!(app.data().visible, [40]);
    key(&mut app, Named::Tab);
    key(&mut app, Named::Space);
    assert!(app.data().only_eligible);
    key(&mut app, Named::Tab);
    key(&mut app, Named::Enter);
    assert_eq!(app.data().visible.len(), 41);
    dispatch(&mut app, M::Focus(Focus::Sort(Sort::Version)));
    key(&mut app, Named::Enter);
    assert_eq!(app.data().order, Sort::Version);
    dispatch(&mut app, M::Focus(Focus::PageNext));
    key(&mut app, Named::Enter);
    assert_eq!(app.data().page, 1);
    dispatch(&mut app, M::Focus(Focus::PagePrev));
    key(&mut app, Named::Enter);
    assert_eq!(app.data().page, 0);
    dispatch(&mut app, M::Select(1));
    dispatch(&mut app, M::Route(Route::Compare));
    key(&mut app, Named::Tab);
    assert_eq!(app.focus, Focus::Changes);
    key(&mut app, Named::Enter);
    assert_eq!(app.data().changes, Changes::Largest);
    key(&mut app, Named::Tab);
    key(&mut app, Named::ArrowLeft);
    assert_eq!(app.data().phase, Some(Stage::Uninstall));
    key(&mut app, Named::ArrowRight);
    assert!(app.data().phase.is_none());
    dispatch(&mut app, M::Focus(Focus::SideReport(1)));
    key(&mut app, Named::Enter);
    assert_eq!(app.route, Route::Report);
    assert_eq!(app.data().current, Some(1));
}

#[test]
fn keyboard_can_cancel_a_load_and_dismiss_validation_errors() {
    let mut app = State::new(vec![], Some(|_| Err("test".into())));
    dispatch(&mut app, M::Load(Some("test".into())));
    key(&mut app, Named::Tab);
    assert_eq!(app.focus, Focus::Retry);
    key(&mut app, Named::Enter);
    assert!(!app.reading);
    app.notice = Some(Notice::LoadFailed);
    key(&mut app, Named::Tab);
    assert_eq!(app.focus, Focus::Dismiss);
    key(&mut app, Named::Space);
    assert!(app.notice.is_none());
}

#[test]
fn no_pair_prompts_for_a_manual_choice() {
    let mut row = fixture("1.1.0");
    row.scenario_id = "cedar-reboot-v1".into();
    let mut app = State::new(vec![fixture("1.0.0"), row], None);
    dispatch(&mut app, M::Report(0));
    dispatch(&mut app, M::CompareCurrent);
    assert!(matches!(app.dialog, Some(Dialog::NoPair(0))));
    key(&mut app, Named::Enter);
    assert_eq!(app.route, Route::Index);
    assert_eq!(app.local.chosen, [0]);
}

#[test]
fn real_trace_schema_keeps_public_trial_ordinal_and_exact_time() {
    let mut sample = fixture("1.0.0");
    let idle = (1..=120)
        .map(|i| Point {
            elapsed_ms: i * 1000,
            cpu_bp: i,
            private_ws_bytes: i,
            private_commit_bytes: i * 2,
        })
        .collect::<Vec<_>>();
    let mut closed = idle.clone();
    closed[0].private_ws_bytes = 0;
    sample.trials[1].trace = Some(Trace { idle, closed });
    let mut app = State::new(vec![sample], None);
    let record = app.local.active().unwrap();
    let (trial, trace) = record.trace(Metric::Cpu).unwrap();
    assert_eq!(trial, 2);
    assert_eq!(trace.last().unwrap().elapsed_ms, 120_000);
    assert_eq!(
        record.trace(Metric::ClosedResident).unwrap().1[0].private_ws_bytes,
        0
    );
    assert!(record.trace(Metric::Read).is_none());
    dispatch(&mut app, M::Report(0));
    dispatch(&mut app, M::ToggleTrace);
    dispatch(&mut app, M::TracePage(99));
    assert_eq!(app.data().trace_page, 9);
    let _ = app.view(ui(), Route::Report);
    dispatch(&mut app, M::SetMetric(Metric::Program));
    assert!(!app.samples && app.data().trace_page == 0);
}

#[test]
fn report_export_is_public_versioned_and_never_overwrites() {
    let tmp = tempfile::tempdir().unwrap();
    let demo = Collection::demo();
    let source = &demo.rows[0].series;
    let first = files::export(source, tmp.path()).unwrap();
    std::fs::write(tmp.path().join(&first), b"keep me").unwrap();
    let second = files::export(source, tmp.path()).unwrap();
    assert_ne!(first, second);
    assert_eq!(std::fs::read(tmp.path().join(first)).unwrap(), b"keep me");
    let bytes = std::fs::read(tmp.path().join(second)).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(data["provenance"], "DEMO");
    assert_eq!(data["schema_version"], 1);
    assert_eq!(data["projection_id"], source.id());
    assert_eq!(data["metrics"].as_array().unwrap().len(), 11);
    assert_eq!(data["series"], serde_json::to_value(source).unwrap());
    let text = String::from_utf8(bytes).unwrap();
    for private in [
        "run_id",
        "baseline_id",
        "host_profile",
        "machine_id",
        "actor",
        "path",
        "private_key",
        "pid",
    ] {
        assert!(!text.contains(&format!("\"{private}\"")));
    }
}

#[test]
fn keyboard_shortcuts_keep_their_positions_on_the_russian_layout() {
    let mut state = State::new(vec![], Some(|_| Err("test".into())));
    state.open_demo();
    assert!(matches!(
        state.key(&Key::Character("щ".into()), Modifiers::CTRL, ui()),
        Some(M::Load(None))
    ));
    assert!(matches!(
        state.key(&Key::Character("а".into()), Modifiers::CTRL, ui()),
        Some(M::Focus(Focus::Query))
    ));
    state.open_route(Route::Compare);
    assert!(matches!(
        state.key(&Key::Character("Ч".into()), Modifiers::default(), ui()),
        Some(M::Swap)
    ));
    state.open_route(Route::Report);
    assert!(matches!(
        state.key(&Key::Character("ы".into()), Modifiers::CTRL, ui()),
        Some(M::Export)
    ));
}

#[test]
fn pilot_method_and_sources_are_localized_in_each_shipping_language() {
    for lang in [Lang::En, Lang::Ru, Lang::Es] {
        assert!(!lang.missing().any(|key| key.starts_with("browser_pilot_")));
        assert!(lang.t("browser_pilot_open").contains("7-Zip"));
        // Windows encrypted the disk during every pilot launch. Say so in the
        // comparison window and in the offline report.
        for key in ["browser_pilot_limits", "report_pilot_scope"] {
            assert!(lang.t(key).contains("BitLocker"), "{lang:?} {key}");
        }
        for key in model::PILOT_METRICS {
            assert_ne!(format::definition(key, lang, true), "[missing]");
            assert_ne!(format::source(key, lang, true), "[missing]");
        }
    }
}

#[test]
fn desktop_scenes_and_locales_build_every_screen_and_dialog() {
    let mut state = State::new(Vec::new(), Some(|_| Err("test".into())));
    for (width, height) in [(1060., 620.), (1366., 768.), (1440., 900.), (1920., 1080.)] {
        for lang in [Lang::En, Lang::Ru, Lang::Es] {
            for dark in [false, true] {
                let ui = Ui::new(width, height, lang, dark);
                state.preview("empty");
                let _ = state.view(ui, Route::Index);
                if state.open_pilot() {
                    for route in [Route::Index, Route::Compare, Route::Report] {
                        state.open_route(route);
                        let _ = state.view(ui, route);
                        if route != Route::Index {
                            for metric in model::PILOT_METRICS {
                                state.show(Dialog::Info(metric));
                                let _ = state.view(ui, route);
                                state.dialog = None;
                            }
                        }
                    }
                }
                state.open_demo();
                for route in [Route::Index, Route::Report, Route::Compare] {
                    state.open_route(route);
                    let _ = state.view(ui, route);
                    if route == Route::Report {
                        for metric in Metric::ALL {
                            dispatch(&mut state, M::SetMetric(metric));
                            let _ = state.view(ui, route);
                        }
                    }
                    if route != Route::Index {
                        state.show(Dialog::Info(Metric::Resident));
                        let _ = state.view(ui, route);
                        state.dialog = None;
                    }
                }
            }
        }
    }
}

#[test]
fn empty_state_is_keyboard_operable_and_version_comparison_does_not_overflow() {
    let mut state = State::new(vec![], None);
    let available = state.pilot_available();
    key(&mut state, Named::Tab);
    assert_eq!(
        state.focus,
        if available {
            Focus::Workspace
        } else {
            Focus::Lab
        }
    );
    key(&mut state, Named::Enter);
    assert!(!state.is_demo());
    assert_eq!(
        state.route,
        if available {
            Route::Compare
        } else {
            Route::Lab
        }
    );
    let mut data = Collection::new(
        vec![
            fixture("1.0.10000000000000000000000000000000"),
            fixture("1.0.9000000000000000000000000000000"),
            fixture("1.0.10"),
            fixture("1.0.9"),
        ],
        Origin::Local,
    )
    .unwrap();
    data.sort(Sort::Version);
    assert_eq!(data.visible, [3, 2, 1, 0]);
}

fn click(app: &State, ui: Ui, route: Route, x: f32, y: f32) -> Vec<M> {
    use iced::{Event, Point, Size, advanced::mouse};
    use iced_runtime::user_interface::{Cache, UserInterface};
    let mut renderer = crate::preview::software_renderer();
    let mut tree = UserInterface::build(
        app.view(ui, route),
        Size::new(ui.width, ui.height),
        Cache::new(),
        &mut renderer,
    );
    let location = Point::new(x, y);
    let cursor = mouse::Cursor::Available(location);
    let events = [
        Event::Window(iced::window::Event::RedrawRequested(
            iced::time::Instant::now(),
        )),
        Event::Mouse(mouse::Event::CursorMoved { position: location }),
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    let mut messages = Vec::new();
    let _ = tree.update(
        &events,
        cursor,
        &mut renderer,
        &mut iced_tiny_skia::core::clipboard::Null,
        &mut messages,
    );
    messages
}

#[test]
fn actual_iced_tree_keeps_select_and_open_as_separate_targets() {
    let mut app = State::new(vec![], None);
    app.open_demo();
    let select = click(&app, ui(), Route::Index, 21., 142.);
    assert!(
        select.iter().any(|m| matches!(m, M::Select(1))),
        "{select:?}"
    );
    assert!(!select.iter().any(|m| matches!(m, M::Report(_))));
    let open = click(&app, ui(), Route::Index, 120., 142.);
    assert!(open.iter().any(|m| matches!(m, M::Report(1))), "{open:?}");
    assert!(!open.iter().any(|m| matches!(m, M::Select(_))));
}

#[test]
#[ignore = "runs 1,000 searches over 1,000 in-memory demo versions"]
fn catalog_search_benchmark() {
    let source = Catalog
        .project(&Series::parse_demo(DEMO_A).unwrap())
        .unwrap();
    let rows = (0..1_000)
        .map(|i| PublicSeries {
            version: format!("1.0.{i:03}"),
            artifact_sha256: format!("{i:064x}"),
            ..source.clone()
        })
        .collect();
    let start = std::time::Instant::now();
    let mut c = Collection::new(rows, Origin::Synthetic).unwrap();
    let indexing = start.elapsed();
    assert_eq!(c.visible.len(), 1_000);
    let mut elapsed = Vec::with_capacity(1_000);
    for i in 0..1_000 {
        c.query = format!("Cedar 1.0.{i:03} X64");
        let start = std::time::Instant::now();
        c.filter();
        elapsed.push(start.elapsed());
        assert_eq!(c.visible, [i]);
    }
    elapsed.sort_unstable();
    eprintln!(
        "1,000 synthetic versions · index {indexing:?}, 1,000 searches p50 {:?}, p95 {:?}, maximum {:?}",
        elapsed[499], elapsed[949], elapsed[999]
    );
}

#[test]
fn overlapping_change_is_neutral_for_every_source() {
    let ui = ui();
    let mut row =
        State::new(vec![], None).demo.comparison.unwrap().metrics[&Metric::Resident].clone();
    row.delta = Some(8.);
    row.change = bloatmark_core::Change::Increased;
    row.ranges_overlap = false;
    assert_eq!(super::compare::change_color(ui, Some(&row)), ui.p.coral);
    row.ranges_overlap = true;
    assert_eq!(super::compare::change_color(ui, Some(&row)), ui.p.text);
}

#[test]
fn first_launch_exposes_only_actions_with_a_real_target() {
    let mut app = State::new(vec![], Some(|_| Err("no I/O in tests".into())));
    let desk = Ui::new(1060., 620., Lang::Ru, false);
    let at = |x, y| click(&app, desk, Route::Index, x, y);
    // The setup actions are centered beside a variable-height preview.
    let action = |x| {
        [181., 166., 196., 151., 211.]
            .into_iter()
            .map(|y| at(x, y))
            .find(|messages| !messages.is_empty())
            .unwrap_or_default()
    };
    let folder = action(55.);
    let lab = action(195.);
    let pilot = at(925., 92.);
    assert!(
        folder.iter().any(|m| matches!(m, M::Load(None))),
        "{folder:?}"
    );
    assert!(
        lab.iter().any(|m| matches!(m, M::Route(Route::Lab))),
        "{lab:?}"
    );
    assert_eq!(
        pilot
            .iter()
            .any(|m| matches!(m, M::Workspace(Workspace::Pilot))),
        app.pilot_available(),
        "{pilot:?}"
    );
    assert!(
        app.key(&Key::Character("/".into()), Modifiers::default(), desk)
            .is_none()
    );
    key(&mut app, Named::Tab);
    assert_eq!(app.focus, Focus::Folder);
    key(&mut app, Named::Tab);
    assert_eq!(app.focus, Focus::Lab);
    assert!(matches!(
        app.key(&Key::Named(Named::Enter), Modifiers::default(), desk),
        Some(M::Route(Route::Lab))
    ));
    key(&mut app, Named::Tab);
    if !app.pilot_available() {
        assert_eq!(app.focus, Focus::Method);
        assert!(app.local.rows.is_empty() && !app.is_demo() && !app.is_pilot());
        return;
    }
    assert_eq!(app.focus, Focus::Workspace);
    key(&mut app, Named::Enter);
    assert_eq!(app.route, Route::Compare);
    assert!(app.is_pilot() && app.local.rows.is_empty());
}

pub(super) fn max_versions() -> Collection {
    let source = Collection::demo();
    let rows = source
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| PublicSeries {
            version: format!("10.{}.{}", "1234567890".repeat(9), 10 + i),
            ..r.series.clone()
        })
        .collect();
    Collection::new(rows, Origin::Synthetic).unwrap()
}

#[test]
fn full_length_versions_remain_searchable_in_both_selectors() {
    let mut app = State::new(vec![], None);
    app.open_demo();
    app.preview("test-version");
    let version = app.data().rows[0].series.version.clone();
    assert_eq!(version.len(), 96);
    assert_ne!(app.data().rows[0].caption(), app.data().rows[1].caption());
    assert!(app.data().rows[0].version().chars().count() <= 12);
    dispatch(&mut app, M::Search(version.clone()));
    assert_eq!(app.data().visible, [0]);
    dispatch(&mut app, M::Side(0));
    dispatch(&mut app, M::SideFilter(version));
    assert_eq!(app.candidates(0), [0]);
}

#[test]
#[ignore = "offscreen layout regression for 96-character version fields"]
fn render_long_versions() {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    for (lang, route, name) in [
        (Lang::Es, Route::Index, "index"),
        (Lang::En, Route::Compare, "compare"),
        (Lang::Ru, Route::Report, "report"),
    ] {
        let frame = crate::preview::Frame {
            route,
            lang,
            dark: true,
            width: 1060,
            height: 620,
            scale: 1.,
            variant: "test-version",
        };
        let img = crate::preview::render(&frame).unwrap();
        assert_eq!(img.dimensions(), (1060, 620));
        if std::env::var_os("BLOATMARK_BROWSER_TEST_FRAMES").is_some() {
            img.save(target.join(format!("catalog-version-test-{name}.png")))
                .unwrap();
        }
    }
}
