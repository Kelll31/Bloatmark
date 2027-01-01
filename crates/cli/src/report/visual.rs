//! Self-contained, static SVG exports. All values are derived from the same
//! observations as the HTML view. No font downloads or external references.
use super::style::color;
use super::{Comparison, Kind, M, Series, date, esc, product, summarize, value};
use bloatmark_i18n::Lang;
use std::fmt::Write as _;

const WORDMARK: &str = include_str!("../../../../assets/brand/puff-on-dark.svg");
const SVG_NS: &str = r#" xmlns="http://www.w3.org/2000/svg""#;

pub fn logo() -> String {
    WORDMARK
        .replace(SVG_NS, "")
        .replace("Bloatmark-Soft-04-Puff", "Bloatmark")
        .replace(color("invariant", "cream"), "currentColor")
}

/// The containing HTML element has already labelled the measurement.
pub fn fish(bytes: Option<f64>) -> String {
    let svg = bloatmark_puff::frame(bytes.map(|n| n / 1_048_576.), 0., true);
    if svg.is_empty() {
        return svg;
    }
    format!(
        r#"<div class="fish" aria-hidden="true">{}</div>"#,
        svg.replace(SVG_NS, "")
    )
}

fn mark(x: u16, y: u16, width: u16, height: u16) -> String {
    let text = color("dark", "text");
    logo().replace(
        r#"width="736" height="200""#,
        &format!(r##"x="{x}" y="{y}" width="{width}" height="{height}" color="{text}""##),
    )
}

fn measurement(median: Option<f64>, lang: Lang) -> String {
    median.map_or_else(
        || esc(lang.t("report_not_measured")),
        |v| esc(&value(M::Installed, Some(v), false, lang)),
    )
}

pub fn badge(series: &Series, lang: Lang) -> String {
    let [bg, text, gold] = ["bg", "text", "gold"].map(|role| color("dark", role));
    let pilot = bloatmark_core::pilot::is_view(series);
    let origin = if series.kind == Kind::Synthetic {
        "DEMO".to_owned()
    } else if pilot {
        esc(lang.t("report_pilot_short"))
    } else {
        esc(&lang.t("report_local").to_uppercase())
    };
    let observed = measurement(summarize(series, M::Installed).median, lang);
    let metric = esc(lang.t("report_web_installed"));
    let label = format!(
        "{origin} · {} {} · {metric} {observed}",
        esc(product(series)),
        esc(&series.version)
    );
    let right = if pilot {
        format!("7-Zip {} · {metric} {observed}", esc(&series.version))
    } else {
        format!("{metric} {observed}")
    };
    let width = 128 + (origin.chars().count() + right.chars().count()) * 8 + 34;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="34" viewBox="0 0 {width} 34" role="img" aria-label="Bloatmark · {label}">
<title>Bloatmark · {label}</title><rect width="{width}" height="34" rx="5" fill="{bg}"/>{}
<g font-family="Inter,Segoe UI,sans-serif" font-size="12" font-weight="700">
<text x="121" y="21" fill="{gold}">{origin}</text>
<text x="{}" y="21" text-anchor="end" fill="{text}">{right}</text></g></svg>"##,
        mark(6, 3, 101, 28),
        width - 12
    )
}

// Extremely long or adversarial version/profile IDs must never run into
// a neighbouring column. Full strings remain available in the linked result.
fn short(s: &str, limit: usize) -> String {
    if s.chars().count() > limit {
        format!("{}…", esc(&s.chars().take(limit - 1).collect::<String>()))
    } else {
        esc(s)
    }
}

pub fn card(
    a: &Series,
    b: &Series,
    c: &Comparison,
    lang: Lang,
    dates: [Option<&str>; 2],
) -> String {
    let metric = M::Installed;
    let row = &c.metrics[&metric];
    let origin = super::origin(Some(a), b, lang);
    let heading = if a.app_id == b.app_id {
        short(product(b), 19)
    } else {
        format!("{} → {}", short(product(a), 8), short(product(b), 8))
    };
    let title = esc(metric.title(lang));
    let change = esc(&value(metric, row.delta, true, lang));
    let qualifier = if !c.compatible {
        esc(lang.t("report_different"))
    } else if row.delta.is_none() {
        esc(lang.t("report_web_short"))
    } else {
        let mut result = esc(&super::phases::relative(row, lang));
        if row.ranges_overlap && row.delta != Some(0.) {
            write!(result, " · {}", esc(lang.t("browser_overlap"))).unwrap();
        }
        result
    };
    let [bg, text, gold, edge, muted, bar] =
        ["bg", "text", "gold", "edge", "muted", "bar"].map(|role| color("dark", role));
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630" role="img" lang="{}">
<title>Bloatmark · {} · {} {} → {} {} · {title}</title>
<rect width="1200" height="630" fill="{bg}"/>{}
<g font-family="Inter,Segoe UI,sans-serif" fill="{text}">
<text x="1144" y="68" text-anchor="end" fill="{gold}" font-size="24" font-weight="700">{}</text>
<path d="M56 108H1144 M56 505H1144" stroke="{edge}" stroke-width="2"/>
<text x="56" y="190" font-family="Inter,Segoe UI,sans-serif" font-size="60" font-weight="700">{heading}</text>
<text x="56" y="236" fill="{muted}" font-size="28">{title}</text>"##,
        lang.code(),
        esc(origin),
        esc(product(a)),
        esc(&a.version),
        esc(product(b)),
        esc(&b.version),
        mark(48, 22, 222, 60),
        esc(origin)
    );
    if row.delta.is_some() {
        write!(svg,r##"<text x="1144" y="190" text-anchor="end" font-size="58" font-weight="700" fill="{gold}">{change}</text>"##).unwrap();
    }
    write!(svg,r##"<text x="1144" y="{}" text-anchor="end" font-size="{}" fill="{muted}">{qualifier}</text>"##,
        if row.delta.is_some(){236}else{228},if row.delta.is_some(){26}else{18}).unwrap();
    let scale = Scale::new(row.base.median, row.candidate.median);
    for (i, (side, s, stats, ink)) in [
        ("A", a, &row.base, color("dark", "blue")),
        ("B", b, &row.candidate, color("dark", "sea")),
    ]
    .into_iter()
    .enumerate()
    {
        let center = 320 + i * 105;
        let y = center + 10;
        let size = measurement(stats.median, lang);
        write!(
            svg,
            r##"<rect x="56" y="{}" width="46" height="46" rx="5" fill="{ink}"/>
<text x="79" y="{}" text-anchor="middle" fill="{bg}" font-weight="700" font-size="23">{side}</text>
<text x="124" y="{y}" font-family="DM Mono,Consolas,monospace" font-size="27">{}</text>
<text x="1144" y="{y}" text-anchor="end" font-size="29" font-weight="700">{size}</text>"##,
            center - 23,
            center + 8,
            short(&s.version, 10)
        )
        .unwrap();
        if let Some(n) = stats.median.filter(|_| c.compatible) {
            let (start, width) = scale.bar(n, 585.);
            let start = 312. + start;
            write!(svg,r##"<rect x="312" y="{0}" width="585" height="22" rx="5" fill="{bar}"/><rect x="{start:.3}" y="{0}" width="{width:.3}" height="22" rx="5" fill="{ink}"/>"##,center-11).unwrap();
            if scale.signed {
                write!(
                    svg,
                    r##"<path d="M604.5 {}v32" stroke="{text}" stroke-width="2"/>"##,
                    center - 16
                )
                .unwrap();
            }
        }
        let foot = 552 + 41 * i;
        write!(
            svg,
            r##"<g font-family="DM Mono,Consolas,monospace" font-size="21" fill="{muted}">
<text x="66" y="{foot}" font-weight="700" fill="{ink}">{side}</text>
<text x="124" y="{foot}">{}</text><text x="535" y="{foot}">{}</text>
<text x="798" y="{foot}">{}</text><text x="1144" y="{foot}" text-anchor="end">n={}/{}</text></g>"##,
            short(&s.environment.lab_profile, 28),
            short(&s.environment.method_id, 18),
            esc(&date(dates[i], lang)),
            stats.n,
            s.runs.len()
        )
        .unwrap();
    }
    svg.push_str("</g></svg>");
    svg
}

/// A net change in allocated disk space can be negative. Give the two
/// directions equal room on a shared axis if either observation is negative.
pub(super) struct Scale {
    pub signed: bool,
    max: f64,
}

impl Scale {
    pub fn new(a: Option<f64>, b: Option<f64>) -> Self {
        let values = [a, b].into_iter().flatten();
        Self {
            signed: values.clone().any(|v| v < 0.),
            max: values.map(f64::abs).fold(0., f64::max),
        }
    }
    pub fn bar(&self, n: f64, extent: f64) -> (f64, f64) {
        let zero = if self.signed { extent / 2. } else { 0. };
        let width = if self.max == 0. {
            0.
        } else {
            (extent - zero) * n.abs() / self.max
        };
        (if n < 0. { zero - width } else { zero }, width)
    }
}

#[cfg(test)]
mod tests {
    use super::super::summary;
    use super::*;

    #[test]
    fn text_summary_marks_overlapping_changes_with_both_ranges() {
        let fixture = |data: &[u8], values: [i64; 3]| {
            let mut s = Series::parse_demo(data).unwrap();
            for (run, v) in s.runs.iter_mut().zip(values.iter().cycle()) {
                run.metrics.insert(M::Launch, Some(*v));
            }
            s
        };
        let a = fixture(bloatmark_core::DEMO_A, [700, 3400, 6700]);
        let b = fixture(bloatmark_core::DEMO_B, [680, 690, 730]);
        let text = summary(&bloatmark_core::compare(&a, &b), Lang::En);
        let line = |m: M| {
            text.lines()
                .find(|l| l.starts_with(m.title(Lang::En)))
                .unwrap()
        };
        let launch = line(M::Launch);
        assert!(launch.contains("Ranges overlap"), "{launch}");
        assert!(launch.contains("700 ms–6700 ms"), "{launch}");
        assert!(launch.contains("680 ms–730 ms"), "{launch}");
        assert!(!line(M::Installed).contains("overlap"));
    }

    #[test]
    fn small_sizes_remain_distinct_on_cards_badges_and_in_tables() {
        fn fixture(data: &[u8], bytes: i64) -> Series {
            let mut s = Series::parse_demo(data).unwrap();
            for run in &mut s.runs {
                run.metrics.insert(M::Installed, Some(bytes));
            }
            s
        }
        let a = fixture(bloatmark_core::DEMO_A, 2_003_456);
        let b = fixture(bloatmark_core::DEMO_B, 2_006_528);
        let result = bloatmark_core::compare(&a, &b);
        for &lang in Lang::all() {
            let point = lang.t("report_decimal_separator");
            let svg = card(&a, &b, &result, lang, [None, None]);
            for (s, digits) in [(&a, "911"), (&b, "914")] {
                let expected = format!("1{point}{digits} MiB");
                assert!(svg.contains(&expected));
                assert!(badge(s, lang).contains(&expected));
                assert_eq!(
                    value(M::Download, summarize(s, M::Installed).median, false, lang),
                    expected
                );
            }
            assert!(svg.contains("+3 KiB"));
            assert_eq!(
                value(M::Installed, Some(-1025.), true, lang),
                format!("-1{point}001 KiB")
            );
        }
    }

    #[test]
    fn signed_allocations_keep_a_common_zero() {
        let scale = Scale::new(Some(-20.), Some(40.));
        assert_eq!(scale.bar(-20., 100.), (25., 25.));
        assert_eq!(scale.bar(40., 100.), (50., 50.));
        let scale = Scale::new(None, Some(0.));
        assert_eq!(scale.bar(0., 100.), (0., 0.));
    }
}
