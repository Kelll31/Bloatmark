//! Opt-in observation of the calling process only. No target PID, child
//! process, command, file name, guest, installer, or upload is accepted.
//!
//! The output has its own schema. It is not a measured S0–S6 lab series.
use crate::{Result, Tick, Window, incomplete, invalid, summarize};
use serde::Serialize;
use std::time::{Duration, Instant};

mod gpu;
pub use gpu::Gpu;

const LIMIT: usize = 3600;

/// Requests, event-loop progress and actual frame completions are distinct.
/// The caller supplies only events it has really observed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Landmark {
    FirstRedraw,
    NextEvent,
    FirstFrame,
    WarmRedraw,
    WarmFrame,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FrameTimes {
    pub first_redraw_us: Option<u64>,
    pub next_event_us: Option<u64>,
    pub first_frame_us: Option<u64>,
    pub warm_redraw_us: Option<u64>,
    pub warm_frame_us: Option<u64>,
    /// Elapsed time from a known warm redraw request to its frame.
    /// Without a separate request timestamp this remains absent.
    pub warm_render_us: Option<u64>,
}

impl FrameTimes {
    fn with(mut self, event: Landmark, at: u64) -> Result<Self> {
        let last = [
            self.first_redraw_us,
            self.next_event_us,
            self.first_frame_us,
            self.warm_redraw_us,
            self.warm_frame_us,
        ]
        .into_iter()
        .flatten()
        .max();
        if last.is_some_and(|time| time > at) {
            return Err(invalid("frame timestamp precedes an earlier event"));
        }
        let slot = match event {
            Landmark::FirstRedraw if self.first_frame_us.is_some() => {
                return Err(invalid("first redraw after first frame"));
            }
            Landmark::NextEvent if self.first_redraw_us.is_none() => {
                return Err(invalid("next event requires first redraw"));
            }
            Landmark::WarmRedraw | Landmark::WarmFrame if self.first_frame_us.is_none() => {
                return Err(invalid("warm frame requires first frame"));
            }
            Landmark::WarmRedraw if self.warm_frame_us.is_some() => {
                return Err(invalid("warm redraw after warm frame"));
            }
            Landmark::FirstRedraw => &mut self.first_redraw_us,
            Landmark::NextEvent => &mut self.next_event_us,
            Landmark::FirstFrame => &mut self.first_frame_us,
            Landmark::WarmRedraw => &mut self.warm_redraw_us,
            Landmark::WarmFrame => &mut self.warm_frame_us,
        };
        if slot.replace(at).is_some() {
            return Err(invalid("duplicate frame event"));
        }
        self.warm_render_us = self
            .warm_redraw_us
            .zip(self.warm_frame_us)
            .map(|(start, end)| end - start);
        Ok(self)
    }
}

/// All counters are cumulative except the instantaneous memory gauges.
/// The first reading is the baseline. The last is taken during finish().
#[derive(Clone, Debug, Serialize)]
pub struct Reading {
    pub elapsed_us: u64,
    pub utc: String,
    pub landmark: Option<Landmark>,
    pub private_ws_bytes: u64,
    pub private_commit_bytes: u64,
    /// Kernel high-water mark over this process's lifetime. Includes shared pages.
    pub peak_ws_bytes: u64,
    pub cpu_100ns: u64,
    pub read_bytes: u64,
    pub write_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Totals {
    pub observation_us: u64,
    pub cpu_100ns: u64,
    /// Normalized to all active logical CPUs. Missing for very short intervals.
    pub cpu_bp: Option<u64>,
    pub read_bytes: u64,
    pub write_bytes: u64,
    pub peak_ws_bytes: u64,
    pub max_observed_private_ws_bytes: u64,
    pub max_observed_private_commit_bytes: u64,
}

fn totals(readings: &[Reading], cpus: u16) -> Result<Totals> {
    if cpus == 0 || readings.len() < 2 {
        return Err(invalid("incomplete self profile"));
    }
    let first = &readings[0];
    let last = readings.last().unwrap();
    let delta = |a: u64, b: u64| {
        b.checked_sub(a)
            .ok_or_else(|| incomplete("self counter regression"))
    };
    let observation_us = delta(first.elapsed_us, last.elapsed_us)?;
    let cpu_100ns = delta(first.cpu_100ns, last.cpu_100ns)?;
    // The shared lab sampler also requires at least a 500 ms interval.
    // 10,000 ticks/ms cancel 10,000 basis points. Use µs here for short
    // startup events and avoid rounding the CPU clock before normalizing.
    let cpu_bp = if observation_us >= 500_000 {
        let denominator = u128::from(observation_us) * u128::from(cpus);
        let bp = (u128::from(cpu_100ns) * 1000 + denominator / 2) / denominator;
        if bp > 10000 {
            return Err(incomplete("self CPU exceeds logical capacity"));
        }
        Some(bp as u64)
    } else {
        None
    };
    Ok(Totals {
        observation_us,
        cpu_100ns,
        cpu_bp,
        read_bytes: delta(first.read_bytes, last.read_bytes)?,
        write_bytes: delta(first.write_bytes, last.write_bytes)?,
        peak_ws_bytes: readings.iter().map(|r| r.peak_ws_bytes).max().unwrap(),
        max_observed_private_ws_bytes: readings.iter().map(|r| r.private_ws_bytes).max().unwrap(),
        max_observed_private_commit_bytes: readings
            .iter()
            .map(|r| r.private_commit_bytes)
            .max()
            .unwrap(),
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub kind: &'static str,
    pub scope: &'static str,
    pub lab_eligible: bool,
    pub logical_processors: u16,
    pub frames: FrameTimes,
    pub totals: Totals,
    /// The standard 1 Hz aggregation is populated only for correctly spaced
    /// calls to sample(). Frame annotations do not enter that series.
    pub periodic: Option<Window>,
    pub periodic_samples: usize,
    pub cadence_gap: bool,
    pub samples: Vec<Reading>,
}

#[derive(Debug)]
pub struct Profiler {
    origin: Instant,
    cpus: u16,
    frames: FrameTimes,
    readings: Vec<Reading>,
    ticks: Vec<Tick>,
    faulted: bool,
}

fn micros(d: Duration) -> Result<u64> {
    u64::try_from(d.as_micros()).map_err(|_| invalid("self profile duration overflow"))
}

#[cfg(windows)]
fn processors() -> Result<u16> {
    use windows_sys::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};
    // SAFETY: this system query takes only the documented all-groups value.
    let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    u16::try_from(count)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| crate::unavailable("logical processor count"))
}

#[cfg(not(windows))]
fn processors() -> Result<u16> {
    Err(crate::unavailable(
        "self profiling needs Windows process counters",
    ))
}

impl Profiler {
    pub fn start() -> Result<Self> {
        Self::start_at(Instant::now())
    }

    /// Supply an earlier monotonic origin to include pre-window setup in the
    /// frame timings. Counter deltas always begin at the first actual reading.
    pub fn start_at(origin: Instant) -> Result<Self> {
        if origin > Instant::now() {
            return Err(invalid("future self profile origin"));
        }
        let mut this = Self {
            origin,
            cpus: processors()?,
            frames: FrameTimes::default(),
            readings: Vec::new(),
            ticks: Vec::new(),
            faulted: false,
        };
        this.capture(None, true)?;
        Ok(this)
    }

    /// Take an explicit periodic sample. A gap outside 500–1500 ms prevents
    /// a standard periodic summary. No missing interval is filled with zeros.
    pub fn sample(&mut self) -> Result<()> {
        if self.ticks.len() > LIMIT {
            return Err(invalid("self profile sample limit reached"));
        }
        self.capture(None, true)
    }

    pub fn mark(&mut self, event: Landmark) -> Result<()> {
        self.mark_at(event, self.origin.elapsed())
    }

    /// Record a known timestamp relative to the profiler's origin. Counters
    /// are sampled at the call itself and never backdated to this event.
    pub fn mark_at(&mut self, event: Landmark, elapsed: Duration) -> Result<()> {
        if elapsed > self.origin.elapsed() {
            return Err(invalid("future frame timestamp"));
        }
        let frames = self.frames.with(event, micros(elapsed)?)?;
        self.capture(Some(event), false)?;
        self.frames = frames;
        Ok(())
    }

    #[cfg(not(windows))]
    fn read_current() -> Result<(crate::Sample, u64)> {
        Err(crate::unavailable(
            "self profiling needs Windows process counters",
        ))
    }

    fn capture(&mut self, landmark: Option<Landmark>, periodic: bool) -> Result<()> {
        if self.faulted {
            return Err(incomplete("self profiling counter gap"));
        }
        self.faulted = true;
        let elapsed_us = micros(self.origin.elapsed())?;
        let (sample, peak_ws_bytes) = Self::read_current()?;
        let utc = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|_| incomplete("UTC timestamp unavailable"))?;
        let reading = Reading {
            elapsed_us,
            utc,
            landmark,
            peak_ws_bytes,
            private_ws_bytes: sample
                .private_ws_bytes
                .ok_or_else(|| incomplete("private working set unavailable"))?,
            private_commit_bytes: sample
                .private_commit_bytes
                .ok_or_else(|| incomplete("private commit unavailable"))?,
            cpu_100ns: sample.cpu_100ns,
            read_bytes: sample.read_bytes,
            write_bytes: sample.write_bytes,
        };
        if self.readings.last().is_some_and(|prev| {
            prev.elapsed_us > elapsed_us
                || prev.cpu_100ns > reading.cpu_100ns
                || prev.read_bytes > reading.read_bytes
                || prev.write_bytes > reading.write_bytes
        }) {
            return Err(incomplete("self counter regression"));
        }
        if periodic {
            self.ticks.push(Tick {
                offset_ms: elapsed_us / 1000,
                utc: reading.utc.clone(),
                processes: vec![sample],
                issues: vec![],
            });
        }
        self.readings.push(reading);
        self.faulted = false;
        Ok(())
    }

    pub fn finish(mut self) -> Result<Report> {
        self.capture(None, false)?;
        let periodic_samples = self.ticks.len() - 1;
        let cadence_gap = self
            .ticks
            .windows(2)
            .any(|w| !matches!(w[1].offset_ms.checked_sub(w[0].offset_ms), Some(500..=1500)));
        let periodic = if !cadence_gap && periodic_samples > 0 {
            Some(summarize(&self.ticks, self.cpus)?)
        } else {
            None
        };
        let totals = totals(&self.readings, self.cpus)?;
        Ok(Report {
            schema_version: 1,
            kind: "self_profile",
            scope: "current_process",
            lab_eligible: false,
            logical_processors: self.cpus,
            frames: self.frames,
            totals,
            periodic,
            periodic_samples,
            cadence_gap,
            samples: self.readings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_progress_is_not_a_completed_frame() {
        let t = FrameTimes::default();
        assert!(t.with(Landmark::NextEvent, 0).is_err());
        assert!(t.with(Landmark::WarmFrame, 0).is_err());
        let t = t
            .with(Landmark::FirstRedraw, 10)
            .unwrap()
            .with(Landmark::NextEvent, 11)
            .unwrap();
        assert_eq!(t.first_frame_us, None);
        assert!(t.with(Landmark::FirstRedraw, 13).is_err());
        assert!(t.with(Landmark::FirstFrame, 9).is_err());
        let t = t.with(Landmark::FirstFrame, 20).unwrap();
        assert_eq!(
            t.with(Landmark::WarmFrame, 45).unwrap().warm_render_us,
            None
        );
        let t = t
            .with(Landmark::WarmRedraw, 40)
            .unwrap()
            .with(Landmark::WarmFrame, 45)
            .unwrap();
        assert_eq!(t.warm_render_us, Some(5));
    }
    #[test]
    fn normalized_cpu_and_peak_use_the_correct_counters() {
        let base = Reading {
            elapsed_us: 100,
            utc: String::new(),
            landmark: None,
            private_ws_bytes: 12,
            private_commit_bytes: 20,
            peak_ws_bytes: 55,
            cpu_100ns: 10,
            read_bytes: 100,
            write_bytes: 50,
        };
        let end = Reading {
            elapsed_us: 1_000_100,
            private_ws_bytes: 10,
            private_commit_bytes: 25,
            cpu_100ns: 1_000_010,
            read_bytes: 130,
            write_bytes: 60,
            ..base.clone()
        };
        let result = totals(&[base.clone(), end.clone()], 4).unwrap();
        assert_eq!(result.cpu_bp, Some(250));
        assert_eq!((result.read_bytes, result.write_bytes), (30, 10));
        assert_eq!(
            (
                result.peak_ws_bytes,
                result.max_observed_private_ws_bytes,
                result.max_observed_private_commit_bytes
            ),
            (55, 12, 25)
        );
        assert!(totals(&[end, base.clone()], 4).is_err());
        assert!(totals(std::slice::from_ref(&base), 4).is_err());
        assert_eq!(totals(&[base.clone(), base], 4).unwrap().cpu_bp, None);
    }
    #[cfg(windows)]
    #[test]
    fn observes_this_process_only_without_public_identity_fields() {
        let mut profiler = Profiler::start().unwrap();
        assert!(
            profiler
                .mark_at(Landmark::FirstRedraw, Duration::from_secs(999))
                .is_err()
        );
        profiler.mark(Landmark::FirstRedraw).unwrap();
        profiler.mark(Landmark::NextEvent).unwrap();
        let data = vec![0x51u8; 2 * 1024 * 1024];
        std::hint::black_box(&data);
        std::thread::sleep(Duration::from_millis(650));
        profiler.sample().unwrap();
        let profile = profiler.finish().unwrap();
        std::hint::black_box(&data);
        assert!(!profile.lab_eligible);
        assert_eq!(profile.frames.first_frame_us, None);
        assert_eq!(profile.samples.len(), 5);
        assert!(profile.totals.peak_ws_bytes >= profile.totals.max_observed_private_ws_bytes);
        assert!(profile.totals.max_observed_private_commit_bytes >= data.len() as u64);
        assert!(profile.totals.cpu_bp.is_some_and(|bp| bp <= 10000));
        assert_eq!(profile.periodic.is_some(), !profile.cadence_gap);
        let json = serde_json::to_string(&profile).unwrap();
        for field in [
            "pid",
            "path",
            "machine_id",
            "boot_id",
            "run_id",
            "host_profile",
            "command",
            "executable",
        ] {
            assert!(!json.contains(&format!("\"{field}\"")));
        }
    }
    #[cfg(windows)]
    #[test]
    fn a_too_short_interval_never_enters_a_one_hz_window() {
        let mut profiler = Profiler::start().unwrap();
        profiler.sample().unwrap();
        let profile = profiler.finish().unwrap();
        assert!(profile.cadence_gap && profile.periodic.is_none());
    }
    #[cfg(not(windows))]
    #[test]
    fn unsupported_platforms_never_report_fake_counters() {
        assert!(matches!(
            Profiler::start(),
            Err(crate::LabError::Unavailable(_))
        ));
    }
}
