//! Check in virtual machines: a folder for the operator of the lab, and the
//! result that comes back. This program starts no installer and no machine.
use super::{
    Message as Page, State,
    jobs::{Notice, Output, Running, write},
    to_the_top,
};
use crate::{picker, ui::Ui};
use bloatmark_packaging::{
    Error,
    exam::{self, Exam, Job, Request},
};
use iced::Task;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const MAX_NAME: usize = 40;

#[derive(Clone, Debug)]
pub(crate) enum Message {
    Start,
    Name(String),
    Parameters(String),
    Program(String),
    Prepare,
    Open,
    Save,
    Back,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Form {
    pub(super) name: String,
    pub(super) parameters: String,
    pub(super) program: String,
}

pub(crate) struct Ready {
    pub(super) folder: PathBuf,
    pub(super) job: Job,
}

pub(crate) enum Screen {
    Form(Form),
    Ready(Box<Ready>),
    Result(Arc<Exam>),
}

impl Form {
    pub(super) fn valid(&self) -> bool {
        exam::valid_name(&self.name)
    }
}

/// Letters that the name of a check allows, and hyphens in place of others.
pub(super) fn suggested(product: &str, version: &str) -> String {
    let text = format!("{product} {version}").to_lowercase();
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let words = text.split(|c| !allowed(c)).filter(|word| !word.is_empty());
    let name: String = words.collect::<Vec<_>>().join("-");
    let name = name.chars().take(MAX_NAME).collect::<String>();
    match name.trim_end_matches('-') {
        "" => "check".into(),
        name => name.into(),
    }
}

/// The start of the work of the operator. It only reads and prints a plan.
pub(super) fn command(job: &Job) -> String {
    format!(
        r"target\hyperv-controller\release\bloatmark-hyperv.exe exam-plan {}",
        job.name
    )
}

fn prepare(form: &Form, current: &Path, previous: Option<&Path>, out: &Path) -> Result<Job, Error> {
    let program = form.program.trim();
    exam::prepare(&Request {
        name: &form.name,
        current,
        previous,
        parameters: &exam::split(&form.parameters)?,
        program: (!program.is_empty()).then_some(program),
        out,
    })
}

impl State {
    pub(super) fn exam(&mut self, message: Message, ui: Ui) -> Task<Page> {
        // Fields keep working, and a second job waits for the first one.
        if self.running.is_some() {
            return Task::none();
        }
        match message {
            Message::Start => return self.start_exam(),
            Message::Prepare => return self.prepare_exam(ui),
            Message::Open => return self.open_exam(ui),
            Message::Save => return self.save_exam(ui),
            Message::Back => {
                self.screen = None;
                self.notice = None;
                return Task::batch([self.reveal(ui), to_the_top()]);
            }
            Message::Name(text) => self.edit(|form| form.name = text),
            Message::Parameters(text) => self.edit(|form| form.parameters = text),
            Message::Program(text) => self.edit(|form| form.program = text),
        }
        Task::none()
    }

    fn edit(&mut self, change: impl FnOnce(&mut Form)) {
        if let Some(Screen::Form(form)) = &mut self.screen {
            change(form);
        }
    }

    fn start_exam(&mut self) -> Task<Page> {
        let Some(shown) = &self.shown else {
            return Task::none();
        };
        let package = &shown.newer().unwrap_or(&shown.before).package;
        let own = |name| package.property_text(name);
        self.screen = Some(Screen::Form(Form {
            name: suggested(own("ProductName"), own("ProductVersion")),
            ..Form::default()
        }));
        self.notice = None;
        to_the_top()
    }

    fn prepare_exam(&mut self, ui: Ui) -> Task<Page> {
        let (Some(Screen::Form(form)), Some(shown)) = (&self.screen, &self.shown) else {
            return Task::none();
        };
        if !form.valid() {
            return Task::none();
        }
        let (form, before) = (form.clone(), shown.before.path.clone());
        let after = shown.after.as_ref().map(|(source, _)| source.path.clone());
        let dialog = rfd::FileDialog::new().set_title(ui.t("exam_prepare_folder"));
        let Some(out) = picker::folder(dialog) else {
            return Task::none();
        };
        self.start(Running::Prepare, move || {
            let (current, previous) = match &after {
                Some(after) => (after, Some(before.as_path())),
                None => (&before, None),
            };
            let job = prepare(&form, current, previous, &out)
                .map_err(|e| Notice::Unprepared(e.to_string()))?;
            let folder = out.join(&job.name);
            Ok(Output::Exam(Screen::Ready(Box::new(Ready { folder, job }))))
        })
    }

    fn open_exam(&mut self, ui: Ui) -> Task<Page> {
        let mut dialog = rfd::FileDialog::new()
            .set_title(ui.t("exam_open_result"))
            .add_filter("JSON", &["json"]);
        if let Some(Screen::Ready(ready)) = &self.screen {
            dialog = dialog.set_directory(&ready.folder);
        }
        let Some(path) = picker::file(dialog) else {
            return Task::none();
        };
        self.start(Running::Result, move || {
            let exam = exam::read_result(&path).map_err(|e| Notice::NoResult(e.to_string()))?;
            Ok(Output::Exam(Screen::Result(Arc::new(exam))))
        })
    }

    fn save_exam(&mut self, ui: Ui) -> Task<Page> {
        let Some(Screen::Result(exam)) = &self.screen else {
            return Task::none();
        };
        let exam = exam.clone();
        let dialog = rfd::FileDialog::new()
            .set_title(ui.t("msi_save_report"))
            .add_filter("HTML", &["html"])
            .set_file_name(format!("{}.html", exam.job.name));
        let Some(path) = picker::save(dialog) else {
            return Task::none();
        };
        let lang = ui.lang;
        self.start(Running::Save, move || {
            write(path, &bloatmark_report::exam::page(&exam, lang))
        })
    }
}
