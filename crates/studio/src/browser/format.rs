use super::model::{MIB, Record};
use bloatmark_core::{Change, ComparisonRow, Metric, Unit};
use bloatmark_i18n::Lang;

/// Display strings never participate in ordering, eligibility or deltas.
pub(super) fn number(value: f64, lang: Lang, sign: bool) -> String {
    let mut result = if value != 0. && !(0.005..100_000.).contains(&value.abs()) {
        format!("{value:.2e}")
    } else {
        format!("{value:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };
    if sign && value > 0. {
        result.insert(0, '+');
    }
    let separator = lang.t("studio_decimal_separator");
    if separator != "." {
        result = result.replace('.', separator);
    }
    result
}

pub(super) fn parts(k: Metric, value: f64, lang: Lang, delta: bool) -> (String, &'static str) {
    let (n, unit) = match k.unit() {
        Unit::Bytes if value.abs() >= MIB * 1024. => (value / (MIB * 1024.), "GiB"),
        Unit::Bytes if value == 0. || value.abs() >= MIB => (value / MIB, "MiB"),
        Unit::Bytes if value.abs() >= 1024. => (value / 1024., "KiB"),
        Unit::Bytes => (value, lang.t("studio_unit_byte").trim()),
        Unit::Milliseconds => (value, lang.t("studio_unit_ms").trim()),
        Unit::Count => (value, ""),
        Unit::BasisPoints if delta => (value / 100., lang.t("studio_unit_pp").trim()),
        Unit::BasisPoints => (value / 100., "%"),
    };
    // At two decimals a 3 KiB change can disappear between two 1.91 MiB
    // installers. Keep an extra decimal on small MiB values. Deltas below
    // 1 MiB already use KiB (or bytes) above, including negative deltas.
    let display = if (k.unit() == Unit::BasisPoints && value.fract() != 0.)
        || (unit == "MiB" && n.abs() < 10. && n.fract() != 0.)
    {
        let n = if delta && value > 0. {
            format!("+{n:.3}")
        } else {
            format!("{n:.3}")
        };
        n.replace('.', lang.t("studio_decimal_separator"))
    } else if k.unit() == Unit::BasisPoints && !delta {
        format!("{n:.2}").replace('.', lang.t("studio_decimal_separator"))
    } else {
        number(n, lang, delta)
    };
    (display, unit)
}

pub(super) fn display(k: Metric, value: Option<f64>, lang: Lang, delta: bool) -> String {
    let Some(value) = value else {
        return "—".into();
    };
    let (n, unit) = parts(k, value, lang, delta);
    if matches!(unit, "" | "%") {
        format!("{n}{unit}")
    } else {
        format!("{n} {unit}")
    }
}

pub(super) fn range(record: &Record, k: Metric, lang: Lang) -> String {
    let stats = &record.stats[&k];
    match (stats.min, stats.max) {
        (Some(a), Some(b)) if a != b => {
            let (left, lu) = parts(k, a as f64, lang, false);
            let (right, ru) = parts(k, b as f64, lang, false);
            if lu == ru {
                format!(
                    "{left}–{right}{}{}",
                    if matches!(lu, "" | "%") { "" } else { " " },
                    lu
                )
            } else {
                format!("{left} {lu} – {right} {ru}")
            }
        }
        _ => display(k, stats.median, lang, false),
    }
}

pub(super) fn relative(row: &ComparisonRow, lang: Lang) -> String {
    match row.change {
        Change::Appeared => lang.t("browser_added").into(),
        Change::Unchanged => lang.t("browser_unchanged").into(),
        Change::Insufficient | Change::Incompatible => String::new(),
        _ if row.unit == Unit::BasisPoints => String::new(),
        _ => row
            .percent
            .map_or_else(String::new, |v| format!("{}%", number(v, lang, true))),
    }
}

pub(super) fn date(record: &Record, lang: Lang) -> String {
    let Some(d) = record.series.date.as_deref() else {
        return lang.t("report_undated").into();
    };
    match lang.code() {
        "ru" => format!("{}.{}.{}", &d[8..], &d[5..7], &d[..4]),
        "es" => format!("{}/{}/{}", &d[8..], &d[5..7], &d[..4]),
        _ => d.to_owned(),
    }
}

pub(super) fn short(k: Metric, lang: Lang) -> &'static str {
    match k {
        Metric::Resident => lang.t("browser_idle_ram"),
        Metric::Commit => lang.t("browser_commit_short"),
        Metric::Installed => lang.t("browser_allocated"),
        Metric::Program => lang.t("browser_residue"),
        Metric::ClosedResident => lang.t("browser_after_close"),
        Metric::Cpu => lang.t("browser_idle_cpu"),
        Metric::Download => lang.t("browser_download"),
        _ => k.title(lang),
    }
}

pub(super) fn caption(k: Metric, lang: Lang) -> &'static str {
    match k {
        Metric::Resident => lang.t("browser_physical"),
        Metric::Installed => lang.t("browser_install_caption"),
        Metric::Program => lang.t("browser_program"),
        Metric::ClosedResident => lang.t("browser_closed_ram"),
        Metric::Cpu => lang.t("browser_cpu"),
        _ => k.title(lang),
    }
}

pub(super) fn definition(k: Metric, lang: Lang, pilot: bool) -> &'static str {
    use Metric::*;
    if pilot {
        return bloatmark_core::pilot::definition(k, lang);
    }
    lang.t(match k {
        Download => "report_def_download",
        Installed => "report_def_install",
        Launch => "report_def_launch",
        Commit | ClosedCommit => "report_def_commit",
        Resident | ClosedResident => "report_def_ws",
        Cpu | ClosedCpu => "report_def_cpu",
        Read | Write | ClosedRead | ClosedWrite => "report_def_io",
        Services => "report_def_services",
        Autoruns => "report_def_startup",
        Program => "report_def_program",
        User => "report_def_user",
        Unknown => "report_def_unknown",
    })
}

pub(super) fn source(k: Metric, lang: Lang, pilot: bool) -> &'static str {
    use Metric::*;
    if pilot {
        return match k {
            Download => "MSI · x64",
            Installed => r"C:\Program Files\7-Zip",
            Launch => "7zFM.exe · WM_NULL",
            _ => "7zFM.exe",
        };
    }
    lang.t(match k {
        Download => "browser_source_artifact",
        Installed | Program | User | Unknown => "browser_source_disk",
        Launch => "browser_source_launcher",
        Autoruns => "browser_source_startup",
        Services => "browser_source_service",
        _ => "browser_source_process",
    })
}

pub(super) fn unit(k: Metric, lang: Lang) -> &'static str {
    lang.t(match k.unit() {
        Unit::Bytes => "studio_unit_bytes",
        Unit::BasisPoints => "studio_unit_basis_points",
        Unit::Milliseconds => "studio_unit_milliseconds",
        Unit::Count => "studio_unit_count",
    })
}

pub(super) fn count(n: usize, total: usize, lang: Lang) -> String {
    lang.render(
        "browser_available",
        &[("n", &n.to_string()), ("total", &total.to_string())],
    )
}
