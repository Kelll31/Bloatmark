//! Pages of a check in virtual machines.
use super::{
    Message as Page, OVERVIEW, State,
    exam::{Form, Message as M, Ready, Screen, command},
    view::{named, panel},
};
use crate::{
    ui::{Kind, Ui},
    widgets::{caps, compact, field, icon_button, meta, scroll, tag},
};
use bloatmark_packaging::exam::{Check, Exam, GuestResult, Input, Status, split};
use bloatmark_report::{
    exam as words,
    labels::{grouped, safe},
};
use iced::{
    Alignment, Color, Element, Fill,
    widget::{Column, column, row, space, text},
};

type El<'a> = Element<'a, Page>;

/// The report has the whole list.
const MAX_ITEMS: usize = 8;

fn tint(ui: Ui, status: Status) -> Color {
    match status {
        Status::Passed => ui.p.sea,
        Status::Attention => ui.p.gold,
        Status::Failed | Status::NotRun => ui.p.coral,
        Status::NotApplicable => ui.p.muted,
    }
}

fn breakable<'a>(ui: Ui, value: &str) -> El<'a> {
    let value = safe(ui.lang, value);
    let text = ui.mono(value).size(12).width(Fill);
    text.wrapping(text::Wrapping::WordOrGlyph).into()
}

fn product(ui: Ui, input: &Input) -> String {
    safe(
        ui.lang,
        &format!("{} {} · {}", input.product_name, input.version, input.file),
    )
}

impl State {
    pub(super) fn exam_bar(&self, ui: Ui, screen: &Screen) -> El<'_> {
        let idle = self.running.is_none();
        let on = |message: M| idle.then_some(Page::Exam(message));
        let mut bar = row![ui.heading(ui.t("exam_title")), space().width(Fill)]
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(running) = &self.running {
            bar = bar.push(meta(ui, ui.t(running.title())));
        }
        bar = bar.push(compact(ui, ui.t("exam_back"), Kind::Ghost, on(M::Back)));
        let result = matches!(screen, Screen::Result(_));
        let open = if matches!(screen, Screen::Ready(_)) {
            Kind::Primary
        } else {
            Kind::Secondary
        };
        bar = bar.push(compact(ui, ui.t("exam_open_result"), open, on(M::Open)));
        if result {
            let save = ui.t("msi_save_report");
            bar = bar.push(compact(ui, save, Kind::Primary, on(M::Save)));
        }
        bar.into()
    }

    pub(super) fn exam_page<'a>(&'a self, ui: Ui, screen: &'a Screen) -> El<'a> {
        let body = match screen {
            Screen::Form(form) => self.form(ui, form),
            Screen::Ready(ready) => prepared(ui, ready),
            Screen::Result(exam) => result(ui, exam),
        };
        let page = scroll(ui, body).id(OVERVIEW);
        page.width(Fill).height(Fill).into()
    }

    fn form<'a>(&'a self, ui: Ui, form: &'a Form) -> Column<'a, Page> {
        let compared = self.compared();
        let second = if compared {
            "exam_about_upgrade"
        } else {
            "exam_about_single"
        };
        let input = |title: &str, example: &str, value: &'a str, change: fn(String) -> M| {
            let hint = format!("{title}_hint");
            let title = ui.t(title);
            let change = move |text| Page::Exam(change(text));
            column![
                ui.bold(title).size(13),
                field(ui, example, value, change),
                meta(ui, ui.t(&hint))
            ]
            .spacing(4)
        };
        // A mistake in a parameter is named before anything is copied.
        let parameters = split(&form.parameters).err().map(|e| e.to_string());
        let ready = form.valid() && parameters.is_none() && self.running.is_none();
        let mut fields = column![
            input("exam_name", "my-tool-1-0", &form.name, M::Name),
            input(
                "exam_parameters",
                "INSTALLLEVEL=100",
                &form.parameters,
                M::Parameters
            ),
        ]
        .spacing(14);
        if let Some(mistake) = parameters {
            fields = fields.push(ui.text(safe(ui.lang, &mistake)).size(12).color(ui.p.coral));
        }
        fields = fields.push(input(
            "exam_program",
            r"bin\app.exe",
            &form.program,
            M::Program,
        ));
        let prepare = icon_button(
            ui,
            "file",
            ui.t("exam_prepare"),
            Kind::Primary,
            ready.then_some(Page::Exam(M::Prepare)),
        );
        column![
            ui.text(ui.t("exam_about")),
            ui.text(ui.t(second)),
            panel(ui, fields),
            prepare
        ]
        .spacing(14)
        .max_width(820)
    }
}

fn prepared<'a>(ui: Ui, ready: &Ready) -> Column<'a, Page> {
    let folder = safe(ui.lang, &ready.folder.to_string_lossy());
    let mut facts = column![
        named(ui, ui.t("exam_ready_folder"), folder),
        named(ui, ui.t("exam_current"), product(ui, &ready.job.current)),
    ]
    .spacing(6);
    if let Some(previous) = &ready.job.previous {
        facts = facts.push(named(ui, ui.t("exam_previous"), product(ui, previous)));
    }
    let command = command(&ready.job);
    let how = column![
        ui.text(ui.t("exam_ready_how")),
        breakable(ui, &command),
        compact(
            ui,
            ui.t("exam_copy_command"),
            Kind::Secondary,
            Some(Page::Copy(command))
        ),
        ui.text(ui.t("exam_ready_result")),
    ]
    .spacing(10);
    column![
        ui.heading(ui.t("exam_ready")),
        panel(ui, facts),
        panel(ui, how)
    ]
    .spacing(14)
    .max_width(900)
}

fn result<'a>(ui: Ui, exam: &Exam) -> Column<'a, Page> {
    let status = exam.status();
    let verdict = column![
        ui.heading(words::status(ui.lang, status))
            .color(tint(ui, status)),
        ui.text(words::verdict(ui.lang, status)),
    ];
    let job = &exam.job;
    let mut facts = column![named(ui, ui.t("exam_current"), product(ui, &job.current))].spacing(6);
    if let Some(previous) = &job.previous {
        facts = facts.push(named(ui, ui.t("exam_previous"), product(ui, previous)));
    }
    if !job.parameters.is_empty() {
        let text = safe(ui.lang, &job.parameters.join(" "));
        facts = facts.push(named(ui, ui.t("exam_parameters"), text));
    }
    facts = facts.push(named(ui, ui.t("exam_run"), exam.run_id.clone()));
    let mut body = column![panel(ui, verdict.spacing(6)), panel(ui, facts)]
        .spacing(14)
        .width(Fill);
    for one in &exam.guests {
        body = body.push(guest(ui, one));
    }
    let mut limits = column![caps(ui, ui.t("exam_limits"))].spacing(5);
    for limit in words::LIMITS {
        limits = limits.push(ui.text(format!("•  {}", ui.t(limit))).size(13));
    }
    body.push(panel(ui, limits))
}

fn guest<'a>(ui: Ui, result: &GuestResult) -> El<'a> {
    let status = result.status();
    let head = row![
        ui.heading(words::scenario(ui.lang, result.scenario)),
        tag(ui, words::status(ui.lang, status), tint(ui, status))
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let mut body = column![head].spacing(8);
    if let Some(problem) = &result.problem {
        let text = format!("{}: {}", ui.t("exam_problem"), safe(ui.lang, problem));
        body = body.push(ui.text(text).size(13).color(ui.p.coral));
    }
    match &result.report {
        Some(report) => {
            body = body.push(meta(ui, words::system(ui.lang, report)));
            for check in &report.checks {
                body = body.push(ui.rule()).push(step(ui, check));
            }
        }
        None => body = body.push(ui.text(ui.t("exam_no_report")).size(13)),
    }
    let disk = meta(ui, words::disk(ui.lang, result.disk.as_ref()));
    body = body.push(ui.rule()).push(disk);
    let left = result.disk.iter().flat_map(|disk| &disk.still_there);
    for path in left.take(MAX_ITEMS) {
        body = body.push(breakable(ui, path));
    }
    panel(ui, body)
}

fn step<'a>(ui: Ui, check: &Check) -> El<'a> {
    let status = words::status(ui.lang, check.status);
    let head = row![
        ui.bold(words::check(ui.lang, check.id))
            .size(13)
            .width(Fill),
        meta(ui, words::measured(ui.lang, check)),
        ui.text(status).size(12).color(tint(ui, check.status)),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let mut body = column![head].spacing(4);
    for note in &check.notes {
        body = body.push(ui.text(words::note(ui.lang, note)).size(13));
        let items = note.items.iter().take(MAX_ITEMS);
        let shown = items.len() as u64;
        for item in items {
            body = body.push(breakable(ui, item));
        }
        if !note.items.is_empty() && note.total > shown {
            let more = grouped(note.total - shown);
            let more = ui.lang.render("exam_more", &[("count", &more)]);
            body = body.push(meta(ui, more));
        }
    }
    body.into()
}
