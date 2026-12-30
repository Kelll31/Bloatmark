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
    dispatch(&mut app, M::Workspace(true));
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
    dispatch(&mut app, M::Workspace(false));
    assert!(!app.is_demo() && app.local.rows.is_empty());
    dispatch(&mut app, M::Workspace(true));
    assert_eq!(app.data().chosen, [1, 0]);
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
    assert!(model::highlight(cmp).is_none());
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
        model::highlight(demo.comparison.as_ref().unwrap()),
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
    dispatch(&mut app, M::Scrolled(true, 72.));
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
    assert_eq!(app.scroll_y, [0., 72.]);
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
fn desktop_scenes_and_locales_build_every_screen_and_dialog() {
    let mut state = State::new(Vec::new(), Some(|_| Err("test".into())));
    for (width, height) in [(1060., 620.), (1366., 768.), (1440., 900.), (1920., 1080.)] {
        for lang in [Lang::En, Lang::Ru, Lang::Es] {
            for dark in [false, true] {
                let ui = Ui::new(width, height, lang, dark);
                state.preview("empty");
                let _ = state.view(ui, Route::Index);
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
    key(&mut state, Named::Tab);
    assert_eq!(state.focus, Focus::Workspace);
    key(&mut state, Named::Enter);
    assert!(state.is_demo());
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
fn first_launch_exposes_only_actions_with_a_real_target() {
    let mut app = State::new(vec![], Some(|_| Err("no I/O in tests".into())));
    let desk = Ui::new(1060., 620., Lang::Ru, false);
    let at = |x, y| click(&app, desk, Route::Index, x, y);
    let folder = at(55., 181.);
    let lab = at(195., 181.);
    let demo = at(925., 92.);
    assert!(
        folder.iter().any(|m| matches!(m, M::Load(None))),
        "{folder:?}"
    );
    assert!(
        lab.iter().any(|m| matches!(m, M::Route(Route::Lab))),
        "{lab:?}"
    );
    assert!(
        demo.iter().any(|m| matches!(m, M::Workspace(true))),
        "{demo:?}"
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
    assert_eq!(app.focus, Focus::Workspace);
    key(&mut app, Named::Enter);
    assert!(app.is_demo() && app.local.rows.is_empty());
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
