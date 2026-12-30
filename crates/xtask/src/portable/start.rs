//! The portable entry page shares desktop typography, theme and controls
//! with the reports. This source-only module has no CLI runtime dependency.
#[path = "../../../cli/src/report/style.rs"]
mod style;

use bloatmark_core::{DEMO_A, DEMO_B, Metric, Series, Unit, compare};
use bloatmark_i18n::Lang;
use std::fmt::Write as _;

fn suffix(lang: Lang) -> String {
    if lang == Lang::En {
        String::new()
    } else {
        format!(".{}", lang.code())
    }
}

pub(super) fn filename(lang: Lang) -> String {
    format!("START{}.html", suffix(lang))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn value(m: Metric, v: Option<f64>, delta: bool, lang: Lang) -> String {
    let Some(v) = v else { return "—".into() };
    let sign = if delta && v > 0. { "+" } else { "" };
    let (n, unit) = if m.unit() == Unit::Bytes {
        (v / 1_048_576., " MiB")
    } else {
        (v, "")
    };
    let number = n
        .to_string()
        .replace('.', lang.t("report_decimal_separator"));
    format!("{sign}{}{unit}", escape(&number))
}

fn example(lang: Lang) -> String {
    let a = Series::parse_demo(DEMO_A).expect("checked Cedar A");
    let b = Series::parse_demo(DEMO_B).expect("checked Cedar B");
    let c = compare(&a, &b);
    let mut html = format!(
        r#"<table aria-labelledby="cedar"><thead><tr><th scope="col">{}</th>
<th scope="col"><span class="badge">A</span>{}</th>
<th scope="col"><span class="badge b">B</span>{}</th><th scope="col">B − A</th></tr></thead><tbody>"#,
        escape(lang.t("report_metric")),
        escape(&a.version),
        escape(&b.version)
    );
    for (key, m) in [
        ("start_install", Metric::Installed),
        ("start_ram", Metric::Resident),
        ("start_start", Metric::Autoruns),
        ("start_files", Metric::Program),
    ] {
        let row = &c.metrics[&m];
        write!(
            html,
            r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            escape(lang.t(key)),
            value(m, row.base.median, false, lang),
            value(m, row.candidate.median, false, lang),
            value(m, row.delta, true, lang)
        )
        .unwrap();
    }
    html.push_str("</tbody></table>");
    html
}

pub(super) fn page(lang: Lang) -> String {
    let t = |key| escape(lang.t(key));
    let nav = Lang::all()
        .iter()
        .map(|&l| {
            format!(
                r#"<a hreflang="{l}" lang="{l}" href="{}"{}>{}</a>"#,
                filename(l),
                if lang == l {
                    r#" aria-current="page""#
                } else {
                    ""
                },
                escape(l.native())
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    let report = if lang == Lang::En {
        "index.html".to_owned()
    } else if lang == Lang::Ru {
        "alternate.html".into()
    } else {
        format!("{lang}.html")
    };
    let gallery = format!("community/index{}.html", suffix(lang));
    let card = format!("demo/comparison{}.svg", suffix(lang));
    let mark = include_str!("../../../../assets/brand/puff-on-dark.svg")
        .replace(" xmlns=\"http://www.w3.org/2000/svg\"", "")
        .replace("Bloatmark-Soft-04-Puff", "Bloatmark")
        .replace(style::color("invariant", "cream"), "currentColor");
    format!(
        r##"<!doctype html>
<html lang="{lang}"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; font-src 'self'; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; form-action 'none'">
<meta name="referrer" content="no-referrer"><meta name="robots" content="noindex">
<title>Bloatmark · {label}</title>
<link rel="stylesheet" href="demo/fonts/fonts.css"><style>{theme}{layout}</style></head>
<body><a class="skip" href="#content">{skip}</a><nav><div class="bar">
<span class="brand">{mark}</span><span class="kicker">{label}</span>
<div class="links"><a href="site/{report}">{catalog}</a><a href="{gallery}">{crew}</a></div>
<div class="tools"><details class="locale"><summary class="tool" aria-label="{language} · {code}">{code} ▾</summary><div>{nav}</div></details>
<label class="tool theme"><input type="checkbox" id="theme"> {light}</label></div></div></nav>
<main id="content"><header class="top"><div><h1>{title}</h1><p class="meta">{offline}</p></div>
<div class="actions"><a class="button primary" href="demo/{report}">{open} →</a><a class="button" download href="{card}">↓ {preview}</a></div></header>
<div class="start-grid">
<section class="panel"><div class="head"><h2>{apps}</h2></div>
<div class="content"><p>{intro}</p>
<dl class="apps"><div><dt><code>bloatmark.exe</code></dt><dd>{browser}</dd></div>
<div><dt><code>bloatmark-studio.exe</code></dt><dd>{studio}</dd></div></dl></div>
<p class="note">{guide}</p></section>
<section class="panel"><div class="head flex"><h2 id="cedar">Cedar</h2><span class="tag demo">{demo}</span></div>
{facts}<p class="note">{synthetic}</p></section>
<section class="panel"><div class="head"><h2>{tools}</h2></div><div class="content"><p>{shell}</p>
<pre><code>.\bloatmark.exe languages
.\bloatmark.exe compare demo/v1.json demo/v2.json --lang {lang}</code></pre></div></section>
<section class="panel"><div class="head"><h2>{crew}</h2></div><div class="content"><p>{help}</p>
<div class="linkrow"><a class="button" href="{gallery}">{examples} →</a></div></div></section>
</div>
<section class="storage"><h2>{storage}</h2><p>{settings} <code>%LOCALAPPDATA%\Bloatmark\</code></p><p>{remove}</p></section>
</main><footer>Bloatmark · {label} · v{version} · <a href="LICENSE">MIT</a> · <a href="THIRD-PARTY-NOTICES.txt">{notices}</a></footer></body></html>"##,
        version = env!("CARGO_PKG_VERSION"),
        code = lang.code().to_ascii_uppercase(),
        skip = t("report_web_skip"),
        light = t("report_web_light"),
        language = t("report_language"),
        theme = style::STYLE.as_str(),
        layout = LAYOUT,
        facts = example(lang),
        label = t("start_label"),
        notices = t("start_notices"),
        title = t("start_title"),
        offline = t("start_offline"),
        intro = t("start_intro"),
        open = t("start_open"),
        preview = t("start_preview"),
        catalog = t("start_catalog"),
        apps = t("start_desktop"),
        browser = t("start_browser"),
        studio = t("start_studio"),
        guide = t("start_guide"),
        demo = t("report_demo_data"),
        synthetic = t("start_synthetic"),
        crew = t("start_crew"),
        help = t("start_help"),
        examples = t("start_gallery"),
        tools = t("start_tools"),
        shell = t("start_shell"),
        storage = t("start_storage"),
        settings = t("start_settings"),
        remove = t("start_remove")
    )
}

const LAYOUT: &str = r#"
.start-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:14px}
.start-grid .panel{margin:0;display:flex;flex-direction:column}
.start-grid .head{padding:10px 14px}
.start-grid .content{flex:1}
.start-grid .note{margin-top:auto}
.start-grid th,.start-grid td{padding:6px 12px;text-align:right}
.start-grid th:first-child{text-align:left}
.start-grid tbody th{font-weight:400}
.start-grid tr:last-child>*{border-bottom:0}
.start-grid td{white-space:nowrap}
.apps{margin-top:10px}
.apps div{display:grid;grid-template-columns:minmax(178px,31%) 1fr;gap:14px;padding-block:9px}
.apps div+div{border-top:1px solid var(--line)}
.apps dd,.apps code,pre code{color:var(--text)}
.apps code,pre{background:var(--raised);border:1px solid var(--line);border-radius:var(--bm-radius)}
.apps code{padding:3px 6px;user-select:all;white-space:nowrap}
pre{margin:10px 0 0;padding:7px 10px;white-space:pre-wrap;overflow-wrap:anywhere;line-height:1.55}
.storage{margin-top:16px}
.storage h2{font-size:14px}
.storage p{color:var(--muted);font-size:12px}
.storage code{color:var(--text);user-select:all}
@media print{.start-grid>section{break-inside:avoid}.storage{break-inside:avoid}}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_start_pages_link_to_matching_report_and_actual_demo() {
        for &lang in Lang::all() {
            let html = page(lang);
            let name = match lang.code() {
                "ru" => "alternate.html".to_owned(),
                "en" => "index.html".to_owned(),
                other => format!("{other}.html"),
            };
            for prefix in ["demo", "site"] {
                assert!(html.contains(&format!(r#"href="{prefix}/{name}""#)));
            }
            assert!(html.contains(&format!(r#"href="demo/comparison{}.svg""#, suffix(lang))));
            assert!(html.contains(r#"href="LICENSE">MIT</a>"#));
            assert!(html.contains(r#"href="THIRD-PARTY-NOTICES.txt""#));
            assert!(html.contains(&format!(r#"href="community/index{}.html""#, suffix(lang))));
            for &l in Lang::all() {
                assert!(html.contains(&format!(r#"href="{}""#, filename(l))));
            }
            for label in [
                "DEMO",
                "+25 MiB",
                "+8 MiB",
                "+3 MiB",
                "bloatmark.exe",
                "bloatmark-studio.exe",
                "demo/fonts/fonts.css",
                "aria-labelledby=\"cedar\"",
                "B − A",
                "1.0.0",
                "1.1.0",
                "--bm-minWidth:1060px",
            ] {
                assert!(html.contains(label), "{lang}: {label}");
            }
            for bad in ["[missing]", "<script", "http://", "https://", "fugu-loop"] {
                assert!(!html.contains(bad), "{lang}: {bad}");
            }
        }
    }
}
