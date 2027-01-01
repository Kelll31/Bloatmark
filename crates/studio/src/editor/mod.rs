//! Native Puff plan editor. Ownership of packaging policy stays with
//! bloatmark-packaging. Studio holds an editable draft and review history.
mod build;
mod capture;
mod dialogs;
mod evidence;
mod inspector;
mod jobs;
pub(crate) mod labels;
mod model;
mod plan;
mod product;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_folder;
mod update;
mod widgets;

use crate::{Route, ui::Ui};
use bloatmark_packaging::{Decision, Rejected, Stores, Verification};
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
pub use product::{Field, Part};
pub use widgets::List;
type El<'a> = Element<'a, Message>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Changes,
    History,
    Capture,
    Product,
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
    Icon,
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
    DecideMarked(Decision),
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
    Import(Field, String),
    Edit(Field, String),
    ClearIcon,
    AddShortcut,
    RemoveShortcut(usize),
    Shortcut(usize, Part, String),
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
    /// Rows that accept the decision, and the number of marked rows that
    /// can never be packaged.
    Batch(Vec<usize>, Decision, usize),
    /// Files that stopped the import.
    Rejected(Vec<Rejected>),
    /// Entries left out by rule. They stay visible in the plan.
    Skipped(Vec<usize>),
    Reuse(Box<ReusePreview>),
    Portable,
    Menu,
}

#[derive(Default)]
struct Portable {
    root: Option<PathBuf>,
    store: Option<PathBuf>,
    name: String,
    publisher: String,
    app_id: String,
    version: String,
    authorized: bool,
    discard_previous: bool,
}

pub struct State {
    project: Project,
    page: Page,
    record: Option<usize>,
    stores: Stores,
    /// Store of the open plan.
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
    pub fn new(stores: Stores) -> Self {
        let demo = model::desktop_demo();
        Self {
            project: Project::from_plan(demo, "demo/plan.json".into()),
            page: Page::Changes,
            record: None,
            store: stores.main().to_owned(),
            stores,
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
            match crate::shortcut(c) {
                Some('i') if bloatmark_packaging::can_include(item, &self.project.plan.kind) => {
                    return Some(Message::Decide(Decision::Include));
                }
                Some('e') => return Some(Message::Decide(Decision::Exclude)),
                Some('r') => return Some(Message::Decide(Decision::Review)),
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
            Key::Character(c) if modifiers.command() => match crate::shortcut(c) {
                Some('a') if self.page == Page::Changes => Some(Message::MarkAll),
                Some('f') => Some(Message::FocusSearch),
                Some('s') => Some(Message::Export),
                Some('o') => Some(Message::Pick(Pick::Plan)),
                // Undo restores file decisions, which this page does not show.
                Some('z') if self.project.can_undo() && self.page != Page::Product => {
                    Some(Message::Undo)
                }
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
            "product" => {
                self.project = Project::from_plan(model::product_demo(), "product.json".into());
                self.page = Page::Product;
            }
            "rejected" => {
                self.dialog = Some(Dialog::Rejected(vec![
                    Rejected {
                        path: "plugins/report\u{202e}.dll".into(),
                        reason: bloatmark_packaging::Reason::Name,
                    },
                    Rejected {
                        path: "data/library.bin".into(),
                        reason: bloatmark_packaging::Reason::TooLarge,
                    },
                    Rejected {
                        path: "shared".into(),
                        reason: bloatmark_packaging::Reason::Link,
                    },
                ]));
            }
            "skipped" => {
                self.project = Project::from_plan(model::product_demo(), "product.json".into());
                self.dialog = Some(Dialog::Skipped(bloatmark_packaging::left_out(
                    &self.project.plan,
                )));
            }
            "batch" => {
                self.project.index.marked.extend([payload, pending]);
                self.dialog = Some(Dialog::Batch(vec![payload, pending], Decision::Exclude, 0));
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
