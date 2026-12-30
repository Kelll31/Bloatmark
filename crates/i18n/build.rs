//! Compile data-only locale files. No runtime registry and no network fallback.
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

fn read(path: &Path) -> BTreeMap<String, String> {
    let source = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    toml::from_str(&source).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}
fn variant(code: &str) -> String {
    code.split('-')
        .map(|s| {
            assert!(
                (2..=8).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphabetic()),
                "invalid locale {code}"
            );
            s[..1].to_uppercase() + &s[1..].to_lowercase()
        })
        .collect()
}
fn fields(s: &str) -> BTreeSet<&str> {
    let mut keys = BTreeSet::new();
    let mut part = s;
    while let Some((head, rest)) = part.split_once('{') {
        assert!(!head.contains('}'), "extra closing brace in {s:?}");
        let (key, tail) = rest
            .split_once('}')
            .unwrap_or_else(|| panic!("missing closing brace in {s:?}"));
        assert!(
            !key.is_empty() && key.bytes().all(|x| x.is_ascii_alphanumeric() || x == b'_'),
            "invalid placeholder in {s:?}"
        );
        keys.insert(key);
        part = tail;
    }
    assert!(!part.contains('}'), "extra closing brace in {s:?}");
    keys
}
fn main() {
    let root = Path::new("../../locales");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut locales = BTreeMap::new();
    let mut domains = BTreeMap::new();
    let mut variants = BTreeSet::new();
    for dir in fs::read_dir(root).unwrap() {
        let path = dir.unwrap().path();
        if !path.is_dir() || !path.join("language.toml").is_file() {
            continue;
        }
        let code = path.file_name().unwrap().to_str().unwrap().to_owned();
        let name = variant(&code);
        assert!(variants.insert(name.clone()), "duplicate locale {code}");
        let meta = read(&path.join("language.toml"));
        assert_eq!(meta.len(), 1, "{code}: language.toml takes only name");
        let native = &meta["name"];
        assert!(
            !native.trim().is_empty() && !native.contains(['<', '>', '&', '"', '\n', '\r']),
            "{code}: invalid name"
        );
        let mut rows = BTreeMap::new();
        for entry in fs::read_dir(&path).unwrap() {
            let file = entry.unwrap().path();
            if file.extension().is_none_or(|e| e != "toml") || file.ends_with("language.toml") {
                continue;
            }
            for (key, value) in read(&file) {
                assert!(
                    !key.is_empty()
                        && key
                            .bytes()
                            .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == b'_'),
                    "invalid key {key}"
                );
                assert!(
                    !value.trim().is_empty() && !value.contains(['\0', '\r']),
                    "{code}: empty or invalid {key}"
                );
                if code == "en" {
                    let domain = file.file_stem().unwrap().to_str().unwrap();
                    assert!(
                        domain.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'),
                        "invalid translation file name"
                    );
                    domains.insert(key.clone(), domain.to_string());
                }
                if key.starts_with("crew_")
                    || key.starts_with("report_")
                    || key.starts_with("metric_")
                    || key.starts_with("status_")
                    || key.starts_with("check_")
                {
                    assert!(!value.contains('<'), "{code}: no HTML markup for {key}");
                    assert!(
                        !value.contains('"')
                            || !matches!(key.as_str(), "crew_proof" | "report_language"),
                        "{code}: quote in attribute for {key}"
                    );
                }
                fields(&value);
                assert!(
                    rows.insert(key.clone(), value).is_none(),
                    "{code}: duplicate key {key}"
                );
            }
        }
        locales.insert(code, (name, native.clone(), rows));
    }
    let base = &locales["en"].2;
    let mut rust = String::from(
        "#[derive(Clone,Copy,Debug,Eq,PartialEq,Ord,PartialOrd,Hash,Default)] pub enum Lang {#[default] En,",
    );
    for (code, (name, _, _)) in &locales {
        if code != "en" {
            write!(rust, "{name},").unwrap();
        }
    }
    rust.push_str("}\nimpl Lang { pub const fn all()-> &'static [Self] { &[Self::En,");
    for (code, (name, _, _)) in &locales {
        if code != "en" {
            write!(rust, "Self::{name},").unwrap();
        }
    }
    rust.push_str("] }\n");
    for method in ["native", "code"] {
        write!(
            rust,
            "pub const fn {method}(self)->&'static str {{ match self {{"
        )
        .unwrap();
        for (code, (name, native, _)) in &locales {
            write!(
                rust,
                "Self::{name}=>{:?},",
                if method == "native" { native } else { code }
            )
            .unwrap();
        }
        rust.push_str("} }\n");
    }
    rust.push_str("pub fn lookup(self, key: &str)->Option<&'static str> { match self {");
    for (code, (name, _, rows)) in &locales {
        write!(rust, "Self::{name} => match key {{").unwrap();
        for (k, v) in rows {
            let Some(en) = base.get(k) else {
                panic!("{code}: no English source for {k}")
            };
            assert_eq!(fields(en), fields(v), "{code}: placeholders differ for {k}");
            write!(rust, "{k:?}=>Some({v:?}),").unwrap();
        }
        rust.push_str("_=>None},");
    }
    rust.push_str("} } }\n");
    writeln!(
        rust,
        "pub const KEYS:&[&str]=&{:?};",
        base.keys().collect::<Vec<_>>()
    )
    .unwrap();
    writeln!(
        rust,
        "pub const SOURCES:&[(&str,&str)]=&{:?};",
        domains.iter().collect::<Vec<_>>()
    )
    .unwrap();
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("catalog.rs");
    fs::write(path, rust).unwrap();
}
