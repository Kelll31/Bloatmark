//! Keyboard actions mirror the independent checkboxes and report links.
//! Native text input retains its own editing and IME behavior.
use super::{
    Dialog, Focus, Message, Notice, QUERY, SCROLL, State, Workspace,
    index::{fields, headlines},
    model::{Changes, PAGE, Stage, highlight},
};
use crate::{Route, ui::Ui};
use iced::{
    Task,
    keyboard::{Key, Modifiers, key::Named},
    widget::operation,
};

fn cycle<T: Clone + PartialEq>(values: &[T], current: &T, reverse: bool) -> Option<T> {
    let i = values.iter().position(|v| v == current)?;
    let delta = if reverse { values.len() - 1 } else { 1 };
    values.get((i + delta) % values.len()).cloned()
}

fn cycle_optional<T: Clone + PartialEq>(
    values: &[T],
    current: &Option<T>,
    reverse: bool,
) -> Option<T> {
    let index = current
        .as_ref()
        .and_then(|v| values.iter().position(|candidate| candidate == v))
        .map_or(0, |i| i + 1);
    let next = (index + if reverse { values.len() } else { 1 }) % (values.len() + 1);
    next.checked_sub(1).map(|i| values[i].clone())
}

impl State {
    fn tab_order(&self) -> Vec<Focus> {
        let mut keys = Vec::new();
        if self.reading {
            keys.push(Focus::Retry);
        } else if !self.writing
            && let Some(notice) = self.notice.as_ref()
        {
            if matches!(notice, Notice::ExportFailed)
                || matches!(notice, Notice::LoadFailed) && self.loader.is_some()
            {
                keys.push(Focus::Retry);
            }
            keys.push(Focus::Dismiss);
        }
        keys.extend(self.page_order());
        if self.reading {
            keys.retain(|f| *f != Focus::Folder);
        }
        if self.writing {
            keys.retain(|f| *f != Focus::Export);
        }
        keys
    }

    fn page_order(&self) -> Vec<Focus> {
        let data = self.data();
        match self.route {
            Route::Index | Route::Compare | Route::Report if data.rows.is_empty() => {
                let mut keys = Vec::new();
                if self.loader.is_some() {
                    keys.extend([Focus::Folder, Focus::Lab]);
                }
                if self.workspace_target().is_some() {
                    keys.push(Focus::Workspace);
                }
                if self.loader.is_none() {
                    keys.push(Focus::Lab);
                }
                keys.push(Focus::Method);
                keys
            }
            Route::Index => {
                let mut keys = vec![Focus::Query, Focus::Metric, Focus::Order, Focus::Filters];
                if self.filters_open {
                    keys.extend([
                        Focus::Profile,
                        Focus::Scenario,
                        Focus::Eligible,
                        Focus::Reset,
                    ]);
                }
                keys.extend(fields(data.metric, self.is_pilot()).map(|(key, _)| Focus::Sort(key)));
                if data.visible.is_empty() {
                    keys.push(Focus::Clear);
                }
                keys.extend(
                    data.visible
                        .iter()
                        .skip(data.page * PAGE)
                        .take(PAGE)
                        .copied()
                        .map(Focus::Row),
                );
                if data.page > 0 {
                    keys.push(Focus::PagePrev);
                }
                if data.page + 1 < data.visible.len().div_ceil(PAGE) {
                    keys.push(Focus::PageNext);
                }
                keys.extend(data.chosen.iter().copied().map(Focus::Unpin));
                if data.chosen.len() == 2 {
                    keys.push(Focus::Tray);
                    if data.visible.len() <= 3 {
                        keys.extend(data.report_keys().into_iter().map(Focus::Detail));
                    }
                }
                if self.workspace_target().is_some() {
                    keys.push(Focus::Workspace);
                }
                if self.loader.is_some() {
                    keys.push(Focus::Folder);
                }
                keys
            }
            Route::Report => {
                let stage = Stage::of(data.report);
                let mut keys = vec![
                    Focus::Back,
                    Focus::Compare,
                    Focus::Export,
                    Focus::Stage(stage),
                ];
                if data
                    .active()
                    .is_some_and(|r| r.trace(data.report).is_some())
                {
                    keys.push(Focus::Table);
                    if self.samples {
                        if data.trace_page > 0 {
                            keys.push(Focus::Prev);
                        }
                        if data.trace_page < 9 {
                            keys.push(Focus::Next);
                        }
                    }
                }
                keys.push(Focus::Detail(data.report));
                keys.extend(data.report_keys().into_iter().map(Focus::Related));
                keys.extend([Focus::Copy, Focus::Method]);
                keys
            }
            Route::Compare if data.comparison.is_none() => {
                let mut keys = vec![Focus::Back];
                if self.workspace_target() == Some(Workspace::Pilot) {
                    keys.push(Focus::Workspace);
                }
                keys
            }
            Route::Compare => {
                let mut keys = Vec::new();
                if data.comparison.as_ref().is_some_and(|cmp| cmp.compatible) {
                    keys.push(Focus::Changes);
                }
                keys.extend([
                    Focus::Phase,
                    Focus::Back,
                    Focus::Side(0),
                    Focus::SideReport(0),
                    Focus::Swap,
                    Focus::Side(1),
                    Focus::SideReport(1),
                ]);
                keys.extend(data.metric_keys().into_iter().map(Focus::Detail));
                if let Some(metric) = data.comparison.as_ref().and_then(highlight) {
                    keys.push(Focus::Highlight(metric));
                }
                if !self.is_pilot() {
                    keys.extend([
                        Focus::Inspect(Stage::Closed),
                        Focus::Inspect(Stage::Uninstall),
                    ]);
                }
                keys.push(Focus::Method);
                keys
            }
            _ => Vec::new(),
        }
    }

    fn cycle_picker(&self, reverse: bool) -> Option<Message> {
        let data = self.data();
        use Message as M;
        Some(match self.focus {
            Focus::Metric => M::Metric(cycle(headlines(self.is_pilot()), &data.metric, reverse)?),
            Focus::Profile => M::Profile(cycle_optional(&data.profiles, &data.profile, reverse)),
            Focus::Scenario => {
                M::Scenario(cycle_optional(&data.scenarios, &data.scenario, reverse))
            }
            Focus::Changes => M::Changes(cycle(&Changes::ALL, &data.changes, reverse)?),
            Focus::Phase => M::Phase(cycle_optional(data.stages(), &data.phase, reverse)),
            _ => return None,
        })
    }

    fn activate(&self, space: bool) -> Option<Message> {
        use Message as M;
        Some(match self.focus {
            Focus::Query | Focus::None if self.route == Route::Index => {
                M::Report(*self.data().visible.first()?)
            }
            Focus::Retry if self.reading => M::StopLoad,
            Focus::Retry if matches!(self.notice, Some(Notice::ExportFailed)) => M::Export,
            Focus::Retry if matches!(self.notice, Some(Notice::LoadFailed)) => M::Load(None),
            Focus::Dismiss => M::Dismiss,
            Focus::Sort(sort) => M::Sort(sort),
            Focus::Order => M::Sort(self.data().order),
            Focus::Eligible => M::Eligible,
            Focus::PagePrev => M::Page(self.data().page.saturating_sub(1)),
            Focus::PageNext => M::Page(self.data().page + 1),
            Focus::Unpin(id) => M::Select(id),
            Focus::SideReport(side) => M::Report(*self.data().chosen.get(side)?),
            Focus::Highlight(k) => M::Detail(k),
            Focus::Inspect(stage) => M::Inspect(stage),
            Focus::Row(id) if space => M::Select(id),
            Focus::Row(id) => M::Report(id),
            Focus::Tray => M::Route(Route::Compare),
            Focus::Back => M::Route(Route::Index),
            Focus::Compare => M::CompareCurrent,
            Focus::Export => M::Export,
            Focus::Swap => M::Swap,
            Focus::Stage(stage) => M::SetMetric(stage.metrics()[0]),
            Focus::Detail(metric) => M::Detail(metric),
            Focus::Side(side) => M::Side(side),
            Focus::Workspace => M::Workspace(self.workspace_target()?),
            Focus::Folder => M::Load(None),
            Focus::Lab => M::Route(Route::Lab),
            Focus::Filters => M::Filters,
            Focus::Clear | Focus::Reset => M::Clear,
            Focus::Related(k) if k == self.data().report => M::Detail(k),
            Focus::Related(k) => M::SetMetric(k),
            Focus::Copy => M::Copy,
            Focus::Method => M::Route(Route::Methodology),
            Focus::Table => M::ToggleTrace,
            Focus::Prev => M::TracePage(self.data().trace_page.saturating_sub(1)),
            Focus::Next => M::TracePage(self.data().trace_page + 1),
            _ => return None,
        })
    }

    pub(super) fn candidates(&self, side: usize) -> Vec<usize> {
        let data = self.data();
        let other = data.chosen.get(1usize.saturating_sub(side)).copied();
        let query = self.selector_query.trim().to_lowercase();
        data.rows
            .iter()
            .enumerate()
            .filter(|(index, row)| {
                Some(*index) != other
                    && (query.is_empty()
                        || row.caption().to_lowercase().contains(&query)
                        || row.series.version.contains(&query)
                        || row.id.contains(&query)
                        || row.series.artifact_sha256.contains(&query))
            })
            .map(|(index, _)| index)
            .take(16)
            .collect()
    }

    fn modal_key(&self, dialog: Dialog, key: &Key, modifiers: Modifiers) -> Option<Message> {
        use Message as M;
        let mut actions = match dialog {
            Dialog::Choose(side) => self.candidates(side).into_iter().map(M::Choose).collect(),
            Dialog::Replace(_) => vec![M::Replace(0), M::Replace(1)],
            Dialog::Confirm(..) | Dialog::NoPair(_) => vec![M::Confirm],
            Dialog::Info(_) => Vec::new(),
        };
        actions.push(M::Close);
        let count = actions.len();
        match key {
            Key::Named(Named::Escape) => Some(M::Close),
            Key::Named(Named::Enter | Named::Space) => actions.get(self.dialog_focus).cloned(),
            Key::Named(
                Named::ArrowDown
                | Named::ArrowUp
                | Named::Tab
                | Named::ArrowLeft
                | Named::ArrowRight,
            ) => {
                let reverse = modifiers.shift()
                    || matches!(key, Key::Named(Named::ArrowUp | Named::ArrowLeft));
                Some(M::DialogFocus(
                    (self.dialog_focus + if reverse { count - 1 } else { 1 }) % count,
                ))
            }
            _ => None,
        }
    }

    pub fn key(&self, key: &Key, modifiers: Modifiers, _ui: Ui) -> Option<Message> {
        use Message as M;
        if let Key::Named(code @ (Named::PageDown | Named::PageUp)) = key {
            return Some(M::ScrollPage(*code == Named::PageDown));
        }
        if let Some(dialog) = self.dialog {
            return self.modal_key(dialog, key, modifiers);
        }
        let data = self.data();
        let control = modifiers.command();
        if let Key::Character(c) = key {
            // Iced routes logical characters here. Support the same physical
            // shortcut positions with the Russian keyboard layout selected.
            let code = c.to_lowercase();
            if control && matches!(code.as_str(), "o" | "щ") && self.loader.is_some() {
                return Some(M::Load(None));
            }
            if self.route == Route::Index
                && !data.rows.is_empty()
                && (code == "/" || (control && matches!(code.as_str(), "f" | "а")))
            {
                return Some(M::Focus(Focus::Query));
            }
            if self.route == Route::Report
                && data.current.is_some()
                && control
                && matches!(code.as_str(), "s" | "ы")
            {
                return Some(M::Export);
            }
            if self.route == Route::Compare
                && data.comparison.is_some()
                && !control
                && matches!(code.as_str(), "x" | "ч")
            {
                return Some(M::Swap);
            }
        }
        let Key::Named(code) = key else { return None };
        if matches!(
            code,
            Named::ArrowLeft
                | Named::ArrowUp
                | Named::ArrowRight
                | Named::ArrowDown
                | Named::Enter
                | Named::Space
        ) && let Some(msg) = self
            .cycle_picker(modifiers.shift() || matches!(code, Named::ArrowLeft | Named::ArrowUp))
        {
            return Some(msg);
        }
        match code {
            Named::Escape => Some(M::Escape),
            Named::Tab => {
                let targets = self.tab_order();
                if targets.is_empty() {
                    return None;
                }
                let current = targets.iter().position(|f| *f == self.focus);
                let next = match (current, modifiers.shift()) {
                    (None, false) => 0,
                    (None, true) => targets.len() - 1,
                    (Some(i), true) => i.checked_sub(1)?,
                    (Some(i), false) => i + 1,
                };
                targets.get(next).copied().map(M::Focus)
            }
            Named::Enter | Named::Space => self.activate(*code == Named::Space),
            Named::ArrowUp | Named::ArrowDown
                if self.route == Route::Report && !data.rows.is_empty() =>
            {
                let keys = data.report_keys();
                let i = keys.iter().position(|k| *k == data.report)?;
                let target = if *code == Named::ArrowUp {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(keys.len() - 1)
                };
                Some(M::SetMetric(keys[target]))
            }
            Named::ArrowLeft | Named::ArrowRight | Named::Home | Named::End
                if self.route == Route::Report && !data.rows.is_empty() =>
            {
                let current = match self.focus {
                    Focus::Stage(stage) => stage,
                    _ => Stage::of(data.report),
                };
                let stages = data.stages();
                let index = stages.iter().position(|&s| s == current)?;
                let len = stages.len();
                let position = match code {
                    Named::Home => 0,
                    Named::End => len - 1,
                    Named::ArrowLeft => (index + len - 1) % len,
                    _ => (index + 1) % len,
                };
                Some(M::Focus(Focus::Stage(stages[position])))
            }
            Named::ArrowUp | Named::ArrowDown | Named::Home | Named::End
                if self.route == Route::Index =>
            {
                let current = if let Focus::Row(id) = self.focus {
                    data.visible.iter().position(|&r| r == id)
                } else {
                    None
                };
                let index = match code {
                    Named::Home => 0,
                    Named::End => data.visible.len().saturating_sub(1),
                    Named::ArrowUp => current.unwrap_or(0).saturating_sub(1),
                    _ => current.map_or(0, |i| i + 1),
                };
                data.visible
                    .get(index)
                    .copied()
                    .map(|id| M::Focus(Focus::Row(id)))
            }
            _ => None,
        }
    }

    pub(super) fn move_focus(&mut self, focus: Focus, ui: Ui) -> Task<Message> {
        self.focus = focus;
        if focus == Focus::Query {
            return Task::batch([super::to_top(), operation::focus(QUERY)]);
        }
        let mut tasks = vec![operation::focus("browser-unfocus")];
        if let Focus::Row(id) = focus
            && let Some(i) = self.data().visible.iter().position(|&index| index == id)
        {
            self.last_row = Some(id);
            self.data_mut().page = i / PAGE;
            let position = (i % PAGE) as f32;
            let offset = (132. + position * 36. - ui.height * 0.52).max(0.);
            tasks.push(operation::scroll_to(
                SCROLL,
                operation::AbsoluteOffset { x: 0., y: offset },
            ));
        } else if let Focus::Detail(k) = focus {
            if self.route == Route::Report {
                tasks.push(operation::scroll_to(
                    super::report::DETAIL,
                    operation::AbsoluteOffset { x: 0., y: 120. },
                ));
            } else {
                let index = self.route == Route::Index;
                let keys = if index {
                    self.data().report_keys()
                } else {
                    self.data().metric_keys()
                };
                if let Some(i) = keys.iter().position(|m| *m == k) {
                    let row_height = if super::controls::compact(ui) {
                        28.
                    } else {
                        35.
                    };
                    let start = if index { 270. } else { 150. };
                    let y = (start + i as f32 * row_height - ui.height * 0.5).max(0.);
                    tasks.push(operation::scroll_to(
                        SCROLL,
                        operation::AbsoluteOffset { x: 0., y },
                    ));
                }
            }
        } else if let Focus::Related(metric) = focus {
            if let Some(i) = self.data().report_keys().iter().position(|m| *m == metric) {
                let row_height = if super::controls::compact(ui) {
                    29.
                } else {
                    37.
                };
                let y = (i as f32 * row_height - (ui.height - 165.) / 2.).max(0.);
                tasks.push(operation::scroll_to(
                    SCROLL,
                    operation::AbsoluteOffset { x: 0., y },
                ));
            }
        } else if matches!(
            focus,
            Focus::Copy
                | Focus::Method
                | Focus::Highlight(_)
                | Focus::Inspect(_)
                | Focus::PagePrev
                | Focus::PageNext
        ) {
            tasks.push(operation::snap_to(
                SCROLL,
                operation::RelativeOffset { x: 0., y: 1. },
            ));
        } else if matches!(focus, Focus::Table | Focus::Prev | Focus::Next) {
            tasks.push(operation::scroll_to(
                super::report::DETAIL,
                operation::AbsoluteOffset { x: 0., y: 190. },
            ));
        } else {
            tasks.push(super::to_top());
        }
        Task::batch(tasks)
    }
}
