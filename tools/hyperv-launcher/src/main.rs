//! This operator UI is private to the lab, separate from the desktop reader.
#![windows_subsystem = "windows"]
#![deny(unsafe_op_in_unsafe_fn)]
mod control;
#[cfg(test)]
mod preview;
mod shell;
mod view;
use bloatmark_i18n::Lang;
use bloatmark_packaging::Verification;
use bloatmark_studio::ui::{self, Ui};
use control::{Issue, Run};
use iced::{Event, Size, Subscription, Task, window};
use std::time::Duration;

#[derive(Debug, Clone)]
enum Message {
    Checked(control::Result<Run>),
    Check,
    Lang(Lang),
    Agree(bool),
    Terms,
    Folder,
    Opened(control::Result<()>),
    Start,
    Done(control::Result<u32>),
    Tick,
    Initial(window::Id),
    Monitor(window::Id, Option<Size>),
    Resize(Size),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Checking,
    Blocked,
    Ready,
    Running,
    Inspecting,
    Passed,
    Failed,
}
struct App {
    lang: Lang,
    stage: Stage,
    run: Option<Run>,
    reports: [Option<Verification>; 2],
    error: Option<Issue>,
    accepted: bool,
    status: String,
    zoom: f32,
    size: Size,
}
const WIDTH: f32 = 1110.;
const HEIGHT: f32 = 660.;

fn background<T: Send + 'static>(
    task: impl FnOnce() -> control::Result<T> + Send + 'static,
    reply: fn(control::Result<T>) -> Message,
) -> Task<Message> {
    Task::perform(
        async move {
            let (send, recv) = iced::futures::channel::oneshot::channel();
            if let Err(e) = std::thread::Builder::new().spawn(move || {
                let _ = send.send(task());
            }) {
                return Err(Issue::Windows(e.to_string()));
            }
            recv.await.unwrap_or(Err(Issue::Invalid))
        },
        reply,
    )
}
impl App {
    fn new(lang: Lang) -> Self {
        Self {
            lang,
            stage: Stage::Checking,
            run: None,
            reports: [None, None],
            error: None,
            accepted: false,
            status: String::new(),
            zoom: 1.,
            size: Size::new(WIDTH, HEIGHT),
        }
    }
    fn boot() -> (Self, Task<Message>) {
        let mut s = Self::new(bloatmark_studio::preferred_language());
        if let Some(run) = control::latest_run() {
            s.stage = Stage::Inspecting;
            s.run = Some(run);
            s.refresh();
            return (s, Task::none());
        }
        (s, background(control::preflight, Message::Checked))
    }
    fn ui(&self) -> Ui {
        Ui::new(self.size.width, self.size.height, self.lang, true)
    }
    fn may_start(&self) -> bool {
        self.stage == Stage::Ready && self.accepted && self.run.is_some()
    }
    fn resize(&mut self, sz: Size) {
        if sz.width <= 0. || sz.height <= 0. {
            return;
        }
        let width = sz.width * self.zoom;
        let height = (sz.height * self.zoom).min(width * 0.83);
        self.zoom = (width / WIDTH).min(height / HEIGHT).clamp(0.25, 1.);
        self.size = Size::new(width / self.zoom, height / self.zoom);
    }
    fn refresh(&mut self) {
        if let Some(run) = &self.run {
            self.status = run.latest();
            self.reports = run.reports();
            if self.stage == Stage::Inspecting {
                if self.status.starts_with("FAILED:") {
                    self.stage = Stage::Failed;
                } else if self.status == "Both independent MSI verification matrices passed" {
                    self.stage = if run.complete(&self.reports) {
                        Stage::Passed
                    } else {
                        Stage::Failed
                    };
                }
            }
        }
    }
    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Initial(id) => {
                return window::monitor_size(id).map(move |sz| Message::Monitor(id, sz));
            }
            Message::Monitor(id, Some(size))
                if size.width < WIDTH + 14. || size.height < HEIGHT + 82. =>
            {
                return window::maximize(id, true);
            }
            Message::Resize(size) => self.resize(size),
            Message::Lang(l) => self.lang = l,
            Message::Check
                if matches!(self.stage, Stage::Blocked | Stage::Passed | Stage::Failed) =>
            {
                self.run = None;
                self.reports = [None, None];
                self.status.clear();
                self.accepted = false;
                self.error = None;
                self.stage = Stage::Checking;
                return background(control::preflight, Message::Checked);
            }
            Message::Checked(result) if self.stage == Stage::Checking => {
                self.accepted = false;
                match result {
                    Ok(run) => {
                        self.stage = Stage::Ready;
                        self.run = Some(run);
                        self.error = None;
                    }
                    Err(e) => {
                        self.stage = Stage::Blocked;
                        self.error = Some(e);
                    }
                }
            }
            Message::Agree(val) if self.stage == Stage::Ready => {
                self.accepted = val;
                self.error = None;
            }
            Message::Start if self.may_start() => {
                let Some(run) = self.run.clone() else {
                    return Task::none();
                };
                let accepted = self.accepted;
                self.stage = Stage::Running;
                self.error = None;
                return background(move || run.start(accepted), Message::Done);
            }
            Message::Tick if matches!(self.stage, Stage::Inspecting | Stage::Running) => {
                self.refresh()
            }
            Message::Done(result) if self.stage == Stage::Running => {
                self.refresh();
                match result {
                    Ok(exit) => {
                        self.stage = if self
                            .run
                            .as_ref()
                            .is_some_and(|r| r.passed(exit, &self.reports))
                        {
                            Stage::Passed
                        } else {
                            Stage::Failed
                        };
                    }
                    Err(Issue::Cancelled) => {
                        self.stage = Stage::Ready;
                        self.error = Some(Issue::Cancelled);
                        self.accepted = false;
                    }
                    Err(e) => {
                        self.stage = Stage::Failed;
                        self.error = Some(e);
                    }
                }
            }
            Message::Terms => return background(control::open_terms, Message::Opened),
            Message::Folder if let Some(run) = self.run.clone() => {
                return background(move || run.folder(), Message::Opened);
            }
            Message::Opened(Err(e)) => self.error = Some(e),
            _ => {}
        }
        Task::none()
    }
    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            window::open_events().map(Message::Initial),
            iced::event::listen_with(|event, _, _| match event {
                Event::Window(
                    window::Event::Resized(size) | window::Event::Opened { size, .. },
                ) => Some(Message::Resize(size)),
                _ => None,
            }),
        ];
        if matches!(self.stage, Stage::Running | Stage::Inspecting) {
            subs.push(iced::time::every(Duration::from_secs(2)).map(|_| Message::Tick));
        }
        Subscription::batch(subs)
    }
}
fn main() -> std::process::ExitCode {
    let mut args = std::env::args_os().skip(1);
    if let Some(arg) = args.next() {
        if arg == "--status" && args.next().is_none() {
            return if control::latest_run().is_some() {
                0.into()
            } else {
                1.into()
            };
        }
        if arg == "--check" && args.next().is_none() {
            return if control::preflight().is_ok() {
                0.into()
            } else {
                1.into()
            };
        }
        return 2.into();
    }
    let icon = image::load_from_memory(include_bytes!("../../../assets/brand/fugu-128.png"))
        .ok()
        .and_then(|v| window::icon::from_rgba(v.to_rgba8().into_raw(), 128, 128).ok());
    let mut program = iced::application(App::boot, App::update, App::view)
        .title("Bloatmark · Hyper-V")
        .window(window::Settings {
            size: Size::new(WIDTH, HEIGHT),
            min_size: Some(Size::new(700., 396.)),
            position: window::Position::Centered,
            icon,
            ..Default::default()
        })
        .theme(|a: &App| a.ui().theme())
        .scale_factor(|a: &App| a.zoom)
        .default_font(ui::INTER)
        .subscription(App::subscription)
        .antialiasing(true);
    for f in ui::FONTS {
        program = program.font(f);
    }
    match program.run() {
        Ok(()) => 0.into(),
        Err(e) => {
            bloatmark_studio::startup_error(&e.to_string());
            1.into()
        }
    }
}
