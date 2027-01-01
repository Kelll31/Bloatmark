//! Native catalog, report and directional comparison for public projections.
//! The shell owns global navigation, settings and the application clock.
mod chart;
mod compare;
pub(crate) mod controls;
mod dialog;
mod files;
mod format;
mod index;
mod keys;
mod model;
mod report;
#[cfg(test)]
mod tests;

use crate::{Route, ui::Ui};
use bloatmark_core::{Kind as Origin, Metric, projection::PublicSeries};
use bloatmark_puff::Transition;
use iced::{
    Element, Fill, Subscription, Task,
    widget::{column, operation},
};
use model::{Changes, Collection, Sort, Stage};
use std::path::PathBuf;
use std::sync::Arc;

type View<'a> = Element<'a, Message>;
const SCROLL: &str = "browser-main";
const QUERY: &str = "browser-search";
const SELECT_QUERY: &str = "browser-selection-query";

/// Each collection retains its own filters, pair and scroll position. Cedar
/// is reachable through Lab exercises and explicit test previews only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Workspace {
    Local,
    Cedar,
    Pilot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Focus {
    None,
    Query,
    Row(usize),
    Tray,
    Back,
    Export,
    Compare,
    Swap,
    Stage(Stage),
    Detail(Metric),
    Side(usize),
    Workspace,
    Folder,
    Lab,
    Filters,
    Clear,
    Reset,
    Related(Metric),
    Copy,
    Method,
    Table,
    Prev,
    Next,
    Metric,
    Order,
    Profile,
    Scenario,
    Eligible,
    Sort(Sort),
    PagePrev,
    PageNext,
    Unpin(usize),
    Changes,
    Phase,
    SideReport(usize),
    Inspect(Stage),
    Highlight(Metric),
    Retry,
    Dismiss,
}

#[derive(Debug, Clone, Copy)]
enum Dialog {
    Replace(usize),
    Confirm(usize, usize),
    Choose(usize),
    Info(Metric),
    NoPair(usize),
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Route(Route),
    Workspace(Workspace),
    Load(Option<PathBuf>),
    Scrolled(Workspace, f32),
    InView(usize, bool),
    Loaded(u64, Result<Option<Arc<Collection>>, ()>),
    StopLoad,
    Export,
    Saved(Result<Option<String>, ()>),
    Dismiss,
    Focus(Focus),
    ScrollPage(bool),
    Escape,
    Search(String),
    Clear,
    Sort(Sort),
    Metric(Metric),
    Profile(Option<String>),
    Scenario(Option<String>),
    Eligible,
    Filters,
    Page(usize),
    Select(usize),
    Replace(usize),
    Report(usize),
    SetMetric(Metric),
    Detail(Metric),
    TracePage(usize),
    ToggleTrace,
    CompareCurrent,
    Confirm,
    Swap,
    Side(usize),
    SideFilter(String),
    Choose(usize),
    Changes(Changes),
    Phase(Option<Stage>),
    Inspect(Stage),
    Copy,
    Close,
    DialogFocus(usize),
}

#[derive(Debug, Clone)]
enum Notice {
    LoadFailed,
    ExportFailed,
    Saved(String),
    Copied,
}

pub(crate) struct State {
    local: Collection,
    demo: Collection,
    pilot: Option<Collection>,
    workspace: Workspace,
    route: Route,
    loader: Option<crate::IndexLoader>,
    generation: u64,
    reading: bool,
    writing: bool,
    notice: Option<Notice>,
    filters_open: bool,
    dialog: Option<Dialog>,
    dialog_focus: usize,
    selector_query: String,
    focus: Focus,
    last_row: Option<usize>,
    samples: bool,
    motion: [Transition; 3],
    in_view: [bool; 3],
    scroll_y: [f32; 3],
}

impl State {
    pub fn new(rows: Vec<PublicSeries>, loader: Option<crate::IndexLoader>) -> Self {
        let local = Collection::new(rows, Origin::Local);
        let notice = local.is_err().then_some(Notice::LoadFailed);
        Self {
            local: local.unwrap_or_else(|_| Collection::new(vec![], Origin::Local).unwrap()),
            demo: Collection::demo(),
            pilot: Collection::pilot(),
            workspace: Workspace::Local,
            route: Route::Index,
            loader,
            generation: 0,
            reading: false,
            writing: false,
            notice,
            filters_open: false,
            dialog: None,
            dialog_focus: 0,
            selector_query: String::new(),
            focus: Focus::None,
            last_row: None,
            samples: false,
            motion: [Transition::default(); 3],
            in_view: [false; 3],
            scroll_y: [0.; 3],
        }
    }

    pub fn is_demo(&self) -> bool {
        self.workspace == Workspace::Cedar
    }

    pub fn is_pilot(&self) -> bool {
        self.workspace == Workspace::Pilot
    }

    pub fn pilot_available(&self) -> bool {
        self.pilot.is_some()
    }

    #[cfg(test)]
    pub fn pair_versions(&self) -> Vec<String> {
        let data = self.data();
        data.chosen
            .iter()
            .map(|&i| data.rows[i].version())
            .collect()
    }

    fn workspace_target(&self) -> Option<Workspace> {
        match self.workspace {
            Workspace::Local => self.pilot_available().then_some(Workspace::Pilot),
            Workspace::Pilot | Workspace::Cedar => Some(Workspace::Local),
        }
    }
    pub fn modal(&self) -> bool {
        self.dialog.is_some()
    }

    fn data(&self) -> &Collection {
        match self.workspace {
            Workspace::Local => &self.local,
            Workspace::Cedar => &self.demo,
            Workspace::Pilot => self.pilot.as_ref().expect("checked built-in pair"),
        }
    }
    fn data_mut(&mut self) -> &mut Collection {
        match self.workspace {
            Workspace::Local => &mut self.local,
            Workspace::Cedar => &mut self.demo,
            Workspace::Pilot => self.pilot.as_mut().expect("checked built-in pair"),
        }
    }

    fn switch(&mut self, workspace: Workspace) {
        self.workspace = workspace;
        self.last_row = None;
        self.focus = Focus::None;
        self.filters_open = false;
        self.samples = false;
        self.dialog = None;
        self.notice = None;
        self.sync_motion(0., true);
    }

    pub fn open_pilot(&mut self) -> bool {
        let Some(pilot) = &mut self.pilot else {
            return false;
        };
        pilot.set_pair(0, 1);
        pilot.current = Some(1);
        pilot.report = Metric::Resident;
        pilot.changes = Changes::All;
        pilot.phase = None;
        pilot.reset_filter();
        self.scroll_y[Workspace::Pilot as usize] = 0.;
        self.switch(Workspace::Pilot);
        true
    }

    pub fn open_demo(&mut self) {
        self.demo.set_pair(0, 1);
        self.demo.current = Some(1);
        self.demo.report = Metric::Resident;
        self.switch(Workspace::Cedar);
    }

    pub fn demo_report(&mut self, newer: bool) {
        self.open_demo();
        self.demo.current = Some(usize::from(newer));
        self.sync_motion(0., true);
    }

    pub fn animated(&self) -> bool {
        if self.modal() {
            return false;
        }
        let data = self.data();
        match self.route {
            Route::Report => {
                self.in_view[0]
                    && data
                        .active()
                        .and_then(|r| r.fish_mib(data.report))
                        .is_some()
            }
            Route::Compare => {
                data.comparison.is_some()
                    && data.chosen.iter().enumerate().any(|(slot, &i)| {
                        self.in_view[slot + 1] && data.rows[i].mib(Metric::Resident).is_some()
                    })
            }
            _ => false,
        }
    }

    pub fn restore_scroll(&self, route: Route, _ui: Ui) -> Task<Message> {
        let y = if route == Route::Index {
            self.scroll_y[self.workspace as usize]
        } else {
            0.
        };
        operation::scroll_to(SCROLL, operation::AbsoluteOffset { x: 0., y })
    }

    fn return_focus(&self) -> Focus {
        self.last_row
            .filter(|i| self.data().visible.contains(i))
            .map_or(Focus::None, Focus::Row)
    }

    pub fn open_route(&mut self, route: Route) {
        if self.route != route {
            self.focus = if route == Route::Index {
                self.return_focus()
            } else {
                Focus::None
            };
            self.dialog = None;
            self.samples = false;
            self.route = route;
            self.in_view = [false; 3];
            self.sync_motion(0., true);
        }
    }

    pub fn preview(&mut self, name: &str) {
        match name {
            "empty" => self.switch(Workspace::Local),
            #[cfg(test)]
            "test-version" => {
                self.demo = tests::max_versions();
                self.switch(Workspace::Cedar);
            }
            "closed" if !self.is_pilot() => self.data_mut().report = Metric::ClosedResident,
            "uninstall" if !self.is_pilot() => self.data_mut().report = Metric::Program,
            "install" => self.data_mut().report = Metric::Installed,
            "download" => self.data_mut().report = Metric::Download,
            "cpu" => self.data_mut().report = Metric::Cpu,
            "reversed" => self.data_mut().swap(),
            "search" => {
                self.data_mut().query = self
                    .data()
                    .rows
                    .get(1)
                    .map_or_else(String::new, model::Record::caption);
                self.data_mut().filter();
            }
            "no-results" => {
                self.data_mut().query = "Missing".into();
                self.data_mut().filter();
            }
            "details" if !self.data().rows.is_empty() => {
                self.show(Dialog::Info(self.data().report))
            }
            "filters" => self.filters_open = true,
            "choose" if self.data().rows.len() == 2 => self.show(Dialog::Choose(0)),
            "confirm" if self.data().rows.len() == 2 => self.show(Dialog::Confirm(0, 1)),
            "one" => {
                self.data_mut().toggle(1);
            }
            "none" => {
                self.data_mut().toggle(1);
                self.data_mut().toggle(0);
            }
            _ => (),
        }
        self.sync_motion(0., true);
    }

    fn show(&mut self, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.dialog_focus = 0;
        self.selector_query.clear();
    }

    /// The two comparison fish always use private working set at idle.
    /// CPU changes the number, not the memory encoded by the report fish.
    fn sync_motion(&mut self, now: f32, reduced: bool) {
        let data = self.data();
        let reading = data.active().and_then(|r| r.fish_mib(data.report));
        let side = |n| {
            data.chosen
                .get(n)
                .and_then(|&id: &usize| data.rows[id].mib(Metric::Resident))
        };
        let values = [reading, side(0), side(1)];
        for (motion, value) in self.motion.iter_mut().zip(values) {
            motion.set(value, now, reduced);
        }
    }

    pub fn dropped(&self, path: PathBuf) -> Task<Message> {
        if self.loader.is_some() && self.dialog.is_none() && !self.reading {
            Task::done(Message::Load(Some(path)))
        } else {
            Task::none()
        }
    }

    fn load(&mut self, path: Option<PathBuf>, ui: Ui) -> Task<Message> {
        let Some(loader) = self.loader else {
            return Task::none();
        };
        if self.reading {
            return Task::none();
        }
        self.generation = self.generation.wrapping_add(1);
        let id = self.generation;
        self.reading = true;
        self.notice = None;
        Task::perform(
            files::load(path, loader, ui.t("studio_open_catalog")),
            move |result| Message::Loaded(id, result.map(|rows| rows.map(Arc::new))),
        )
    }

    fn apply_load(
        &mut self,
        id: u64,
        result: Result<Option<Arc<Collection>>, ()>,
    ) -> Option<Route> {
        if self.reading && self.generation == id {
            self.reading = false;
            match result {
                Ok(Some(catalog)) => {
                    let mut catalog = Arc::unwrap_or_clone(catalog);
                    catalog.retain_selection(&self.local);
                    self.local = catalog;
                    self.scroll_y[0] = 0.;
                    self.workspace = Workspace::Local;
                    self.last_row = None;
                    self.focus = Focus::None;
                    self.notice = None;
                    self.dialog = None;
                    return Some(Route::Index);
                }
                Ok(None) => (),
                Err(()) => self.notice = Some(Notice::LoadFailed),
            }
        }
        None
    }

    pub fn update(&mut self, message: Message, ui: Ui) -> (Task<Message>, Option<Route>) {
        use Message as M;
        let mut task = Task::none();
        let mut route = None;
        match message {
            M::Route(r) => route = Some(r),
            M::Scrolled(workspace, y) => self.scroll_y[workspace as usize] = y,
            M::InView(slot, visible) => {
                self.in_view[slot] = visible;
                if !visible {
                    self.motion[slot].finish();
                }
            }
            M::Workspace(Workspace::Pilot) => {
                if self.open_pilot() {
                    route = Some(Route::Compare);
                }
            }
            M::Workspace(workspace) => {
                self.switch(workspace);
                route = Some(Route::Index);
            }
            M::Load(path) => task = self.load(path, ui),
            M::Loaded(id, result) => route = self.apply_load(id, result),
            M::StopLoad => {
                self.reading = false;
                self.generation = self.generation.wrapping_add(1);
            }
            M::Export => {
                if !self.writing
                    && let Some(series) = self.data().active().map(|r| r.series.clone())
                {
                    self.writing = true;
                    self.notice = None;
                    let title = ui.t(if self.is_pilot() {
                        "browser_pilot_export_folder"
                    } else {
                        "browser_export_folder"
                    });
                    task = Task::perform(files::save(series, title), M::Saved);
                }
            }
            M::Saved(result) => {
                self.writing = false;
                self.notice = match result {
                    Ok(Some(name)) => Some(Notice::Saved(name)),
                    Err(()) => Some(Notice::ExportFailed),
                    Ok(None) => None,
                };
            }
            M::Dismiss => self.notice = None,
            M::Focus(focus) => task = self.move_focus(focus, ui),
            M::ScrollPage(down) => {
                let (id, height) = if self.dialog.is_some() {
                    (dialog::SCROLL, ui.height - 230.)
                } else if self.route == Route::Report {
                    (report::DETAIL, ui.height - 185.)
                } else {
                    (SCROLL, ui.height - 80.)
                };
                task = operation::scroll_by(
                    id,
                    operation::AbsoluteOffset {
                        x: 0.,
                        y: height.max(80.) * if down { 1. } else { -1. },
                    },
                );
            }
            M::Escape => {
                if self.dialog.is_some() {
                    self.dialog = None;
                } else if self.notice.is_some() {
                    self.notice = None;
                } else if self.route == Route::Index {
                    if self.data().query.is_empty() {
                        self.focus = self.return_focus();
                        task = operation::focus("browser-unfocus");
                    } else {
                        self.data_mut().query.clear();
                        self.data_mut().filter();
                        task = self.move_focus(Focus::Query, ui);
                    }
                } else {
                    route = Some(Route::Index);
                }
            }
            M::Search(query) => {
                self.data_mut().query = query;
                self.scroll_y[self.workspace as usize] = 0.;
                self.data_mut().filter();
                self.focus = Focus::Query;
            }
            M::Clear => {
                self.data_mut().reset_filter();
                task = self.move_focus(Focus::Query, ui);
            }
            M::Sort(order) => self.data_mut().sort(order),
            M::Metric(metric) => {
                let data = self.data_mut();
                data.metric = metric;
                data.order = Sort::Value(metric);
                data.filter();
            }
            M::Profile(profile) => {
                self.data_mut().profile = profile;
                self.data_mut().filter();
            }
            M::Scenario(scenario) => {
                self.data_mut().scenario = scenario;
                self.data_mut().filter();
            }
            M::Eligible => {
                self.data_mut().only_eligible = !self.data().only_eligible;
                self.data_mut().filter();
            }
            M::Filters => self.filters_open = !self.filters_open,
            M::Page(page) => {
                self.scroll_y[self.workspace as usize] = 0.;
                let data = self.data_mut();
                data.page = page.min(data.visible.len().saturating_sub(1) / model::PAGE);
                self.focus = Focus::None;
                task = to_top();
            }
            M::Select(id) => {
                self.last_row = Some(id);
                self.focus = self.return_focus();
                if self.data_mut().toggle(id) {
                    self.show(Dialog::Replace(id));
                }
            }
            M::Replace(side) => {
                if let Some(Dialog::Replace(index)) = self.dialog
                    && let [a, b] = self.data().chosen[..]
                {
                    let pair = if side == 0 { (index, b) } else { (a, index) };
                    self.data_mut().set_pair(pair.0, pair.1);
                    self.dialog = None;
                }
            }
            M::Report(id) => {
                if id < self.data().rows.len() {
                    let data = self.data_mut();
                    data.current = Some(id);
                    data.report = Metric::Resident;
                    data.trace_page = 0;
                    self.last_row = Some(id);
                    self.samples = false;
                    self.dialog = None;
                    route = Some(Route::Report);
                    task = to_top();
                }
            }
            M::SetMetric(k) => {
                self.data_mut().report = k;
                self.data_mut().trace_page = 0;
                self.samples = false;
                task = Task::batch([
                    self.move_focus(Focus::Related(k), ui),
                    operation::scroll_to(
                        report::DETAIL,
                        operation::AbsoluteOffset { x: 0., y: 0. },
                    ),
                ]);
            }
            M::Detail(k) => self.show(Dialog::Info(k)),
            M::ToggleTrace => {
                self.samples = !self.samples;
                self.data_mut().trace_page = 0;
            }
            M::TracePage(page) => self.data_mut().trace_page = page.min(9),
            M::CompareCurrent => {
                if let Some(id) = self.data().current {
                    if let Some(other) = self.data().suggestion(id) {
                        self.show(Dialog::Confirm(other, id));
                    } else {
                        self.show(Dialog::NoPair(id));
                    }
                }
            }
            M::Confirm => {
                match self.dialog {
                    Some(Dialog::Confirm(a, b)) => {
                        self.data_mut().set_pair(a, b);
                        route = Some(Route::Compare);
                        task = to_top();
                    }
                    Some(Dialog::NoPair(id)) => {
                        let data = self.data_mut();
                        data.chosen.clear();
                        data.toggle(id);
                        route = Some(Route::Index);
                    }
                    _ => (),
                }
                self.dialog = None;
            }
            M::Swap => self.data_mut().swap(),
            M::Side(side) => {
                self.show(Dialog::Choose(side));
                task = operation::focus(SELECT_QUERY);
            }
            M::SideFilter(query) => {
                self.selector_query = query;
                self.dialog_focus = 0;
            }
            M::Choose(id) => {
                if let Some(Dialog::Choose(side)) = self.dialog
                    && let [a, b] = self.data().chosen[..]
                {
                    let pair = if side == 0 { (id, b) } else { (a, id) };
                    self.data_mut().set_pair(pair.0, pair.1);
                    self.dialog = None;
                }
            }
            M::Changes(filter) => self.data_mut().changes = filter,
            M::Phase(phase) => self.data_mut().phase = phase,
            M::Inspect(stage) => {
                self.data_mut().phase = Some(stage);
                self.data_mut().changes = Changes::All;
                if let Some(metric) = self.data().metric_keys().first() {
                    task = self.move_focus(Focus::Detail(*metric), ui);
                }
            }
            M::Copy => {
                if let Some(record) = self.data().active() {
                    task = iced::clipboard::write(record.id.clone());
                    self.notice = Some(Notice::Copied);
                }
            }
            M::Close => self.dialog = None,
            M::DialogFocus(index) => {
                self.dialog_focus = index;
                if let Some(Dialog::Choose(side)) = self.dialog
                    && index < self.candidates(side).len()
                {
                    let offset = (50. + index as f32 * 40. - (ui.height - 185.) * 0.5).max(0.);
                    task = operation::scroll_to(
                        dialog::SCROLL,
                        operation::AbsoluteOffset { x: 0., y: offset },
                    );
                }
            }
        }
        self.sync_motion(ui.seconds, ui.reduced_motion);
        (task, route)
    }

    pub fn view(&self, ui: Ui, route: Route) -> View<'_> {
        let content = match route {
            Route::Report => self.report(ui),
            Route::Compare => self.compare_view(ui),
            _ => self.index(ui),
        };
        let base: View<'_> = if self.reading || self.writing || self.notice.is_some() {
            column![self.banner(ui), content]
                .width(Fill)
                .height(Fill)
                .into()
        } else {
            content
        };
        if let Some(dialog) = self.dialog {
            self.overlay(ui, dialog, base)
        } else {
            base
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        // TextInput consumes Escape as part of losing its native focus.
        // Forward just this captured key for clear-then-return behavior.
        if self.route == Route::Index || matches!(self.dialog, Some(Dialog::Choose(_))) {
            iced::event::listen_with(|event, status, _| match (event, status) {
                (
                    iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                        ..
                    }),
                    iced::event::Status::Captured,
                ) => Some(Message::Escape),
                _ => None,
            })
        } else {
            Subscription::none()
        }
    }
}

fn to_top() -> Task<Message> {
    operation::scroll_to(SCROLL, operation::AbsoluteOffset { x: 0., y: 0. })
}
