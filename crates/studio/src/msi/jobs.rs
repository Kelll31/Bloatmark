//! Reading, comparing and saving away from the render thread.
use super::{Message, Shown, Source, State, exam, to_the_top};
use crate::{background, picker, ui::Ui};
use bloatmark_packaging::view::{self, Contents, ReadError};
use bloatmark_report::msi as report;
use iced::Task;
use std::{
    fs::File,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Running {
    /// A dropped file may follow this one.
    Read(PathBuf),
    /// Two files are read at once.
    Both,
    Compare,
    Save,
    Prepare,
    Result,
}

impl Running {
    pub(super) fn title(&self) -> &'static str {
        match self {
            Self::Read(_) => "msi_reading",
            Self::Compare | Self::Both => "msi_comparing",
            Self::Save => "msi_saving",
            Self::Prepare => "exam_preparing",
            Self::Result => "exam_reading",
        }
    }
}

#[derive(Debug)]
pub(super) enum Notice {
    Unread {
        name: String,
        error: ReadError,
    },
    Saved(PathBuf),
    Exists,
    /// More than two files were dropped.
    TwoFiles,
    Unsaved(String),
    Unprepared(String),
    NoResult(String),
    /// The work itself has failed. The text can be empty.
    Crashed(String),
}

pub(super) enum Output {
    Shown(Shown),
    Saved(PathBuf),
    Exam(exam::Screen),
}

pub(super) type Outcome = Result<Output, Notice>;

/// Iced messages are cloneable. The large result is delivered once and never
/// printed.
#[derive(Clone)]
pub(crate) struct Delivery(Arc<Mutex<Option<Outcome>>>);

impl std::fmt::Debug for Delivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("package")
    }
}

#[cfg(test)]
impl Delivery {
    pub(super) fn failed(text: &str) -> Self {
        let result = Err(Notice::Crashed(text.into()));
        Self(Arc::new(Mutex::new(Some(result))))
    }
}

pub(super) fn open(path: &Path) -> Result<Arc<Source>, Notice> {
    view::open(path)
        .map(|contents| {
            Arc::new(Source {
                path: path.to_owned(),
                contents,
            })
        })
        .map_err(|error| Notice::Unread {
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            error,
        })
}

fn compare(before: Arc<Source>, after: Arc<Source>) -> Shown {
    let comparison = Arc::new(view::compare(&before, &after));
    Shown {
        before,
        after: Some((after, comparison)),
    }
}

/// Nobody says which of two dropped files is older, so the versions decide.
/// Windows ignores the fourth number, but people do not.
pub(super) fn ordered(first: Arc<Source>, second: Arc<Source>) -> Shown {
    match (version(&first), version(&second)) {
        (Some(a), Some(b)) if b < a => compare(second, first),
        _ => compare(first, second),
    }
}

/// Missing numbers are zeros.
fn version(contents: &Contents) -> Option<[u32; 4]> {
    let text = contents.package.property_text("ProductVersion");
    let mut out = [0; 4];
    for (i, number) in text.trim().split('.').enumerate() {
        *out.get_mut(i)? = number.parse().ok()?;
    }
    Some(out)
}

pub(super) fn write(path: PathBuf, page: &str) -> Outcome {
    let failed = |e: std::io::Error| match e.kind() {
        ErrorKind::AlreadyExists => Notice::Exists,
        _ => Notice::Unsaved(e.to_string()),
    };
    let mut file = File::create_new(&path).map_err(failed)?;
    let written = file.write_all(page.as_bytes()).and_then(|()| file.flush());
    drop(file);
    if let Err(error) = written {
        // Half a report must not look like a finished one.
        return Err(match std::fs::remove_file(&path) {
            Ok(()) => failed(error),
            Err(left) => Notice::Unsaved(format!("{error}. {}: {left}", path.display())),
        });
    }
    Ok(Output::Saved(path))
}

fn stem(contents: &Contents) -> String {
    let name = Path::new(&contents.package.name).file_stem();
    name.unwrap_or_default().to_string_lossy().into_owned()
}

fn suggested(shown: &Shown) -> String {
    let before = stem(&shown.before);
    match shown.newer().map(stem) {
        Some(after) if after != before => format!("{before} - {after}.html"),
        _ => format!("{before}.html"),
    }
}

impl State {
    pub(super) fn start(
        &mut self,
        running: Running,
        work: impl FnOnce() -> Outcome + Send + 'static,
    ) -> Task<Message> {
        self.running = Some(running);
        self.notice = None;
        self.job += 1;
        let job = self.job;
        Task::perform(background::run("msi-reader", work), move |result| {
            let result = result.unwrap_or_else(|e| Err(Notice::Crashed(e)));
            Message::Finished(job, Delivery(Arc::new(Mutex::new(Some(result)))))
        })
    }

    pub(super) fn read(&mut self, path: PathBuf) -> Task<Message> {
        self.start(Running::Read(path.clone()), move || {
            let before = open(&path)?;
            Ok(Output::Shown(Shown {
                before,
                after: None,
            }))
        })
    }

    pub(super) fn read_newer(&mut self, before: Arc<Source>, path: PathBuf) -> Task<Message> {
        self.start(Running::Compare, move || {
            Ok(Output::Shown(compare(before, open(&path)?)))
        })
    }

    pub(super) fn read_both(&mut self, first: PathBuf, second: PathBuf) -> Task<Message> {
        self.start(Running::Both, move || {
            Ok(Output::Shown(ordered(open(&first)?, open(&second)?)))
        })
    }

    pub(super) fn choose(&mut self, ui: Ui, newer: bool) -> Task<Message> {
        if self.running.is_some() {
            return Task::none();
        }
        let before = self.shown.as_ref().map(|shown| shown.before.clone());
        let dialog = rfd::FileDialog::new()
            .set_title(ui.t(if newer {
                "msi_compare_with"
            } else {
                "msi_open"
            }))
            .add_filter("MSI", &["msi"]);
        match (picker::file(dialog), before) {
            (Some(path), Some(before)) if newer => self.read_newer(before, path),
            (Some(path), _) => self.read(path),
            (None, _) => Task::none(),
        }
    }

    pub(super) fn swap(&mut self) -> Task<Message> {
        let Some((after, _)) = self.shown.as_ref().and_then(|shown| shown.after.clone()) else {
            return Task::none();
        };
        let Some(before) = self.shown.as_ref().map(|shown| shown.before.clone()) else {
            return Task::none();
        };
        if self.running.is_some() {
            return Task::none();
        }
        self.start(Running::Compare, move || {
            Ok(Output::Shown(compare(after, before)))
        })
    }

    pub(super) fn save(&mut self, ui: Ui) -> Task<Message> {
        let Some(shown) = self.shown.clone().filter(|_| self.running.is_none()) else {
            return Task::none();
        };
        let dialog = rfd::FileDialog::new()
            .set_title(ui.t("msi_save_report"))
            .add_filter("HTML", &["html"])
            .set_file_name(suggested(&shown));
        let Some(path) = picker::save(dialog) else {
            return Task::none();
        };
        let lang = ui.lang;
        self.start(Running::Save, move || {
            let page = match &shown.after {
                Some((after, found)) => report::compare(&shown.before, after, found, lang),
                None => report::show(&shown.before, lang),
            };
            write(path, &page)
        })
    }

    pub(super) fn finish(&mut self, job: u64, delivery: &Delivery) -> Task<Message> {
        if job != self.job {
            return Task::none();
        }
        let Some(result) = delivery.0.lock().ok().and_then(|mut result| result.take()) else {
            return Task::none();
        };
        self.running = None;
        match result {
            Ok(Output::Shown(shown)) => {
                self.show(shown);
                return Task::batch([self.scroll_to(0.), to_the_top()]);
            }
            Ok(Output::Exam(screen)) => {
                self.screen = Some(screen);
                return to_the_top();
            }
            Ok(Output::Saved(path)) => self.notice = Some(Notice::Saved(path)),
            Err(notice) => self.notice = Some(notice),
        }
        Task::none()
    }
}
