//! Result of a check in virtual machines: words for the window and the
//! report, and the report itself.
use crate::{
    esc,
    labels::{grouped, safe},
    page::{cut, document, heading},
};
use bloatmark_i18n::Lang;
use bloatmark_packaging::exam::{
    Check, CheckId, Disk, Exam, GuestResult, Input, Note, Report, Scenario, Status,
};
use std::fmt::Write as _;

/// Every result says what it does not cover.
pub const LIMITS: [&str; 5] = [
    "exam_limit_system",
    "exam_limit_silent",
    "exam_limit_programs",
    "exam_limit_trust",
    "exam_limit_leftovers",
];
const MAX_ROWS: usize = 300;

fn coded(lang: Lang, group: &str, code: &str) -> &'static str {
    lang.t(&format!("exam_{group}_{code}"))
}

pub fn status(lang: Lang, status: Status) -> &'static str {
    coded(lang, "status", status.code())
}

/// What the status of a whole check means. Only four of them are possible.
pub fn verdict(lang: Lang, status: Status) -> &'static str {
    let status = match status {
        Status::NotApplicable => Status::Passed,
        other => other,
    };
    coded(lang, "verdict", status.code())
}

pub fn scenario(lang: Lang, scenario: Scenario) -> &'static str {
    coded(lang, "scenario", scenario.code())
}

pub fn check(lang: Lang, id: CheckId) -> &'static str {
    coded(lang, "check", id.code())
}

pub fn note(lang: Lang, note: &Note) -> String {
    let key = format!("exam_note_{}", note.code.code());
    lang.render(&key, &[("count", &grouped(note.total))])
}

/// Exit code and duration, where Windows Installer ran.
pub fn measured(lang: Lang, check: &Check) -> String {
    let code = check.exit_code.map(|code| code.to_string());
    let code = code.map(|code| lang.render("exam_code", &[("code", &code)]));
    let time = check.seconds.map(grouped);
    let time = time.map(|time| lang.render("exam_seconds", &[("count", &time)]));
    let both: Vec<_> = code.into_iter().chain(time).collect();
    both.join(" · ")
}

pub fn system(lang: Lang, report: &Report) -> String {
    let system = &report.system;
    let values = [
        ("build", safe(lang, &system.windows)),
        ("restarts", system.restarts.to_string()),
        ("started", safe(lang, &system.started)),
        ("finished", safe(lang, &system.finished)),
    ];
    let values = values.each_ref().map(|(key, value)| (*key, value.as_str()));
    lang.render("exam_windows", &values)
}

pub fn disk(lang: Lang, disk: Option<&Disk>) -> String {
    let Some(disk) = disk else {
        return lang.t("exam_no_disk").into();
    };
    let count = grouped(disk.looked_for);
    let left = grouped(disk.still_there.len());
    let text = lang.render("exam_disk", &[("count", &count), ("left", &left)]);
    if disk.not_checked == 0 {
        return text;
    }
    let skipped = grouped(disk.not_checked);
    let skipped = lang.render("exam_disk_skipped", &[("count", &skipped)]);
    format!("{text} {skipped}")
}

fn items(lang: Lang, items: &[String], total: u64) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut out = String::from("<ul>");
    for item in items.iter().take(MAX_ROWS) {
        write!(out, "<li><code>{}</code></li>", esc(&safe(lang, item))).unwrap();
    }
    out.push_str("</ul>");
    let shown = items.len().min(MAX_ROWS);
    out + &cut(lang, shown, usize::try_from(total).unwrap_or(usize::MAX))
}

fn tag(lang: Lang, value: Status) -> String {
    let (code, name) = (value.code(), status(lang, value));
    format!("<span class=\"tag {code}\">{name}</span>")
}

fn step(lang: Lang, found: &Check) -> String {
    let mut body = String::new();
    for one in &found.notes {
        write!(body, "<p>{}</p>", esc(&note(lang, one))).unwrap();
        body.push_str(&items(lang, &one.items, one.total));
    }
    // What needs attention is open, also on paper.
    let calm = matches!(found.status, Status::Passed | Status::NotApplicable);
    format!(
        "<details class=\"item\"{}><summary>{}<b>{}</b><span class=\"hint\">{}</span></summary><div class=\"box\">{body}</div></details>",
        if calm { "" } else { " open" },
        tag(lang, found.status),
        check(lang, found.id),
        esc(&measured(lang, found)),
    )
}

fn guest(lang: Lang, result: &GuestResult) -> String {
    let code = result.scenario.code();
    let mut out = heading(lang, code, scenario(lang, result.scenario), None);
    write!(out, "<div class=\"box\">{}", tag(lang, result.status())).unwrap();
    if let Some(report) = &result.report {
        write!(out, "<p>{}</p>", esc(&system(lang, report))).unwrap();
    }
    write!(out, "<p>{}</p>", esc(&disk(lang, result.disk.as_ref()))).unwrap();
    if let Some(disk) = &result.disk {
        out.push_str(&items(
            lang,
            &disk.still_there,
            disk.still_there.len() as u64,
        ));
    }
    if let Some(problem) = &result.problem {
        let title = lang.t("exam_problem");
        let problem = esc(&safe(lang, problem));
        write!(out, "<p class=\"warning\">{title}: {problem}</p>").unwrap();
    }
    if result.report.is_none() {
        write!(out, "<p>{}</p>", lang.t("exam_no_report")).unwrap();
    }
    out.push_str("</div>");
    for found in result.report.iter().flat_map(|report| &report.checks) {
        out.push_str(&step(lang, found));
    }
    out + "</section>"
}

fn packages(lang: Lang, exam: &Exam) -> String {
    let job = &exam.job;
    let inputs: Vec<_> = job.previous.iter().chain([&job.current]).collect();
    let mut out = String::from("<section class=\"panel\"><table class=\"files\">");
    if inputs.len() > 1 {
        let (old, new) = (lang.t("exam_previous"), lang.t("exam_current"));
        write!(out, "<thead><tr><td></td><th scope=\"col\">{old}</th><th scope=\"col\">{new}</th></tr></thead>").unwrap();
    }
    let mut row = |key: &str, cell: &dyn Fn(&Input) -> String| {
        write!(out, "<tr><th scope=\"row\">{}</th>", lang.t(key)).unwrap();
        for input in &inputs {
            write!(out, "<td>{}</td>", esc(&safe(lang, &cell(input)))).unwrap();
        }
        out.push_str("</tr>");
    };
    row("msi_file", &|input| input.file.clone());
    row("exam_product", &|input| {
        format!("{} {}", input.product_name, input.version)
    });
    row("msi_fact_size", &|input| {
        lang.render("msi_bytes", &[("count", &grouped(input.bytes))])
    });
    row("msi_fact_sha256", &|input| input.sha256.clone());
    row("exam_product_code", &|input| input.product_code.clone());
    let mut common = |key: &str, text: &str| {
        let (name, text) = (lang.t(key), esc(&safe(lang, text)));
        let columns = inputs.len();
        write!(
            out,
            "<tr><th scope=\"row\">{name}</th><td colspan=\"{columns}\">{text}</td></tr>"
        )
        .unwrap();
    };
    if !job.parameters.is_empty() {
        common("exam_parameters", &job.parameters.join(" "));
    }
    if let Some(program) = &job.program {
        common("exam_program", program);
    }
    common("exam_run", &exam.run_id);
    out + "</table></section>"
}

/// The whole result as one HTML page.
pub fn page(exam: &Exam, lang: Lang) -> String {
    let status = exam.status();
    let mut body = format!(
        "<section class=\"panel verdict\"><div class=\"box\"><h2 class=\"{}\">{}</h2><p>{}</p></div></section>",
        status.code(),
        self::status(lang, status),
        verdict(lang, status)
    );
    body.push_str(&packages(lang, exam));
    for result in &exam.guests {
        body.push_str(&guest(lang, result));
    }
    body.push_str(&heading(lang, "limits", lang.t("exam_limits"), None));
    body.push_str("<div class=\"box\"><ul>");
    for limit in LIMITS {
        write!(body, "<li>{}</li>", lang.t(limit)).unwrap();
    }
    body.push_str("</ul></div></section>");
    document(lang, lang.t("exam_title"), &body)
}

#[cfg(test)]
#[path = "exam_tests.rs"]
mod tests;
