use super::{M, Series, Unit, esc};
use bloatmark_i18n::Lang;
use std::fmt::Write as _;

pub fn unit(m: M, lang: Lang) -> &'static str {
    match m.unit() {
        Unit::Bytes => lang.t("report_bytes"),
        Unit::BasisPoints => lang.t("report_points"),
        Unit::Milliseconds => lang.t("report_milliseconds"),
        Unit::Count => lang.t("report_registrations"),
    }
}

pub fn definition(m: M, lang: Lang) -> &'static str {
    match m {
        M::Download => lang.t("report_def_download"),
        M::Installed => lang.t("report_def_install"),
        M::Launch => lang.t("report_def_launch"),
        M::Commit | M::ClosedCommit => lang.t("report_def_commit"),
        M::Resident | M::ClosedResident => lang.t("report_def_ws"),
        M::Cpu | M::ClosedCpu => lang.t("report_def_cpu"),
        M::Read | M::Write | M::ClosedRead | M::ClosedWrite => lang.t("report_def_io"),
        M::Services => lang.t("report_def_services"),
        M::Autoruns => lang.t("report_def_startup"),
        M::Program => lang.t("report_def_program"),
        M::User => lang.t("report_def_user"),
        M::Unknown => lang.t("report_def_unknown"),
    }
}

pub fn method(lang: Lang) -> String {
    let mut html = String::from("<dl>");
    for m in M::ALL {
        write!(
            html,
            "<dt>{} · <code>{m}</code> · {}</dt><dd>{}</dd>",
            m.title(lang),
            unit(m, lang),
            definition(m, lang)
        )
        .unwrap()
    }
    html.push_str("</dl>");
    html
}

pub fn conditions(a: Option<&Series>, b: &Series, lang: Lang, public: bool) -> String {
    let pilot = bloatmark_core::pilot::is_view(b);
    let mut out = format!(
        r#"<section id="method" class="panel"><div class="head"><h2>{}</h2></div><div class="content">
        <p>{}</p><p>{}</p>"#,
        lang.t("report_evidence"),
        lang.t(if pilot {
            "report_pilot_runs"
        } else {
            "report_aggregation"
        }),
        lang.t("report_formula")
    );
    if pilot {
        for key in ["report_pilot_window", "report_pilot_scope"] {
            write!(out, "<p>{}</p>", lang.t(key)).unwrap();
        }
    }
    if b.kind == bloatmark_core::Kind::Synthetic {
        write!(out, "<p>{}</p>", lang.t("report_synthetic")).unwrap();
    }
    out.push_str(r#"<div class="raw">"#);
    for s in a.into_iter().chain([b]) {
        let env = &s.environment;
        let coverage = if pilot {
            format!("{} {}", s.runs.len(), lang.t("report_pilot_guests"))
        } else {
            let done = s
                .runs
                .iter()
                .filter(|r| r.status == bloatmark_core::Status::Complete)
                .count();
            format!("{done}/{} {}", s.runs.len(), lang.t("report_complete"))
        };
        write!(
            out,
            r#"<div><b>{} {} · {coverage}</b><p>{} · {} · {} · v{}</p><p>{} · {} · {}</p><code>SHA-256 · {}</code>"#,
            esc(if pilot { super::product(s) } else { &s.app_id }),
            esc(&s.version),
            esc(&env.arch),
            esc(&env.install_scope),
            esc(&env.channel),
            esc(&env.collector_version),esc(&env.lab_profile),esc(&env.scenario_id),esc(&env.method_id),
            esc(&s.artifact_sha256)
        )
        .unwrap();
        if !public {
            write!(
                out,
                r#"<p>{}</p><code>OS · SHA-256 · {}</code>"#,
                esc(&env.os_build),
                esc(&env.image_sha256)
            )
            .unwrap();
            if let Some(ctx) = &s.context {
                write!(
                    out,
                    "<p>{} · {} · {}</p><p>{}</p>",
                    esc(&ctx.host_profile),
                    esc(&ctx.login),
                    esc(&ctx.network),
                    esc(&ctx.coverage.join(", "))
                )
                .unwrap()
            }
            for t in &s.runs {
                write!(
                    out,
                    r#"<div class="line"><div><code>{} / {}</code></div><small>{}</small></div>"#,
                    esc(&t.run_id),
                    esc(&t.baseline_id),
                    lang.t(&format!("status_{}", t.status.key()))
                )
                .unwrap();
                if let Some(ev) = &t.evidence {
                    write!(
                        out,
                        "<p>{} · {} ms</p><code>{}<br>{}</code>",
                        esc(&ev.started_utc),
                        ev.elapsed_ms,
                        esc(&ev.experiment_sha256),
                        esc(&ev.control_sha256)
                    )
                    .unwrap();
                }
            }
        }
        out.push_str("</div>");
    }
    out.push_str("</div></div></section>");
    out
}
