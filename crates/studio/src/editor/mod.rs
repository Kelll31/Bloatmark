//! Native Puff plan editor. Ownership of packaging policy stays with
//! bloatmark-packaging. Studio holds an editable draft and review history.
mod build;
mod capture;
mod dialogs;
mod evidence;
mod inspector;
mod jobs;
mod labels;
mod model;
mod plan;
#[cfg(test)]
mod tests;
mod update;
mod widgets;

use crate::{Route, ui::Ui};
use bloatmark_packaging::{Decision, Verification};
use evidence::Evidence;
use iced::{
    Element, Subscription, Task,
    keyboard::{Key, Modifiers, key::Named},
};
use jobs::{Delivery, Job};
use model::{Project, ReusePreview};
use std::path::PathBuf;
use widgets::Windows;

pub use model::{Filter, Layer, Sort};
pub use widgets::List;
type El<'a> = Element<'a, Message>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Changes,
    History,
    Capture,
    Build,
    Checks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Plan,
    Export,
    Reuse,
    Evidence,
    Store,
    Folder,
    Source,
    Msi,
    Report,
    SaveReport,
}

#[derive(Debug, Clone)]
pub enum Message {
    Page(Page),
    Pick(Pick),
    Finished(Delivery),
    Scroll(List, f32, f32),
    Query(String),
    FocusSearch,
    Filter(Filter),
    Layer(Layer),
    Sort(Sort),
    Reset,
    Select(String),
    Reveal(String),
    Record(usize),
    Step(isize),
    Inspector,
    Mark(String),
    MarkAll,
    ClearMarked,
    ExcludeMarked,
    Undo,
    Actor(String),
    Note(String),
    Decide(Decision),
    Check,
    Export,
    Confirm,
    Dismiss,
    CloseNotice,
    Menu,
    Portable,
    Product(String),
    Version(String),
    Authorized,
    Replace,
    Reinspect,
    Draft,
    Phase(usize),
    Category(Option<&'static str>),
    Operation(Option<&'static str>),
    Ambiguous,
    Observe(usize),
    Copy(String),
    Lab,
    Tick,
}

enum Dialog {
    Open(PathBuf),
    Draft,
    Export,
    Batch(Vec<usize>),
    Reuse(Box<ReusePreview>),
    Portable,
    Menu,
}

#[derive(Default)]
struct Portable {
    root: Option<PathBuf>,
    store: Option<PathBuf>,
    app_id: String,
    version: String,
    authorized: bool,
    discard_previous: bool,
}

pub struct State {
    project: Project,
    page: Page,
    record: Option<usize>,
    store: PathBuf,
    actor: String,
    note: String,
    windows: Windows,
    dialog: Option<Dialog>,
    notice: Option<(String, bool)>,
    running: Option<Job>,
    verification: Option<Verification>,
    output: Option<String>,
    evidence: Option<Box<Evidence>>,
    portable: Portable,
    preview: bool,
}

impl State {
    pub fn new(store: PathBuf) -> Self {
        let demo = model::desktop_demo();
        Self {
            project: Project::from_plan(demo, "demo/plan.json".into()),
            page: Page::Changes,
            record: None,
            store,
            actor: "operator".into(),
            note: String::new(),
            windows: Windows::default(),
            dialog: None,
            notice: None,
            running: None,
            verification: None,
            output: None,
            evidence: None,
            portable: Portable::default(),
            preview: false,
        }
    }

    pub fn dirty(&self) -> bool {
        self.project.dirty
    }
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }
    pub fn is_demo(&self) -> bool {
        self.project.synthetic()
    }
    pub fn modal(&self) -> bool {
        self.dialog.is_some()
    }

    pub fn load(&mut self, path: PathBuf) -> Task<Message> {
        if self.busy() {
            return Task::none();
        }
        if self.dirty() {
            self.dialog = Some(Dialog::Open(path));
            Task::none()
        } else {
            self.open(path)
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        // All file and build work is event-driven. An idle editor needs no timer.
        Subscription::none()
    }

    pub fn key(&self, key: &Key, modifiers: Modifiers, _ui: Ui) -> Option<Message> {
        if !self.busy()
            && self.dialog.is_none()
            && self.page == Page::Changes
            && modifiers == Modifiers::ALT
            && let Key::Character(c) = key
            && let Some(id) = self.project.index.selection
        {
            let item = &self.project.plan.entries[id];
            match c.to_ascii_lowercase().as_str() {
                "i" if bloatmark_packaging::can_include(item, &self.project.plan.kind) => {
                    return Some(Message::Decide(Decision::Include));
                }
                "e" => return Some(Message::Decide(Decision::Exclude)),
                "r" => return Some(Message::Decide(Decision::Review)),
                _ => {}
            }
        }
        if self.modal() {
            return matches!(key, Key::Named(Named::Escape)).then_some(Message::Dismiss);
        }
        let query = if self.page == Page::Capture {
            self.evidence
                .as_ref()
                .map(|e| e.query.as_str())
                .unwrap_or_default()
        } else {
            &self.project.index.query
        };
        match key {
            Key::Character(c) if modifiers.command() => match c.to_ascii_lowercase().as_str() {
                "a" if self.page == Page::Changes => Some(Message::MarkAll),
                "f" => Some(Message::FocusSearch),
                "s" => Some(Message::Export),
                "o" => Some(Message::Pick(Pick::Plan)),
                "z" if self.project.can_undo() => Some(Message::Undo),
                _ => None,
            },
            Key::Character(c) if c.as_str() == "/" && modifiers.is_empty() => {
                Some(Message::FocusSearch)
            }
            Key::Named(Named::Escape)
                if !query.is_empty() && matches!(self.page, Page::Capture | Page::Changes) =>
            {
                Some(Message::Query(String::new()))
            }
            Key::Named(Named::Escape) if self.notice.is_some() => Some(Message::Dismiss),
            Key::Named(Named::Space) if self.page == Page::Changes && modifiers.is_empty() => self
                .project
                .index
                .selection
                .map(|i| Message::Mark(self.project.plan.entries[i].evidence_id.clone())),
            Key::Named(Named::PageDown) if self.page == Page::Changes => {
                Some(Message::Step(self.windows.page_step(List::Changes)))
            }
            Key::Named(Named::PageUp) if self.page == Page::Changes => {
                Some(Message::Step(-self.windows.page_step(List::Changes)))
            }
            Key::Named(Named::ArrowDown) if self.page == Page::Changes => Some(Message::Step(1)),
            Key::Named(Named::ArrowUp) if self.page == Page::Changes => Some(Message::Step(-1)),
            Key::Named(Named::Home) if self.page == Page::Changes => {
                Some(Message::Step(isize::MIN))
            }
            Key::Named(Named::End) if self.page == Page::Changes => Some(Message::Step(isize::MAX)),
            Key::Named(Named::Enter) if self.page == Page::Changes => Some(Message::Inspector),
            _ => None,
        }
    }

    pub fn view(&self, ui: Ui, _route: Route) -> El<'_> {
        self.workspace(ui)
    }

    /// Reproducible, offline review examples. This function never launches a
    /// picker or overwrites an open local project.
    pub fn preview(&mut self, name: &str) {
        if self.busy() || self.dirty() || !self.is_demo() {
            return;
        }
        let (Some(&pending), Some(&payload)) = (
            self.project.index.by_id.get("f03"),
            self.project.index.by_id.get("f01"),
        ) else {
            return;
        };
        // Screenshot metadata must not depend on disk or renderer speed.
        self.preview = true;
        self.dialog = None;
        self.page = Page::Changes;
        self.project.index.reset(&self.project.plan);
        match name {
            "review" => {
                self.project.index.filter = Filter::Review;
                self.project.refilter();
            }
            "inspector" => {
                let _ = self.project.select("f02");
            }
            "export" => self.dialog = Some(Dialog::Export),
            "history" => {
                let _ = self
                    .project
                    .decide(&[pending], Decision::Exclude, "demo", "not_supported");
                self.page = Page::History;
            }
            "build" => self.page = Page::Build,
            "checks" => self.page = Page::Checks,
            "capture" => self.page = Page::Capture,
            "portable" => self.dialog = Some(Dialog::Portable),
            "batch" => {
                self.project.index.marked.extend([payload, pending]);
                self.dialog = Some(Dialog::Batch(vec![payload, pending]));
            }
            "reuse" => {
                let mut previous = self.project.plan.clone();
                if previous
                    .decide("f03", Decision::Exclude, "demo", "not_supported")
                    .is_ok()
                    && let Ok(preview) = self.project.preview(previous, "demo")
                {
                    self.dialog = Some(Dialog::Reuse(Box::new(preview)));
                }
            }
            _ => {}
        }
    }
}
