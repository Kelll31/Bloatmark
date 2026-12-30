use crate::{BUBBLES_MS, CHANGE_MS, Reading, SWIM_MS, geometry};

const DURATION: f32 = CHANGE_MS as f32 / 1000.0;
const LIVE_FPS: f64 = 30.0;

pub(super) fn clock(seconds: f32, stopped: bool) -> f64 {
    if stopped || !seconds.is_finite() {
        0.0
    } else {
        f64::from(seconds.max(0.0))
    }
}

/// Interruptible interpolation of the *logarithmic level*. Use elapsed
/// seconds on a monotonic application clock. No background work is spawned.
#[derive(Clone, Copy, Debug, Default)]
pub struct Transition {
    target: Option<Reading>,
    from: f64,
    start: f32,
}

impl Transition {
    pub fn new(memory_mib: Option<f64>) -> Self {
        let target = Reading::new(memory_mib);
        Self {
            target,
            from: target.map_or(0.0, |v| v.level),
            start: 0.0,
        }
    }

    /// Retarget from the currently displayed shape. Repeating a reading
    /// leaves an in-progress transition alone. Returns whether to redraw.
    pub fn set(&mut self, memory_mib: Option<f64>, now_seconds: f32, reduced_motion: bool) -> bool {
        let next = Reading::new(memory_mib);
        let stopped = reduced_motion || !now_seconds.is_finite();
        if self.target == next {
            let redraw = stopped && self.is_active(now_seconds);
            if stopped {
                self.finish();
            }
            return redraw;
        }
        let current = self.sample(now_seconds, stopped);
        let same_scale = self.target.map(|v| v.level) == next.map(|v| v.level);
        self.target = next;
        match (current, next) {
            (Some(current), Some(_)) if !stopped => {
                if !same_scale {
                    self.from = current.level;
                    self.start = now_seconds.max(0.0);
                }
            }
            _ => self.finish(),
        }
        true
    }

    /// Resolve immediately when paused, reduced motion is enabled or the
    /// panel is hidden. No stale transition resumes when it becomes visible.
    pub fn finish(&mut self) {
        self.from = self.target.map_or(0.0, |v| v.level);
    }

    /// A frame subscription is needed only while this predicate is true.
    pub fn is_active(&self, now_seconds: f32) -> bool {
        now_seconds.is_finite()
            && now_seconds < self.start + DURATION
            && self.target.is_some_and(|v| v.level != self.from)
    }

    fn sample(&self, now_seconds: f32, reduced_motion: bool) -> Option<Reading> {
        let mut reading = self.target?;
        if !reduced_motion && self.is_active(now_seconds) {
            let progress = ((now_seconds - self.start) / DURATION).clamp(0.0, 1.0);
            let eased = 0.5 - 0.5 * (std::f64::consts::PI * f64::from(progress)).cos();
            reading.level = self.from + (reading.level - self.from) * eased;
        }
        Some(reading)
    }

    pub fn level_at(&self, now_seconds: f32, reduced_motion: bool) -> Option<f32> {
        self.sample(now_seconds, reduced_motion)
            .map(|v| v.level as f32)
    }

    /// The accessible value is the real target measurement throughout.
    /// Idle movement is deliberately absent from a data transition.
    pub fn frame(&self, now_seconds: f32, reduced_motion: bool) -> String {
        self.sample(now_seconds, reduced_motion)
            .map_or_else(String::new, |reading| geometry::svg(reading, 0.0, false))
    }
}

/// Optional presentation offsets for one decorative school, in logical
/// pixels and degrees, independent of the memory indicator's geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drift {
    pub swim_y: f32,
    pub rotation_deg: f32,
    pub bubble_y: f32,
    pub bubble_opacity: f32,
}

fn phase(seconds: f64, duration_ms: u32) -> f32 {
    let time = (seconds * 1000.0 / f64::from(duration_ms)).fract();
    let x = 1.0 - (2.0 * time - 1.0).abs();
    // Invert the x coordinate of cubic-bezier(.42,0,.58,1), then take y.
    let mut u = x;
    for _ in 0..4 {
        let offset = ((0.52 * u - 0.78) * u + 1.26) * u - x;
        let derivative = (1.56 * u - 1.56) * u + 1.26;
        u -= offset / derivative;
    }
    ((3.0 - 2.0 * u) * u * u) as f32
}

pub fn drift(seconds: f32, reduced_motion: bool) -> Drift {
    if reduced_motion || !seconds.is_finite() {
        return Drift {
            swim_y: 0.0,
            rotation_deg: 0.0,
            bubble_y: 0.0,
            bubble_opacity: 1.0,
        };
    }
    let time = clock(seconds, false);
    let swim = phase(time, SWIM_MS);
    let air = phase(time, BUBBLES_MS);
    Drift {
        swim_y: 3.0 - 8.0 * swim,
        rotation_deg: -1.5 * swim,
        bubble_y: 3.0 - 6.0 * air,
        bubble_opacity: 0.69 + 0.31 * air,
    }
}

/// Bounded, one-entry cache of an SVG string or a renderer-specific handle.
/// The conversion closure runs only on a cache miss. An unknown value clears
/// the entry instead of leaving a previous result visible.
pub struct FrameCache<T> {
    entry: Option<(Reading, f64, bool, T)>,
}

impl<T> Default for FrameCache<T> {
    fn default() -> Self {
        Self { entry: None }
    }
}

impl<T> FrameCache<T> {
    fn get(
        &mut self,
        reading: Option<Reading>,
        seconds: f64,
        tight: bool,
        load: impl FnOnce(String) -> T,
    ) -> Option<&T> {
        let Some(reading) = reading else {
            self.entry = None;
            return None;
        };
        if !self
            .entry
            .as_ref()
            .is_some_and(|(r, s, compact, _)| *r == reading && *s == seconds && *compact == tight)
        {
            self.entry = Some((
                reading,
                seconds,
                tight,
                load(geometry::svg(reading, seconds, tight)),
            ));
        }
        self.entry.as_ref().map(|(_, _, _, value)| value)
    }

    /// Cap idle movement at 30 samples per second. A reduced frame never
    /// changes its key with time.
    pub fn frame(
        &mut self,
        memory_mib: Option<f64>,
        seconds: f32,
        reduced_motion: bool,
        load: impl FnOnce(String) -> T,
    ) -> Option<&T> {
        let time = (clock(seconds, reduced_motion) * LIVE_FPS).floor() / LIVE_FPS;
        self.get(Reading::new(memory_mib), time, false, load)
    }

    pub fn transition(
        &mut self,
        change: &Transition,
        now_seconds: f32,
        reduced_motion: bool,
        load: impl FnOnce(String) -> T,
    ) -> Option<&T> {
        self.get(change.sample(now_seconds, reduced_motion), 0.0, false, load)
    }

    pub fn icon(&mut self, memory_mib: Option<f64>, load: impl FnOnce(String) -> T) -> Option<&T> {
        self.get(Reading::new(memory_mib), 0.0, true, load)
    }
}
