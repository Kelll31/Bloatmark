//! Any MSI package: what it contains and how two of them differ. Packages
//! are only read, on a background thread.
mod exam;
mod exam_view;
mod jobs;
#[cfg(test)]
mod tests;
mod view;

use crate::{ui::Ui, widgets::Window};
use bloatmark_i18n::Lang;
use bloatmark_packaging::view::{
    Comparison, Contents, Item, Pair, SectionId, State as Found, Value,
};
use bloatmark_report::labels;
use iced::{
    Task,
    keyboard::{Key, Modifiers, key::Named},
    widget::{operation, scrollable},
};
use jobs::{Delivery, Notice, Running, open, ordered};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const SEARCH: &str = "msi-search";
const ROWS: &str = "msi-rows";
const DETAILS: &str = "msi-details";
const OVERVIEW: &str = "msi-overview";
const ROW: f32 = 34.;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    #[default]
    Overview,
    Section(SectionId),
    Table(Arc<str>),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Move {
    By(isize),
    Page(isize),
    First,
    Last,
}

#[derive(Clone, Debug)]
pub(crate) enum Message {
    Open,
    Compare,
    Swap,
    Save,
    Finished(u64, Delivery),
    Go(Place),
    Query(String),
    OnlyDifferences(bool),
    Select(usize),
    Move(Move),
    Scroll(f32, f32),
    Search,
    Clear,
    Copy(String),
    Exam(exam::Message),
    Dismiss,
}

/// A package and the file it was read from.
struct Source {
    path: PathBuf,
    contents: Contents,
}

impl std::ops::Deref for Source {
    type Target = Contents;
    fn deref(&self) -> &Contents {
        &self.contents
    }
}

/// Packages on the page. The second one is the newer.
#[derive(Clone)]
pub(crate) struct Shown {
    before: Arc<Source>,
    after: Option<(Arc<Source>, Arc<Comparison>)>,
}

/// The open list. Rows of a raw table are read only when it is opened.
#[derive(Default)]
struct List {
    rows: Option<(Vec<Item>, Vec<Item>)>,
    pairs: Vec<Pair>,
    /// Positions in `pairs` that pass the filter.
    passed: Vec<usize>,
    /// Text of every pair for the search, in one language.
    index: Option<(Lang, Vec<String>)>,
}

#[derive(Default)]
pub(crate) struct State {
    shown: Option<Shown>,
    /// Covers the packages while a check is prepared or its result is read.
    screen: Option<exam::Screen>,
    place: Place,
    list: List,
    query: String,
    only_differences: bool,
    /// Position in `list.pairs`.
    selected: Option<usize>,
    window: Window,
    /// The list was moved before its height was known.
    unsure: bool,
    running: Option<Running>,
    /// Number of the last job. Answers of the earlier ones are ignored.
    job: u64,
    notice: Option<Notice>,
}

/// Whether a dropped file belongs here. Its contents are checked on opening.
pub(crate) fn accepts(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("msi"))
}

impl Shown {
    fn comparison(&self) -> Option<&Comparison> {
        self.after.as_ref().map(|(_, comparison)| &**comparison)
    }
    fn newer(&self) -> Option<&Contents> {
        self.after.as_ref().map(|(source, _)| &source.contents)
    }

    fn has_table(&self, name: &str) -> bool {
        let both = [Some(&self.before.contents), self.newer()];
        let mut tables = both.into_iter().flatten().flat_map(Contents::tables);
        tables.any(|(known, _)| known == name)
    }

    /// One package is shown as a comparison without differences.
    fn list(&self, place: &Place) -> List {
        let alone = |items: &[Item]| {
            let pair = |i| Pair {
                state: Found::Same,
                before: Some(i),
                after: None,
            };
            (0..items.len()).map(pair).collect()
        };
        match place {
            Place::Overview => List::default(),
            Place::Section(id) => List {
                pairs: match self.comparison() {
                    Some(comparison) => comparison.section(*id).to_vec(),
                    None => alone(self.before.section(*id)),
                },
                ..List::default()
            },
            Place::Table(name) => {
                let before = self.before.table(name);
                let after = self.newer().map(|contents| contents.table(name));
                let found = self.comparison().and_then(|comparison| {
                    let mut tables = comparison.tables.iter();
                    tables.find(|table| table.name == **name)
                });
                List {
                    pairs: found.map_or_else(|| alone(&before), |table| table.pairs.clone()),
                    rows: Some((before, after.unwrap_or_default())),
                    ..List::default()
                }
            }
        }
    }
}

/// Text for the search. A space that does not break looks like any other.
fn plain(text: &str) -> String {
    text.to_lowercase().replace('\u{a0}', " ")
}

/// Another item or another package starts from its beginning.
fn to_the_top() -> Task<Message> {
    let start = scrollable::AbsoluteOffset { x: 0., y: 0. };
    Task::batch([DETAILS, OVERVIEW].map(|id| operation::scroll_to(id, start)))
}

impl State {
    pub(crate) fn saving(&self) -> bool {
        matches!(self.running, Some(Running::Save | Running::Prepare))
    }

    fn compared(&self) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|shown| shown.after.is_some())
    }

    fn sides(&self) -> (&[Item], &[Item]) {
        let Some(shown) = &self.shown else {
            return (&[], &[]);
        };
        match (&self.list.rows, &self.place) {
            (Some((before, after)), _) => (before, after),
            (None, Place::Section(id)) => (
                shown.before.section(*id),
                shown.newer().map_or(&[], |contents| contents.section(*id)),
            ),
            _ => (&[], &[]),
        }
    }

    /// Both versions of the thing in this place of the list.
    fn pair(&self, at: usize) -> Option<(Found, Option<&Item>, Option<&Item>)> {
        let pair = self.list.pairs.get(at)?;
        let (before, after) = self.sides();
        Some((
            pair.state,
            pair.before.and_then(|i| before.get(i)),
            pair.after.and_then(|i| after.get(i)),
        ))
    }

    fn show(&mut self, shown: Shown) {
        self.screen = None;
        // A table of the previous package may not exist in this one.
        if let Place::Table(name) = &self.place
            && !shown.has_table(name)
        {
            self.place = Place::Overview;
        }
        if shown.after.is_some() != self.compared() {
            self.only_differences = shown.after.is_some();
        }
        self.shown = Some(shown);
        self.enter(self.place.clone());
    }

    fn enter(&mut self, place: Place) {
        self.list = match &self.shown {
            Some(shown) => shown.list(&place),
            None => List::default(),
        };
        self.place = place;
        self.query.clear();
        self.filter(Lang::default());
        self.selected = self.list.passed.first().copied();
        self.window.y = 0.;
    }

    fn filter(&mut self, lang: Lang) {
        let query = plain(self.query.trim());
        let fresh = matches!(&self.list.index, Some((known, _)) if *known == lang);
        if !query.is_empty() && !fresh {
            let texts = (0..self.list.pairs.len()).map(|at| self.searchable(at, lang));
            self.list.index = Some((lang, texts.collect()));
        }
        let only = self.only_differences && self.compared();
        let texts = self.list.index.as_ref().map(|(_, texts)| texts);
        let passes = |(at, pair): (usize, &Pair)| {
            let differs = !only || pair.state != Found::Same;
            let found = || texts.is_some_and(|texts| texts[at].contains(&query));
            (differs && (query.is_empty() || found())).then_some(at)
        };
        self.list.passed = self
            .list
            .pairs
            .iter()
            .enumerate()
            .filter_map(passes)
            .collect();
        if self.selected.is_none_or(|at| self.position(at).is_none()) {
            self.selected = self.list.passed.first().copied();
        }
    }

    fn searchable(&self, at: usize, lang: Lang) -> String {
        let mut out = String::new();
        let Some((_, before, after)) = self.pair(at) else {
            return out;
        };
        let mut put = |value: &Value| {
            match value {
                Value::Text(text) => out.push_str(&plain(text)),
                other => out.push_str(&plain(&labels::value(lang, other))),
            }
            // A size is shown in groups of digits, but typed without them.
            if let Value::Bytes(n) = value {
                out.push_str(&format!("\n{n}"));
            }
            out.push('\n');
        };
        for item in [before, after].into_iter().flatten() {
            put(&item.title);
            item.facts.iter().for_each(|fact| put(&fact.value));
        }
        out
    }

    /// Visible position of a pair.
    fn position(&self, at: usize) -> Option<usize> {
        self.list.passed.binary_search(&at).ok()
    }

    fn step(&mut self, to: Move, ui: Ui) -> Task<Message> {
        let Some(last) = self.list.passed.len().checked_sub(1) else {
            return Task::none();
        };
        let height = self.height(ui);
        let page = ((height / ROW) as isize - 1).max(1);
        let now = self.selected.and_then(|at| self.position(at));
        let by = |n: isize| now.unwrap_or(0).saturating_add_signed(n).min(last);
        let next = match to {
            Move::By(n) => by(n),
            Move::Page(n) => by(n * page),
            Move::First => 0,
            Move::Last => last,
        };
        self.selected = Some(self.list.passed[next]);
        let (top, bottom) = (next as f32 * ROW, (next + 1) as f32 * ROW);
        let y = if top < self.window.y {
            top
        } else if bottom > self.window.y + height {
            bottom - height
        } else {
            return Task::none();
        };
        self.scroll_to(y)
    }

    /// The list reports its height only when it does not fit.
    fn height(&self, ui: Ui) -> f32 {
        match self.window.height {
            height if height > 0. => height.max(ROW),
            _ => ui.height.max(ROW),
        }
    }

    fn scroll_to(&mut self, y: f32) -> Task<Message> {
        self.window.y = y;
        operation::scroll_to(ROWS, scrollable::AbsoluteOffset { x: 0., y })
    }

    /// Keeps the selected row on the screen after the list has changed or
    /// the page is shown again.
    pub(crate) fn reveal(&mut self, ui: Ui) -> Task<Message> {
        let at = self.selected.and_then(|at| self.position(at));
        let top = at.unwrap_or(0) as f32 * ROW;
        let height = self.height(ui);
        self.unsure = self.window.height <= 0.;
        let end = (self.list.passed.len() as f32 * ROW - height).max(0.);
        self.scroll_to((top - height / 2.).clamp(0., end))
    }

    /// Texts of the program are searched too, so the results follow it.
    pub(crate) fn translate(&mut self, ui: Ui) -> Task<Message> {
        if self.query.trim().is_empty() {
            return Task::none();
        }
        let before = self.selected;
        self.filter(ui.lang);
        let task = self.reveal(ui);
        if self.selected != before {
            return Task::batch([task, to_the_top()]);
        }
        task
    }

    pub(crate) fn update(&mut self, message: Message, ui: Ui) -> Task<Message> {
        let before = self.selected;
        let moved = matches!(message, Message::Go(_));
        let task = self.apply(message, ui);
        if moved || self.selected != before {
            return Task::batch([task, to_the_top()]);
        }
        task
    }

    fn apply(&mut self, message: Message, ui: Ui) -> Task<Message> {
        match message {
            Message::Open => return self.choose(ui, false),
            Message::Compare => return self.choose(ui, true),
            Message::Swap => return self.swap(),
            Message::Save => return self.save(ui),
            Message::Finished(job, delivery) => return self.finish(job, &delivery),
            Message::Go(place) => {
                self.enter(place);
                return self.scroll_to(0.);
            }
            Message::Query(query) => {
                self.query = query;
                self.filter(ui.lang);
                return self.reveal(ui);
            }
            Message::Clear => return self.apply(Message::Query(String::new()), ui),
            Message::OnlyDifferences(only) => {
                self.only_differences = only;
                self.filter(ui.lang);
                return self.reveal(ui);
            }
            Message::Select(at) => self.selected = Some(at),
            Message::Move(to) => return self.step(to, ui),
            Message::Scroll(y, height) => {
                self.window = Window { y, height };
                // Now it is known where the end of the list is.
                if self.unsure {
                    return self.reveal(ui);
                }
            }
            Message::Search => return operation::focus(SEARCH),
            Message::Exam(message) => return self.exam(message, ui),
            Message::Dismiss => self.notice = None,
            // The application owns the clipboard.
            Message::Copy(_) => {}
        }
        Task::none()
    }

    pub(crate) fn key(&self, key: &Key, modifiers: Modifiers) -> Option<Message> {
        if let Some(screen) = &self.screen {
            return match key.as_ref() {
                Key::Named(Named::Escape) if self.notice.is_some() => Some(Message::Dismiss),
                Key::Named(Named::Escape) => Some(Message::Exam(exam::Message::Back)),
                Key::Character(c) if modifiers.command() && crate::shortcut(c) == Some('s') => {
                    let saves = matches!(screen, exam::Screen::Result(_));
                    saves.then_some(Message::Exam(exam::Message::Save))
                }
                _ => None,
            };
        }
        let listed = self.place != Place::Overview && self.shown.is_some();
        match key.as_ref() {
            Key::Character(c) if modifiers.command() => match crate::shortcut(c)? {
                'o' => Some(Message::Open),
                's' if self.shown.is_some() => Some(Message::Save),
                'f' if listed => Some(Message::Search),
                _ => None,
            },
            Key::Named(Named::Escape) if self.notice.is_some() => Some(Message::Dismiss),
            Key::Named(Named::Escape) if !self.query.is_empty() => Some(Message::Clear),
            Key::Named(name) if listed && modifiers.is_empty() => Some(Message::Move(match name {
                Named::ArrowUp => Move::By(-1),
                Named::ArrowDown => Move::By(1),
                Named::PageUp => Move::Page(-1),
                Named::PageDown => Move::Page(1),
                Named::Home => Move::First,
                Named::End => Move::Last,
                _ => return None,
            })),
            _ => None,
        }
    }

    /// One file is opened, or compared with the only package on the page or
    /// with the one that is being read. The system reports several dropped
    /// files one after another.
    pub(crate) fn dropped(&mut self, path: PathBuf) -> Task<Message> {
        if self.saving() {
            return Task::none();
        }
        if let Some(Running::Read(first)) = &self.running {
            let first = first.clone();
            return self.read_both(first, path);
        }
        if matches!(self.running, Some(Running::Both | Running::Compare)) {
            self.notice = Some(Notice::TwoFiles);
            return Task::none();
        }
        match &self.shown {
            Some(shown) if shown.after.is_none() => {
                let before = shown.before.clone();
                self.start(Running::Read(path.clone()), move || {
                    Ok(jobs::Output::Shown(ordered(before, open(&path)?)))
                })
            }
            _ => self.read(path),
        }
    }
}
