use super::{
    Dialog, Field, Filter, Layer, List, Message, Page, Pick, Project, State,
    widgets::{SEARCH, Windows},
};
use crate::{Route, ui::Ui};
use bloatmark_packaging::Decision;
use iced::{Task, widget::operation};

impl State {
    pub(super) fn info(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), false));
    }
    pub(super) fn error(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), true));
    }
    pub(super) fn invalidate(&mut self) {
        self.record = None;
        self.output = None;
        self.verification = None;
    }

    pub(super) fn replace(&mut self, project: Project, keep_evidence: bool) {
        self.project = project;
        self.page = Page::Changes;
        self.windows = Windows::default();
        self.dialog = None;
        self.notice = None;
        self.note.clear();
        if !keep_evidence {
            self.evidence = None;
        }
        self.invalidate();
    }

    fn filter(&mut self) -> Task<Message> {
        let old = self.project.index.selection;
        self.project.refilter();
        if old != self.project.index.selection {
            self.note.clear();
        }
        self.windows.jump(List::Changes, 0)
    }

    fn snapshot_filter(&mut self) -> Task<Message> {
        if let Some(data) = &mut self.evidence {
            data.filter();
        }
        self.windows.jump(List::Evidence, 0)
    }

    fn reveal(&mut self, id: &str, reset: bool) -> Task<Message> {
        if !self.project.index.by_id.contains_key(id) {
            return Task::none();
        }
        self.page = Page::Changes;
        let old = self.project.index.selection;
        if reset {
            self.project.index.reset(&self.project.plan);
        }
        let Some(pos) = self.project.select(id) else {
            return Task::none();
        };
        if old != self.project.index.selection {
            self.note.clear();
        }
        self.notice = None;
        if reset {
            self.windows.jump(List::Changes, pos)
        } else {
            Task::none()
        }
    }

    fn decide(&mut self, ids: &[usize], decision: Decision, ui: Ui) -> Task<Message> {
        let before = &self.project.index;
        let review = before.review;
        let old_pos = before.position().unwrap_or_default();
        let log = self.project.plan.history.len();
        if let Err(e) = self.project.decide(ids, decision, &self.actor, &self.note) {
            self.error(e);
            return Task::none();
        }
        if log == self.project.plan.history.len() {
            return Task::none();
        }
        self.note.clear();
        self.invalidate();
        let next = &mut self.project.index;
        if matches!(next.filter, Filter::Review | Filter::Blockers) && decision != Decision::Review
        {
            next.selection = next
                .visible
                .get(old_pos)
                .or_else(|| next.visible.first())
                .copied();
        }
        let task = if let Some(pos) = next.position() {
            self.windows.ensure_visible(List::Changes, pos)
        } else {
            self.windows.jump(List::Changes, 0)
        };
        let done = review != 0 && next.review == 0;
        self.info(if done {
            ui.t("editor_review_complete")
        } else {
            ui.t("studio_decision_recorded")
        });
        task
    }

    fn confirm(&mut self, ui: Ui) -> Task<Message> {
        match self.dialog.take() {
            Some(Dialog::Open(path)) => self.open(path),
            Some(Dialog::Draft) => {
                if let Some(evidence) = &self.evidence {
                    match evidence.draft() {
                        Ok(project) => {
                            self.replace(project, true);
                            self.info(ui.t("studio_draft_created"));
                        }
                        Err(e) => self.error(e),
                    }
                }
                Task::none()
            }
            Some(Dialog::Batch(ids, decision, _)) => self.decide(&ids, decision, ui),
            Some(Dialog::Reuse(preview)) => {
                match self.project.reapply(&preview.previous, &self.actor) {
                    Ok(n) => {
                        self.invalidate();
                        self.info(format!("{}  {n}", ui.t("studio_decisions_reused")));
                    }
                    Err(e) => self.error(e),
                }
                self.windows.jump(List::Changes, 0)
            }
            Some(Dialog::Portable) => self.import_folder(),
            Some(Dialog::Rejected(_)) => {
                self.dialog = Some(Dialog::Portable);
                Task::none()
            }
            Some(Dialog::Export) => self.pick(Pick::Export, ui),
            _ => Task::none(),
        }
    }

    fn dismiss(&mut self) -> Task<Message> {
        if self.dialog.take().is_none() {
            self.notice = None;
        }
        let list = match self.page {
            Page::Changes => List::Changes,
            Page::Capture => List::Evidence,
            Page::History => List::History,
            Page::Build => List::Blockers,
            Page::Product | Page::Checks => return Task::none(),
        };
        self.windows.restore(list)
    }

    fn change_page(&mut self, page: Page) -> Task<Message> {
        self.dialog = None;
        self.page = page;
        self.notice = None;
        match page {
            Page::Changes => self.windows.restore(List::Changes),
            Page::History => self.windows.restore(List::History),
            Page::Capture => self.windows.restore(List::Evidence),
            Page::Build => Task::batch([
                self.windows.restore(List::Blockers),
                self.windows.restore(List::Manifest),
            ]),
            Page::Product | Page::Checks => Task::none(),
        }
    }

    /// Protected files never join an approval. Their number is shown instead
    /// of refusing the whole selection.
    fn mark_decision(&mut self, decision: Decision) -> Task<Message> {
        let plan = &self.project.plan;
        let marked = &self.project.index.marked;
        let rows: Vec<_> = marked
            .iter()
            .copied()
            .filter(|&i| {
                decision != Decision::Include
                    || bloatmark_packaging::can_include(&plan.entries[i], &plan.kind)
            })
            .collect();
        if marked.is_empty() {
            return Task::none();
        }
        let skipped = marked.len() - rows.len();
        self.dialog = Some(Dialog::Batch(rows, decision, skipped));
        self.windows.jump(List::Batch, 0)
    }

    fn import_field(&mut self, field: Field, value: String) {
        let form = &mut self.portable;
        *match field {
            Field::Name => &mut form.name,
            Field::Publisher => &mut form.publisher,
            Field::AppId => &mut form.app_id,
            Field::Version => &mut form.version,
            Field::Website | Field::Support => return,
        } = value;
    }

    fn handle(&mut self, message: Message, ui: Ui) -> Task<Message> {
        use Message as M;
        match message {
            M::Finished(delivery) => {
                self.finish(delivery, ui);
                return Task::batch([
                    self.windows.restore(List::Changes),
                    self.windows.restore(List::Evidence),
                ]);
            }
            M::Scroll(list, y, h) => self.windows.observe(list, y, h),
            M::Copy(value) => return iced::clipboard::write(value),
            M::CloseNotice => self.notice = None,
            M::Tick => {}
            // Freeze the draft while a worker has an immutable copy. In
            // particular, a completed export cannot clear a newer dirty edit.
            _ if self.busy() => {}
            M::Page(page) => return self.change_page(page),
            M::Pick(pick) => {
                if matches!(self.dialog, Some(Dialog::Menu)) {
                    self.dialog = None;
                }
                return self.pick(pick, ui);
            }
            M::Export => self.dialog = Some(Dialog::Export),
            M::Confirm => return self.confirm(ui),
            M::Dismiss => return self.dismiss(),
            M::FocusSearch => {
                if self.page != Page::Capture || self.evidence.is_none() {
                    self.page = Page::Changes;
                }
                return operation::focus(SEARCH);
            }
            M::Query(query) => {
                if self.page == Page::Capture
                    && let Some(data) = self.evidence.as_mut()
                {
                    data.query = query;
                    return self.snapshot_filter();
                }
                self.project.index.query = query;
                return self.filter();
            }
            M::Filter(f) => {
                self.project.index.filter = f;
                return self.filter();
            }
            M::Layer(layer) => {
                self.project.index.layer = if self.project.plan.kind == "portable" {
                    Layer::All
                } else {
                    layer
                };
                return self.filter();
            }
            M::Sort(order) => {
                self.project.index.sort = order;
                self.project.refilter();
                return self.windows.ensure_visible(
                    List::Changes,
                    self.project.index.position().unwrap_or_default(),
                );
            }
            M::Reset => {
                self.project.index.reset(&self.project.plan);
                self.note.clear();
                return self.windows.jump(List::Changes, 0);
            }
            M::Select(id) => return self.reveal(&id, false),
            M::Reveal(id) => return self.reveal(&id, true),
            M::Record(index) => {
                if self.page == Page::History && index < self.project.plan.history.len() {
                    self.record = Some(index);
                }
            }
            M::Step(by) => {
                if let Some(pos) = self.project.index.step(by) {
                    self.note.clear();
                    return self.windows.ensure_visible(List::Changes, pos);
                }
            }
            M::Inspector => {
                if self.project.index.selection.is_some() {
                    return operation::focus("review-note");
                }
            }
            M::Mark(id) => {
                let index = &mut self.project.index;
                if let Some(&i) = index.by_id.get(&id)
                    && index.visible.contains(&i)
                    && !index.marked.remove(&i)
                {
                    index.marked.insert(i);
                }
            }
            M::MarkAll => {
                let index = &mut self.project.index;
                if index.marked.len() == index.visible.len() {
                    index.marked.clear();
                } else {
                    index.marked.extend(index.visible.iter().copied());
                }
            }
            M::ClearMarked => self.project.index.marked.clear(),
            M::DecideMarked(decision) => return self.mark_decision(decision),
            M::Undo => match self
                .project
                .undo(&self.actor, ui.t("studio_undo_in_studio"))
            {
                Ok(()) => {
                    self.invalidate();
                    self.note.clear();
                    self.info(ui.t("studio_undo_success"));
                    return self.windows.ensure_visible(
                        List::Changes,
                        self.project.index.position().unwrap_or_default(),
                    );
                }
                Err(e) => self.error(e),
            },
            M::Actor(v) => self.actor = v,
            M::Note(v) => self.note = v,
            M::Decide(d) => {
                if let Some(i) = self.project.index.selection {
                    return self.decide(&[i], d, ui);
                }
            }
            M::Check => {
                self.project.recheck();
                self.info(ui.t("studio_plan_checked_again"));
            }
            M::Menu => self.dialog = Some(Dialog::Menu),
            M::Portable => {
                self.portable.authorized = false;
                self.portable.discard_previous = false;
                self.dialog = Some(Dialog::Portable);
            }
            M::Import(field, v) => self.import_field(field, v),
            M::Edit(field, v) => self.edit(field, v),
            M::ClearIcon => self.set_icon(None),
            M::AddShortcut => self.add_shortcut(),
            M::RemoveShortcut(i) => self.remove_shortcut(i),
            M::Shortcut(i, part, v) => self.edit_shortcut(i, part, v),
            M::Authorized => self.portable.authorized = !self.portable.authorized,
            M::Replace => self.portable.discard_previous = !self.portable.discard_previous,
            M::Reinspect => {
                if let (Some(data), Some(i)) = (&mut self.evidence, self.project.index.selection)
                    && let Some((phase, row)) = data.linked(&self.project, i)
                {
                    data.select(phase, row);
                    self.page = Page::Capture;
                    return self.windows.jump(List::Evidence, row);
                }
            }
            M::Draft => {
                self.dialog = Some(Dialog::Draft);
                if !self.dirty() {
                    return self.confirm(ui);
                }
            }
            M::Phase(phase) => {
                if let Some(data) = &mut self.evidence
                    && phase < 2
                {
                    data.phase = phase;
                }
                return self.snapshot_filter();
            }
            M::Category(filter) => {
                if let Some(data) = &mut self.evidence {
                    data.category = filter;
                }
                return self.snapshot_filter();
            }
            M::Operation(filter) => {
                if let Some(data) = &mut self.evidence {
                    data.operation = filter;
                }
                return self.snapshot_filter();
            }
            M::Ambiguous => {
                if let Some(data) = &mut self.evidence {
                    data.ambiguous_only = !data.ambiguous_only;
                }
                return self.snapshot_filter();
            }
            M::Observe(i) => {
                if let Some(data) = &mut self.evidence
                    && data.rows.contains(&i)
                {
                    data.selected = Some(i);
                }
            }
            M::Lab => {}
        }
        Task::none()
    }

    pub fn update(&mut self, message: Message, ui: Ui) -> (Task<Message>, Option<Route>) {
        let route = (matches!(message, Message::Lab) && !self.busy()).then_some(Route::Lab);
        (self.handle(message, ui), route)
    }
}
