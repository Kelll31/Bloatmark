use super::*;
use bloatmark_packaging::view;
use msi::{Column, Insert, PackageType, Value};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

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

const PROPERTIES: [(&str, &str); 5] = [
    ("ProductName", "<script>alert(1)</script>"),
    ("ProductVersion", "1.0.0"),
    ("MsiHiddenProperties", "TOKEN"),
    ("TOKEN", "open sesame"),
    ("NOTE", "a\u{202e}b"),
];

#[test]
fn text_of_a_package_never_becomes_markup() {
    let dir = tempfile::tempdir().unwrap();
    let values = [("\"><img src=x onerror=1>", "<b>&")];
    let path = package(dir.path(), "a.msi", &PROPERTIES, &values);
    let contents = view::open(&path).unwrap();
    for lang in [Lang::En, Lang::Ru, Lang::Es] {
        let page = show(&contents, lang);
        assert!(!page.contains("<script") && !page.contains("<img"));
        assert!(page.contains("&lt;script&gt;alert(1)") && page.contains("&lt;b&gt;&amp;"));
        assert!(!page.contains('\u{202e}'));
        assert!(!page.contains("msi_"), "a text without a translation");
        assert!(page.contains("default-src 'none'"));
    }
}

#[test]
fn hidden_values_are_absent_and_their_change_is_not_denied() {
    let dir = tempfile::tempdir().unwrap();
    let mut newer = PROPERTIES;
    newer[3].1 = "other secret";
    let before = package(dir.path(), "a.msi", &PROPERTIES, &[]);
    let after = package(dir.path(), "b.msi", &newer, &[]);
    let (before, after) = (view::open(&before).unwrap(), view::open(&after).unwrap());
    let page = compare(&before, &after, &view::compare(&before, &after), Lang::En);
    assert!(!page.contains("open sesame") && !page.contains("other secret"));
    assert!(!show(&before, Lang::En).contains("open sesame"));
    assert!(page.contains("TOKEN"));
}

#[test]
fn a_comparison_lists_every_difference_and_no_equal_item() {
    let dir = tempfile::tempdir().unwrap();
    let old = [("Port", "80"), ("Gone", "1"), ("Equal", "same value")];
    let new = [("Port", "81"), ("Fresh", "2"), ("Equal", "same value")];
    let before = package(dir.path(), "a.msi", &PROPERTIES, &old);
    let after = package(dir.path(), "b.msi", &PROPERTIES, &new);
    let (before, after) = (view::open(&before).unwrap(), view::open(&after).unwrap());
    let page = compare(&before, &after, &view::compare(&before, &after), Lang::En);
    for name in ["Port", "Gone", "Fresh"] {
        assert!(page.contains(&format!("Tool → {name}")), "{name}");
    }
    assert!(page.contains("<td>80</td><td>81</td>"));
    assert!(!page.contains("same value"));
}

#[test]
fn a_shortened_list_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<_> = (0..=MAX_ROWS).map(|n| format!("Value{n:04}")).collect();
    let values: Vec<_> = names.iter().map(|name| (name.as_str(), "1")).collect();
    let path = package(dir.path(), "a.msi", &PROPERTIES, &values);
    let page = show(&view::open(&path).unwrap(), Lang::En);
    let shown = [("shown", "300"), ("total", "301")];
    assert!(page.contains(&Lang::En.render("msi_shown_first", &shown)));
}
