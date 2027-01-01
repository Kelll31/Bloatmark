use super::*;
use bloatmark_i18n::Lang;
use std::fs;

fn session(store: &Path, base: &Path) -> Session {
    let frame = Frame {
        route: Route::Studio,
        lang: Lang::Ru,
        dark: true,
        width: 1440,
        height: 900,
        scale: 1.,
        variant: "",
    };
    Session::new(&frame, store.to_owned(), base).unwrap()
}

fn text(value: &str) -> Target {
    Target::Text(value.into())
}

fn click(value: &str) -> Step {
    Step::Click(text(value))
}

fn fill(field: &str, value: &str) -> Step {
    Step::Fill {
        field: text(field),
        text: value.into(),
    }
}

fn play(session: &mut Session, steps: &[Step]) {
    for step in steps {
        if let Err(e) = session.step(step) {
            panic!("{step:?}: {e}\n{:?}", session.visible());
        }
    }
}

#[test]
fn a_folder_becomes_an_msi_by_visible_controls_only() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("Мой редактор");
    fs::create_dir_all(input.join("Данные")).unwrap();
    fs::create_dir(tmp.path().join("out")).unwrap();
    fs::write(input.join("Мой редактор (x64)+.exe"), b"program").unwrap();
    fs::write(input.join("Данные/Справка по работе.txt"), b"help").unwrap();
    let mut app = session(&tmp.path().join("store"), tmp.path());
    play(
        &mut app,
        &[
            click("Из папки"),
            Step::Choose(Some("Мой редактор".into())),
            click("Выбрать папку приложения…"),
            fill("Издатель", "ООО «Пример»"),
            fill("ID продукта", "my-editor"),
            click("У меня есть разрешение на упаковку этих файлов."),
            click("Создать план"),
            Step::Absent("Новый проект из папки".into()),
            click("На проверку"),
            Step::Key("ctrl+a".into()),
            Step::Click(Target::Nth {
                text: "Включить".into(),
                nth: 1,
            }),
            click("Включить"),
            click("Собрать MSI"),
            Step::Choose(Some("out".into())),
            click("Собрать MSI…"),
            Step::Expect("MSI собран.".into()),
        ],
    );
    app.finish().unwrap();
    let package = tmp.path().join("out/my-editor-1.0.0-msi/package.msi");
    let info = bloatmark_packaging::inspect(&package).unwrap();
    assert_eq!(info.manufacturer, "ООО «Пример»");
}

#[test]
fn a_dialog_hides_the_page_beneath_it() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = session(tmp.path(), tmp.path());
    play(&mut app, &[Step::Expect("Инспектор".into())]);
    play(
        &mut app,
        &[
            click("Из папки"),
            Step::Absent("Инспектор".into()),
            Step::Key("escape".into()),
            Step::Expect("Инспектор".into()),
        ],
    );
}

#[test]
fn a_disabled_or_missing_control_stops_the_script() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = session(tmp.path(), tmp.path());
    play(&mut app, &[click("Из папки")]);
    let disabled = app.step(&click("Создать план")).unwrap_err();
    assert!(disabled.contains("disabled"), "{disabled}");
    let missing = app.step(&click("Нет такой кнопки")).unwrap_err();
    assert!(missing.contains("not on the page"), "{missing}");
}

#[test]
fn every_system_dialog_needs_an_answer_and_every_answer_a_dialog() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = session(tmp.path(), tmp.path());
    play(&mut app, &[click("Из папки")]);
    let choose = click("Выбрать папку приложения…");
    let error = app.step(&choose).unwrap_err();
    assert!(error.contains("choose"), "{error}");
    play(&mut app, &[Step::Choose(None), choose]);
    app.finish().unwrap();
    play(&mut app, &[Step::Choose(None)]);
    assert!(app.finish().is_err());
}

#[test]
fn a_plan_never_replaces_a_file_and_says_so_in_the_chosen_language() {
    let tmp = tempfile::tempdir().unwrap();
    let kept = tmp.path().join("plan.json");
    fs::write(&kept, b"mine").unwrap();
    let mut app = session(&tmp.path().join("store"), tmp.path());
    play(
        &mut app,
        &[
            Step::Choose(Some("plan.json".into())),
            click("Экспорт плана"),
            click("Сохранить копию…"),
            Step::Expect("Такой файл уже есть.".into()),
        ],
    );
    assert_eq!(fs::read(&kept).unwrap(), b"mine");
}

#[test]
fn a_picture_shows_what_was_typed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = session(tmp.path(), tmp.path());
    play(&mut app, &[click("Из папки")]);
    let before = app.shot().unwrap();
    play(&mut app, &[fill("Издатель", "Учёт")]);
    assert_ne!(before, app.shot().unwrap());
    play(&mut app, &[fill("Издатель", "")]);
    assert!(app.visible().iter().all(|i| i.text != "Учёт"));
}

#[test]
fn steps_read_from_json_and_refuse_unknown_words() {
    let steps: Vec<Step> = serde_json::from_str(
        r#"[{"open":"studio"},{"click":"A"},{"click":{"text":"A","nth":2}},{"click":{"at":[1,2]}},
        {"fill":{"field":"B","text":"c"}},{"key":"ctrl+a"},{"scroll":{"over":"A","lines":3}},
        {"choose":null},{"choose":"x"},{"expect":"A"},{"absent":"A"},{"shot":"one"}]"#,
    )
    .unwrap();
    assert_eq!(steps.len(), 12);
    assert!(serde_json::from_str::<Step>(r#"{"click":{"text":"A","nht":2}}"#).is_err());
    assert!(serde_json::from_str::<Step>(r#"{"press":"A"}"#).is_err());
}

#[test]
fn chords_name_real_keys() {
    let (key, modifiers) = chord_of("ctrl+shift+z").unwrap();
    assert_eq!(key, Key::Character("z".into()));
    assert!(modifiers.command() && modifiers.shift());
    assert!(chord_of("hyper+z").is_err() && chord_of("return").is_err());
}
