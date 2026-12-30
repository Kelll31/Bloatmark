//! Explicit self-observation with the same renderer and widgets as the desktop.
//! Only bundled examples are reachable. The observation measures Bloatmark.
//! Screenshots are taken from the Iced compositor, never from the user's screen.
use super::{App, Boot, Message, Route, launch};
use bloatmark_i18n::Lang;
use bloatmark_lab::self_profile::{Gpu, Landmark, Profiler, Report};
use iced::{Event, Subscription, Task, window};
use serde_json::{Value, json};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

pub struct Capture {
    pub data: Value,
    pub png: Vec<u8>,
}
struct Measured {
    startup: Report,
    interval: Report,
    image: window::Screenshot,
    ticks: u32,
    reduced: bool,
    gpu: Vec<Option<f64>>,
}
#[derive(Clone, Debug)]
pub(super) enum Signal {
    First(window::Id),
    Picture(window::Screenshot),
    Second,
}

pub(super) struct Session {
    tx: Sender<Result<Measured, String>>,
    startup: Option<Profiler>,
    report: Option<Report>,
    interval: Option<Profiler>,
    finished: Option<Report>,
    pub(super) window: Option<window::Id>,
    check_gpu: bool,
    gpu: Option<Gpu>,
    readings: Vec<Option<f64>>,
    warmup: u8,
    target: u16,
    n: u16,
    warm: bool,
    ticks: u32,
    start: Instant,
    pub(super) motion: bool,
    waiting: bool,
}
/// Observe a fresh native window. A requested animation still respects the OS.
pub fn measure(
    lang: Lang,
    screen: &str,
    seconds: u16,
    motion: bool,
    gpu: bool,
) -> Result<Capture, String> {
    let start = Instant::now();
    if !(1..=300).contains(&seconds) {
        return Err("observation outside 1–300 seconds".into());
    }
    let mut boot = Boot::catalog(vec![], lang, Some(|_| Err("self profile".into())));
    boot.route = match screen {
        "index" => Route::Index,
        "studio" => Route::Studio,
        "report" => Route::Report,
        "compare" => Route::Compare,
        "lab" => Route::Lab,
        _ => return Err("unknown profile screen".into()),
    };
    let content = match boot.route {
        Route::Compare | Route::Report => {
            if bloatmark_core::pilot::seven_zip().is_none() {
                return Err(lang.t("report_pilot_unavailable").into());
            }
            "bundled_7zip_pilot"
        }
        Route::Index => "empty_index",
        _ => "synthetic_workspace",
    };
    let (tx, rx) = channel();
    boot.observation = Some(Box::new(Session {
        check_gpu: gpu,
        gpu: None,
        readings: vec![],
        warmup: 0,
        tx,
        startup: Some(Profiler::start_at(start).map_err(|e| e.to_string())?),
        report: None,
        interval: None,
        finished: None,
        window: None,
        target: seconds,
        n: 0,
        warm: false,
        ticks: 0,
        start,
        motion,
        waiting: false,
    }));
    launch(boot)?;
    let result = rx.try_recv().map_err(|_| "self profile interrupted")??;
    let size = result.image.size;
    let data = json!({
        "kind":"desktop_self_profile","schema_version":1,"lab_eligible":false,
        "screen":screen,"lang":lang.code(),"content":content,
        "dimensions_px":[size.width,size.height],"scale":result.image.scale_factor,
        "motion_requested":motion,"reduced_motion":result.reduced,"animation_updates":result.ticks,
        "startup":result.startup,"interval":result.interval,
        "gpu_requested":gpu,"gpu_engine_percent":result.gpu,
    });
    let mut png = Vec::new();
    use image::ImageEncoder;
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            &result.image.rgba,
            size.width,
            size.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    Ok(Capture { data, png })
}
/// A hidden Win32 window may never receive system-generated paint events.
/// Request only the initial frame and actual animation ticks for this window.
/// This does not read the desktop or send events to any other application.
#[cfg(windows)]
pub(super) fn request_frame(id: window::Id) -> Task<Message> {
    use raw_window_handle::RawWindowHandle;
    use windows::Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::{PostMessageW, WM_PAINT},
    };
    window::run(id, |own| {
        if let Ok(handle) = own.window_handle()
            && let RawWindowHandle::Win32(win) = handle.as_raw()
        {
            let hwnd = HWND(win.hwnd.get() as *mut _);
            // SAFETY: Iced lends the live native handle for this callback only.
            // WM_PAINT carries no data pointers and is queued to this window.
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_PAINT, WPARAM(0), LPARAM(0));
            }
        }
    })
    .discard()
}
#[cfg(not(windows))]
pub(super) fn request_frame(_: window::Id) -> Task<Message> {
    Task::none()
}

impl Session {
    pub(super) fn subscription(&self) -> Subscription<Message> {
        let second =
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Observe(Signal::Second));
        if self.window.is_none() {
            // End the raw-event subscription on the first frame. Leaving it
            // active would cause the profiler to drive its own redraw loop.
            let redraw = iced::event::listen_raw(|event, _, id| {
                matches!(event, Event::Window(window::Event::RedrawRequested(_)))
                    .then_some(Message::Observe(Signal::First(id)))
            });
            Subscription::batch([redraw, second])
        } else {
            second
        }
    }
    fn picture(&self) -> Task<Message> {
        window::screenshot(self.window.expect("redrawn window"))
            .map(|image| Message::Observe(Signal::Picture(image)))
    }
    fn done(&self, value: Result<Measured, String>) -> Task<Message> {
        let _ = self.tx.send(value);
        iced::exit()
    }
    fn handle(
        &mut self,
        signal: Signal,
        reduced: bool,
    ) -> Result<Task<Message>, Box<dyn std::error::Error>> {
        if self.start.elapsed() > Duration::from_secs(u64::from(self.target) + 30) {
            return Err(format!(
                "native window timed out (redraw={}, frame={}, warm={}, samples={})",
                self.window.is_some(),
                self.warm,
                self.report.is_some(),
                self.n
            )
            .into());
        }
        match signal {
            Signal::First(id) if self.window.is_none() => {
                self.window = Some(id);
                self.startup
                    .as_mut()
                    .expect("starting")
                    .mark(Landmark::FirstRedraw)?;
                return Ok(self.picture());
            }
            Signal::Picture(image) if self.waiting => {
                if image.rgba.is_empty()
                    || !image
                        .rgba
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[0] > 220 && p[1] > 145 && p[2] < 120)
                {
                    return Err("empty or incomplete desktop readback".into());
                }
                let startup = self.report.take().ok_or("missing startup observations")?;
                let interval = self
                    .finished
                    .take()
                    .ok_or("missing periodic observations")?;
                let gpu = std::mem::take(&mut self.readings);
                return Ok(self.done(Ok(Measured {
                    startup,
                    interval,
                    image,
                    ticks: self.ticks,
                    reduced,
                    gpu,
                })));
            }
            Signal::Picture(image) if self.startup.is_some() => {
                let tracker = self.startup.as_mut().expect("starting");
                if image.rgba.is_empty() {
                    return Err("empty compositor frame".into());
                }
                if !self.warm {
                    tracker.mark(Landmark::FirstFrame)?;
                    self.warm = true;
                    tracker.mark(Landmark::WarmRedraw)?;
                    return Ok(self.picture());
                }
                tracker.mark(Landmark::WarmFrame)?;
                self.report = Some(self.startup.take().expect("finished startup").finish()?);
                if self.check_gpu {
                    self.gpu = Gpu::start();
                }
            }
            Signal::Second if self.report.is_some() && !self.waiting => {
                if let Some(interval) = self.interval.as_mut() {
                    interval.sample()?;
                    if self.check_gpu {
                        self.readings.push(self.gpu.as_mut().and_then(Gpu::sample));
                    }
                    self.n += 1;
                    if self.n >= self.target {
                        self.finished =
                            Some(self.interval.take().ok_or("missing baseline")?.finish()?);
                        self.waiting = true;
                        return Ok(self.picture());
                    }
                } else {
                    if self.warmup < 10 && self.gpu.as_ref().is_some_and(|gpu| !gpu.is_ready()) {
                        self.warmup += 1;
                        return Ok(Task::none());
                    }
                    if let Some(gpu) = &mut self.gpu {
                        let _ = gpu.sample();
                    }
                    self.ticks = 0;
                    self.interval = Some(Profiler::start()?);
                }
            }
            _ => {}
        }
        Ok(Task::none())
    }
}
impl App {
    pub(super) fn observe(&mut self, signal: Signal) -> Task<Message> {
        let reduced = self.ui().reduced_motion;
        if let Some(probe) = self.observation.as_mut() {
            return probe
                .handle(signal, reduced)
                .unwrap_or_else(|e| probe.done(Err(e.to_string())));
        }
        Task::none()
    }
    pub(super) fn animated_tick(&mut self) {
        if let Some(probe) = self.observation.as_mut()
            && !probe.waiting
        {
            probe.ticks += 1;
        }
    }
}
