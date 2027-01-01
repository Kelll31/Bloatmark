use super::*;
use crate::{
    Route,
    dev::{Session, Step, Target},
    preview::Frame,
};
use bloatmark_packaging::view::{Fact, Label, Value as Kept};
use msi::{Column, Insert, PackageType, Value};
use std::{fs, io::Cursor};

/// Properties and registry values of a package.
fn package(
    folder: &Path,
    name: &str,
    properties: &[(&str, &str)],
    values: &[(&str, &str)],
) -> PathBuf {
    let bytes = Cursor::new(vec![]);
    let mut db = msi::Package::create(PackageType::Installer, bytes).unwrap();
    let key = |name| Column::build(name).primary_key().string(0);
    let text = |name| Column::build(name).nullable().string(0);
    db.create_table("Property", vec![key("Property"), text("Value")])
        .unwrap();
    for (name, value) in properties {
        let row = vec![Value::from(*name), Value::from(*value)];
        db.insert_rows(Insert::into("Property").row(row)).unwrap();
    }
    let root = Column::build("Root").int16();
    let columns = vec![
        key("Registry"),
        root,
        text("Key"),
        text("Name"),
        text("Value"),
        text("Component_"),
    ];
    db.create_table("Registry", columns).unwrap();
    for (name, value) in values {
        let row = vec![
            Value::from(*name),
            Value::Int(2),
            Value::from("Software\\Tool"),
            Value::from(*name),
            Value::from(*value),
            Value::from("Main"),
        ];
        db.insert_rows(Insert::into("Registry").row(row)).unwrap();
    }
    let path = folder.join(name);
    fs::write(&path, db.into_inner().unwrap().into_inner()).unwrap();
    path
}

fn version(folder: &Path, name: &str, version: &str, values: &[(&str, &str)]) -> PathBuf {
    let code = version.replace('.', "");
    let code = format!("{{11111111-1111-1111-1111-{code:0>12}}}");
    let properties = [
        ("ProductName", "Tool"),
        ("ProductVersion", version),
        ("ProductCode", code.as_str()),
        ("UpgradeCode", "{AAAAAAAA-0000-0000-0000-000000000001}"),
    ];
    package(folder, name, &properties, values)
}

fn pair(folder: &Path) {
    let old = [("Port", "80"), ("Gone", "1"), ("Equal", "0")];
    version(folder, "old.msi", "1.0.0", &old);
    version(
        folder,
        "new.msi",
        "2.0.0",
        &[("Port", "81"), ("Equal", "0")],
    );
}

fn session(folder: &Path, route: Route) -> Session {
    let frame = Frame {
        route,
        lang: Lang::En,
        dark: true,
        width: 1440,
        height: 900,
        scale: 1.,
        variant: "",
    };
    Session::new(&frame, folder.join("store"), folder).unwrap()
}

fn click(text: &str) -> Step {
    Step::Click(Target::Text(text.into()))
}

/// The first of several equal texts, which is the one on the left.
fn first(text: &str) -> Step {
    Step::Click(Target::Nth {
        text: text.into(),
        nth: 1,
    })
}

fn shows(text: &str) -> Step {
    Step::Expect(text.into())
}

fn play(session: &mut Session, steps: &[Step]) {
    for step in steps {
        if let Err(e) = session.step(step) {
            panic!("{step:?}: {e}\n{:?}", session.visible());
        }
    }
}

fn file(name: &str) -> Step {
    Step::Choose(Some(name.into()))
}

#[test]
fn two_versions_are_opened_compared_and_saved_by_visible_controls() {
    let dir = tempfile::tempdir().unwrap();
    pair(dir.path());
    let mut app = session(dir.path(), Route::Msi);
    play(
        &mut app,
        &[
            file("old.msi"),
            click("Open MSI…"),
            first("Registry"),
            shows("HKLM\\Software\\Tool → Equal"),
            file("new.msi"),
            click("Compare with a newer one…"),
            shows("HKLM\\Software\\Tool → Gone"),
            Step::Absent("HKLM\\Software\\Tool → Equal".into()),
            click("Only differences"),
            shows("HKLM\\Software\\Tool → Equal"),
            file("report.html"),
            click("Save report…"),
            shows("Report saved"),
            file("report.html"),
            click("Save report…"),
            Step::Absent("Report saved".into()),
        ],
    );
    app.finish().unwrap();
    let page = fs::read_to_string(dir.path().join("report.html")).unwrap();
    assert!(page.contains("<td>80</td><td>81</td>"));
}

#[test]
fn files_dropped_in_any_order_are_compared_from_old_to_new() {
    let dir = tempfile::tempdir().unwrap();
    pair(dir.path());
    let mut app = session(dir.path(), Route::Studio);
    let drops = [Step::Drop("new.msi".into()), Step::Drop("old.msi".into())];
    play(&mut app, &drops);
    play(&mut app, &[first("Registry"), shows("Removed")]);
    let visible = app.visible();
    let place = |name: &str| visible.iter().position(|item| item.text == name);
    assert!(place("old.msi").is_some() && place("old.msi") < place("new.msi"));
}

#[test]
fn a_broken_file_is_explained_and_the_open_package_stays() {
    let dir = tempfile::tempdir().unwrap();
    pair(dir.path());
    fs::write(dir.path().join("broken.msi"), b"not a package").unwrap();
    let mut app = session(dir.path(), Route::Msi);
    play(
        &mut app,
        &[
            file("old.msi"),
            click("Open MSI…"),
            file("broken.msi"),
            click("Compare with a newer one…"),
            shows("broken.msi did not open"),
            shows("old.msi"),
            Step::Key("escape".into()),
            Step::Absent("broken.msi did not open".into()),
        ],
    );
}

fn opened(folder: &Path) -> State {
    pair(folder);
    let open = |name: &str| open(&folder.join(name)).unwrap();
    let (before, after) = (open("old.msi"), open("new.msi"));
    let comparison = Arc::new(bloatmark_packaging::view::compare(&before, &after));
    let mut state = State::default();
    state.show(Shown {
        before,
        after: Some((after, comparison)),
    });
    state.enter(Place::Section(SectionId::Registry));
    state
}

fn ui() -> Ui {
    Ui::new(1440., 900., Lang::En, true)
}

#[test]
fn search_and_the_filter_work_together_and_keep_a_valid_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = opened(dir.path());
    assert_eq!(state.list.passed.len(), 2);
    let _ = state.update(Message::Query("equal".into()), ui());
    assert!(state.list.passed.is_empty() && state.selected.is_none());
    let _ = state.update(Message::OnlyDifferences(false), ui());
    assert_eq!(state.list.passed.len(), 1);
    assert_eq!(state.selected, state.list.passed.first().copied());
    let _ = state.update(Message::Query("81".into()), ui());
    assert_eq!(
        state.list.passed.len(),
        1,
        "the newer value is searched too"
    );
}

#[test]
fn keys_move_the_selection_and_stop_at_the_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = opened(dir.path());
    let mut press = |name| {
        let message = state.key(&Key::Named(name), Modifiers::empty()).unwrap();
        let _ = state.update(message, ui());
        state.position(state.selected.unwrap()).unwrap()
    };
    assert_eq!(press(Named::ArrowUp), 0);
    assert_eq!(press(Named::ArrowDown), 1);
    assert_eq!(press(Named::ArrowDown), 1);
    assert_eq!(press(Named::Home), 0);
    assert_eq!(press(Named::PageDown), 1);
}

/// Two files dropped at once arrive while the first one is still being read.
#[test]
fn a_second_drop_joins_the_file_that_is_still_being_read() {
    let dir = tempfile::tempdir().unwrap();
    pair(dir.path());
    let mut state = State::default();
    let _ = state.dropped(dir.path().join("new.msi"));
    let _ = state.dropped(dir.path().join("old.msi"));
    assert_eq!(state.running, Some(Running::Both));
    assert_eq!(state.job, 2, "the first answer is ignored");
}

#[test]
fn a_drop_joins_the_file_that_was_just_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = opened(dir.path());
    let _ = state.read(dir.path().join("new.msi"));
    let _ = state.dropped(dir.path().join("old.msi"));
    assert_eq!(state.running, Some(Running::Both));
}

#[test]
fn the_fourth_number_orders_two_builds() {
    let dir = tempfile::tempdir().unwrap();
    let build = |name: &str, number| open(&version(dir.path(), name, number, &[])).unwrap();
    let [a, b] = [build("a.msi", "1.0.0.12"), build("b.msi", "1.0.0.9")];
    let name = |shown: &Shown| shown.before.package.name.clone();
    assert_eq!(name(&ordered(a.clone(), b.clone())), "b.msi");
    assert_eq!(name(&ordered(b, a)), "b.msi");
}

#[test]
fn a_page_of_a_short_list_reaches_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<_> = (0..12).map(|i| format!("V{i:02}")).collect();
    let values: Vec<_> = names.iter().map(|name| (name.as_str(), "1")).collect();
    let path = version(dir.path(), "short.msi", "1.0.0", &values);
    let mut state = State::default();
    state.show(Shown {
        before: open(&path).unwrap(),
        after: None,
    });
    state.enter(Place::Section(SectionId::Registry));
    let _ = state.update(Message::Move(Move::Page(1)), ui());
    assert_eq!(state.selected, Some(11));
    assert_eq!(state.window.y, 0., "the whole list is on the screen");
}

#[test]
fn a_size_is_found_as_it_is_typed_and_as_it_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = opened(dir.path());
    let mut item = state
        .pair(0)
        .and_then(|(_, item, _)| item.cloned())
        .unwrap();
    item.facts = vec![Fact {
        label: Label::Code("size"),
        value: Kept::Bytes(1_234_567),
    }];
    state.list.rows = Some((vec![item], vec![]));
    state.list.pairs = vec![Pair {
        state: Found::Removed,
        before: Some(0),
        after: None,
    }];
    for query in ["1234567", "1 234 567", "1\u{a0}234"] {
        let _ = state.update(Message::Query(query.into()), ui());
        assert_eq!(state.list.passed.len(), 1, "{query}");
    }
}

/// The page already shows one package, but both dropped files belong together.
#[test]
fn two_dropped_files_replace_the_open_package_and_a_third_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    pair(dir.path());
    let mut state = State::default();
    state.show(Shown {
        before: open(&dir.path().join("old.msi")).unwrap(),
        after: None,
    });
    let _ = state.dropped(dir.path().join("new.msi"));
    let _ = state.dropped(dir.path().join("old.msi"));
    assert_eq!(state.running, Some(Running::Both));
    let job = state.job;
    let _ = state.dropped(dir.path().join("third.msi"));
    assert_eq!(state.job, job, "the comparison goes on");
    assert!(matches!(state.notice, Some(Notice::TwoFiles)));
}

#[test]
fn a_file_dropped_during_a_comparison_does_not_replace_the_chosen_one() {
    let dir = tempfile::tempdir().unwrap();
    pair(dir.path());
    let before = open(&dir.path().join("old.msi")).unwrap();
    let mut state = State::default();
    let _ = state.read_newer(before, dir.path().join("new.msi"));
    let job = state.job;
    let _ = state.dropped(dir.path().join("third.msi"));
    assert_eq!((state.job, &state.running), (job, &Some(Running::Compare)));
    assert!(matches!(state.notice, Some(Notice::TwoFiles)));
}

#[test]
fn the_selected_row_is_shown_when_a_short_list_grows() {
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<_> = (0..200).map(|i| format!("V{i:03}")).collect();
    let mut values: Vec<_> = names.iter().map(|name| (name.as_str(), "1")).collect();
    version(dir.path(), "old.msi", "1.0.0", &values);
    values[199].1 = "2";
    version(dir.path(), "new.msi", "2.0.0", &values);
    let mut app = session(dir.path(), Route::Msi);
    let steps = [
        Step::Drop("old.msi".into()),
        Step::Drop("new.msi".into()),
        first("Registry"),
        click("Only differences"),
        shows("HKLM\\Software\\Tool → V199"),
        shows("HKLM\\Software\\Tool → V190"),
    ];
    play(&mut app, &steps);
}

#[test]
fn swapping_keeps_the_open_table_and_the_filter() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = opened(dir.path());
    state.enter(Place::Table("Registry".into()));
    let _ = state.update(Message::OnlyDifferences(false), ui());
    state.show(state.shown.clone().unwrap());
    assert_eq!(state.place, Place::Table("Registry".into()));
    assert!(!state.only_differences);
}

#[test]
fn a_found_text_of_the_program_follows_the_language() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = opened(dir.path());
    let text = Lang::En.t("msi_value_reg_sz");
    let _ = state.update(Message::Query(text.into()), ui());
    assert!(!state.list.passed.is_empty());
    let _ = state.translate(Ui::new(1440., 900., Lang::Ru, true));
    assert!(state.list.passed.is_empty());
}

/// A message at the bottom and a banner at the top must not reset the list.
#[test]
fn messages_do_not_scroll_the_list_back() {
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<_> = (0..200).map(|i| format!("V{i:03}")).collect();
    let values: Vec<_> = names.iter().map(|name| (name.as_str(), "1")).collect();
    version(dir.path(), "long.msi", "1.0.0", &values);
    fs::write(dir.path().join("broken.msi"), b"not a package").unwrap();
    let mut app = session(dir.path(), Route::Msi);
    let steps = [
        file("long.msi"),
        click("Open MSI…"),
        first("Registry"),
        Step::Key("end".into()),
        Step::Scroll {
            over: Target::Nth {
                text: "HKLM\\Software\\Tool → V199".into(),
                nth: 1,
            },
            lines: -5.,
        },
        shows("HKLM\\Software\\Tool → V185"),
        click("Copy"),
        shows("HKLM\\Software\\Tool → V185"),
        file("broken.msi"),
        click("Compare with a newer one…"),
        shows("broken.msi did not open"),
        shows("HKLM\\Software\\Tool → V185"),
        Step::Key("escape".into()),
        shows("HKLM\\Software\\Tool → V185"),
    ];
    play(&mut app, &steps);
}

#[test]
fn the_list_is_where_it_was_after_visiting_another_page() {
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<_> = (0..200).map(|i| format!("V{i:03}")).collect();
    let values: Vec<_> = names.iter().map(|name| (name.as_str(), "1")).collect();
    version(dir.path(), "long.msi", "1.0.0", &values);
    let mut app = session(dir.path(), Route::Msi);
    let steps = [
        file("long.msi"),
        click("Open MSI…"),
        first("Registry"),
        Step::Key("end".into()),
        Step::Key("alt+4".into()),
        Step::Key("alt+5".into()),
        shows("HKLM\\Software\\Tool → V190"),
    ];
    play(&mut app, &steps);
}

#[test]
fn an_answer_of_an_earlier_job_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = opened(dir.path());
    let _ = state.read(dir.path().join("old.msi"));
    let _ = state.read(dir.path().join("new.msi"));
    let late = jobs::Delivery::failed("late");
    let _ = state.update(Message::Finished(state.job - 1, late.clone()), ui());
    assert!(state.running.is_some() && state.notice.is_none());
    let _ = state.update(Message::Finished(state.job, late), ui());
    assert!(state.running.is_none() && state.notice.is_some());
}

#[test]
fn a_long_path_keeps_the_name_of_the_file() {
    let path = r"[ProgramFiles64Folder]\Tool\Справка.txt";
    assert_eq!(view::ending(path, 12), "…Справка.txt");
    assert_eq!(view::ending(path, 80), path);
}

fn fill(field: &str, text: &str) -> Step {
    Step::Fill {
        field: Target::Text(field.into()),
        text: text.into(),
    }
}

#[test]
fn a_check_of_two_versions_is_prepared_and_its_result_is_read() {
    let dir = tempfile::tempdir().unwrap();
    pair(dir.path());
    fs::create_dir(dir.path().join("checks")).unwrap();
    let mut app = session(dir.path(), Route::Msi);
    play(
        &mut app,
        &[
            file("old.msi"),
            click("Open MSI…"),
            file("new.msi"),
            click("Compare with a newer one…"),
            click("Check in VMs…"),
            shows(Lang::En.t("exam_about_upgrade")),
            fill("INSTALLLEVEL=100", "REBOOT=Force"),
            shows("the check sets this property itself"),
        ],
    );
    let refused = app.step(&click("Prepare the check…")).unwrap_err();
    assert!(refused.contains("disabled"), "{refused}");
    play(
        &mut app,
        &[
            fill("REBOOT=Force", "INSTALLLEVEL=3"),
            file("checks"),
            click("Prepare the check…"),
            shows("The check is prepared, but not started"),
            shows("exam-plan tool-2-0-0"),
        ],
    );
    let folder = dir.path().join("checks/tool-2-0-0");
    let job = bloatmark_packaging::exam::load(&folder).unwrap();
    assert_eq!(job.current.version, "2.0.0");
    assert_eq!(job.previous.as_ref().unwrap().version, "1.0.0");
    assert_eq!(job.parameters, ["INSTALLLEVEL=3"]);

    let guest = |scenario: &str| {
        serde_json::json!({
            "scenario":scenario,"report":null,"disk":null,"problem":"stopped by the operator"
        })
    };
    let result = serde_json::json!({
        "schema_version":1,"run_id":"11111111-2222-4333-8444-555555555555",
        "job":job,"guests":[guest("clean"),guest("upgrade")]
    });
    fs::write(dir.path().join("result.json"), result.to_string()).unwrap();
    play(
        &mut app,
        &[
            file("result.json"),
            click("Open check result…"),
            shows("Not done"),
            shows("stopped by the operator"),
            file("check.html"),
            click("Save report…"),
            shows("Report saved"),
            Step::Key("escape".into()),
            click("Back"),
            shows("Overview"),
        ],
    );
    let page = fs::read_to_string(dir.path().join("check.html")).unwrap();
    assert!(page.contains("stopped by the operator"));
}

#[test]
fn a_result_opens_without_a_package_and_a_wrong_file_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("other.json"), "{}").unwrap();
    let mut app = session(dir.path(), Route::Msi);
    play(
        &mut app,
        &[
            file("other.json"),
            click("Open check result…"),
            shows("The result cannot be opened"),
            shows("Open MSI…"),
        ],
    );
}

#[test]
fn a_suggested_name_is_always_allowed() {
    use bloatmark_packaging::exam::valid_name;
    for (product, version, name) in [
        ("My Tool (x64)", "1.2.3", "my-tool-x64-1-2-3"),
        ("Моя программа", "1.0", "1-0"),
        ("Программа", "", "check"),
    ] {
        assert_eq!(exam::suggested(product, version), name);
    }
    for length in 30..50 {
        let name = exam::suggested(&"a".repeat(length), "1.0");
        assert!(valid_name(&name), "{name}");
    }
}
