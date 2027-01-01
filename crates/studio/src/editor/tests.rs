use super::widgets::{ROW, Window};
use super::*;
use bloatmark_i18n::Lang;
use iced::futures::{StreamExt, executor::block_on};
use iced_runtime::Action;
use std::time::{Duration, Instant};

fn demo() -> State {
    State::new(Stores::chosen(".bloatmark/objects".into()))
}
fn desktop() -> Ui {
    Ui::new(1440., 900., Lang::En, true)
}

fn send(app: &mut State, msg: Message) {
    let _ = app.update(msg, desktop());
}

fn run(app: &mut State, task: Task<Message>) {
    if let Some(mut actions) = iced_runtime::task::into_stream(task) {
        block_on(async {
            while let Some(action) = actions.next().await {
                if let Action::Output(message) = action {
                    send(app, message);
                }
            }
        });
    }
}

#[test]
fn editable_demo_exports_reopens_and_keeps_real_msi_disabled() {
    let mut app = demo();
    assert_eq!(app.project.index.selection, Some(2));
    assert_eq!(app.project.plan.entries[2].evidence_id, "f03");
    assert_eq!(app.project.lint.status, "review_required");
    send(&mut app, Message::Filter(Filter::Review));
    send(&mut app, Message::Actor("operator".into()));
    send(&mut app, Message::Note("not_supported".into()));
    send(&mut app, Message::Decide(Decision::Exclude));
    assert!(app.project.index.visible.is_empty());
    assert_eq!(app.project.lint.status, "synthetic_only");
    assert!(!app.project.build_allowed());
    assert!(app.dirty());
    send(&mut app, Message::Pick(Pick::Msi));
    assert!(app.page == Page::Build && !app.busy());
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("план.json");
    for source in [Pick::Source, Pick::Msi] {
        let task = app.generate(tmp.path().to_owned(), source);
        run(&mut app, task);
    }
    assert_eq!(tmp.path().read_dir().unwrap().count(), 0);
    let task = app.export_plan(path.clone());
    assert!(app.busy() && app.dirty());
    send(&mut app, Message::Undo);
    run(&mut app, task);
    assert_eq!(app.project.plan.history.len(), 1);
    let original = app.project.plan.clone();
    assert!(!app.dirty());
    send(&mut app, Message::Undo);
    assert_eq!(app.project.plan.history.len(), 2);
    let task = app.export_plan(path.clone());
    run(&mut app, task);
    assert!(app.notice.as_ref().is_some_and(|(_, error)| *error));
    assert!(app.dirty() && !app.busy());
    let task = app.load(path.clone());
    run(&mut app, task);
    assert!(matches!(app.dialog, Some(Dialog::Open(_))));
    send(&mut app, Message::Dismiss);
    assert_eq!(app.project.plan.history.len(), 2);
    let task = app.load(path);
    run(&mut app, task);
    let (task, _) = app.update(Message::Confirm, desktop());
    run(&mut app, task);
    assert_eq!(app.project.plan, original);
    assert_eq!(app.project.plan.history[0].note, "not_supported");
    assert!(!app.busy() && !app.dirty() && !app.project.build_allowed());
}

#[test]
fn draft_is_preserved_when_opening_a_bad_file_or_interrupting_a_batch() {
    let mut app = demo();
    let before = app.project.plan.clone();
    send(&mut app, Message::MarkAll);
    send(&mut app, Message::Layer(Layer::Launch));
    assert_eq!(app.project.index.visible, [1, 13]);
    assert_eq!(
        app.project.index.marked.iter().copied().collect::<Vec<_>>(),
        [1, 13]
    );
    send(&mut app, Message::Reset);
    send(&mut app, Message::Mark("f01".into()));
    send(&mut app, Message::Mark("f03".into()));
    send(&mut app, Message::DecideMarked(Decision::Exclude));
    assert!(matches!(app.dialog, Some(Dialog::Batch(..))));
    send(&mut app, Message::Dismiss);
    assert_eq!(app.project.plan, before);
    send(&mut app, Message::DecideMarked(Decision::Exclude));
    send(&mut app, Message::Confirm);
    assert_eq!(app.project.index.exclude, 7);
    assert_eq!(app.project.plan.history.len(), 2);
    let before = app.project.plan.clone();
    let tmp = tempfile::tempdir().unwrap();
    let broken = tmp.path().join("broken.json");
    std::fs::write(&broken, b"{").unwrap();
    let _ = app.load(broken);
    let (task, _) = app.update(Message::Confirm, desktop());
    assert!(app.busy());
    send(&mut app, Message::Undo);
    assert_eq!(app.project.plan, before);
    run(&mut app, task);
    assert!(app.notice.as_ref().is_some_and(|(_, error)| *error));
    assert!(app.dirty() && !app.busy());
    assert_eq!(app.project.plan, before);
    send(&mut app, Message::Undo);
    assert_eq!(app.project.plan.history.len(), 4);
    assert_eq!(app.project.index.review, 1);
}

#[test]
fn stable_ids_preserve_selection_across_desktop_widths_and_sorting() {
    let mut app = demo();
    send(&mut app, Message::Sort(Sort::Path));
    assert_eq!(app.project.index.selection, Some(2));
    send(&mut app, Message::Query("на проверку f03".into()));
    assert_eq!(app.project.index.visible, [2]);
    send(&mut app, Message::Reset);
    let small = Ui::new(1060., 620., Lang::Ru, true);
    let _ = app.update(Message::Select("f02".into()), small);
    assert!(!app.modal());
    assert_eq!(app.project.index.selection, Some(1));
    let before = app.project.plan.clone();
    send(&mut app, Message::Decide(Decision::Include));
    assert_eq!(app.project.plan, before);
    assert!(app.notice.as_ref().is_some_and(|(_, error)| *error));
    send(&mut app, Message::Dismiss);
    assert!(!app.modal());
    send(&mut app, Message::Sort(Sort::Decision));
    assert_eq!(app.project.index.selection, Some(1));
    send(&mut app, Message::Filter(Filter::Kind("file")));
    assert_eq!(app.project.index.visible.len(), 9);
    let key = app.key(&Key::Character("/".into()), Modifiers::NONE, small);
    assert!(matches!(key, Some(Message::FocusSearch)));
}

#[test]
fn compatible_decisions_do_not_cross_a_changed_digest() {
    let mut source = demo();
    send(&mut source, Message::Decide(Decision::Exclude));
    let mut stale = demo();
    stale.project.plan.entries[2].source_ref = Some("d".repeat(64));
    let diff = stale
        .project
        .preview(source.project.plan.clone(), "operator")
        .unwrap();
    assert_eq!(diff.changed_hashes, [2]);
    assert!(diff.matches.is_empty());
    stale.dialog = Some(Dialog::Reuse(Box::new(diff)));
    send(&mut stale, Message::Confirm);
    assert_eq!(stale.project.plan.entries[2].decision, Decision::Review);
    let mut matching = demo();
    matching.preview("reuse");
    assert!(matching.modal());
    send(&mut matching, Message::Confirm);
    assert_eq!(matching.project.plan.entries[2].decision, Decision::Exclude);
    send(&mut matching, Message::Undo);
    assert!(matching.project.plan.entries[2].decision == Decision::Review);
}

#[test]
fn portable_import_requires_explicit_consent_and_real_local_objects() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("input");
    let store = tmp.path().join("store");
    std::fs::create_dir(&input).unwrap();
    // The non-executable ten-byte fixture exercises the optional menu entry.
    std::fs::write(input.join("labels.exe"), b"local test").unwrap();
    let mut app = State::new(Stores::chosen(store.clone()));
    send(&mut app, Message::Portable);
    app.portable.root = Some(input);
    send(&mut app, Message::Import(Field::AppId, "cedar.test".into()));
    send(&mut app, Message::Import(Field::Version, "1.0.0".into()));
    send(&mut app, Message::Import(Field::Name, "Cedar".into()));
    send(&mut app, Message::Import(Field::Publisher, "Test".into()));
    send(&mut app, Message::Confirm);
    assert!(app.is_demo() && !store.exists());
    send(&mut app, Message::Portable);
    send(&mut app, Message::Authorized);
    let (task, _) = app.update(Message::Confirm, desktop());
    run(&mut app, task);
    assert!(!app.is_demo());
    assert!(app.dirty() && !app.project.build_allowed());
    // The version entry does not own the file's bytes.
    assert_eq!(app.project.plan.shortcuts.len(), 1);
    assert!(
        app.project
            .plan
            .entries
            .iter()
            .any(|e| e.kind == "registry")
    );
    let index = app
        .project
        .plan
        .entries
        .iter()
        .position(|e| e.kind == "file")
        .unwrap();
    assert_eq!(app.project.index.sizes[index], Some(10));
    assert!(
        app.project
            .plan
            .entries
            .iter()
            .zip(&app.project.index.sizes)
            .all(|(entry, size)| entry.kind == "file" || size.is_none())
    );
    send(&mut app, Message::Decide(Decision::Include));
    assert!(app.project.build_allowed());
    let task = app.generate(tmp.path().to_owned(), Pick::Source);
    assert!(app.busy());
    run(&mut app, task);
    let out = tmp.path().join("cedar.test-1.0.0-wix");
    assert!(app.output.as_ref().is_some_and(|v| v.contains("WiX")));
    assert!(
        out.read_dir()
            .unwrap()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|ext| ext == "wxs"))
    );
    let object = app.project.plan.entries[index]
        .source_ref
        .as_deref()
        .unwrap();
    let changed = tmp.path().join("changed");
    std::fs::create_dir(&changed).unwrap();
    std::fs::write(store.join(object), b"different").unwrap();
    let task = app.generate(changed, Pick::Source);
    run(&mut app, task);
    assert!(app.output.is_none() && !app.busy());
    assert!(app.notice.as_ref().is_some_and(|(_, error)| *error));
    send(&mut app, Message::Undo);
    assert!(!app.project.build_allowed());
}

#[test]
fn every_screen_builds_in_both_themes_at_reference_widths() {
    for &lang in Lang::all() {
        for &(width, height) in &[
            (1060., 620.),
            (1280., 720.),
            (1366., 768.),
            (1440., 900.),
            (1920., 1080.),
        ] {
            for name in [
                "studio",
                "review",
                "inspector",
                "history",
                "capture",
                "checks",
                "build",
                "export",
                "portable",
                "product",
                "rejected",
                "skipped",
                "batch",
                "reuse",
            ] {
                let mut app = demo();
                app.preview(name);
                for dark in [true, false] {
                    let ui = Ui::new(width, height, lang, dark);
                    let _ = app.view(ui, Route::Studio);
                }
            }
        }
        let modules = [
            include_str!("plan.rs"),
            include_str!("dialogs.rs"),
            include_str!("capture.rs"),
            include_str!("inspector.rs"),
            include_str!("build.rs"),
            include_str!("update.rs"),
            include_str!("jobs.rs"),
            include_str!("labels.rs"),
            include_str!("product.rs"),
        ];
        for source in modules {
            for part in source.split("\"editor_").skip(1) {
                let code = part.split('"').next().unwrap();
                assert!(
                    lang.lookup(&format!("editor_{code}")).is_some(),
                    "missing {code} in {lang}"
                );
            }
        }
    }
}

#[test]
fn virtual_window_never_builds_a_hundred_thousand_widgets() {
    let size = 100_000;
    for offset in [0., 100. * ROW, 75_001. * ROW, 99_999. * ROW, 100_000_000.] {
        let view = Window {
            y: offset,
            height: 600.,
        };
        let range = view.range(size, ROW, 900.);
        // One row may be partially visible, with three rows of overscan per end.
        assert!(range.len() <= (900. / ROW).ceil() as usize + 7);
        assert!(range.end <= size);
        assert!(range.contains(&((offset / ROW).floor() as usize).min(size - 1)));
        assert_eq!(view.range(0, ROW, 900.), 0..0);
    }
}

#[test]
#[ignore = "indexes and filters 100,000 synthetic objects, creates 90 Iced trees"]
fn virtual_table_benchmark() {
    let ui = desktop();
    let mut app = demo();
    let sample = app.project.plan.entries[2].clone();
    app.project.plan.kind = "portable".into();
    app.project.plan.entries = (0..100_000)
        .map(|id| bloatmark_packaging::Entry {
            evidence_id: format!("item-{id:06}"),
            target: format!("app/file-{id:06}.txt"),
            ..sample.clone()
        })
        .collect();
    let started = Instant::now();
    app.project.recheck();
    let index = started.elapsed();
    assert_eq!(app.project.index.visible.len(), 100_000);
    assert!(!app.project.build_allowed());
    let started = Instant::now();
    for i in 0..90 {
        app.windows
            .observe(List::Changes, i as f32 * 1000. * ROW, 600.);
        std::hint::black_box(app.view(ui, Route::Studio));
    }
    let duration = started.elapsed();
    let desktop = measure_scroll(&mut app, ui);
    app.project.index.query = "file-088123".into();
    let started = Instant::now();
    app.project.refilter();
    let filter = started.elapsed();
    assert_eq!(app.project.index.visible, [88_123]);
    eprintln!(
        "100,000 objects · validate + index {index:?}, filter {filter:?}, 90 Iced widget trees {duration:?}, 90 full scroll layouts and draw commands {desktop:?}"
    );
}

#[test]
fn report_export_preserves_failure_and_cannot_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("verification-copy.json");
    let mut report = Verification::pending(&"a".repeat(64));
    report.status = "failed".into();
    report.checks[0].status = "failed".into();
    report.checks[0].exit_code = Some(1603);
    report.checks[0].message = "Test failure".into();
    report.validate(&report.sha256).unwrap();
    jobs::save_report(&report, &path).unwrap();
    assert!(jobs::save_report(&Verification::pending(&"a".repeat(64)), &path).is_err());
    let saved: Verification = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(report, saved);
}

/// Route real pointer events through Iced layout and hit testing, without
/// constructing a native window, touching the clipboard or opening a picker.
fn test_renderer() -> iced::Renderer {
    crate::preview::software_renderer()
}

fn click(app: &mut State, ui: Ui, x: f32, y: f32) {
    use iced::{Event, mouse};
    use iced_runtime::user_interface::{Cache, UserInterface};
    let cursor = mouse::Cursor::Available(iced::Point::new(x, y));
    let mut messages = vec![];
    let mut renderer = test_renderer();
    let mut tree = UserInterface::build(
        app.view(ui, Route::Studio),
        iced::Size::new(ui.width, ui.height),
        Cache::new(),
        &mut renderer,
    );
    let events = [
        Event::Window(iced::window::Event::RedrawRequested(
            iced::time::Instant::now(),
        )),
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    let _ = tree.update(
        &events,
        cursor,
        &mut renderer,
        &mut iced_tiny_skia::core::clipboard::Null,
        &mut messages,
    );
    drop(tree);
    for msg in messages {
        let _ = app.update(msg, ui);
    }
}

#[test]
fn desktop_hit_tests_cover_row_choice_decision_and_export_cancel() {
    // Logical editor coordinates within a 1440 by 900 desktop.
    let mut app = demo();
    let ui = desktop();
    let third = app.project.index.visible[2];
    click(&mut app, ui, 370., 265.);
    assert_eq!(app.project.index.selection, Some(third));
    click(&mut app, ui, 370., 197.);
    assert_eq!(app.project.index.selection, Some(2));
    click(&mut app, ui, 1095., 284.);
    assert_eq!(app.project.plan.entries[2].decision, Decision::Exclude);
    assert_eq!(app.project.plan.history.len(), 1);
    assert!(app.dirty() && !app.project.build_allowed());
    click(&mut app, ui, ui.width - 185., 30.);
    assert!(matches!(app.dialog, Some(Dialog::Export)));
    click(&mut app, ui, 1095., 284.);
    assert!(!app.modal());
    assert_eq!(app.project.plan.history.len(), 1);
    assert!(!app.busy() && app.dirty());
}

#[test]
fn minimum_desktop_shows_rows_and_inspector_side_by_side() {
    let mut app = demo();
    let ui = Ui::new(1060., 620., Lang::Ru, true);
    // The full height tree and inspector remain usable beside a scrolling table.
    click(&mut app, ui, 74., 229.);
    assert_eq!(app.project.index.filter, Filter::Kind("user_data"));
    assert_eq!(app.project.index.selection, Some(1));
    assert!(!app.modal() && !app.dirty());
    click(&mut app, ui, ui.width - 230., 253.);
    assert!(!app.modal() && !app.dirty());
}

#[test]
fn keyboard_respects_restricted_entries_and_dialog_boundaries() {
    use iced::keyboard::key::Named;
    let mut app = demo();
    let press = |app: &mut State, k: Key, mods: Modifiers| {
        if let Some(action) = app.key(&k, mods, desktop()) {
            send(app, action);
        }
    };
    press(&mut app, Key::Named(Named::End), Modifiers::NONE);
    assert_eq!(app.project.index.position(), Some(13));
    press(&mut app, Key::Character("i".into()), Modifiers::ALT);
    assert!(!app.dirty());
    press(&mut app, Key::Named(Named::PageUp), Modifiers::NONE);
    assert!(app.project.index.position().unwrap() < 13);
    press(&mut app, Key::Named(Named::Home), Modifiers::NONE);
    assert_eq!(app.project.index.selection, Some(2));
    press(&mut app, Key::Named(Named::Space), Modifiers::NONE);
    assert!(app.project.index.marked.contains(&2));
    send(&mut app, Message::DecideMarked(Decision::Exclude));
    press(&mut app, Key::Character("e".into()), Modifiers::ALT);
    press(&mut app, Key::Named(Named::Enter), Modifiers::NONE);
    assert!(app.modal() && !app.dirty());
    press(&mut app, Key::Named(Named::Escape), Modifiers::NONE);
    send(&mut app, Message::Filter(Filter::Review));
    press(&mut app, Key::Character("e".into()), Modifiers::ALT);
    assert!(app.reviewed_filter() && app.dirty());
    send(&mut app, Message::Undo);
    assert!(!app.reviewed_filter());
    assert_eq!(app.project.index.selection, Some(2));
    press(&mut app, Key::Character("i".into()), Modifiers::ALT);
    assert!(app.reviewed_filter() && !app.project.build_allowed());
}

#[test]
fn brief_viewports_keep_keyboard_selection_within_the_visible_range() {
    let mut windows = Windows::default();
    for h in [ROW, ROW * 1.5, ROW * 2., ROW * 5., ROW * 9.] {
        windows.observe(List::Changes, 0., h);
        let _ = windows.jump(List::Changes, 67);
        let y = windows.offset_for_test(List::Changes);
        assert!(y <= 67. * ROW && y + h >= 68. * ROW);
        assert!(windows.page_step(List::Changes) >= 1);
    }
}

/// Keep Iced's real widget cache through a sequence of large scroll jumps.
/// No compositor is needed to exercise text shaping and the draw command list.
fn measure_scroll(app: &mut State, ui: Ui) -> Duration {
    use iced::{Event, advanced::renderer, mouse};
    use iced_runtime::user_interface::{Cache, UserInterface};
    use iced_tiny_skia::core::widget::{Id, operation::scrollable};
    let mut cache = Cache::new();
    let mut renderer = test_renderer();
    let mut hit = None;
    let mut messages = vec![];
    let started = Instant::now();
    for frame in 0..90 {
        let start = frame * 1000;
        let y = start as f32 * ROW;
        app.windows.observe(List::Changes, y, 600.);
        let mut tree = UserInterface::build(
            app.view(ui, Route::Studio),
            iced::Size::new(ui.width, ui.height),
            cache,
            &mut renderer,
        );
        tree.operate(
            &renderer,
            &mut scrollable::scroll_to(
                Id::new(List::Changes.id()),
                scrollable::AbsoluteOffset {
                    x: Some(0.),
                    y: Some(y),
                },
            ),
        );
        let cursor = mouse::Cursor::Available(iced::Point::new(370., 197.));
        messages.clear();
        let _ = tree.update(
            &[Event::Window(iced::window::Event::RedrawRequested(
                iced::time::Instant::now(),
            ))],
            cursor,
            &mut renderer,
            &mut iced_tiny_skia::core::clipboard::Null,
            &mut messages,
        );
        tree.draw(
            &mut renderer,
            &iced::Theme::Dark,
            &renderer::Style {
                text_color: ui.p.text,
            },
            cursor,
        );
        if frame == 89 {
            let _ = tree.update(
                &[
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                ],
                cursor,
                &mut renderer,
                &mut iced_tiny_skia::core::clipboard::Null,
                &mut messages,
            );
            hit = messages.iter().find_map(|msg| {
                if let Message::Select(id) = msg {
                    Some(id.clone())
                } else {
                    None
                }
            });
        }
        cache = tree.into_cache();
    }
    let elapsed = started.elapsed();
    let first = app.project.index.visible[89_000];
    assert_eq!(
        hit.as_ref(),
        Some(&app.project.plan.entries[first].evidence_id)
    );
    elapsed
}

#[test]
fn expanded_exercise_does_not_change_opened_files_or_build_permissions() {
    let mut app = demo();
    assert!(app.is_demo() && !app.dirty());
    assert_eq!(app.project.plan.entries.len(), 14);
    assert_eq!(app.project.index.review, 1);
    assert_eq!(app.project.index.selection, Some(2));
    assert_eq!(app.project.lint.status, "review_required");
    assert!(app.project.index.sizes.iter().all(Option::is_none));
    for (kind, count) in [
        ("registry", 2),
        ("user_data", 2),
        ("shortcut", 1),
        ("file", 9),
    ] {
        send(&mut app, Message::Filter(Filter::Kind(kind)));
        assert_eq!(app.project.index.visible.len(), count);
        assert!(
            app.project
                .index
                .visible
                .iter()
                .all(|&i| app.project.plan.entries[i].kind == kind)
        );
    }
    send(&mut app, Message::Reset);
    send(&mut app, Message::Query("S2 профиль settings".into()));
    assert_eq!(app.project.index.visible.len(), 1);
    let shown = app.project.index.visible[0];
    assert_eq!(
        app.project.plan.entries[shown].target,
        "profile/settings.json"
    );
    send(&mut app, Message::Query("S0 профиль".into()));
    assert!(app.project.index.visible.is_empty());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m0.json");
    std::fs::write(&path, bloatmark_core::DEMO_PLAN).unwrap();
    let task = app.load(path);
    run(&mut app, task);
    assert_eq!(
        app.project.plan,
        bloatmark_packaging::Plan::parse(bloatmark_core::DEMO_PLAN).unwrap()
    );
    assert_eq!(app.project.index.visible.len(), 3);
    send(&mut app, Message::Decide(Decision::Exclude));
    assert_eq!(app.project.lint.status, "synthetic_only");
    assert!(!app.project.build_allowed());
}

#[test]
fn desktop_wheel_scroll_reaches_the_last_row_of_the_builtin_exercise() {
    use iced::{Event, mouse};
    use iced_runtime::user_interface::{Cache, UserInterface};
    let mut renderer = test_renderer();
    let ui = Ui::new(1060., 620., Lang::En, true);
    let mut app = demo();
    let cursor = mouse::Cursor::Available(iced::Point::new(350., 252.));
    let mut messages = vec![];
    let mut tree = UserInterface::build(
        app.view(ui, Route::Studio),
        iced::Size::new(ui.width, ui.height),
        Cache::new(),
        &mut renderer,
    );
    let _ = tree.update(
        &[
            Event::Window(iced::window::Event::RedrawRequested(
                iced::time::Instant::now(),
            )),
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x: 0., y: -3000. },
            }),
            Event::Window(iced::window::Event::RedrawRequested(
                iced::time::Instant::now(),
            )),
        ],
        cursor,
        &mut renderer,
        &mut iced_tiny_skia::core::clipboard::Null,
        &mut messages,
    );
    drop(tree);
    let (offset, height) = messages
        .iter()
        .rev()
        .find_map(|msg| match msg {
            Message::Scroll(List::Changes, y, h) => Some((*y, *h)),
            _ => None,
        })
        .expect("mouse wheel reached the Changes table");
    assert!(offset > 0.);
    assert!((offset + height - ROW * app.project.index.visible.len() as f32).abs() < 2.);
    for msg in messages {
        let _ = app.update(msg, ui);
    }
    assert_eq!(app.windows.offset_for_test(List::Changes), offset);
    assert!(!app.dirty());
}

#[test]
fn older_history_entries_keep_full_notes_and_link_to_the_current_record() {
    let mut app = demo();
    let note = "Решение оператора. ".repeat(9);
    send(&mut app, Message::Note(note.clone()));
    for d in [
        Decision::Exclude,
        Decision::Review,
        Decision::Include,
        Decision::Exclude,
    ] {
        send(&mut app, Message::Decide(d));
    }
    send(&mut app, Message::Page(Page::History));
    let before = app.project.plan.clone();
    send(&mut app, Message::Record(0));
    send(&mut app, Message::Record(usize::MAX));
    assert_eq!(app.record, Some(0));
    let record = &app.project.plan.history[app.record.unwrap()];
    assert_eq!(record.note, note.trim());
    assert_eq!(record.before, Decision::Review);
    let id = record.evidence_id.clone();
    send(&mut app, Message::Reveal(id));
    assert_eq!(app.project.plan, before);
    assert_eq!(app.page, Page::Changes);
    assert_eq!(app.project.index.selection, Some(2));
    send(&mut app, Message::Undo);
    assert!(app.record.is_none());
    assert_eq!(app.project.plan.history.len(), 5);
}
