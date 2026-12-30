use bloatmark_community::{
    Person,
    awards::{self, TIERS, TRACKS, roster, tier},
    site, svg,
};
use bloatmark_i18n::Lang;
use std::{collections::BTreeSet, fs, process::Command};

#[test]
fn all_levels_and_boundaries() {
    for (count, key) in [
        (0, "idea"),
        (1, "explorer"),
        (2, "explorer"),
        (3, "diver"),
        (9, "diver"),
        (10, "navigator"),
        (24, "navigator"),
        (25, "captain"),
        (49, "captain"),
        (50, "admiral"),
        (750, "admiral"),
    ] {
        assert_eq!(tier(count).key, key);
    }
    let h = awards::sample();
    let r = roster(&h, &BTreeSet::new()).unwrap();
    assert_eq!(r.profiles.len(), 6);
    assert_eq!(
        r.profiles.iter().map(|p| p.merges).sum::<usize>(),
        h.merges.len()
    );
    assert_eq!(r.profiles[0].next().unwrap().threshold, 25);
    assert!(r.profiles.last().unwrap().next().is_none());
    assert_eq!(r.profiles[0].stamps["language"], 1);
    assert_eq!(r.profiles[0].stamps["quality"], 3);
    assert_eq!(r.profiles[1].merges, 0);
    assert_eq!(r.profiles[1].stamps["idea"], 1);
}

#[test]
fn shuffled_history_is_stable_and_rename_preserves_awards() {
    let mut h = awards::sample();
    let r = roster(&h, &BTreeSet::new()).unwrap();
    h.merges.reverse();
    assert_eq!(r, roster(&h, &BTreeSet::new()).unwrap());
    h.merges
        .iter_mut()
        .find(|m| m.number == 10)
        .unwrap()
        .author
        .login = "renamed".into();
    let r = roster(&h, &BTreeSet::from([6])).unwrap();
    assert_eq!(r.profiles.len(), 5);
    assert_eq!(r.profiles[0].person.login, "renamed");
    assert_eq!(r.profiles[0].merges, 10);
    assert_eq!(r.profiles[1].number, 3);
    assert!(!serde_json::to_string(&r).unwrap().contains("wave-demo"));
}

#[test]
fn no_credit_by_text_or_self_credit_or_splitting() {
    let mut h = awards::sample();
    h.merges.truncate(2);
    h.merges[0].labels = vec!["credit-idea".into(), "idea-by-1".into()];
    h.merges[0].ideas.push(Person {
        id: 1,
        login: "reef-demo".into(),
    });
    h.merges[1].labels.push("skip-credit".into());
    let r = roster(&h, &BTreeSet::new()).unwrap();
    assert_eq!(r.profiles.len(), 1);
    assert_eq!(r.profiles[0].merges, 1);
    assert!(!r.profiles[0].stamps.contains_key("idea"));
    h.merges[0].labels.push("idea-by-6".into());
    h.merges[0].ideas.push(Person {
        id: 6,
        login: "wave-demo".into(),
    });
    let r = roster(&h, &BTreeSet::new()).unwrap();
    assert_eq!(r.profiles.len(), 2);
    assert_eq!(r.profiles[1].evidence.len(), 1);
    h.merges[0].labels.remove(0);
    assert_eq!(roster(&h, &BTreeSet::new()).unwrap().profiles.len(), 1);
}

#[test]
fn classifications_have_sources() {
    let mut h = awards::sample();
    h.merges.truncate(1);
    let pr = &mut h.merges[0];
    pr.files = [
        "crates/core/src/a.rs",
        "tests/vector.json",
        "docs/METHOD.md",
        "crates/studio/src/theme.rs",
        "crates/packaging/src/wix.rs",
        "locales/en/shared.toml",
        "recipes/cedar.toml",
        ".github/workflows/test.yml",
    ]
    .map(str::to_owned)
    .to_vec();
    pr.labels
        .extend(["credit-replication", "credit-classification", "bug"].map(str::to_owned));
    let r = roster(&h, &BTreeSet::new()).unwrap();
    for &track in &TRACKS[1..] {
        assert_eq!(r.profiles[0].stamps.get(track), Some(&1), "{track}");
    }
    for t in TIERS {
        assert!(svg::badge(t, None).contains(svg::title(t)));
    }
    for k in TRACKS {
        assert!(svg::stamp(k, false).contains(svg::track(k)));
    }
}

#[test]
fn rejects_alias_collision_or_unsafe_paths() {
    let mut h = awards::sample();
    h.merges.truncate(2);
    let check = |h: &_| assert!(roster(h, &BTreeSet::new()).is_err());
    h.merges[1].author.id = 8;
    check(&h);
    h.merges[1].author.login = "<svg/>".into();
    check(&h);
    h.merges[1].author.login = "ok-name".into();
    h.merges[1].number = 1;
    check(&h);
    h.merges[1].number = 2;
    h.repo = "a/../b".into();
    check(&h);
}

#[test]
fn permanent_markdown_uses_account_id_and_auditable_source_pr() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = awards::sample();
    h.merges.truncate(1);
    h.merges[0].labels.push("<img src=oops>".into());
    let r = roster(&h, &BTreeSet::new()).unwrap();
    site::export(tmp.path(), &r, false).unwrap();
    let md = fs::read_to_string(tmp.path().join("people/1/README.ru.md")).unwrap();
    assert!(md.contains(
        "https://raw.githubusercontent.com/example/bloatmark-preview/recognition/people/1/card.svg"
    ));
    assert!(md.contains("https://github.com/example/bloatmark-preview/pull/1"));
    assert!(md.contains("/blob/recognition/people/1/README.md"));
    assert!(md.contains("stamp-language.svg"));
    assert!(!md.contains("oops"));
    let json = fs::read_to_string(tmp.path().join("contributors.json")).unwrap();
    assert!(!json.contains("oops") && !json.contains("locales/"));
}

#[test]
fn offline_cli_builds_usable_marked_examples_without_overwriting() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("awards");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_bloatmark-community"))
            .arg("preview")
            .arg("--out")
            .arg(&out)
            .output()
            .unwrap()
    };
    let first = run();
    assert!(first.status.success(), "{:?}", first.stderr);
    let root = out.join("people/1");
    assert_eq!(run().status.code(), Some(2));
    for f in [
        "card.svg",
        "badge.svg",
        "stamp-language.svg",
        "index.ru.html",
        "README.ru.md",
    ] {
        let text = fs::read_to_string(root.join(f)).unwrap();
        assert!(
            !text.contains("https://") && !text.contains("<script") && !text.contains("[missing]"),
            "{f}"
        );
        assert!(
            text.contains("DEMO")
                || text.contains("Пример")
                || text.contains("Ejemplo")
                || text.contains("Preview"),
            "{f}"
        );
    }
    let page = fs::read_to_string(out.join("index.es.html")).unwrap();
    assert_eq!(page.matches("loading=\"lazy\"").count(), 6);
    assert!(!page.contains("[missing]"));
}
#[test]
fn public_guide_artwork_matches_the_renderer() {
    let out = tempfile::tempdir().unwrap();
    site::levels(out.path()).unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../community/levels");
    let mut count = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let src = entry.unwrap().path();
        assert_eq!(src.extension().unwrap(), "svg");
        let preview = fs::read_to_string(out.path().join(src.file_name().unwrap())).unwrap();
        let checked_in = fs::read_to_string(&src).unwrap();
        assert_eq!(
            checked_in.replace("\r\n", "\n"),
            preview.replace("\r\n", "\n"),
            "{}",
            src.display()
        );
        assert!(
            !preview.contains("https://")
                && !preview.contains("<script")
                && !preview.contains("[missing]")
        );
        count += 1;
    }
    assert_eq!(count, TIERS.len() + TRACKS.len());
}

#[test]
fn locale_kit_is_comment_only_and_preserves_every_message() {
    let root = tempfile::tempdir().unwrap();
    let kit = |code: &str| {
        Command::new(env!("CARGO_BIN_EXE_bloatmark-community"))
            .args(["kit", "--code", code, "--name", "Example", "--root"])
            .arg(root.path())
            .output()
            .unwrap()
    };
    assert!(kit("xy-ZZ").status.success());
    assert_eq!(kit("xy-ZZ").status.code(), Some(2));
    assert_eq!(kit("../private").status.code(), Some(2));
    assert_eq!(kit("en").status.code(), Some(2));
    let mut found = BTreeSet::new();
    for f in fs::read_dir(root.path().join("xy-ZZ")).unwrap() {
        let path = f.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        if path.ends_with("language.toml") {
            assert_eq!(text.trim(), r#"name = "Example""#);
            continue;
        }
        for line in text.lines() {
            let (key, english) = line.strip_prefix("# ").unwrap().split_once(" = ").unwrap();
            assert!(found.insert(key.to_string()));
            assert_eq!(
                serde_json::from_str::<String>(english).unwrap(),
                Lang::En.t(key)
            );
        }
    }
    assert_eq!(found.len(), bloatmark_i18n::KEYS.len());
}

#[test]
fn every_language_shares_one_english_award_and_english_profile_snippet() {
    fn snippets(markdown: &str) -> Vec<String> {
        markdown
            .split("```markdown\n")
            .skip(1)
            .map(|code| code.split_once("\n```").unwrap().0.to_owned())
            .collect()
    }
    let h = awards::sample();
    let r = roster(&h, &BTreeSet::new()).unwrap();
    for preview in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        site::export(tmp.path(), &r, preview).unwrap();
        for p in &r.profiles {
            let path = tmp.path().join("people").join(p.person.id.to_string());
            let mut files = BTreeSet::from(["card.svg".to_owned(), "badge.svg".to_owned()]);
            files.extend(p.stamps.keys().map(|k| format!("stamp-{k}.svg")));
            let actual: BTreeSet<_> = fs::read_dir(&path)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|f| f.ends_with(".svg"))
                .collect();
            assert_eq!(files, actual);
            let card = fs::read_to_string(path.join("card.svg")).unwrap();
            assert!(card.contains(svg::title(p.tier)));
            let base = snippets(&fs::read_to_string(path.join("README.md")).unwrap());
            assert_eq!(base.len(), files.len());
            for lang in Lang::all() {
                let suffix = if *lang == Lang::En {
                    String::new()
                } else {
                    format!(".{}", lang.code())
                };
                let readme = fs::read_to_string(path.join(format!("README{suffix}.md"))).unwrap();
                let html = fs::read_to_string(path.join(format!("index{suffix}.html"))).unwrap();
                assert_eq!(snippets(&readme), base);
                assert!(html.contains(svg::title(p.tier)));
                for file in &files {
                    assert!(html.contains(&format!("src=\"{file}\"")), "{file}");
                }
            }
        }
    }
}
