//! Render bounded, anonymous time series. Only one complete run per side is
//! shown. Each phase has its own clock and the line breaks at the boundary.
use super::{M, Series, decimal, esc, value};
use bloatmark_core::{Point, Status, Trace};
use bloatmark_i18n::Lang;
use std::fmt::Write as _;

fn example(s: &Series) -> Option<(usize, &str, &Trace)> {
    s.runs.iter().enumerate().find_map(|(i, r)| {
        if r.status == Status::Complete && r.issues.is_empty() {
            Some((i + 1, r.run_id.as_str(), r.trace.as_ref()?))
        } else {
            None
        }
    })
}

pub fn render(base: Option<&Series>, candidate: &Series, lang: Lang) -> String {
    let series = [base.and_then(example), example(candidate)];
    if series.iter().all(Option::is_none) {
        return String::new();
    }
    let mut html = format!(
        r#"<section class="panel" id="traces"><div class="head"><h2>{}</h2><p>{}</p><div class="linkrow">"#,
        lang.t("report_timelines"),
        lang.t("report_time_hint")
    );
    for (i, s) in series.iter().enumerate() {
        if let Some((n, id, _)) = s {
            let badge = if i == 0 { "A" } else { "B" };
            let class = if i == 0 { "" } else { "b" };
            write!(
                html,
                r#"<span>{} {} {n} · <code>{}</code></span>"#,
                if base.is_some() {
                    format!(r#"<b class="badge {class}">{badge}</b>"#)
                } else {
                    String::new()
                },
                lang.t("report_trial"),
                esc(id)
            )
            .unwrap();
        }
    }
    html.push_str(r#"</div></div><div class="content"><div class="chart-grid">"#);
    let ends = [0, 1].map(|j| {
        series
            .iter()
            .flatten()
            .filter_map(|(_, _, t)| {
                if j == 0 {
                    t.idle.last()
                } else {
                    t.closed.last()
                }
            })
            .map(|p| p.elapsed_ms)
            .max()
            .unwrap_or_default()
            .max(1)
    });
    for m in [M::Resident, M::Commit, M::Cpu] {
        let get = |p: &Point| match m {
            M::Resident => p.private_ws_bytes,
            M::Commit => p.private_commit_bytes,
            _ => p.cpu_bp,
        };
        let peak = series
            .iter()
            .flatten()
            .flat_map(|(_, _, trace)| trace.idle.iter().chain(&trace.closed))
            .map(get)
            .max()
            .unwrap_or_default();
        let top = peak.max(1);
        let title = esc(m.title(lang));
        let peak_label = value(m, Some(peak as f64), false, lang);
        write!(html,r#"<figure><div class="flex"><h3>{title}</h3><span class="hint">{} {peak_label}</span></div>
        <svg viewBox="0 0 640 112" role="img" aria-label="{title}" >
        <path stroke="var(--line)" fill="none" d="M5 8H635M5 44H635M5 80H635M320 4V83"/>"#,lang.t("report_peak")).unwrap();
        for (i, s) in series.iter().enumerate() {
            let Some((_, _, trace)) = s else { continue };
            let (ink, dash) = if i == 0 {
                ("var(--blue)", "6 3")
            } else {
                ("var(--sea)", "none")
            };
            for (j, window) in [&trace.idle, &trace.closed].into_iter().enumerate() {
                if window.is_empty() {
                    continue;
                }
                let offset = if j == 0 { 5. } else { 325. };
                let width = 310.;
                let mut points = String::new();
                for p in window {
                    let x = offset + width * p.elapsed_ms as f64 / ends[j] as f64;
                    let y = 80. - 72. * get(p) as f64 / top as f64;
                    write!(points, "{x:.2},{y:.2} ").unwrap();
                }
                write!(html,r#"<polyline fill="none" stroke="{ink}" stroke-width="2.6" stroke-dasharray="{dash}" points="{points}"/>"#).unwrap();
            }
        }
        let seconds = |j: usize| decimal(ends[j] as f64 / 1000., lang);
        write!(html,r#"<g fill="var(--muted)" font-size="20" text-anchor="middle"><text x="160" y="103">{} · {} s</text><text x="480" y="103">{} · {} s</text></g></svg></figure>"#,lang.t("report_open"),seconds(0),lang.t("report_closed"),seconds(1)).unwrap();
    }
    html.push_str("</div>");
    for (i, s) in series.iter().enumerate() {
        let Some((n, id, trace)) = s else { continue };
        let prefix = match (base.is_some(), i) {
            (true, 0) => "A · ",
            (true, _) => "B · ",
            _ => "",
        };
        write!(
            html,
            r#"<details class="samples"><summary>{prefix}{} · {} {n}</summary>
<p><code>{}</code></p><p class="hint">{}. {}.</p>"#,
            esc(lang.t("browser_show_samples")),
            lang.t("report_trial"),
            esc(id),
            lang.t("report_web_samples_raw"),
            lang.t("report_web_time_axis")
        )
        .unwrap();
        for (window, label, metrics) in [
            (
                &trace.idle,
                lang.t("report_open"),
                [M::Resident, M::Commit, M::Cpu],
            ),
            (
                &trace.closed,
                lang.t("report_closed"),
                [M::ClosedResident, M::ClosedCommit, M::ClosedCpu],
            ),
        ] {
            write!(
                html,
                r#"<table><caption>{prefix}{label} · n={}</caption><thead><tr>
<th scope="col">{} (ms)</th><th scope="col">{} (B)</th>
<th scope="col">{} (B)</th><th scope="col">{} (bp)</th></tr></thead><tbody>"#,
                window.len(),
                esc(lang.t("browser_elapsed")),
                esc(metrics[0].title(lang)),
                esc(metrics[1].title(lang)),
                esc(metrics[2].title(lang))
            )
            .unwrap();
            for p in window {
                write!(
                    html,
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    p.elapsed_ms, p.private_ws_bytes, p.private_commit_bytes, p.cpu_bp
                )
                .unwrap();
            }
            html.push_str("</tbody></table>");
        }
        html.push_str("</details>");
    }
    html.push_str("</div></section>");
    html
}
