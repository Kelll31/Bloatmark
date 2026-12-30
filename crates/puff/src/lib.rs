//! Bloatmark's memory indicator. All coordinates come from the Puff 1.1
//! shape model. Rendering needs neither a window nor a timer.

#![forbid(unsafe_code)]

mod demo;
mod geometry;
mod motion;

pub use demo::demo_svg;
pub use motion::{Drift, FrameCache, Transition, drift};

pub const MIN_MIB: f64 = 32.0;
pub const MAX_MIB: f64 = 8192.0;
pub const CHANGE_MS: u32 = 480;
pub const SWIM_MS: u32 = 4200;
pub const BUBBLES_MS: u32 = 3200;
pub const VIEW_BOX: &str = "-230 -190 460 380";
pub const SUN: &str = "#ffcf47";
pub const INK: &str = "#091820";

/// Convert bytes before rounding for display.
pub fn mib(bytes: Option<u64>) -> Option<f64> {
    bytes.map(|value| value as f64 / 1_048_576.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Reading {
    mib: f64,
    level: f64,
}

impl Reading {
    fn new(memory_mib: Option<f64>) -> Option<Self> {
        let value = memory_mib.filter(|value| value.is_finite() && *value >= 0.0)?;
        let level = if value <= MIN_MIB {
            0.0
        } else if value >= MAX_MIB {
            1.0
        } else {
            (value / MIN_MIB).log2() / 8.0
        };
        Some(Self {
            mib: value.abs(),
            level,
        })
    }
}

/// A missing or invalid measurement has no level. Zero is a valid measurement.
pub fn level(memory_mib: Option<f64>) -> Option<f32> {
    Reading::new(memory_mib).map(|reading| reading.level as f32)
}

/// One self-contained 460 × 380 SVG. The clock is in seconds. Use a reduced
/// frame for a report or printout. Missing or invalid input yields no SVG.
pub fn frame(memory_mib: Option<f64>, seconds: f32, reduced_motion: bool) -> String {
    Reading::new(memory_mib).map_or_else(String::new, |reading| {
        geometry::svg(reading, motion::clock(seconds, reduced_motion), false)
    })
}

/// A stationary image with a tight viewBox and six units of padding.
/// Use the fixed frame instead where relative size carries meaning.
pub fn icon(memory_mib: Option<f64>) -> String {
    Reading::new(memory_mib).map_or_else(String::new, |reading| geometry::svg(reading, 0.0, true))
}

#[cfg(test)]
mod tests;
