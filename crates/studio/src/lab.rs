//! Native lab operations. Simulation uses embedded observations and never
//! crosses the guest boundary. Real measurements always go through lab::run.
mod views;
pub(super) use views::{diagnostics, history, view};

use crate::picker;
use bloatmark_core::{DEMO_A, DEMO_B, Metric, Series, summarize};
use bloatmark_lab::{self as backend, Doctor, RunControl};
use iced::{Subscription, Task};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const STEPS: [(&str, &str, Metric); 5] = [
    ("puff_download", "dl", Metric::Download),
    ("puff_install", "box", Metric::Installed),
    ("puff_opened", "pc", Metric::Resident),
    ("puff_closed", "off", Metric::ClosedResident),
    ("puff_uninstall", "bin", Metric::Program),
];
const STEP: Duration = Duration::from_millis(760);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Recipe,
    Profile,
    Out,
    Journal,
}
#[derive(Debug, Clone)]
pub(super) enum Message {
    Probe,
    Probed(Arc<Doctor>),
    Mode(bool),
    Release(bool),
    Inspect(usize),
    ToggleDemo,
    Tick(Instant),
    Report(bool),
    Pick(Pick),
    Selected(Pick, Option<PathBuf>),
    Journal(Result<Vec<Entry>, ()>),
    Start,
    Cancel,
    Finished(Result<(usize, usize), RunFailure>),
}
#[derive(Debug, Clone)]
pub(super) struct RunFailure {
    detail: String,
    cancelled: bool,
}
#[derive(Debug, Clone)]
pub(super) struct Entry {
    when: String,
    source: String,
    status: String,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Ready,
    Playing,
    Stopping,
    Done,
    Cancelled,
    Partial,
    Failed,
}
impl Stage {
    fn active(self) -> bool {
        matches!(self, Self::Playing | Self::Stopping)
    }
    fn key(self, demo: bool) -> &'static str {
        match self {
            Self::Ready if demo => "puff_demo_ready",
            Self::Ready => "puff_ready",
            Self::Playing => "puff_running",
            Self::Stopping => "puff_stopping",
            Self::Done if demo => "puff_demo_done",
            Self::Done => "puff_done",
            Self::Cancelled => "puff_cancelled",
            Self::Partial => "puff_partial",
            Self::Failed => "puff_failed",
        }
    }
}

pub(super) struct Lab {
    real: bool,
    newer: bool,
    fixtures: [Series; 2],
    stage: Stage,
    step: usize,
    selected: usize,
    start: Option<Instant>,
    elapsed: Duration,
    doctor: Option<Arc<Doctor>>,
    probing: bool,
    recipe: Option<PathBuf>,
    profile: Option<PathBuf>,
    output: Option<PathBuf>,
    session: Vec<Entry>,
    events: Vec<Entry>,
    failed_journal: bool,
    control: RunControl,
    problem: Option<String>,
    destination: Option<PathBuf>,
}
impl Default for Lab {
    fn default() -> Self {
        Self {
            real: false,
            newer: true,
            fixtures: [DEMO_A, DEMO_B]
                .map(|bytes| Series::parse_demo(bytes).expect("checked Cedar input")),
            stage: Stage::Ready,
            step: 0,
            selected: 2,
            start: None,
            elapsed: Duration::ZERO,
            doctor: None,
            probing: false,
            recipe: None,
            profile: None,
            output: None,
            session: vec![],
            events: vec![],
            failed_journal: false,
            control: RunControl::default(),
            problem: None,
            destination: None,
        }
    }
}
fn elapsed(duration: Duration) -> String {
    let s = duration.as_secs();
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

fn journal(path: &Path) -> Result<Vec<Entry>, ()> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let metadata = path.symlink_metadata().map_err(|_| ())?;
    if !metadata.file_type().is_file() || metadata.len() > LIMIT {
        return Err(());
    }
    let mut contents = String::new();
    std::fs::File::open(path)
        .map_err(|_| ())?
        .take(LIMIT + 1)
        .read_to_string(&mut contents)
        .map_err(|_| ())?;
    if contents.len() as u64 > LIMIT {
        return Err(());
    }
    let mut entries = vec![];
    for line in contents.lines() {
        if line.len() > 4096 || entries.len() >= 4096 {
            return Err(());
        }
        let doc: serde_json::Value = serde_json::from_str(line).map_err(|_| ())?;
        let get = |key: &str| {
            doc.get(key)
                .and_then(|v| v.as_str())
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 128
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"._-:+".contains(&c))
                })
                .map(str::to_owned)
                .ok_or(())
        };
        let status = get("event")?;
        if !matches!(
            status.as_str(),
            "reserving"
                | "reserved"
                | "start"
                | "resume_after_install_restart"
                | "resume_after_logon"
                | "recorded"
                | "failed_released"
                | "released"
                | "diagnostic"
                | "release_failed"
        ) {
            return Err(());
        }
        let status = if status == "diagnostic" {
            format!("{} · {}", get("phase")?, get("error")?)
        } else {
            status
        };
        entries.push(Entry {
            when: get("utc")?,
            source: get("run_id")?,
            status,
        });
    }
    if entries.is_empty() {
        return Err(());
    }
    Ok(entries)
}

impl Lab {
    pub(super) fn is_demo(&self) -> bool {
        !self.real
    }
    pub(super) fn busy(&self) -> bool {
        self.real && self.stage.active()
    }
    pub(super) fn ensure_doctor(&mut self) -> Task<Message> {
        if self.doctor.is_none() && !self.probing {
            self.update(Message::Probe)
        } else {
            Task::none()
        }
    }
    pub(super) fn subscription(&self) -> Subscription<Message> {
        if self.stage.active() {
            iced::time::every(Duration::from_millis(if self.real { 350 } else { 100 }))
                .map(Message::Tick)
        } else {
            Subscription::none()
        }
    }
    pub(super) fn key(&self, key: &iced::keyboard::Key) -> Option<Message> {
        use iced::keyboard::{Key, key::Named};
        if self.real {
            return None;
        }
        match key.as_ref() {
            Key::Named(Named::ArrowDown) => {
                Some(Message::Inspect((self.selected + 1) % STEPS.len()))
            }
            Key::Named(Named::ArrowUp) => Some(Message::Inspect(
                (self.selected + STEPS.len() - 1) % STEPS.len(),
            )),
            Key::Named(Named::Enter) if self.stage == Stage::Done => {
                Some(Message::Report(self.newer))
            }
            Key::Named(Named::Space | Named::Enter) => Some(Message::ToggleDemo),
            _ => None,
        }
    }
    fn series(&self) -> &Series {
        &self.fixtures[usize::from(self.newer)]
    }
    fn metric(&self, m: Metric) -> Option<f64> {
        summarize(self.series(), m).median.map(|v| v / 1_048_576.)
    }
    fn reset(&mut self) {
        self.stage = Stage::Ready;
        self.start = None;
        self.step = 0;
        self.elapsed = Duration::ZERO;
        self.problem = None;
        self.destination = None;
    }
    fn record(&mut self, outcome: Stage) {
        self.stage = outcome;
        let source = if self.real {
            self.destination
                .as_deref()
                .and_then(Path::file_name)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            format!("DEMO · Cedar {}", self.series().version)
        };
        self.session.push(Entry {
            when: elapsed(self.elapsed),
            source,
            status: outcome.key(!self.real).to_owned(),
        });
    }
    fn ready(&self) -> bool {
        self.real
            && !self.probing
            && !self.stage.active()
            && self.doctor.as_ref().is_some_and(|d| d.lab_ready)
            && self.recipe.is_some()
            && self.profile.is_some()
            && self.output.is_some()
    }
    pub(super) fn preview(&mut self, name: &str) {
        match name {
            "blocked" | "diagnostics" => {
                self.real = true;
                self.doctor = Some(Arc::new(Doctor {
                    platform: "Windows · DEMO".into(),
                    hyper_v_provider: false,
                    guest_service_registered: false,
                    enrollment_present: false,
                    lab_ready: false,
                    available_bytes: None,
                    affected_commands: vec![],
                    blockers: vec![],
                    pending_leases: 0,
                }));
            }
            "done" => {
                self.stage = Stage::Done;
                self.step = 5;
                self.elapsed = STEP * 5;
            }
            "running" => {
                self.stage = Stage::Playing;
                self.step = 2;
                self.elapsed = STEP * 2;
            }
            "cancelled" => {
                self.stage = Stage::Cancelled;
                self.step = 1;
            }
            _ => {}
        }
    }
    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Probe if !self.probing && !self.stage.active() => {
                self.probing = true;
                return Task::perform(async { Arc::new(backend::doctor()) }, Message::Probed);
            }
            Message::Probed(report) => {
                self.probing = false;
                self.doctor = Some(report);
            }
            Message::Mode(real) if !self.stage.active() && real != self.real => {
                self.real = real;
                self.reset();
                if real {
                    return self.ensure_doctor();
                }
            }
            Message::Release(newer)
                if !self.real && !self.stage.active() && self.newer != newer =>
            {
                self.newer = newer;
                self.reset();
            }
            Message::Inspect(index) if !self.real && index < STEPS.len() => self.selected = index,
            Message::ToggleDemo if !self.real => {
                if self.stage.active() {
                    self.stage = Stage::Stopping;
                } else {
                    self.reset();
                    self.selected = 0;
                    self.stage = Stage::Playing;
                    self.start = Some(Instant::now());
                }
            }
            Message::Tick(now) if self.stage.active() => {
                if let Some(start) = self.start {
                    self.elapsed = now.saturating_duration_since(start);
                }
                if !self.real {
                    if self.stage == Stage::Stopping {
                        self.record(Stage::Cancelled);
                    } else {
                        let previous = self.step;
                        self.step = (self.elapsed.as_millis() / STEP.as_millis())
                            .min(STEPS.len() as u128) as usize;
                        if self.selected == previous && self.step < STEPS.len() {
                            self.selected = self.step;
                        }
                        if self.step == STEPS.len() {
                            self.record(Stage::Done);
                        }
                    }
                }
            }
            Message::Pick(which) if !self.stage.active() => {
                return Task::perform(
                    async move {
                        let dialog = rfd::FileDialog::new();
                        match which {
                            Pick::Out => picker::folder(dialog),
                            Pick::Journal => {
                                picker::file(dialog.add_filter("JSON Lines", &["jsonl"]))
                            }
                            _ => picker::file(dialog.add_filter("TOML", &["toml"])),
                        }
                    },
                    move |path| Message::Selected(which, path),
                );
            }
            Message::Selected(which, Some(path)) if !self.stage.active() => {
                if which == Pick::Journal {
                    return Task::perform(async move { journal(&path) }, Message::Journal);
                }
                self.reset();
                match which {
                    Pick::Out => self.output = Some(path),
                    Pick::Profile => self.profile = Some(path),
                    Pick::Recipe => self.recipe = Some(path),
                    Pick::Journal => {}
                }
            }
            Message::Journal(result) => {
                self.failed_journal = result.is_err();
                self.events = result.unwrap_or_default();
            }
            Message::Start if self.ready() => {
                let (Some(recipe), Some(profile), Some(folder)) =
                    (&self.recipe, &self.profile, &self.output)
                else {
                    return Task::none();
                };
                let id = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let out = folder.join(format!("capture-{id}"));
                let (recipe, profile) = (recipe.clone(), profile.clone());
                self.reset();
                self.control = RunControl::default();
                let control = self.control.clone();
                self.stage = Stage::Playing;
                self.start = Some(Instant::now());
                self.destination = Some(out.clone());
                return Task::perform(
                    async move {
                        backend::run_monitored(&recipe,&profile,3,&out,control)
                        .map(|report|(report.complete,report.attempted))
                        .map_err(|e|RunFailure{cancelled:matches!(&e,backend::LabError::Incomplete(text) if text.contains("cancelled")),detail:e.to_string()})
                    },
                    Message::Finished,
                );
            }
            Message::Cancel if self.real && self.stage == Stage::Playing => {
                self.stage = Stage::Stopping;
                self.control.cancel();
            }
            Message::Finished(result) if self.busy() => {
                if let Some(start) = self.start {
                    self.elapsed = start.elapsed();
                }
                let stage = match result {
                    Ok((complete, total)) if total == 6 && complete == total => Stage::Done,
                    Ok(_) => Stage::Partial,
                    Err(fail) => {
                        self.problem = Some(fail.detail);
                        if fail.cancelled {
                            Stage::Cancelled
                        } else {
                            Stage::Failed
                        }
                    }
                };
                self.record(stage);
                self.doctor = None;
                return self.ensure_doctor();
            }
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn send(lab: &mut Lab, m: Message) {
        let _ = lab.update(m);
    }
    #[test]
    fn replay_uses_only_validated_series_and_never_opens_a_guest() {
        let mut lab = Lab::default();
        for (latest, mb) in [(true, 88.), (false, 80.)] {
            send(&mut lab, Message::Release(latest));
            send(&mut lab, Message::ToggleDemo);
            let start = lab.start.unwrap();
            send(&mut lab, Message::Mode(true));
            assert!(lab.is_demo());
            send(&mut lab, Message::Tick(start + STEP * 2));
            assert_eq!(lab.step, 2);
            assert_eq!(lab.metric(Metric::Resident), Some(mb));
            assert_eq!(lab.metric(Metric::ClosedResident), None);
            send(&mut lab, Message::Tick(start + STEP * 5));
            assert_eq!(lab.stage, Stage::Done);
            assert!(lab.destination.is_none());
        }
        assert_eq!(lab.session.len(), 2);
    }
    #[test]
    fn request_and_acknowledgement_are_separate_and_no_host_fallback() {
        let mut lab = Lab::default();
        send(&mut lab, Message::ToggleDemo);
        send(&mut lab, Message::ToggleDemo);
        assert_eq!(lab.stage, Stage::Stopping);
        send(
            &mut lab,
            Message::Tick(Instant::now() + Duration::from_secs(8)),
        );
        assert_eq!(lab.stage, Stage::Cancelled);
        lab.preview("blocked");
        send(&mut lab, Message::Start);
        assert!(!lab.busy());
        assert!(lab.destination.is_none());
    }
    #[test]
    fn manual_inspection_and_automatic_playback_have_distinct_state() {
        let mut lab = Lab::default();
        send(&mut lab, Message::ToggleDemo);
        let start = lab.start.unwrap();
        send(&mut lab, Message::Tick(start + STEP));
        assert_eq!(lab.selected, 1);
        send(&mut lab, Message::Inspect(4));
        send(&mut lab, Message::Tick(start + STEP * 2));
        assert_eq!((lab.selected, lab.step), (4, 2));
        send(&mut lab, Message::Inspect(99));
        assert_eq!(lab.selected, 4);
        send(&mut lab, Message::Tick(start + STEP * 5));
        assert!(lab.start.is_some());
        assert_eq!(lab.stage, Stage::Done);
    }
    #[test]
    fn malformed_journals_are_not_treated_as_completed_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("journal.jsonl");
        std::fs::write(
            &path,
            r#"{"run_id":"a-1","event":"started!","utc":"2026-12-29"}"#,
        )
        .unwrap();
        assert!(journal(&path).is_err());
        std::fs::write(
            &path,
            r#"{"run_id":"a-1","event":"reserving","utc":"2026-12-29"}"#,
        )
        .unwrap();
        assert_eq!(journal(&path).unwrap().len(), 1);
    }
}
