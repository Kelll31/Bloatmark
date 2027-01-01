//! The path from an ordinary folder to a finished MSI through the editor.
use super::*;
use bloatmark_i18n::Lang;
use bloatmark_packaging::Reason;
use iced::futures::{StreamExt, executor::block_on};
use iced_runtime::Action;
use std::fs;
use std::path::Path;

const PROGRAM: &str = "Мой редактор (x64)+.exe";

fn desktop() -> Ui {
    Ui::new(1440., 900., Lang::Ru, true)
}

/// Run a message and every background job it starts.
fn send(app: &mut State, message: Message) {
    let (task, _) = app.update(message, desktop());
    run(app, task);
}

fn run(app: &mut State, task: Task<Message>) {
    let Some(mut actions) = iced_runtime::task::into_stream(task) else {
        return;
    };
    block_on(async {
        while let Some(action) = actions.next().await {
            if let Action::Output(message) = action {
                let _ = app.update(message, desktop());
            }
        }
    });
}

fn folder(root: &Path, files: &[&str]) -> PathBuf {
    let input = root.join("Мой редактор");
    for name in files {
        let path = input.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name.as_bytes()).unwrap();
    }
    input
}

fn import(root: &Path, files: &[&str]) -> State {
    let mut app = State::new(Stores::chosen(root.join("store")));
    send(&mut app, Message::Portable);
    app.choose_folder(folder(root, files));
    send(&mut app, Message::Import(Field::AppId, "my-editor".into()));
    send(&mut app, Message::Authorized);
    send(&mut app, Message::Confirm);
    app
}

fn include_all(app: &mut State) {
    send(app, Message::MarkAll);
    send(app, Message::DecideMarked(Decision::Include));
    send(app, Message::Confirm);
}

#[test]
fn folder_with_cyrillic_names_becomes_an_msi_and_can_be_built_again() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = import(
        tmp.path(),
        &[
            PROGRAM,
            "Данные/Справка по работе.txt",
            "app.log",
            "key.pem",
        ],
    );
    let Some(Dialog::Skipped(rows)) = &app.dialog else {
        panic!("files left out by rule must be shown");
    };
    assert_eq!(rows.len(), 2);
    send(&mut app, Message::Dismiss);
    include_all(&mut app);
    assert_eq!(app.project.index.review, 0);
    assert_eq!(app.project.index.include, 3);

    // The publisher is the only thing nobody can guess.
    assert!(!app.project.build_allowed());
    send(&mut app, Message::Page(Page::Product));
    send(
        &mut app,
        Message::Edit(Field::Publisher, "ООО «Пример»".into()),
    );
    assert!(app.project.build_allowed(), "{:?}", app.project.lint);

    let out = tmp.path().join("out");
    fs::create_dir(&out).unwrap();
    for name in ["my-editor-1.0.0-msi", "my-editor-1.0.0-msi-2"] {
        let task = app.generate(out.clone(), Pick::Msi);
        run(&mut app, task);
        assert!(out.join(name).join("package.msi").is_file(), "{name}");
        assert!(!app.notice.as_ref().unwrap().1);
    }
}

#[test]
fn chosen_folder_fills_the_form() {
    let mut app = State::new(Stores::chosen("unused".into()));
    app.choose_folder(PathBuf::from("C:/Apps/My Editor 2"));
    assert_eq!(app.portable.name, "My Editor 2");
    assert_eq!(app.portable.app_id, "my-editor-2");
    assert_eq!(app.portable.version, "1.0.0");
    app.choose_folder(PathBuf::from("C:/Apps/Мой редактор"));
    assert_eq!(app.portable.name, "Мой редактор");
    assert_eq!(app.portable.app_id, "");
    app.choose_folder(PathBuf::from("C:/Apps/7-Zip"));
    assert_eq!(app.portable.app_id, "zip");
}

#[cfg(windows)]
#[test]
fn every_file_that_stops_the_import_is_listed() {
    let tmp = tempfile::tempdir().unwrap();
    let app = import(
        tmp.path(),
        &[PROGRAM, "bad\u{202e}name.txt", "sub/also\u{2066}bad.txt"],
    );
    let Some(Dialog::Rejected(files)) = &app.dialog else {
        panic!("rejected files must be listed");
    };
    assert_eq!(files.len(), 2);
    assert!(files.iter().all(|f| f.reason == Reason::Name));
    assert!(app.is_demo());
    let _ = app.view(desktop(), Route::Studio);

    let mut app = app;
    send(&mut app, Message::Confirm);
    assert!(matches!(app.dialog, Some(Dialog::Portable)));
    assert_eq!(app.portable.app_id, "my-editor");
}

#[test]
fn protected_files_are_counted_and_never_join_an_approval() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = import(tmp.path(), &[PROGRAM, "app.log"]);
    send(&mut app, Message::Dismiss);
    send(&mut app, Message::MarkAll);
    send(&mut app, Message::DecideMarked(Decision::Include));
    let Some(Dialog::Batch(rows, Decision::Include, skipped)) = &app.dialog else {
        panic!("the approval must be confirmed");
    };
    assert_eq!((rows.len(), *skipped), (2, 1));
    send(&mut app, Message::Confirm);
    let log = app
        .project
        .plan
        .entries
        .iter()
        .find(|e| e.target == "app/app.log")
        .unwrap();
    assert_eq!(log.decision, Decision::Exclude);
}

#[test]
fn shortcuts_are_added_edited_and_removed_with_live_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = import(tmp.path(), &["One.exe", "Two.exe"]);
    include_all(&mut app);
    send(&mut app, Message::Edit(Field::Publisher, "Test".into()));
    assert!(app.project.plan.shortcuts.is_empty());
    send(&mut app, Message::AddShortcut);
    send(&mut app, Message::AddShortcut);
    let targets: Vec<_> = app
        .project
        .plan
        .shortcuts
        .iter()
        .map(|s| (s.name.as_str(), s.target.as_str()))
        .collect();
    assert_eq!(targets, [("One", "app/One.exe"), ("Two", "app/Two.exe")]);
    assert!(app.project.build_allowed());

    send(&mut app, Message::Shortcut(1, Part::Name, "one".into()));
    assert!(!app.project.build_allowed());
    send(&mut app, Message::Shortcut(1, Part::Name, "Два".into()));
    send(
        &mut app,
        Message::Shortcut(1, Part::Arguments, "--safe".into()),
    );
    assert!(app.project.build_allowed());
    send(&mut app, Message::RemoveShortcut(0));
    assert_eq!(app.project.plan.shortcuts.len(), 1);
    assert_eq!(app.project.plan.shortcuts[0].arguments, "--safe");
    send(&mut app, Message::RemoveShortcut(9));
    assert_eq!(app.project.plan.shortcuts.len(), 1);
}

#[test]
fn reuse_brings_product_data_and_one_undo_takes_it_back() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = import(tmp.path(), &[PROGRAM]);
    include_all(&mut app);
    let mut previous = app.project.plan.clone();
    previous.product.as_mut().unwrap().publisher = "Прежний издатель".into();

    let mut app = import(tmp.path(), &[PROGRAM]);
    let before = app.project.plan.clone();
    let preview = app.project.preview(previous, "operator").unwrap();
    assert!(preview.product);
    app.dialog = Some(Dialog::Reuse(Box::new(preview)));
    send(&mut app, Message::Confirm);
    assert!(app.project.build_allowed());
    send(&mut app, Message::Undo);
    assert_eq!(app.project.plan.product, before.product);
    assert_eq!(app.project.index.review, 1);
    assert!(!app.project.build_allowed());
}

#[test]
fn undo_after_reuse_keeps_later_product_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = import(tmp.path(), &[PROGRAM]);
    include_all(&mut app);
    let mut previous = app.project.plan.clone();
    let product = previous.product.as_mut().unwrap();
    product.publisher = "Прежний издатель".into();
    product.website = "https://example.org/old".into();
    previous.shortcuts.clear();

    let mut app = import(tmp.path(), &[PROGRAM]);
    let before = app.project.plan.clone();
    let preview = app.project.preview(previous, "operator").unwrap();
    app.dialog = Some(Dialog::Reuse(Box::new(preview)));
    send(&mut app, Message::Confirm);
    send(
        &mut app,
        Message::Edit(Field::Publisher, "Новый издатель".into()),
    );
    send(&mut app, Message::Undo);
    assert_eq!(app.project.index.review, 1);
    let product = app.project.plan.product.as_ref().unwrap();
    assert_eq!(product.publisher, "Новый издатель");
    assert_eq!(product.website, before.product.unwrap().website);
    assert_eq!(app.project.plan.shortcuts, before.shortcuts);
}

#[test]
fn undoing_reused_product_data_marks_the_project_unsaved() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = import(tmp.path(), &[PROGRAM]);
    let mut previous = app.project.plan.clone();
    previous.product.as_mut().unwrap().publisher = "Прежний издатель".into();
    let preview = app.project.preview(previous, "operator").unwrap();
    app.dialog = Some(Dialog::Reuse(Box::new(preview)));
    send(&mut app, Message::Confirm);
    app.project.dirty = false;
    send(&mut app, Message::Undo);
    assert!(app.project.dirty);
}

#[test]
fn another_folder_keeps_the_product_fields_typed_by_hand() {
    let mut app = State::new(Stores::chosen("unused".into()));
    app.choose_folder(PathBuf::from("C:/Apps/My Editor"));
    send(
        &mut app,
        Message::Import(Field::AppId, "acme-editor".into()),
    );
    app.choose_folder(PathBuf::from("C:/Apps/Cleaned copy"));
    assert_eq!(app.portable.app_id, "acme-editor");
    assert_eq!(app.portable.name, "Cleaned copy");
}

#[test]
fn undo_key_does_not_change_hidden_decisions_from_the_product_page() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = import(tmp.path(), &[PROGRAM]);
    include_all(&mut app);
    let key = iced::keyboard::Key::Character("z".into());
    let undo = |app: &State| {
        let action = app.key(&key, iced::keyboard::Modifiers::COMMAND, desktop());
        matches!(action, Some(Message::Undo))
    };
    send(&mut app, Message::Page(Page::Changes));
    assert!(undo(&app));
    send(&mut app, Message::Page(Page::Product));
    assert!(!undo(&app));
}

#[test]
fn long_texts_and_many_shortcuts_never_make_the_plan_invalid() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = import(tmp.path(), &[PROGRAM]);
    include_all(&mut app);
    send(&mut app, Message::Edit(Field::Name, "Ж".repeat(5000)));
    send(
        &mut app,
        Message::Shortcut(0, Part::Arguments, "ж".repeat(5000)),
    );
    for _ in 0..40 {
        send(&mut app, Message::AddShortcut);
    }
    let plan = &app.project.plan;
    assert_eq!(plan.shortcuts.len(), bloatmark_packaging::MAX_SHORTCUTS);
    let codes: Vec<_> = plan.lint().blockers.into_iter().map(|b| b.code).collect();
    assert!(codes.contains(&"product_name".to_owned()));
    assert!(!codes.contains(&"invalid_plan".to_owned()), "{codes:?}");
}

#[test]
fn an_older_plan_opens_without_product_data() {
    let mut app = State::new(Stores::chosen("unused".into()));
    send(&mut app, Message::Page(Page::Product));
    send(&mut app, Message::Edit(Field::Name, "ignored".into()));
    send(&mut app, Message::AddShortcut);
    assert!(app.project.plan.product.is_none() && !app.dirty());
    let _ = app.view(desktop(), Route::Studio);
}
