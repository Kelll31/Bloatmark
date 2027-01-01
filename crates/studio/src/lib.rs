//! Native Bloatmark shell. Only validated public projections reach the catalog.
//! Loading projects and communicating with a guest are explicit local operations.
#![deny(unsafe_op_in_unsafe_fn)]
mod background;
mod browser;
pub mod dev;
mod editor;
mod home;
mod lab;
mod msi;
mod picker;
mod preferences;
pub mod preview;
pub mod profile;
pub mod ui;
mod widgets;

use bloatmark_core::projection::PublicSeries;
use bloatmark_i18n::Lang;
use bloatmark_packaging::Stores;
use iced::{
    Element, Event, Size, Subscription, Task, Theme,
    keyboard::{self, Key, Modifiers, key::Named},
    theme::Mode,
    widget::operation,
    window,
};
use preferences::Appearance;
pub use preferences::preferred_language;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use ui::Ui;

/// The combined CLI/GUI executable is a Windows console application. Explorer
/// creates a new, otherwise empty console when a user opens it from a folder.
/// Never detach an existing terminal or a redirected command.
#[cfg(windows)]
pub fn detach_private_console() -> bool {
    use std::io::IsTerminal;
    use windows::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    if !std::io::stdout().is_terminal() || !std::io::stderr().is_terminal() {
        return false;
    }
    let mut attached = [0u32; 2];
    // SAFETY: the OS writes at most the length of this local buffer. Detach
    // affects this process only and runs before creating the first window.
    unsafe {
        GetConsoleProcessList(&mut attached) == 1
            && attached[0] == std::process::id()
            && FreeConsole().is_ok()
    }
}
#[cfg(windows)]
pub fn startup_error(reason: &str) {
    rfd::MessageDialog::new()
        .set_title("Bloatmark")
        .set_level(rfd::MessageLevel::Error)
        .set_description(reason)
        .show();
}

pub type IndexLoader = fn(&Path) -> Result<Vec<PublicSeries>, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Index,
    Report,
    Compare,
    Lab,
    Studio,
    Msi,
    Settings,
    Diagnostics,
    Methodology,
    About,
    Contribute,
    History,
    Components,
}

impl Route {
    fn catalog(self) -> bool {
        matches!(self, Self::Index | Self::Report | Self::Compare)
    }
    fn title(self, lang: Lang) -> &'static str {
        lang.t(match self {
            Self::Index => "puff_index",
            Self::Report => "puff_report",
            Self::Compare => "puff_compare",
            Self::Lab => "puff_lab",
            Self::Studio => return "Studio",
            Self::Msi => "msi_nav",
            Self::Settings => "puff_settings",
            Self::Diagnostics => "puff_diagnostics",
            Self::Components => "puff_components",
            Self::Methodology => "puff_method",
            Self::About => "puff_about",
            Self::Contribute => "studio_join",
            Self::History => "puff_history",
        })
    }
}

pub fn open_index(rows: Vec<PublicSeries>, lang: Lang) -> Result<(), String> {
    launch(Boot::catalog(rows, lang, None))
}

pub fn open_index_with_loader(
    rows: Vec<PublicSeries>,
    lang: Lang,
    loader: IndexLoader,
) -> Result<(), String> {
    launch(Boot::catalog(rows, lang, Some(loader)))
}

pub fn open(plan: &Path, lang: Lang) -> Result<(), String> {
    open_standalone(Some(plan), lang, Stores::resolve(None, Path::new("")))
}

/// No explicit plan means the embedded training project. Never pick up an
/// unrelated plan from the current directory or a portable archive.
pub fn open_standalone(plan: Option<&Path>, lang: Lang, stores: Stores) -> Result<(), String> {
    let mut boot = Boot::catalog(vec![], lang, None);
    boot.route = Route::Studio;
    boot.stores = stores;
    boot.plan = plan.map(Path::to_owned);
    launch(boot)
}

struct Boot {
    observation: Option<Box<profile::Session>>,
    route: Route,
    lang: Lang,
    rows: Vec<PublicSeries>,
    loader: Option<IndexLoader>,
    plan: Option<PathBuf>,
    stores: Stores,
}
impl Boot {
    fn catalog(rows: Vec<PublicSeries>, lang: Lang, loader: Option<IndexLoader>) -> Self {
        Self {
            observation: None,
            rows,
            lang,
            loader,
            route: Route::Index,
            plan: None,
            stores: Stores::resolve(None, Path::new("")),
        }
    }
}

fn launch(boot: Boot) -> Result<(), String> {
    let image = image::load_from_memory(include_bytes!("../../../assets/brand/fugu-128.png"))
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let icon = window::icon::from_rgba(image.into_raw(), 128, 128).map_err(|e| e.to_string())?;
    // The launcher is called once. Moving the catalog on boot avoids cloning
    // a large index on the UI thread.
    let observed = boot.observation.is_some();
    let boot = std::cell::RefCell::new(Some(boot));
    let mut application = iced::application(
        move || {
            let options = boot.borrow_mut().take().expect("single desktop instance");
            App::start(options)
        },
        App::update,
        App::view,
    )
    .title(|app: &App| format!("Bloatmark · {}", app.route.title(app.lang)))
    .window(window::Settings {
        size: Size::new(1366., 840.),
        min_size: Some(Size::new(640., 360.)),
        visible: !observed,
        position: window::Position::Centered,
        icon: Some(icon),
        exit_on_close_request: false,
        ..Default::default()
    })
    .scale_factor(|app: &App| app.zoom)
    .theme(App::theme)
    .default_font(ui::INTER)
    .subscription(App::subscription)
    .antialiasing(true);
    for bytes in ui::FONTS {
        application = application.font(bytes);
    }
    application.run().map_err(|e| e.to_string())
}

/// Iced reports the logical character. Shortcuts follow the physical key, so
/// that they also work with Caps Lock or a Russian layout.
fn shortcut(text: &str) -> Option<char> {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    let c = chars.next().filter(|_| chars.next().is_none())?;
    const RUSSIAN: &str = "йцукенгшщзфывапролдячсмитьб";
    const LATIN: &str = "qwertyuiopasdfghjklzxcvbnm,";
    let position = RUSSIAN.chars().position(|r| r == c);
    position.map_or(Some(c), |i| LATIN.chars().nth(i))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialog {
    Menu,
    Languages,
    Discard,
    Busy,
}
#[derive(Debug, Clone)]
enum Message {
    Observe(profile::Signal),
    Opened(window::Id),
    Monitor(window::Id, Option<Size>),
    Window(window::Event),
    Key(Key, Modifiers),
    System(Mode),
    Tick(iced::time::Instant),
    Go(Route),
    Back,
    Modal(Option<Dialog>),
    Quit,
    ComparePilot,
    CycleTheme,
    SetTheme(Appearance),
    Language(Lang),
    Motion(bool),
    Copy(String),
    Clear,
    Editor(editor::Message),
    Msi(msi::Message),
    Browser(browser::Message),
    Lab(lab::Message),
}

struct App {
    observation: Option<Box<profile::Session>>,
    route: Route,
    history: Vec<Route>,
    dialog: Option<Dialog>,
    dialog_focus: usize,
    lang: Lang,
    appearance: preferences::Options,
    system_dark: bool,
    system_reduced: bool,
    size: Size,
    zoom: f32,
    notice: Option<&'static str>,
    focus: bool,
    frozen: bool,
    start: iced::time::Instant,
    seconds: f32,
    browser: browser::State,
    editor: editor::State,
    msi: msi::State,
    lab: lab::Lab,
}

impl App {
    fn new(boot: Boot) -> Self {
        Self {
            observation: boot.observation,
            route: boot.route,
            history: vec![],
            dialog: None,
            dialog_focus: 0,
            lang: boot.lang,
            appearance: preferences::Options::default(),
            system_dark: true,
            system_reduced: false,
            size: Size::new(1366., 840.),
            zoom: 1.,
            notice: None,
            focus: true,
            frozen: false,
            start: iced::time::Instant::now(),
            seconds: 0.,
            browser: browser::State::new(boot.rows, boot.loader),
            editor: editor::State::new(boot.stores),
            msi: msi::State::default(),
            lab: lab::Lab::default(),
        }
    }
    fn start(mut boot: Boot) -> (Self, Task<Message>) {
        let plan = boot.plan.take();
        let mut app = Self::new(boot);
        app.system_reduced = preferences::system_reduced();
        if let Some(session) = &app.observation {
            app.appearance.reduced = !session.motion;
            app.appearance.theme = Appearance::Dark;
            if app.route.catalog() && app.route != Route::Index {
                app.browser.open_pilot();
                app.browser.open_route(app.route);
            }
            return (app, Task::none());
        }
        app.appearance = preferences::load();
        let read = if let Some(path) = plan {
            app.editor.load(path).map(Message::Editor)
        } else {
            Task::none()
        };
        (
            app,
            Task::batch([read, iced::system::theme().map(Message::System)]),
        )
    }
    fn dark(&self) -> bool {
        match self.appearance.theme {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => self.system_dark,
        }
    }
    fn theme(&self) -> Theme {
        self.ui().theme()
    }
    fn ui(&self) -> Ui {
        let mut ui = Ui::new(self.size.width, self.size.height, self.lang, self.dark());
        ui.reduced_motion =
            self.frozen || !self.focus || self.appearance.reduced || self.system_reduced;
        ui.seconds = if ui.reduced_motion { 0. } else { self.seconds };
        ui
    }
    fn page_modal(&self) -> bool {
        if self.route.catalog() {
            self.browser.modal()
        } else {
            self.route == Route::Studio && self.editor.modal()
        }
    }
    fn demo(&self) -> bool {
        match self.route {
            Route::Studio => self.editor.is_demo(),
            Route::Lab => self.lab.is_demo(),
            r if r.catalog() => self.browser.is_demo(),
            _ => false,
        }
    }
    fn go(&mut self, route: Route, remember: bool) -> Task<Message> {
        self.notice = None;
        self.dialog = None;
        if remember && self.route != route {
            if self.history.len() >= 64 {
                self.history.remove(0);
            }
            self.history.push(self.route);
        }
        self.route = route;
        if route.catalog() {
            self.browser.open_route(route);
            return self
                .browser
                .restore_scroll(route, self.ui())
                .map(Message::Browser);
        }
        if route == Route::Msi {
            // The list is a new widget and starts from its beginning.
            return self.msi.reveal(self.ui()).map(Message::Msi);
        }
        if matches!(route, Route::Diagnostics | Route::Lab) && !self.frozen {
            return self.lab.ensure_doctor().map(Message::Lab);
        }
        Task::none()
    }
    fn back(&mut self) -> Task<Message> {
        if self.dialog.take().is_some() {
            return Task::none();
        }
        let previous = self.history.pop().unwrap_or(Route::Index);
        self.go(previous, false)
    }
    fn save(&mut self) {
        if !self.frozen && preferences::save(self.appearance).is_err() {
            self.notice = Some("puff_saved_failed");
        }
    }
    fn resize(&mut self, size: Size) {
        if size.width <= 0. || size.height <= 0. {
            return;
        }
        // winit has already divided by the last application scale. Recover
        // desktop units first so repeated size events never compound the zoom.
        let width = size.width * self.zoom;
        let height = ui::desk_height(width, size.height * self.zoom);
        self.zoom = ui::fit_scale(width, height);
        self.size = Size::new(width / self.zoom, height / self.zoom);
    }
    fn update(&mut self, m: Message) -> Task<Message> {
        let ui = self.ui();
        if self.observation.is_some()
            && !matches!(
                &m,
                Message::Observe(_)
                    | Message::Opened(_)
                    | Message::Tick(_)
                    | Message::Browser(_)
                    | Message::Window(
                        window::Event::Resized(_)
                            | window::Event::Opened { .. }
                            | window::Event::CloseRequested
                    )
            )
        {
            return Task::none();
        }
        match m {
            Message::Observe(signal) => return self.observe(signal),
            Message::System(mode) => self.system_dark = !matches!(mode, Mode::Light),
            Message::Opened(id) if self.observation.is_some() => return profile::request_frame(id),
            Message::Opened(id) => {
                return window::monitor_size(id).map(move |size| Message::Monitor(id, size));
            }
            Message::Monitor(id, Some(size)) => {
                let minimum = Size::new(
                    (size.width - 40.).clamp(600., ui::MIN_WIDTH),
                    (size.height - 100.).clamp(275., ui::MIN_HEIGHT),
                );
                let limit = window::set_min_size(id, Some(minimum));
                return if size.width < 1380. || size.height < 920. {
                    Task::batch([limit, window::maximize(id, true)])
                } else {
                    limit
                };
            }
            Message::Monitor(..) => {}
            Message::Window(event) => match event {
                window::Event::Resized(size) | window::Event::Opened { size, .. } => {
                    self.resize(size)
                }
                window::Event::Focused => {
                    self.focus = true;
                    self.system_reduced = preferences::system_reduced();
                }
                window::Event::Unfocused => self.focus = false,
                window::Event::FileDropped(path)
                    if matches!(self.route, Route::Studio | Route::Msi)
                        && msi::accepts(&path)
                        && self.dialog.is_none()
                        && !self.page_modal() =>
                {
                    let read = self.msi.dropped(path).map(Message::Msi);
                    return Task::batch([self.go(Route::Msi, true), read]);
                }
                window::Event::FileDropped(path)
                    if self.route == Route::Studio
                        && self.dialog.is_none()
                        && !self.page_modal() =>
                {
                    return self.editor.load(path).map(Message::Editor);
                }
                window::Event::FileDropped(path)
                    if self.route.catalog() && self.dialog.is_none() && !self.page_modal() =>
                {
                    return self.browser.dropped(path).map(Message::Browser);
                }
                window::Event::CloseRequested => {
                    self.dialog_focus = 0;
                    if self.editor.busy() || self.lab.busy() || self.msi.saving() {
                        self.dialog = Some(Dialog::Busy);
                    } else if self.editor.dirty() {
                        self.dialog = Some(Dialog::Discard);
                    } else {
                        return iced::exit();
                    }
                }
                _ => {}
            },
            Message::Key(key, modifiers) => return self.key(key, modifiers),
            Message::Tick(now) => {
                self.animated_tick();
                self.seconds = now.saturating_duration_since(self.start).as_secs_f32();
                if let Some(id) = self.observation.as_ref().and_then(|s| s.window) {
                    return profile::request_frame(id);
                }
            }
            Message::Modal(d) => {
                self.dialog = d;
                self.dialog_focus = match d {
                    Some(Dialog::Menu) => home::TOOLS
                        .iter()
                        .position(|&r| r == self.route)
                        .unwrap_or_default(),
                    Some(Dialog::Languages) => Lang::all()
                        .iter()
                        .position(|&l| l == self.lang)
                        .unwrap_or_default(),
                    _ => 0,
                };
            }
            Message::Quit
                if self.dialog == Some(Dialog::Discard)
                    && !self.editor.busy()
                    && !self.msi.saving()
                    && !self.lab.busy() =>
            {
                return iced::exit();
            }
            Message::Quit => {}
            Message::Go(route) => return self.go(route, true),
            Message::Back => return self.back(),
            Message::ComparePilot => {
                if self.browser.open_pilot() {
                    return self.go(Route::Compare, true);
                }
            }
            Message::Language(lang) => {
                self.dialog = None;
                if !self.frozen && preferences::remember(self.lang, lang).is_err() {
                    self.notice = Some("puff_saved_failed");
                }
                self.lang = lang;
                return self.msi.translate(self.ui()).map(Message::Msi);
            }
            Message::SetTheme(theme) => {
                self.appearance.theme = theme;
                self.save();
            }
            Message::CycleTheme => {
                return self.update(Message::SetTheme(if self.dark() {
                    Appearance::Light
                } else {
                    Appearance::Dark
                }));
            }
            Message::Motion(reduced) => {
                self.appearance.reduced = reduced;
                self.save();
            }
            Message::Copy(text) => {
                self.notice = Some("puff_copied");
                return iced::clipboard::write(text);
            }
            Message::Clear => self.notice = None,
            Message::Editor(msg) => {
                let (task, route) = self.editor.update(msg, ui);
                let mut out = task.map(Message::Editor);
                if let Some(target) = route {
                    out = Task::batch([out, self.go(target, true)]);
                }
                return out;
            }
            Message::Msi(msi::Message::Copy(text)) => return self.update(Message::Copy(text)),
            Message::Msi(msg) => return self.msi.update(msg, ui).map(Message::Msi),
            Message::Browser(msg) => {
                let (task, route) = self.browser.update(msg, ui);
                let mut out = task.map(Message::Browser);
                if let Some(target) = route {
                    out = Task::batch([out, self.go(target, true)]);
                }
                return out;
            }
            Message::Lab(lab::Message::Report(newer)) => {
                self.browser.demo_report(newer);
                return self.go(Route::Report, true);
            }
            Message::Lab(msg) => return self.lab.update(msg).map(Message::Lab),
        }
        Task::none()
    }
    fn key(&mut self, key: Key, mods: Modifiers) -> Task<Message> {
        if let Some(dialog) = self.dialog {
            let size = match dialog {
                Dialog::Menu => home::TOOLS.len(),
                Dialog::Languages => Lang::all().len(),
                Dialog::Discard => 2,
                Dialog::Busy => 1,
            };
            return match key.as_ref() {
                Key::Named(Named::Escape) => self.update(Message::Modal(None)),
                Key::Named(
                    k @ (Named::ArrowUp
                    | Named::ArrowDown
                    | Named::ArrowRight
                    | Named::ArrowLeft
                    | Named::Tab),
                ) => {
                    let prev = matches!(k, Named::ArrowUp | Named::ArrowLeft)
                        || k == Named::Tab && mods.shift();
                    self.dialog_focus =
                        (self.dialog_focus + if prev { size - 1 } else { 1 }) % size;
                    Task::none()
                }
                Key::Named(Named::Enter | Named::Space) => self.update(match dialog {
                    Dialog::Languages => Message::Language(Lang::all()[self.dialog_focus]),
                    Dialog::Menu => Message::Go(home::TOOLS[self.dialog_focus]),
                    Dialog::Discard if self.dialog_focus == 1 => Message::Quit,
                    _ => Message::Modal(None),
                }),
                Key::Character(c) if self.dialog == Some(Dialog::Menu) => {
                    let actions = home::TOOLS;
                    if let Ok(n) = c.parse::<usize>()
                        && let Some(&route) = actions.get(n.wrapping_sub(1))
                    {
                        return self.go(route, true);
                    }
                    Task::none()
                }
                Key::Character(c) if self.dialog == Some(Dialog::Languages) => {
                    if let Ok(n) = c.parse::<usize>()
                        && let Some(&lang) = Lang::all().get(n.wrapping_sub(1))
                    {
                        return self.update(Message::Language(lang));
                    }
                    Task::none()
                }
                _ => Task::none(),
            };
        }
        let ui = self.ui();
        let child = match self.route {
            Route::Lab => self.lab.key(&key).map(Message::Lab),
            Route::Studio => self.editor.key(&key, mods, ui).map(Message::Editor),
            Route::Msi => self.msi.key(&key, mods).map(Message::Msi),
            r if r.catalog() => self.browser.key(&key, mods, ui).map(Message::Browser),
            _ => None,
        };
        if let Some(event) = child {
            return self.update(event);
        }
        if self.page_modal() && key != Key::Named(Named::Tab) {
            return Task::none();
        }
        let next = match key.as_ref() {
            Key::Named(Named::Escape) => Message::Back,
            Key::Named(Named::ArrowLeft) if mods.alt() => Message::Back,
            Key::Named(Named::F1) => {
                if self.route == Route::Contribute {
                    Message::Back
                } else {
                    Message::Go(Route::Contribute)
                }
            }
            Key::Named(Named::Tab) => {
                return if mods.shift() {
                    operation::focus_previous()
                } else {
                    operation::focus_next()
                };
            }
            Key::Character(c) => match shortcut(c) {
                Some(',') if mods.command() => Message::Go(Route::Settings),
                Some('1') if mods.alt() => Message::Go(Route::Index),
                Some('2') if mods.alt() => Message::Go(Route::Compare),
                Some('3') if mods.alt() => Message::Go(Route::Lab),
                Some('4') if mods.alt() => Message::Go(Route::Studio),
                Some('5') if mods.alt() => Message::Go(Route::Msi),
                Some('m') if mods.alt() => Message::Modal(Some(Dialog::Menu)),
                Some('l') if mods.alt() => Message::Modal(Some(Dialog::Languages)),
                Some('t') if mods.alt() => Message::CycleTheme,
                _ => return Task::none(),
            },
            _ => return Task::none(),
        };
        self.update(next)
    }
    fn subscription(&self) -> Subscription<Message> {
        let mut items = vec![
            window::open_events().map(Message::Opened),
            iced::event::listen_with(|event, status, _| match event {
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                    if status == iced::event::Status::Ignored =>
                {
                    Some(Message::Key(key, modifiers))
                }
                Event::Window(window::Event::RedrawRequested(_)) => None,
                Event::Window(event) => Some(Message::Window(event)),
                _ => None,
            }),
            iced::system::theme_changes().map(Message::System),
            self.lab.subscription().map(Message::Lab),
        ];
        if let Some(probe) = &self.observation {
            items.push(probe.subscription());
        }
        if self.route.catalog() {
            items.push(self.browser.subscription().map(Message::Browser));
            if self.dialog.is_none()
                && !self.page_modal()
                && self.browser.animated()
                && !self.ui().reduced_motion
            {
                items.push(iced::time::every(Duration::from_millis(50)).map(Message::Tick));
            }
        }
        if self.route == Route::Studio || self.editor.busy() {
            items.push(self.editor.subscription().map(Message::Editor));
        }
        Subscription::batch(items)
    }
    fn view(&self) -> Element<'_, Message> {
        home::view(self)
    }
}
