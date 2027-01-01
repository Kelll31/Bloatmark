use bloatmark_core::{DEMO_A, DEMO_B, DEMO_PLAN, compare, pilot};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;

fn run(cwd: &Path, cmd: &[&str], expected: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_bloatmark"))
        .args(cmd)
        .arg("--json")
        .current_dir(cwd)
        // The default object store lives in the profile. Tests get their own.
        .env("LOCALAPPDATA", cwd.join("profile"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{cmd:?} · {stdout} · {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("expected exactly one JSON document: {stdout}"));
    assert_eq!(value["schema_version"], 1);
    value
}

#[test]
fn from_empty_directory_to_reviewed_plan_and_db_report() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let demo = run(
        path,
        &[
            "demo",
            "--fixture",
            "cedar",
            "--out",
            "пример",
            "--lang",
            "ru",
        ],
        0,
    );
    assert_eq!(demo["kind"], "synthetic");
    assert_eq!(demo["plan"]["status"], "review_required");
    let ids = demo["series"].as_array().unwrap();
    let id = ids[1].as_str().unwrap();
    let base = ids[0].as_str().unwrap();
    let direct = run(path, &["compare", "пример/v1.json", "пример/v2.json"], 0);
    let from_db = run(
        path,
        &[
            "compare",
            base,
            id,
            "--db",
            "пример/demo.sqlite",
            "--out",
            "rebuilt",
        ],
        0,
    );
    assert_eq!(direct, from_db);
    let from_report: Value =
        serde_json::from_slice(&fs::read(path.join("пример/comparison.json")).unwrap()).unwrap();
    assert_eq!(from_db, from_report);
    assert_eq!(from_db["metrics"]["autoruns_added"]["percent"], Value::Null);
    run(
        path,
        &[
            "report",
            id,
            "--db",
            "пример/demo.sqlite",
            "--out",
            "single",
        ],
        0,
    );
    run(
        path,
        &[
            "package",
            "plan",
            "--series",
            id,
            "--db",
            "пример/demo.sqlite",
            "--out",
            "copy.json",
        ],
        0,
    );
    let lint = run(path, &["plan", "lint", "copy.json"], 6);
    assert_eq!(lint["blockers"][0]["evidence_id"], "f03");
    let reviewed = run(
        path,
        &[
            "plan",
            "decide",
            "copy.json",
            "f03",
            "exclude",
            "--out",
            "approved.json",
        ],
        0,
    );
    assert_eq!(reviewed["decisions"], 1);
    assert_eq!(reviewed["lint"]["build_allowed"], false);
    for p in [
        "пример/plan-include.json",
        "пример/plan-exclude.json",
        "approved.json",
    ] {
        assert_eq!(
            run(path, &["plan", "lint", p], 6)["status"],
            "synthetic_only"
        );
        run(path, &["package", "build", p, "--out", "forbidden"], 6);
        assert!(!path.join("forbidden").exists());
    }
    run(
        path,
        &[
            "public",
            "export",
            "--series",
            id,
            "--db",
            "пример/demo.sqlite",
            "--out",
            "public",
        ],
        4,
    );
    assert!(!path.join("public").exists());
    assert!(!path.join(".bloatmark").exists());
    run(path, &["demo", "--fixture", "cedar", "--out", "пример"], 2);
    assert_eq!(fs::read(path.join("пример/plan.json")).unwrap(), DEMO_PLAN);
}

#[test]
fn no_network_and_multilingual_static_output() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    run(p, &["index", "build", "--out", "site"], 0);
    let root = fs::read_to_string(p.join("site/index.html")).unwrap();
    assert!(root.contains("No local measurements yet") && !root.contains("125 MiB"));
    let available = pilot::seven_zip().is_some();
    assert_eq!(root.contains("href=\"demo/index.html\""), available);
    assert_eq!(p.join("site/demo").exists(), available);
    assert!(!root.contains("Cedar"));
    linked_pages(&p.join("site"));
    let products: Value =
        serde_json::from_slice(&fs::read(p.join("site/v1/products.json")).unwrap()).unwrap();
    assert_eq!(products["products"], json!([]));
    let hits = run(p, &["index", "search", "site", "cedar"], 0);
    assert_eq!(hits["results"], json!([]));
    let hits = run(p, &["index", "search", "site", "7-zip"], 0);
    assert_eq!(hits["results"], json!([]));
    for name in [
        "index.html",
        "alternate.html",
        "demo/index.html",
        "demo/alternate.html",
        "es.html",
        "demo/es.html",
        "methods/lab-v1/es.html",
        "changes/es.html",
        "changes/index.html",
        "methods/lab-v1/index.html",
    ] {
        if !available && name.starts_with("demo/") {
            continue;
        }
        let html = fs::read_to_string(p.join("site").join(name)).unwrap();
        assert!(html.contains("default-src 'none'"));
        assert!(!html.contains("[missing]"), "{name}");
        assert!(html.contains("#ffcf47") && html.contains("<title>Bloatmark</title>"));
        assert!(html.contains(r#"viewBox="0 0 736 200""#));
        assert!(html.contains("@media print") && html.contains("size:landscape"));
        assert!(html.contains("outline:var(--bm-focus) solid"));
        assert!(html.contains("--bm-minWidth:1060px"));
        assert!(html.contains("min-width:var(--bm-minWidth)"));
        assert!(!html.contains("class=\"mobile\""));
        for lang in bloatmark_i18n::Lang::all() {
            assert!(html.contains(&format!("hreflang=\"{lang}\"")));
        }
        for bad in [
            "<script", "http://", "https://", "@import", "url(", "<iframe", "<object", "<embed",
            "<form", "<base ", "<img",
        ] {
            assert!(
                !html.to_lowercase().contains(bad),
                "external/active content {name} {bad}"
            );
        }
        if name.starts_with("demo/") {
            assert!(html.contains("7-Zip") && html.contains(pilot::METHOD));
            assert!(!html.contains("Cedar") && !html.contains("plan.json"));
            assert!(html.contains(if name.contains("alternate") {
                "Сравнение версий"
            } else if name.ends_with("es.html") {
                "Comparación de versiones"
            } else {
                "Release comparison"
            }));
        }
    }
    if available {
        for file in ["badge.svg", "comparison.svg"] {
            let svg = fs::read_to_string(p.join("site/demo").join(file)).unwrap();
            assert!(svg.contains("7-Zip") && !svg.contains("<script"));
        }
    }
}

#[test]
fn default_demo_never_substitutes_training_data_or_imports_a_pilot() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    run(p, &["demo", "--fixture", "unknown", "--out", "original"], 2);
    assert!(!p.join("original").exists());
    let Some([a, b]) = pilot::seven_zip() else {
        for &lang in bloatmark_i18n::Lang::all() {
            let result = run(p, &["demo", "--lang", lang.code(), "--out", "example"], 4);
            assert_eq!(result["error"], lang.t("report_pilot_unavailable"));
        }
        assert!(!p.join("example").exists());
        assert!(!p.join(".bloatmark").exists());
        return;
    };

    let result = run(p, &["demo", "--out", "example", "--lang", "en"], 0);
    assert_eq!(result["kind"], "pilot");
    assert_eq!(result["report_only"], true);
    assert_eq!(result["method_id"], pilot::METHOD);
    assert_eq!(result["series"], json!([a.id(), b.id()]));
    assert!(result.get("plan").is_none() && result.get("database").is_none());
    run(p, &["index", "build", "--out", "site", "--lang", "en"], 0);
    linked_pages(&p.join("example"));
    linked_pages(&p.join("site"));
    for folder in ["example", "site/demo"] {
        let out = p.join(folder);
        for name in [
            "plan.json",
            "lint.json",
            "plan-include.json",
            "plan-exclude.json",
            "demo.sqlite",
            "series",
        ] {
            assert!(!out.join(name).exists(), "unexpected {folder}/{name}");
        }
        for (name, record) in [("v1.json", a), ("v2.json", b)] {
            assert_eq!(
                fs::read(out.join(name)).unwrap(),
                serde_json::to_vec_pretty(record).unwrap()
            );
        }
        for (prefix, left, right) in [("", a, b), ("reverse", b, a)] {
            let dir = out.join(prefix);
            let mut expected = compare(&left.view(), &right.view());
            assert!(expected.compatible);
            assert_eq!(json!(expected)["report_only"], true);
            expected.base_id = left.id();
            expected.candidate_id = right.id();
            assert_eq!(
                fs::read(dir.join("comparison.json")).unwrap(),
                serde_json::to_vec_pretty(&expected).unwrap()
            );
            for (file, suffix, lang) in [
                ("index.html", "", bloatmark_i18n::Lang::En),
                ("alternate.html", ".ru", bloatmark_i18n::Lang::Ru),
                ("es.html", ".es", bloatmark_i18n::Lang::Es),
            ] {
                let html = fs::read_to_string(dir.join(file)).unwrap();
                let card = fs::read_to_string(dir.join(format!("comparison{suffix}.svg"))).unwrap();
                let badge = fs::read_to_string(dir.join(format!("badge{suffix}.svg"))).unwrap();
                for text in [&html, &card, &badge] {
                    assert!(text.contains("7-Zip") && text.contains(&right.version));
                    for absent in [
                        "Cedar",
                        "DEMO",
                        "lab-v1",
                        "plan.json",
                        "<script",
                        "[missing]",
                        "NaN",
                        "agent_sha256",
                        "control_sha256",
                    ] {
                        assert!(
                            !text.contains(absent),
                            "{folder}/{prefix}/{file} contains {absent}"
                        );
                    }
                }
                assert!(html.contains(&format!("{} → {}", left.version, right.version)));
                assert!(html.contains(lang.t("report_pilot_scope")));
                assert!(html.contains(lang.t("report_pilot_runs")));
                assert!(html.contains(&pilot::launch_ranges(&expected, lang).unwrap()));
                // Both launch ranges overlap. The headline must not turn the
                // unsupported -80% / +393% median ratio into a finding.
                let lead = html
                    .split_once(r#"<aside class="notable">"#)
                    .and_then(|(_, rest)| rest.split_once("</aside>"))
                    .unwrap()
                    .0;
                assert!(lead.contains("#detail-download_bytes"), "{lead}");
                assert!(!lead.contains("first_launch_ms"), "{lead}");
                assert!(html.contains("WM_NULL") && html.contains("PrivateWorkingSetSize"));
                assert!(
                    html.contains(&left.artifact_sha256) && html.contains(&right.artifact_sha256)
                );
                assert_eq!(html.matches(r#"class="measurement""#).count(), 8);
                assert!(!html.contains("<polyline") && !html.contains("id=\"studio\""));
                assert!(card.contains(lang.t("report_pilot_tag")) && card.contains(pilot::METHOD));
                assert!(badge.contains(lang.t("report_pilot_short")));
            }
        }
    }

    // A public display record cannot enter either database, even under
    // its correct content-addressed index filename.
    run(p, &["series", "import", "example/v1.json"], 2);
    run(p, &["compare", "example/v1.json", "example/v2.json"], 2);
    let forged = p.join("input/v1/series");
    fs::create_dir_all(&forged).unwrap();
    fs::copy(
        p.join("example/v1.json"),
        forged.join(format!("{}.json", a.id())),
    )
    .unwrap();
    run(p, &["index", "build", "input", "--out", "forged"], 2);
    assert!(!p.join("forged").exists() && !p.join(".bloatmark").exists());
    run(p, &["demo", "--out", "example"], 2);
}

#[test]
fn exit_codes_and_bad_provenance() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path();
    fs::write(cwd.join("a.json"), DEMO_A).unwrap();
    fs::write(cwd.join("b.json"), DEMO_B).unwrap();
    fs::write(
        cwd.join("rules.toml"),
        include_str!("../../../budgets.toml"),
    )
    .unwrap();
    let budget = run(
        cwd,
        &[
            "budget",
            "check",
            "--base",
            "a.json",
            "--candidate",
            "b.json",
            "--rules",
            "rules.toml",
        ],
        5,
    );
    assert_eq!(budget["passed"], false);
    run(
        cwd,
        &[
            "budget",
            "check",
            "--candidate",
            "a.json",
            "--base",
            "b.json",
            "--rules",
            "rules.toml",
        ],
        0,
    );
    let mut doc: Value = serde_json::from_slice(DEMO_B).unwrap();
    doc["environment"]["method_id"] = json!("lab-v2");
    let save = |v: &Value| fs::write(cwd.join("b.json"), serde_json::to_vec(v).unwrap()).unwrap();
    save(&doc);
    let incompatible = run(cwd, &["compare", "a.json", "b.json"], 4);
    assert_eq!(incompatible["differences"][0]["field"], "method_id");
    doc["environment"]["method_id"] = json!("lab-v1");
    doc["runs"][0]["metrics"]["first_launch_ms"] = Value::Null;
    save(&doc);
    let missing = run(cwd, &["compare", "a.json", "b.json"], 4);
    assert_eq!(missing["metrics"]["first_launch_ms"]["candidate"]["n"], 2);
    assert!(missing["metrics"]["first_launch_ms"]["delta"].is_null());
    doc["kind"] = json!("local");
    save(&doc);
    run(cwd, &["series", "import", "b.json"], 2);
    run(cwd, &["lab", "import", "a.json", "b.json"], 2);
    run(cwd, &["compare", "a.json"], 2);
    run(cwd, &["unknown"], 2);
    fs::create_dir_all(cwd.join("public/v1/series")).unwrap();
    fs::write(cwd.join("public/v1/series/secret.json"), b"PRIVATE_MARKER").unwrap();
    run(cwd, &["index", "build", "public", "--out", "leak"], 2);
    assert!(!cwd.join("leak").exists());
}

#[test]
fn three_pairs_are_planned_without_running_any_installer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let q = run(
        &root,
        &[
            "lab",
            "plan",
            "recipes/cedar-v1.toml",
            "--lab",
            "labs/win11.toml",
            "--repeat",
            "3",
        ],
        0,
    );
    assert_eq!(q["jobs"].as_array().unwrap().len(), 6);
    assert_eq!(q["dry_run"], true);
    assert_eq!(q["phases"][10], "finalize");
}
#[test]
fn approved_portable_to_inspected_build_and_failed_verification() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::create_dir(p.join("owned")).unwrap();
    fs::write(p.join("owned/help.txt"), b"Owned test document").unwrap();
    let args = [
        "package",
        "portable",
        "owned",
        "--app-id",
        "local.help",
        "--version",
        "1.0.0",
        "--publisher",
        "Test",
        "--out",
        "draft.json",
    ];
    run(p, &args, 6);
    let mut approved = args.to_vec();
    approved.push("--authorized");
    run(p, &approved, 0);
    run(
        p,
        &["package", "build", "draft.json", "--out", "blocked"],
        6,
    );
    run(
        p,
        &[
            "plan",
            "decide",
            "draft.json",
            "f00001",
            "include",
            "--out",
            "ready.json",
        ],
        0,
    );
    assert_eq!(
        run(p, &["plan", "lint", "ready.json"], 0)["build_allowed"],
        true
    );
    run(
        p,
        &[
            "package",
            "export",
            "ready.json",
            "--format",
            "wix",
            "--out",
            "wix",
        ],
        0,
    );
    assert!(p.join("wix/Package.wxs").is_file());
    let build = run(
        p,
        &[
            "package",
            "build",
            "ready.json",
            "--backend",
            "native",
            "--out",
            "built",
        ],
        0,
    );
    assert_eq!(build["status"], "built_unverified");
    let inspected = run(p, &["package", "inspect", "built/package.msi"], 0);
    assert_eq!(inspected["sha256"], build["sha256"]);
    let mut verify = run(p, &["package", "verify", "built"], 3);
    assert_eq!(verify["status"], "not_run");
    verify["status"] = json!("failed");
    verify["checks"][0]["status"] = json!("failed");
    verify["checks"][0]["message"] = json!("<img src=\"PRIVATE_MARKER\" onerror=\"danger\">");
    verify["checks"][0]["exit_code"] = json!(1603);
    fs::write(
        p.join("built/verification.json"),
        serde_json::to_vec(&verify).unwrap(),
    )
    .unwrap();
    let report = run(p, &["package", "verify", "built", "--out", "report"], 7);
    assert_eq!(report["checks"][0]["exit_code"], 1603);
    let html = fs::read_to_string(p.join("report/index.html")).unwrap();
    assert!(html.contains("failed") && html.contains("1603") && !html.contains("<img"));
    fs::write(p.join("built/package.msi"), b"altered").unwrap();
    let failure = Command::new(env!("CARGO_BIN_EXE_bloatmark"))
        .args(["package", "verify", "built", "--json"])
        .current_dir(p)
        .output()
        .unwrap();
    assert!(!failure.status.success());
}

#[test]
fn cyrillic_folder_becomes_an_msi_with_product_data_and_shortcuts() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let input = p.join("Мой редактор");
    fs::create_dir_all(input.join("Данные")).unwrap();
    fs::write(input.join("Мой редактор (x64)+.exe"), b"main").unwrap();
    fs::write(input.join("Second Tool.exe"), b"second").unwrap();
    fs::write(input.join("Данные/Справка по работе.txt"), b"help").unwrap();
    fs::write(input.join("app.log"), b"private").unwrap();
    let import = [
        "package",
        "portable",
        "Мой редактор",
        "--app-id",
        "local.editor",
        "--version",
        "1.0.0",
        "--name",
        "Мой редактор",
        "--authorized",
        "--out",
        "draft.json",
    ];
    let imported = run(p, &import, 0);
    assert_eq!(
        imported["left_out"],
        json!([{"path": "app/app.log", "reason": "sensitive"}])
    );
    assert!(p.join("profile/Bloatmark").is_dir() && !p.join(".bloatmark").exists());

    let pending = |out| {
        run(
            p,
            &[
                "plan",
                "decide-pending",
                "draft.json",
                "include",
                "--out",
                out,
            ],
            0,
        )
    };
    assert_eq!(pending("included.json")["left_out"], imported["left_out"]);
    // The publisher is still missing.
    run(
        p,
        &["package", "build", "included.json", "--out", "blocked"],
        6,
    );
    run(
        p,
        &[
            "plan",
            "product",
            "included.json",
            "--publisher",
            "ООО «Пример»",
            "--shortcut",
            "Редактор|app/Мой редактор (x64)+.exe|--new \"окно\"",
            "--shortcut",
            "Second|app/Second Tool.exe",
            "--out",
            "ready.json",
        ],
        0,
    );
    let plan: Value = serde_json::from_slice(&fs::read(p.join("ready.json")).unwrap()).unwrap();
    assert_eq!(plan["schema_version"], 2);
    assert_eq!(plan["product"]["name"], "Мой редактор");
    assert_eq!(plan["shortcuts"].as_array().unwrap().len(), 2);
    for (plan, replaced) in [("draft.json", true), ("ready.json", false)] {
        let out = format!("reused-{plan}");
        let reused = run(
            p,
            &["plan", "reapply", plan, "ready.json", "--out", &out],
            0,
        );
        assert_eq!(reused["product_replaced"], replaced, "{plan}");
    }
    let log = plan["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["target"] == "app/app.log")
        .unwrap();
    assert_eq!(log["decision"], "exclude");
    let build = run(p, &["package", "build", "ready.json", "--out", "сборка"], 0);
    assert_eq!(build["status"], "built_unverified");
    let inspected = run(p, &["package", "inspect", "сборка/package.msi"], 0);
    assert_eq!(inspected["sha256"], build["sha256"]);
}

/// Builds a small package from a folder with one file.
fn built(p: &Path, version: &str, text: &[u8]) -> String {
    let folder = format!("app-{version}");
    fs::create_dir(p.join(&folder)).unwrap();
    fs::write(p.join(&folder).join("Справка.txt"), text).unwrap();
    let (draft, ready) = (format!("{version}-draft.json"), format!("{version}.json"));
    let import = ["package", "portable", &folder, "--app-id", "local.tool"];
    let product = ["--version", version, "--publisher", "Example"];
    let consent = ["--authorized", "--out", &draft];
    run(p, &[&import[..], &product, &consent].concat(), 0);
    let decide = ["plan", "decide-pending", &draft, "include", "--out", &ready];
    run(p, &decide, 0);
    let out = format!("build-{version}");
    run(p, &["package", "build", &ready, "--out", &out], 0);
    format!("{out}/package.msi")
}

#[test]
fn two_packages_are_shown_and_compared_with_a_report() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let old = built(p, "1.0.0", b"one");
    let new = built(p, "1.1.0", b"second");
    let shown = run(p, &["package", "show", &old, "--out", "one.html"], 0);
    assert!(shown.to_string().contains("Справка.txt"));
    let command = ["package", "compare", &old, &new, "--out", "two.html"];
    let compared = run(p, &command, 0);
    assert_eq!(compared["relation"]["outcome"], "replaces");
    let page = fs::read_to_string(p.join("two.html")).unwrap();
    assert!(page.contains("Справка.txt") && page.contains("1.1.0"));
    // A report that exists is never replaced.
    run(p, &command, 2);
    assert_eq!(fs::read_to_string(p.join("two.html")).unwrap(), page);
    fs::write(p.join("text.msi"), b"text").unwrap();
    run(p, &["package", "show", "text.msi"], 2);
}

#[test]
fn a_check_is_prepared_and_its_result_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let old = built(p, "1.0.0", b"one");
    let new = built(p, "1.1.0", b"second");
    let prepare = ["package", "exam", "prepare", &new, "--previous", &old];
    let named = ["--name", "tool", "--parameter", "INSTALLLEVEL=3"];
    let command = [&prepare[..], &named].concat();
    let ready = run(p, &command, 0);
    assert_eq!(ready["status"], "prepared");
    let folder = p.join("out/exam/tool");
    assert!(folder.join("current").is_dir() && folder.join("previous").is_dir());
    // A prepared check is never replaced.
    run(p, &command, 2);

    // Nothing ran yet, and the result has to say so.
    let guest = |scenario: &str| {
        serde_json::json!({
            "scenario":scenario,"report":null,"disk":null,
            "problem":"the guest did not finish in time"
        })
    };
    let result = serde_json::json!({
        "schema_version":1,"run_id":"11111111-2222-4333-8444-555555555555",
        "job":ready["job"],"guests":[guest("clean"),guest("upgrade")]
    });
    fs::write(p.join("result.json"), result.to_string()).unwrap();
    let report = [
        "package",
        "exam",
        "report",
        "result.json",
        "--out",
        "r.html",
    ];
    let shown = run(p, &report, 3);
    assert_eq!(shown["status"], "not_run");
    let page = fs::read_to_string(p.join("r.html")).unwrap();
    assert!(page.contains("the guest did not finish in time"));
    fs::write(p.join("other.json"), "{}").unwrap();
    run(p, &["package", "exam", "report", "other.json"], 2);
}

#[test]
fn a_refused_import_never_writes_the_icon_into_the_program_folder() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::create_dir(p.join("input")).unwrap();
    fs::write(p.join("input/App.exe"), b"main").unwrap();
    // One 16-byte directory entry and a PNG signature.
    let mut icon = vec![
        0, 0, 1, 0, 1, 0, 1, 1, 0, 0, 1, 0, 32, 0, 8, 0, 0, 0, 22, 0, 0, 0,
    ];
    icon.extend(b"\x89PNG\r\n\x1a\n");
    fs::write(p.join("app.ico"), icon).unwrap();
    let import = |store, code| {
        let args = [
            "--store",
            store,
            "package",
            "portable",
            "input",
            "--app-id",
            "local.app",
            "--version",
            "1.0.0",
            "--icon",
            "app.ico",
            "--authorized",
            "--out",
            "plan.json",
        ];
        run(p, &args, code)
    };
    import("input/objects", 6);
    assert_eq!(fs::read_dir(p.join("input")).unwrap().count(), 1);
    assert!(!p.join("plan.json").exists());
    import("objects", 0);
    let plan: Value = serde_json::from_slice(&fs::read(p.join("plan.json")).unwrap()).unwrap();
    let hash = plan["product"]["icon"].as_str().unwrap();
    assert!(p.join("objects").join(hash).is_file());
}

#[test]
fn compare_explains_a_missing_file_and_a_display_only_study() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    let missing = run(p, &["compare", "нет.json", "nope.json"], 2);
    assert_eq!(missing["error"], "File not found: нет.json");
    let missing = run(p, &["compare", "нет.json", "nope.json", "--lang", "ru"], 2);
    assert_eq!(missing["error"], "Файл не найден: нет.json");
    run(p, &["demo", "--out", "seven"], 0);
    let study = run(p, &["compare", "seven/v1.json", "seven/v2.json"], 2);
    let reason = study["error"].as_str().unwrap();
    assert!(
        reason.contains("seven/v1.json") && reason.contains("report"),
        "{reason}"
    );
}

#[test]
#[ignore = "first generate isolated test evidence with cargo test -p bloatmark-lab --lib write_test_fixtures -- --ignored"]
fn full_guest_fixture_pipeline() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-lab-fixtures");
    let mut ids = Vec::new();
    for v in ["v1", "v2"] {
        let dir = root.join(v).canonicalize().unwrap();
        let data = fs::read_dir(dir)
            .unwrap()
            .map(|f| f.unwrap().path().to_str().unwrap().to_string())
            .collect::<Vec<_>>();
        let mut args = vec!["lab", "import", "--db", "lab.sqlite"];
        args.extend(data.iter().map(String::as_str));
        let imported = run(p, &args, 0);
        let id = imported["series"][0].as_str().unwrap().to_owned();
        assert_eq!(run(p, &args, 0), imported);
        ids.push(id);
    }
    let capture = run(
        p,
        &[
            "package",
            "plan",
            "--series",
            &ids[0],
            "--db",
            "lab.sqlite",
            "--out",
            "capture.json",
        ],
        0,
    );
    assert_eq!(capture["kind"], "capture");
    let lint = run(p, &["plan", "lint", "capture.json"], 6);
    assert_eq!(lint["build_allowed"], false);
    assert!(lint.to_string().contains("capture_no_payload"));
    let draft: Value = serde_json::from_slice(&fs::read(p.join("capture.json")).unwrap()).unwrap();
    assert!(
        draft["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["evidence_id"].as_str().unwrap().starts_with("s12-"))
    );
    let comparison = run(
        p,
        &[
            "compare",
            &ids[0],
            &ids[1],
            "--out",
            "report",
            "--db",
            "lab.sqlite",
        ],
        4,
    );
    assert_eq!(comparison["compatible"], true);
    assert!(comparison["metrics"]["services_added"]["delta"].is_null());
    assert_eq!(
        comparison["metrics"]["closed_private_ws_bytes"]["candidate"]["n"],
        3
    );
    let html = fs::read_to_string(p.join("report/index.html")).unwrap();
    assert_eq!(html.matches("<polyline").count(), 12);
    assert_eq!(html.matches("<table>").count(), 4);
    assert_eq!(html.matches("<tr><td>").count(), 480);
    assert_eq!(html.matches(r#"class="fish""#).count(), 4);
    assert!(!html.contains("NaN"));
    let public = run(
        p,
        &[
            "public",
            "export",
            "--series",
            &ids[0],
            "--series",
            &ids[1],
            "--db",
            "lab.sqlite",
            "--out",
            "public",
        ],
        0,
    );
    run(p, &["index", "build", "public", "--out", "site"], 0);
    assert_eq!(
        run(p, &["index", "search", "site", "cedar"], 0)["results"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let (a, b) = (
        public["public_ids"][0].as_str().unwrap(),
        public["public_ids"][1].as_str().unwrap(),
    );
    run(p, &["index", "compare", "site", a, b, "--out", "pair"], 4);
    assert!(p.join(format!("site/compare/{a}/{b}/index.html")).is_file());
    run(
        p,
        &["index", "compare", "site", a, a, "--out", "duplicate"],
        2,
    );
    assert!(!p.join("duplicate").exists());
    let reverse =
        fs::read(p.join(format!("site/compare/{a}/{b}/reverse/comparison.json"))).unwrap();
    let result: Value = serde_json::from_slice(&reverse).unwrap();
    assert_eq!(result["base_id"], b);
    assert_eq!(result["candidate_id"], a);
    for id in [a, b] {
        let exported: Value =
            serde_json::from_slice(&fs::read(p.join(format!("site/v1/series/{id}.json"))).unwrap())
                .unwrap();
        assert_eq!(exported["collector_version"], env!("CARGO_PKG_VERSION"));
        let single = fs::read_to_string(p.join(format!("site/runs/{id}/index.html"))).unwrap();
        assert!(single.contains(&format!("v1/series/{id}.json")));
        assert!(single.contains(&format!("compare/{a}/{b}/")));
        assert!(single.contains(&format!("v1/badges/{id}.svg")));
        assert_eq!(single.matches("<table>").count(), 2);
    }
    linked_pages(&p.join("site"));
    linked_pages(&p.join("pair"));
    fn scan(dir: &Path) {
        for entry in fs::read_dir(dir).unwrap() {
            let file = entry.unwrap().path();
            if file.is_dir() {
                scan(&file);
                continue;
            }
            if file.extension().is_some_and(|ext| ext == "ttf") {
                // Binary assets must be byte-for-byte copies of the approved local fonts.
                let name = file.file_name().unwrap();
                let source = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../assets/fonts")
                    .join(name);
                assert_eq!(fs::read(&file).unwrap(), fs::read(source).unwrap());
                continue;
            }
            let text = fs::read_to_string(file).unwrap();
            for banned in [
                "test-only-host",
                "vm_id",
                "owner_id",
                "agent_sha256",
                "experiment_sha256",
                "HKCU",
                "nonce",
                "BloatmarkLab",
                "<script",
            ] {
                assert!(!text.contains(banned), "private marker {banned}");
            }
        }
    }
    scan(&p.join("site"));
    let file = p.join(format!("site/v1/series/{a}.json"));
    let mut data: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    data["version"] = json!("2.0.0");
    fs::write(file, serde_json::to_vec(&data).unwrap()).unwrap();
    run(p, &["index", "build", "site", "--out", "tampered"], 4);
    let blob = fs::read_dir(p.join("lab.evidence"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(blob, b"modified evidence").unwrap();
    run(p, &["compare", &ids[0], &ids[1], "--db", "lab.sqlite"], 4);
}
#[test]
fn language_choices_change_display_without_changing_json_data() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let languages = run(dir, &["languages"], 0);
    assert_eq!(
        languages["languages"].as_array().unwrap().len(),
        bloatmark_i18n::Lang::all().len()
    );
    let mut expected = None;
    for &l in bloatmark_i18n::Lang::all() {
        let folder = format!("demo-{l}");
        run(
            dir,
            &[
                "demo",
                "--fixture",
                "cedar",
                "--out",
                &folder,
                "--lang",
                l.code(),
            ],
            0,
        );
        let html = fs::read_to_string(dir.join(&folder).join("index.html")).unwrap();
        assert!(html.contains(&format!(r#"<html lang="{l}""#)));
        assert!(html.contains(l.t("report_comparison")) && !html.contains("[missing]"));
        let data = fs::read(dir.join(&folder).join("comparison.json")).unwrap();
        assert_eq!(expected.get_or_insert_with(|| data.clone()), &data);
        for &target in bloatmark_i18n::Lang::all() {
            let marker = format!(r#"hreflang="{target}" href=""#);
            let name = html
                .split_once(&marker)
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap();
            let text = fs::read_to_string(dir.join(&folder).join(name)).unwrap();
            assert!(text.contains(&format!(r#"<html lang="{target}""#)));
            assert_eq!(text.matches("aria-current=\"page\"").count(), 1);
            let image = if target == l {
                "comparison.svg".to_owned()
            } else {
                format!("comparison.{target}.svg")
            };
            assert!(text.contains(&format!("href=\"{image}\"")));
            let svg = fs::read_to_string(dir.join(&folder).join(&image)).unwrap();
            assert!(svg.contains(target.t("metric_installed_allocated_bytes")));
        }
        let help = std::process::Command::new(env!("CARGO_BIN_EXE_bloatmark"))
            .args(["package", "verify", "--lang", l.code(), "--help"])
            .output()
            .unwrap();
        assert!(help.status.success());
        let message = String::from_utf8(help.stdout).unwrap();
        assert!(
            message.contains(l.t("cli_package_verify")) && message.contains(l.t("cli_options")),
            "{message}"
        );
        for command in ["show", "compare"] {
            let help = std::process::Command::new(env!("CARGO_BIN_EXE_bloatmark"))
                .args(["package", command, "--lang", l.code(), "--help"])
                .output()
                .unwrap();
            let message = String::from_utf8(help.stdout).unwrap();
            let words = message.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                words.contains("--out <FILE>") && words.contains(l.t("cli_arg_html_out")),
                "{message}"
            );
        }
    }
    run(dir, &["languages", "--lang", "invalid/path"], 2);
}

/// Walk only the generated directory and resolve every navigation, download
/// and font link as it would open directly from disk, including reverse pages.
fn linked_pages(dir: &Path) {
    fn walk(root: &Path, at: &Path) {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path);
                continue;
            }
            if !path.extension().is_some_and(|ext| ext == "html") {
                continue;
            }
            let html = fs::read_to_string(&path).unwrap();
            assert!(!html.contains("[missing]"), "{path:?}");
            for attr in html.split("href=\"").skip(1) {
                let url = attr.split_once('"').unwrap().0;
                if let Some(id) = url.strip_prefix('#') {
                    assert!(
                        html.contains(&format!(r#"id="{id}""#)),
                        "missing anchor {url} in {path:?}"
                    );
                    continue;
                }
                assert!(!url.contains([':', '\\']), "unsafe URL {url}");
                let dest = path.parent().unwrap().join(url);
                assert!(dest.is_file(), "missing destination {url} in {path:?}");
                assert!(
                    dest.canonicalize().unwrap().starts_with(root),
                    "link leaves export {url}"
                );
            }
        }
    }
    walk(&dir.canonicalize().unwrap(), dir);
}

#[test]
fn reverse_pair_uses_new_base_and_shared_memory_scale() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    run(base, &["demo", "--fixture", "cedar", "--out", "report"], 0);
    let demo = base.join("report");
    linked_pages(&demo);
    let reverse: Value =
        serde_json::from_slice(&fs::read(demo.join("reverse/comparison.json")).unwrap()).unwrap();
    let expected = run(base, &["compare", "report/v2.json", "report/v1.json"], 0);
    assert_eq!(reverse, expected);
    assert_eq!(
        reverse["metrics"]["installed_allocated_bytes"]["percent"],
        -20.0
    );
    let view = fs::read_to_string(demo.join("index.html")).unwrap();
    for phase in ["download", "install", "running", "closed", "uninstall"] {
        assert!(view.contains(&format!(r#"id="panel-{phase}""#)));
        assert!(view.contains(&format!(r#"aria-controls="panel-{phase}""#)));
    }
    assert!(view.contains(r#"aria-controls="panel-running" checked"#));
    assert_eq!(view.matches(r#"class="fish""#).count(), 2);
    assert_eq!(view.matches(r#"viewBox="-230 -190 460 380""#).count(), 2);
    assert!(!view.contains("<polyline"));
    assert!(!view.contains("<animate"));
    let closed = view
        .split_once(r#"id="panel-closed""#)
        .unwrap()
        .1
        .split_once("</section>")
        .unwrap()
        .0;
    assert!(!closed.contains(r#"class="fish""#));
    assert!(closed.contains("Not measured"));
    for prefix in ["", "reverse/"] {
        for suffix in ["", ".ru", ".es"] {
            let card =
                fs::read_to_string(demo.join(format!("{prefix}comparison{suffix}.svg"))).unwrap();
            assert!(card.contains(r#"width="1200" height="630" viewBox="0 0 1200 630""#));
            assert!(
                card.contains("vm-fixture-v1") && card.contains("lab-v1") && card.contains("n=3/3")
            );
            assert!(card.contains("DEMO") && card.contains("1.0.0") && card.contains("1.1.0"));
            assert!(card.contains(if prefix.is_empty() { "+25%" } else { "-20%" }));
            let badge =
                fs::read_to_string(demo.join(format!("{prefix}badge{suffix}.svg"))).unwrap();
            assert!(badge.contains(if prefix.is_empty() {
                "125 MiB"
            } else {
                "100 MiB"
            }));
            for svg in [card, badge] {
                assert!(
                    !svg.contains("href=") && !svg.contains("<script") && !svg.contains("<animate")
                );
                assert!(!svg.contains("run-v1") && !svg.contains("control-v1"));
            }
        }
    }
}

#[test]
fn percentage_points_and_partial_memory_agree_across_offline_exports() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    run(
        p,
        &[
            "demo",
            "--fixture",
            "cedar",
            "--out",
            "original",
            "--lang",
            "en",
        ],
        0,
    );
    let html = fs::read_to_string(p.join("original/index.html")).unwrap();
    assert!(html.contains("+0.05 pp"));
    assert!(!html.contains("+16.67%"));
    let mut b: Value = serde_json::from_slice(DEMO_B).unwrap();
    b["runs"][0]["status"] = json!("partial");
    b["runs"][0]["metrics"]["idle_private_ws_bytes"] = Value::Null;
    fs::write(p.join("partial.json"), serde_json::to_vec(&b).unwrap()).unwrap();
    let result = run(
        p,
        &[
            "compare",
            "original/v1.json",
            "partial.json",
            "--out",
            "partial",
        ],
        4,
    );
    let ram = &result["metrics"]["idle_private_ws_bytes"];
    assert_eq!(ram["candidate"]["n"], 2);
    assert_eq!(ram["candidate"]["exclusions"]["partial"], 1);
    assert_eq!(ram["candidate"]["eligible"], false);
    assert!(ram["delta"].is_null() && ram["percent"].is_null());
    for name in ["index.html", "alternate.html", "es.html"] {
        let doc = fs::read_to_string(p.join("partial").join(name)).unwrap();
        assert!(doc.contains("n=2/3"), "missing coverage in {name}");
    }
}

#[test]
fn web_distinguishes_unavailable_zero_and_incompatible() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let mut a: Value = serde_json::from_slice(DEMO_A).unwrap();
    let mut b: Value = serde_json::from_slice(DEMO_B).unwrap();
    for trial in a["runs"].as_array_mut().unwrap() {
        trial["metrics"]["idle_private_ws_bytes"] = json!(0);
    }
    for trial in b["runs"].as_array_mut().unwrap() {
        trial["metrics"]["idle_private_ws_bytes"] = Value::Null;
        trial["metrics"]["installed_allocated_bytes"] = Value::Null;
    }
    let save = |name: &str, data: &Value| {
        fs::write(p.join(name), serde_json::to_vec(data).unwrap()).unwrap()
    };
    save("a.json", &a);
    save("b.json", &b);
    run(
        p,
        &["compare", "a.json", "b.json", "--out", "incomplete"],
        4,
    );
    let read = |name: &str| fs::read_to_string(p.join(name)).unwrap();
    let html = read("incomplete/index.html");
    assert_eq!(html.matches(r#"class="fish""#).count(), 1);
    assert!(html.contains(r#"aria-label="0 MiB""#));
    assert!(html.contains("n=0/3") && html.contains("Not measured"));
    assert!(html.contains("At least 3 usable observations"));
    assert!(read("incomplete/badge.svg").contains("Not measured"));
    assert!(!read("incomplete/badge.svg").contains("0 MiB"));
    assert!(read("incomplete/comparison.svg").contains("n=0/3"));
    b["environment"]["lab_profile"] = json!("alternative");
    save("b.json", &b);
    run(p, &["compare", "a.json", "b.json", "--out", "mismatch"], 4);
    let html = read("mismatch/index.html");
    assert!(html.contains("Different conditions") && html.contains("alternative"));
    for excluded in [
        r#"class="change""#,
        r#"class="delta""#,
        r#"class="notable""#,
    ] {
        assert!(!html.contains(excluded));
    }
    assert!(read("mismatch/comparison.svg").contains("Different conditions"));
    linked_pages(&p.join("mismatch"));
    b["app_id"] = json!("bad.\"><script>invalid</script>");
    save("b.json", &b);
    run(p, &["report", "b.json", "--out", "unsafe"], 2);
    assert!(!p.join("unsafe").exists());
}
