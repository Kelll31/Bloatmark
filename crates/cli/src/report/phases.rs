//! Native radio buttons select phases without scripts. Print reveals all five.
use super::{
    Comparison, Lang, M, Series, Stats, Unit, decimal, esc, product, summarize, value, visual,
};
use std::fmt::Write as _;

const PHASES: [(&str, M, &[M], &str); 5] = [
    ("download", M::Download, &[], "browser_installer_hint"),
    (
        "install",
        M::Installed,
        &[M::Services, M::Autoruns],
        "browser_storage_hint",
    ),
    (
        "running",
        M::Resident,
        &[M::Commit, M::Cpu, M::Launch],
        "report_web_process",
    ),
    (
        "closed",
        M::ClosedResident,
        &[M::ClosedCommit, M::ClosedCpu],
        "browser_closed_hint",
    ),
    (
        "uninstall",
        M::Program,
        &[M::User, M::Unknown],
        "browser_uninstall_hint",
    ),
];

pub fn render(
    base: Option<&Series>,
    candidate: &Series,
    c: Option<&Comparison>,
    lang: Lang,
) -> String {
    let pilot = bloatmark_core::pilot::is_view(candidate);
    let mut html = format!(
        r#"<fieldset class="phases"><legend class="sr">{}</legend><div class="phase-grid">"#,
        esc(lang.t("browser_phase"))
    );
    for (phase, _, _, _) in PHASES {
        let checked = if phase == "running" { " checked" } else { "" };
        write!(html,r#"<input class="sr" name="phase" id="phase-{phase}" type="radio" aria-controls="panel-{phase}"{checked}><label for="phase-{phase}">{}</label>"#,
            esc(lang.t(&format!("browser_{phase}")))).unwrap();
    }
    for (phase, m, others, hint) in PHASES {
        let name = esc(lang.t(&format!("browser_{phase}")));
        let title = esc(m.title(lang));
        write!(
            html,
            r#"<section id="panel-{phase}" class="scene"><div class="flex">
<h2><span class="print-only">{name} · </span>{title}</h2>"#
        )
        .unwrap();
        if pilot && matches!(m, M::ClosedResident | M::Program) {
            write!(
                html,
                r#"</div><p class="note">{}</p></section>"#,
                lang.t("report_pilot_omitted")
            )
            .unwrap();
            continue;
        }
        if let Some(row) = c.filter(|r| r.compatible).and_then(|r| r.metrics.get(&m)) {
            if let Some(delta) = row.delta {
                let rel = relative(row, lang);
                let warning = if row.ranges_overlap && delta != 0. {
                    format!(
                        r#"<span class="warning">{}</span>"#,
                        esc(lang.t("browser_overlap"))
                    )
                } else {
                    String::new()
                };
                write!(
                    html,
                    r#"<div class="change"><span>{}</span> <b>{}</b> {rel} {warning}</div>"#,
                    lang.t("report_web_sides"),
                    value(m, Some(delta), true, lang)
                )
                .unwrap();
            } else {
                write!(
                    html,
                    r#"<p class="warning">{}</p>"#,
                    lang.t("report_web_short")
                )
                .unwrap();
            }
        }
        let (others, hint) = if pilot {
            match m {
                M::Download => (others, "report_pilot_download"),
                M::Installed => (&[][..], "report_pilot_install"),
                M::Resident => (others, "report_pilot_window"),
                _ => (others, hint),
            }
        } else {
            (others, hint)
        };
        html.push_str(r#"</div><div class="readings">"#);
        if let Some(a) = base {
            reading(&mut html, a, Some("A"), m, others, lang);
        }
        reading(&mut html, candidate, base.map(|_| "B"), m, others, lang);
        write!(html, r#"</div><p class="hint">{}</p>"#, esc(lang.t(hint))).unwrap();
        if matches!(m, M::Resident | M::ClosedResident) {
            let present = base
                .into_iter()
                .chain([candidate])
                .any(|s| summarize(s, m).median.is_some());
            if present {
                write!(
                    html,
                    r#"<p class="hint">{}</p>"#,
                    lang.t("report_web_scale")
                )
                .unwrap();
            } else if m == M::ClosedResident {
                write!(
                    html,
                    r#"<p class="hint">{}</p>"#,
                    lang.t("report_no_closed")
                )
                .unwrap();
            }
        }
        html.push_str("</section>");
    }
    html.push_str("</div></fieldset>");
    if let Some(result) = c.filter(|r| r.compatible) {
        largest(&mut html, result, lang);
    }
    html
}

fn reading(html: &mut String, s: &Series, side: Option<&str>, m: M, others: &[M], lang: Lang) {
    let stats = summarize(s, m);
    let next = if side == Some("A") { "" } else { " b" };
    let badge = side.map_or_else(String::new, |letter| {
        format!(r#"<b class="badge{next}">{letter}</b>"#)
    });
    let image = if matches!(m, M::Resident | M::ClosedResident) {
        visual::fish(stats.median)
    } else {
        String::new()
    };
    let reading = if let Some(n) = stats.median {
        let text = value(m, Some(n), false, lang);
        let (number, unit) = text.split_once(' ').unwrap_or((&text, ""));
        let size = match number.chars().count() {
            0..=3 => "usual",
            4..=5 => "medium",
            _ => "long",
        };
        format!(r#"<strong class="big {size}">{number} <span>{unit}</span></strong>"#)
    } else {
        format!(
            r#"<strong class="empty">{}</strong>"#,
            lang.t("report_not_measured")
        )
    };
    write!(
        html,
        r#"<article class="reading{next}"><div class="observed"><div>
<h3>{badge}{} <span class="version">{}</span></h3>{reading}
<p class="sample">{}</p></div>{image}</div>"#,
        esc(product(s)),
        esc(&s.version),
        range(m, &stats, s.runs.len(), lang)
    )
    .unwrap();
    if !others.is_empty() {
        html.push_str(r#"<dl class="facts">"#);
        for &key in others {
            let n = summarize(s, key).median;
            let number = n.map_or_else(
                || lang.t("report_not_measured").to_string(),
                |_| value(key, n, false, lang),
            );
            write!(
                html,
                r#"<div><dt>{}</dt><dd>{number}</dd></div>"#,
                esc(key.title(lang))
            )
            .unwrap();
        }
        html.push_str("</dl>");
    }
    html.push_str("</article>");
}

fn range(m: M, s: &Stats, total: usize, lang: Lang) -> String {
    let mut text = format!("n={}/{total}", s.n);
    if let (Some(lo), Some(hi)) = (s.min, s.max) {
        let min = value(m, Some(lo as f64), false, lang);
        let max = value(m, Some(hi as f64), false, lang);
        let first = match (min.split_once(' '), max.split_once(' ')) {
            (Some((number, u1)), Some((_, u2))) if u1 == u2 => number,
            _ => &min,
        };
        write!(
            text,
            r#" · {}<br>min–max <span>{first}–{max}</span>"#,
            lang.t("report_web_median")
        )
        .unwrap();
    }
    if !s.eligible && s.n < 3 && s.n > 0 {
        write!(
            text,
            r#"<br><span class="warning">{}</span>"#,
            esc(&lang.render("browser_trial_short", &[("n", &s.n.to_string())]))
        )
        .unwrap();
    }
    text
}

pub fn relative(row: &bloatmark_core::ComparisonRow, lang: Lang) -> String {
    // Match the native table. CPU already has its percentage-point change
    // in the adjacent column. Keep the ratio available in comparison JSON.
    if row.unit == Unit::BasisPoints {
        "—".into()
    } else if let Some(p) = row.percent {
        format!("{}{}%", if p > 0. { "+" } else { "" }, decimal(p, lang))
    } else if matches!(row.change, bloatmark_core::Change::Appeared) {
        lang.t("report_new").into()
    } else if row.delta == Some(0.) {
        lang.t("report_same").into()
    } else {
        "—".into()
    }
}

fn largest(html: &mut String, c: &Comparison, lang: Lang) {
    let largest = c
        .metrics
        .iter()
        .filter(|(m, _)| m.unit() != Unit::BasisPoints)
        .filter_map(|(&m, row)| Some((m, row, row.percent?)))
        .max_by(|a, b| a.2.abs().total_cmp(&b.2.abs()).then_with(|| b.0.cmp(&a.0)));
    if let Some((m, row, _)) = largest.filter(|(_, _, p)| *p != 0.) {
        let overlap = if row.ranges_overlap {
            format!(r#"<p class="warning">{}</p>"#, lang.t("report_overlap"))
        } else {
            String::new()
        };
        write!(
            html,
            r##"<aside class="notable"><div><p class="kicker">{}</p>
<a href="#detail-{}"><b>{}</b> · {} · {}</a>{overlap}</div><p class="hint">{}</p></aside>"##,
            esc(lang.t("browser_largest")),
            m.key(),
            esc(m.title(lang)),
            value(m, row.delta, true, lang),
            relative(row, lang),
            esc(lang.t("browser_rank_rule"))
        )
        .unwrap();
    }
}
