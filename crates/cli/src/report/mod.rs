mod bundle;
mod definitions;
mod phases;
mod trends;
mod visual;
use crate::{Result, files, pack};
use bloatmark_core::{
    Comparison, DEMO_PLAN, Kind, Metric as M, Series, Stats, Unit, pilot, summarize,
};
use bloatmark_i18n::Lang;
pub use bloatmark_report::esc;
use bloatmark_report::style;
use bundle::Report;
pub use bundle::{fonts, pilot_comparison, public_comparison, public_report, write};
pub use definitions::method;
use std::fmt::Write as _;
pub use visual::badge;

pub(super) fn image_name(stem: &str, default: Lang, language: Lang) -> String {
    if language == default {
        format!("{stem}.svg")
    } else {
        format!("{stem}.{language}.svg")
    }
}
pub(super) fn filename(default: Lang, language: Lang) -> String {
    if language == default {
        return "index.html".into();
    }
    // Preserve the second page name for existing EN/RU report bookmarks.
    if language
        == if default == Lang::En {
            Lang::Ru
        } else {
            Lang::En
        }
    {
        return "alternate.html".into();
    }
    format!("{}.html", language.code())
}
pub(super) fn pages(default: Lang) -> impl Iterator<Item = (String, Lang, Lang)> {
    Lang::all()
        .iter()
        .copied()
        .map(move |lang| (filename(default, lang), default, lang))
}
pub fn page(
    title: &str,
    body: &str,
    lang: Lang,
    default: Lang,
    nav: &str,
    assets: Option<&str>,
) -> String {
    let mut languages = String::new();
    for &language in Lang::all() {
        let code = language.code();
        let label = language.native();
        let flag = if language == lang {
            " aria-current=\"page\""
        } else {
            ""
        };
        write!(
            languages,
            r#"<a lang="{code}" hreflang="{code}" href="{}"{flag}>{label}</a>"#,
            filename(default, language)
        )
        .unwrap();
    }
    let display = lang.code().to_ascii_uppercase();
    let menu = format!(
        r#"<details class="locale"><summary class="tool" aria-label="{} · {display}">{display} ▾</summary><div>{languages}</div></details>"#,
        lang.t("report_language")
    );
    let mark = visual::logo();
    let font_link = assets
        .map(|root| format!(r#"<link rel="stylesheet" href="{root}fonts/fonts.css">"#))
        .unwrap_or_default();
    format!(
        r##"<!doctype html>
<html lang="{}"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'self' 'unsafe-inline'; font-src 'self'; base-uri 'none'; object-src 'none'; form-action 'none'">
<meta name="referrer" content="no-referrer"><meta name="robots" content="noindex">
<title>{} · Bloatmark</title>{font_link}<style>{}</style></head>
<body id="top"><a class="skip" href="#content">{}</a>
<nav><div class="bar"><a class="brand" href="#top" aria-label="Bloatmark">{mark}</a>
<div class="links">{nav}</div><div class="tools">{menu}<label class="tool theme"><input type="checkbox" id="theme"> {}</label></div></div></nav>
<main id="content">{body}</main><footer>Bloatmark · {} · v{}</footer></body></html>"##,
        lang.code(),
        esc(title),
        style::STYLE.as_str(),
        lang.t("report_web_skip"),
        lang.t("report_web_light"),
        lang.t("report_offline"),
        env!("CARGO_PKG_VERSION")
    )
}

fn product(s: &Series) -> &str {
    match s.app_id.as_str() {
        pilot::APP_ID if pilot::is_view(s) => "7-Zip",
        "demo.cedar" | "lab.cedar" => "Cedar",
        other => other,
    }
}

fn origin(a: Option<&Series>, b: &Series, lang: Lang) -> &'static str {
    if b.kind == Kind::Synthetic || a.is_some_and(|s| s.kind == Kind::Synthetic) {
        lang.t("report_demo_data")
    } else if pilot::is_view(b) && a.is_none_or(pilot::is_view) {
        lang.t("report_pilot_tag")
    } else {
        lang.t("report_local_tag")
    }
}

pub(super) fn date(raw: Option<&str>, lang: Lang) -> String {
    let Some(raw) = raw else {
        return lang.t("report_undated").into();
    };
    let mut parts = raw.split('-');
    match (lang.code(), parts.next(), parts.next(), parts.next()) {
        ("ru", Some(year), Some(month), Some(day)) => format!("{day}.{month}.{year}"),
        ("es", Some(year), Some(month), Some(day)) => format!("{day}/{month}/{year}"),
        _ => raw.to_string(),
    }
}

fn decimal(n: f64, lang: Lang) -> String {
    decimal_places(n, lang, 2)
}

fn decimal_places(n: f64, lang: Lang, places: usize) -> String {
    if n != 0. && n.abs() < 0.005 {
        return format!("{n:.1e}").replace('.', lang.t("report_decimal_separator"));
    }
    let s = format!("{n:.places$}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', lang.t("report_decimal_separator"))
}

pub fn value(m: M, v: Option<f64>, delta: bool, lang: Lang) -> String {
    let Some(v) = v else { return "—".into() };
    let (n, suffix) = match m.unit() {
        Unit::Bytes if v.abs() >= 1073741824. => (v / 1073741824., " GiB"),
        Unit::Bytes if v.abs() >= 1048576. || v == 0. => (v / 1048576., " MiB"),
        Unit::Bytes if v.abs() >= 1024. => (v / 1024., " KiB"),
        Unit::Bytes => (v, " B"),
        Unit::Count => (v, ""),
        Unit::Milliseconds => (v, lang.t("report_ms")),
        Unit::BasisPoints => (v / 100., if delta { lang.t("report_pp") } else { "%" }),
    };
    let sign = if delta && v > 0. { "+" } else { "" };
    // At two decimal places two distinct small MSIs can both read 1.91 MiB.
    // Keep KiB changes precise to a byte in tables, phase panels and cards.
    let places = if (suffix == " MiB" && n.abs() < 10.) || (delta && suffix == " KiB") {
        3
    } else {
        2
    };
    format!("{sign}{}{suffix}", decimal_places(n, lang, places))
}

pub fn summary(c: &Comparison, lang: Lang) -> String {
    let mut out = format!("{} · {} → {}\n", c.kind.key(), c.base_id, c.candidate_id);
    for d in &c.differences {
        writeln!(out, "{} · {} ≠ {}", d.field, d.base, d.candidate).unwrap()
    }
    for (&m, r) in &c.metrics {
        write!(
            out,
            "{} · {} → {} · {} · n={}/{}",
            m.title(lang),
            value(m, r.base.median, false, lang),
            value(m, r.candidate.median, false, lang),
            value(m, r.delta, true, lang),
            r.base.n,
            r.candidate.n
        )
        .unwrap();
        if r.ranges_overlap && r.delta.is_some_and(|d| d != 0.) {
            let range = |s: &bloatmark_core::Stats| {
                let limit = |v: Option<i64>| value(m, v.map(|n| n as f64), false, lang);
                format!("{}–{}", limit(s.min), limit(s.max))
            };
            write!(
                out,
                " · {} (A {}, B {})",
                lang.t("browser_overlap"),
                range(&r.base),
                range(&r.candidate)
            )
            .unwrap();
        }
        out.push('\n');
    }
    out
}

fn render(report: &Report<'_>, c: Option<&Comparison>, lang: Lang, default: Lang) -> String {
    let a = report.a.map(|side| side.data);
    let b = report.b.data;
    let public = report.b.public.is_some();
    let synthetic = b.kind == Kind::Synthetic || a.is_some_and(|s| s.kind == Kind::Synthetic);
    let pilot = report.is_pilot();
    let label = origin(a, b, lang);
    let versions = if let Some(left) = a {
        format!("{} → {}", left.version, b.version)
    } else {
        b.version.clone()
    };
    let name = if let Some(left) = a.filter(|left| left.app_id != b.app_id) {
        format!("{} → {}", product(left), product(b))
    } else {
        product(b).to_owned()
    };
    let title = format!("{name} {versions} · {label}");
    let heading = if a.is_some() {
        lang.t("report_comparison")
    } else {
        lang.t("report_measurements")
    };
    let root = report.root();
    let site_file = filename(default, lang);
    let mut nav = String::new();
    if report.site.is_some() {
        write!(
            nav,
            r#"<a href="{root}{site_file}">{}</a>"#,
            lang.t("report_index")
        )
        .unwrap();
    }
    write!(
        nav,
        r##"<a href="#metrics">{}</a>"##,
        lang.t("report_measurements")
    )
    .unwrap();
    if report.fixture {
        nav.push_str(r##"<a href="#studio">Studio</a>"##)
    }
    write!(
        nav,
        r##"<a href="#method">{}</a>"##,
        lang.t("report_method")
    )
    .unwrap();
    let env = &b.environment;
    let [da, db] = report.dates();
    let when = if a.is_some() && da != db {
        format!("{} → {}", date(da, lang), date(db, lang))
    } else {
        date(db, lang)
    };
    let profile = if pilot {
        lang.t("report_pilot_profile").to_owned()
    } else {
        format!(
            "{} · {} · {} · {} · {}",
            env.arch, env.lab_profile, env.scenario_id, env.channel, env.method_id
        )
    };
    let mut body = format!(
        r#"<header class="top"><div class="identity"><div class="origin"><span class="kicker">{heading}</span>
<span class="tag {}">{label}</span></div>
<h1>{} <span class="version">{}</span></h1>
<p class="meta">{} · {}</p></div><div class="actions">"#,
        if synthetic { "demo" } else { "" },
        esc(&name),
        esc(&versions),
        esc(&profile),
        esc(&when)
    );
    if c.is_some() {
        let path = if report.reverse { "../" } else { "reverse/" };
        write!(body,r#"<a class="button primary" href="{path}{site_file}"><span aria-hidden="true">⇄</span> {}</a>"#,
            esc(lang.t("browser_swap"))).unwrap();
    }
    if let Some((path, other_version)) = report.suggestion {
        write!(
            body,
            r#"<a class="button primary" href="{root}{path}/{site_file}">{} · {} → {}</a>"#,
            lang.t("report_web_compare"),
            esc(&b.version),
            esc(other_version)
        )
        .unwrap();
    }
    let json = match (a, report.b.public) {
        (Some(_), _) => "comparison.json".to_owned(),
        (None, Some(record)) => format!("{root}v1/series/{}.json", record.id()),
        (None, None) => "series.json".to_owned(),
    };
    write!(
        body,
        r#"<a class="button" download href="{json}">↓ JSON</a>"#
    )
    .unwrap();
    if c.is_some() {
        write!(
            body,
            r#"<a class="button" download href="{}">↓ {} SVG</a>"#,
            image_name("comparison", default, lang),
            lang.t("report_web_card")
        )
        .unwrap();
    }
    let badge = if let (None, Some(record)) = (a, report.b.public) {
        format!(
            "{root}v1/badges/{}",
            image_name(&record.id(), Lang::En, lang)
        )
    } else {
        image_name("badge", default, lang)
    };
    write!(
        body,
        r#"<a class="button" download href="{badge}">↓ {}{}</a></div></header>"#,
        lang.t("report_web_badge"),
        if c.is_some() { " B" } else { "" }
    )
    .unwrap();
    if let Some(result) = c.filter(|result| !result.compatible) {
        write!(
            body,
            r#"<section class="notice warn"><h2>{}</h2>"#,
            lang.t("report_different")
        )
        .unwrap();
        for d in &result.differences {
            write!(
                body,
                "<p><code>{}</code> · {} ≠ {}</p>",
                esc(&d.field),
                esc(&d.base),
                esc(&d.candidate)
            )
            .unwrap();
        }
        body.push_str("</section>");
    }
    body.push_str(r#"<div class="board">"#);
    let separate = c.is_some_and(|c| !c.compatible);
    let class = if separate { "panel separate" } else { "panel" };
    write!(
        body,
        r#"<section class="{class}" id="metrics"><div class="head"><h2>{}</h2><p>{}</p></div>"#,
        lang.t("report_web_all"),
        lang.t("report_web_open_row")
    )
    .unwrap();
    if let Some(left) = a.filter(|_| separate) {
        write!(body,r#"<div class="metric fields"><span>{}</span><span><b class="badge">A</b>{}</span><span><b class="badge b">B</b>{}</span></div>"#,lang.t("report_metric"),esc(&left.version),esc(&b.version)).unwrap();
    } else if let Some(left) = a {
        write!(body,r#"<div class="metric fields"><span>{}</span><span><b class="badge">A</b>{}</span><span><b class="badge b">B</b>{}</span><span>{}</span><span><span class="sr">{}</span><span aria-hidden="true">Δ %</span></span></div>"#,lang.t("report_metric"),esc(&left.version),esc(&b.version),lang.t("report_change"),lang.t("report_relative")).unwrap();
    } else {
        write!(body,r#"<div class="metric fields single"><span>{}</span><span>{}</span><span>n</span></div>"#,lang.t("report_metric"),esc(&b.version)).unwrap();
    }
    let groups: &[(&str, &[M])] = &[
        (
            "report_group_install",
            &[M::Download, M::Installed, M::Services, M::Autoruns],
        ),
        (
            "report_group_launch_idle",
            &[M::Launch, M::Resident, M::Commit, M::Cpu, M::Read, M::Write],
        ),
        (
            "report_group_after_closing",
            &[
                M::ClosedResident,
                M::ClosedCommit,
                M::ClosedCpu,
                M::ClosedRead,
                M::ClosedWrite,
            ],
        ),
        (
            "report_group_after_uninstall",
            &[M::Program, M::User, M::Unknown],
        ),
    ];
    let visible = |m: &M| {
        if pilot {
            // Keep a missing observation visible, including a rejected idle
            // window. Other phases have no pilot measurement protocol.
            pilot::METRICS.contains(m)
        } else {
            a.into_iter()
                .chain([b])
                .any(|s| s.runs.iter().any(|r| r.metrics.contains_key(m)))
        }
    };
    for &(key, keys) in groups {
        if pilot && !keys.iter().any(visible) {
            continue;
        }
        write!(body, r#"<div class="group">{}</div>"#, lang.t(key)).unwrap();
        let mut displayed = false;
        for &m in keys.iter().filter(|m| visible(m)) {
            displayed = true;
            body.push_str(&row(m, a, b, c, lang));
        }
        if !displayed {
            write!(
                body,
                r#"<div class="note">{}</div>"#,
                lang.t("report_no_closed")
            )
            .unwrap();
        }
    }
    if pilot {
        if let Some(ranges) = c.and_then(|comparison| pilot::launch_ranges(comparison, lang)) {
            write!(body, r#"<div class="note"><b>{}</b></div>"#, esc(&ranges)).unwrap();
        }
        write!(
            body,
            r#"<div class="note">{}</div>"#,
            lang.t("report_pilot_summary")
        )
        .unwrap();
    }
    write!(
        body,
        r#"<div class="note">{}</div></section>"#,
        lang.t("report_scale_hint")
    )
    .unwrap();
    body.push_str(r#"<div class="inspector">"#);
    body.push_str(&phases::render(a, b, c, lang));
    body.push_str("</div></div>");
    if c.is_none_or(|result| result.compatible) {
        body.push_str(&trends::render(a, b, lang));
    }
    if synthetic {
        write!(
            body,
            r#"<p class="hint">{}</p>"#,
            lang.t("report_web_traces")
        )
        .unwrap();
    }
    if report.fixture {
        body.push_str(&plan_review(lang, report.top()));
    }
    body.push_str(&definitions::conditions(a, b, lang, public));
    if public || report.fixture {
        write!(
            body,
            r#"<section class="panel box"><h2>{}</h2>"#,
            lang.t("report_web_archive")
        )
        .unwrap();
        for (i, side) in report.a.into_iter().chain([report.b]).enumerate() {
            let mut label = format!("{} {}", esc(product(side.data)), esc(&side.data.version));
            let (id, file) = if let Some(record) = side.public.filter(|_| !pilot) {
                let id = record.id();
                if report.site.is_some() {
                    label = format!(r#"<a href="{root}runs/{id}/{site_file}">{label}</a>"#);
                }
                (
                    id.clone(),
                    format!(
                        "{root}{}series/{id}.json",
                        if report.site.is_some() { "v1/" } else { "" }
                    ),
                )
            } else {
                let n = if report.reverse { 2 - i } else { i + 1 };
                let id = side.public.map_or_else(|| side.data.id(), |p| p.id());
                (id, format!("{}v{n}.json", report.top()))
            };
            write!(body,r#"<div class="line"><b>{label}</b><code>{id}</code><a href="{file}" download>↓ JSON</a></div>"#).unwrap();
        }
        body.push_str("</section>");
    }
    if public {
        write!(
            body,
            r#"<p class="trail">{}</p>"#,
            lang.t("report_privacy_hint")
        )
        .unwrap();
    }
    page(&title, &body, lang, default, &nav, Some(&root))
}

fn row(m: M, a: Option<&Series>, b: &Series, c: Option<&Comparison>, lang: Lang) -> String {
    let left = a.map(|s| summarize(s, m));
    let right = summarize(b, m);
    let scale = visual::Scale::new(left.as_ref().and_then(|s| s.median), right.median);
    let cell = |s: &Stats, side: &str| {
        let text = value(m, s.median, false, lang);
        let bar = if let Some(v) = s
            .median
            .filter(|_| a.is_some() && c.is_some_and(|c| c.compatible))
        {
            let (start, width) = scale.bar(v, 100.);
            let signed = if scale.signed { " signed" } else { "" };
            format!(
                r#"<span class="meter {}{signed}" aria-hidden="true"><i style="margin-inline-start:{start:.2}%;width:{width:.2}%"></i></span>"#,
                if side == "right" { "next" } else { "" }
            )
        } else {
            String::new()
        };
        let side_name = if side == "left" { "A" } else { "B" };
        let label = if a.is_some() {
            format!(r#"<b class="sr">{side_name} </b>"#)
        } else {
            String::new()
        };
        format!(r#"<span class="{side}">{label}{bar}<span class="datum">{text}</span></span>"#)
    };
    let mut out = format!(
        r#"<details class="measurement" id="{}"><summary class="metric {}"><span>{}</span>"#,
        m.key(),
        if a.is_none() { "single" } else { "" },
        esc(m.title(lang))
    );
    if let Some(left) = &left {
        out.push_str(&cell(left, "left"))
    }
    out.push_str(&cell(&right, "right"));
    if let Some(c) = c.filter(|c| c.compatible) {
        let r = c.metrics.get(&m);
        let delta = r.and_then(|r| r.delta);
        let relative = r.map_or_else(|| "—".to_owned(), |r| phases::relative(r, lang));
        let overlap = if r.is_some_and(|r| r.ranges_overlap && r.delta != Some(0.)) {
            format!(
                r#"<small class="warning">{}</small>"#,
                esc(lang.t("browser_overlap"))
            )
        } else {
            String::new()
        };
        write!(out,
            r#"<span class="delta"><b class="sr">B − A </b>{}{overlap}</span><span class="mute">{relative}</span>"#,
            value(m, delta, true, lang)
        ).unwrap();
    } else if c.is_none() {
        write!(out, r#"<span><b class="sr">n=</b>{}</span>"#, right.n).unwrap()
    }
    write!(
        out,
        r#"</summary><div class="expanded" id="detail-{m}"><p>{}</p><p><code>{m}</code> · {}</p>"#,
        if pilot::is_view(b) {
            pilot::definition(m, lang)
        } else {
            definitions::definition(m, lang)
        },
        definitions::unit(m, lang)
    )
    .unwrap();
    if let Some(r) = c.and_then(|c| c.metrics.get(&m))
        && r.ranges_overlap
        && r.delta != Some(0.)
    {
        write!(out, "<p>{}</p>", lang.t("report_overlap")).unwrap();
    }
    out.push_str(r#"<div class="raw">"#);
    if let (Some(a), Some(left)) = (a, left) {
        out.push_str(&raw(a, m, &left, lang))
    }
    out.push_str(&raw(b, m, &right, lang));
    out.push_str("</div></div></details>");
    out
}

fn raw(s: &Series, m: M, stats: &Stats, lang: Lang) -> String {
    let pilot = pilot::is_view(s);
    let mut out = format!(
        r#"<div><b>{} · n={}/{}</b><p>min–max &nbsp; {} – {}</p>"#,
        esc(&s.version),
        stats.n,
        s.runs.len(),
        value(m, stats.min.map(|x| x as f64), false, lang),
        value(m, stats.max.map(|x| x as f64), false, lang)
    );
    if !stats.eligible {
        write!(
            out,
            "<p>{}</p>",
            lang.t(if pilot {
                "report_web_short"
            } else {
                "report_experimental"
            })
        )
        .unwrap()
    }
    for (index, t) in s.runs.iter().enumerate() {
        let raw = t
            .metrics
            .get(&m)
            .copied()
            .flatten()
            .map(|n| n.to_string())
            .unwrap_or_else(|| lang.t("report_not_measured").to_string());
        if pilot {
            write!(
                out,
                r#"<div class="line"><span>{} {}</span><b>{raw}</b></div>"#,
                lang.t("report_trial"),
                index + 1
            )
            .unwrap();
        } else {
            write!(out,r#"<div class="line"><div><code>{}</code><br><small class="sub">{} {}</small></div><b>{raw}</b></div>"#,esc(&t.run_id),lang.t(&format!("status_{}",t.status.key())),esc(&t.issues.join(", "))).unwrap();
        }
    }
    out.push_str("</div>");
    out
}

fn plan_review(lang: Lang, root: &str) -> String {
    let p = pack::Plan::parse(DEMO_PLAN).expect("checked embedded plan");
    let mut out = format!(
        r#"<section class="panel" id="studio"><div class="head flex"><h2>Studio · {}</h2><span class="tag demo">{}</span></div><div class="content">"#,
        lang.t("report_review"),
        lang.t("report_demo_blocked")
    );
    write!(out, "<p>{}</p>", lang.t("report_web_demo_plan")).unwrap();
    for e in p.entries {
        let status = match e.decision {
            pack::Decision::Include => lang.t("report_included"),
            pack::Decision::Exclude => lang.t("report_excluded"),
            pack::Decision::Review => lang.t("report_decide"),
        };
        write!(out,r#"<div class="line"><code>{}</code><div><b>{}</b></div><span class="tag {}">{status}</span></div>"#,e.evidence_id,esc(&e.target),if e.decision==pack::Decision::Review{"demo"}else{""}).unwrap();
    }
    write!(out,r#"</div><div class="note"><p>{}</p><div class="linkrow"><a class="button primary" href="{root}plan-exclude.json" download>{}</a><a class="button" href="{root}plan-include.json" download>{}</a><a class="button" href="{root}plan.json" download>{}</a></div></div></section>"#,
        lang.t("report_choose"),
        lang.t("report_exclude"),lang.t("report_include"),lang.t("report_plan")).unwrap();
    out
}

pub fn verification(v: &pack::Verification, lang: Lang, default: Lang) -> String {
    let title = lang.t("report_verification");
    let mut body = format!(
        r#"<header class="top"><h1>{title}</h1><span class="tag demo">{}</span></header><section class="panel"><div class="head"><code>SHA-256 · {}</code></div><div class="content">"#,
        lang.t(&format!("status_{}", v.status)),
        esc(&v.sha256)
    );
    for c in &v.checks {
        write!(body,r#"<div class="line"><div><b>{}</b><p>{}</p></div><span>{}</span> <code>{}</code></div>"#,lang.t(&format!("check_{}",c.id)),if c.status=="pending"{lang.t("check_waiting").to_owned()}else if c.status=="passed"{String::new()}else{esc(&c.message)},format_args!("{} · {}",lang.t(&format!("status_{}",c.status)),esc(&c.status)),c.exit_code.map(|n|n.to_string()).unwrap_or_default()).unwrap();
    }
    body.push_str("</div></section>");
    page(title, &body, lang, default, "", None)
}
