use crate::{Result, incomplete, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// PID alone is not stable, even in a short measurement.
#[derive(Debug, Clone, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(deny_unknown_fields)]
pub struct ProcessKey {
    pub boot_id: String,
    pub pid: u32,
    pub started_100ns: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub key: ProcessKey,
    pub attribution: String,
    pub reason: String,
    pub exited: bool,
    pub born_in_window: bool,
    pub private_commit_bytes: Option<u64>,
    pub private_ws_bytes: Option<u64>,
    pub cpu_100ns: u64,
    pub read_bytes: u64,
    pub write_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tick {
    pub offset_ms: u64,
    pub utc: String,
    pub processes: Vec<Sample>,
    pub issues: Vec<String>,
}

pub trait ResourceSampler {
    /// Return a final sample for each process that exited during this interval.
    fn sample(&mut self, offset_ms: u64) -> Result<Tick>;
}

#[derive(Debug, Clone, Serialize)]
pub struct Window {
    pub duration_ms: u64,
    pub cpu_bp: u64,
    pub private_commit_bytes: u64,
    pub private_ws_bytes: u64,
    pub read_bytes: u64,
    pub write_bytes: u64,
}

fn median(mut measurements: Vec<u64>) -> u64 {
    measurements.sort_unstable();
    let a = measurements[(measurements.len() - 1) / 2];
    let b = measurements[measurements.len() / 2];
    a + (b - a).div_ceil(2)
}
fn add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b).ok_or_else(|| invalid("counter overflow"))
}

/// The first tick is the baseline. Aggregate processes at each subsequent
/// instant *before* taking the median. No shared working sets enter the sum.
pub fn summarize(ticks: &[Tick], vcpus: u16) -> Result<Window> {
    if vcpus == 0 || !(2..=3601).contains(&ticks.len()) {
        return Err(invalid("invalid observation window"));
    }
    let mut previous: BTreeMap<&ProcessKey, &Sample> = BTreeMap::new();
    let mut retired = BTreeSet::new();
    let mut ws = Vec::new();
    let mut commit = Vec::new();
    let mut cpu = 0u64;
    let mut read = 0u64;
    let mut written = 0u64;
    let mut boot = None;
    for (index, tick) in ticks.iter().enumerate() {
        if !tick.issues.is_empty() || tick.processes.len() > 256 {
            return Err(incomplete("process collection gap or unknown attribution"));
        }
        if index > 0
            && !matches!(
                tick.offset_ms.checked_sub(ticks[index - 1].offset_ms),
                Some(500..=1500)
            )
        {
            return Err(incomplete("sample clock gap"));
        }
        let mut current = BTreeMap::new();
        let mut resident = 0;
        let mut allocated = 0;
        let mut seen = BTreeSet::new();
        let mut active_pids = BTreeSet::new();
        for process in &tick.processes {
            if process.attribution == "background" {
                continue;
            }
            if !matches!(process.attribution.as_str(), "direct" | "corroborated")
                || process.reason.is_empty()
            {
                return Err(incomplete("unresolved process ownership"));
            }
            if !seen.insert(&process.key)
                || retired.contains(&process.key)
                || (!process.exited && !active_pids.insert(process.key.pid))
                || process.key.pid == 0
                || process.key.boot_id.is_empty()
                || boot
                    .replace(&process.key.boot_id)
                    .is_some_and(|id| id != &process.key.boot_id)
            {
                return Err(invalid("duplicate process instance or changed boot ID"));
            }
            let old = previous.remove(&process.key);
            if index > 0 {
                if old.is_none() && !process.born_in_window {
                    return Err(incomplete("no starting counter for new participant"));
                }
                let delta = |counter: fn(&Sample) -> u64| {
                    counter(process)
                        .checked_sub(old.map_or(0, counter))
                        .ok_or_else(|| invalid("counter regression"))
                };
                cpu = add(cpu, delta(|s| s.cpu_100ns)?)?;
                read = add(read, delta(|s| s.read_bytes)?)?;
                written = add(written, delta(|s| s.write_bytes)?)?;
            }
            if process.exited {
                retired.insert(&process.key);
            } else {
                resident = add(
                    resident,
                    process
                        .private_ws_bytes
                        .ok_or_else(|| incomplete("private working set unavailable"))?,
                )?;
                allocated = add(
                    allocated,
                    process
                        .private_commit_bytes
                        .ok_or_else(|| incomplete("private commit unavailable"))?,
                )?;
                current.insert(&process.key, process);
            }
        }
        if !previous.is_empty() {
            return Err(incomplete("missing terminal process counters"));
        }
        previous = current;
        if index > 0 {
            ws.push(resident);
            commit.push(allocated);
        }
    }
    let duration_ms = ticks.last().unwrap().offset_ms - ticks[0].offset_ms;
    // 10,000 ticks of 100 ns per ms cancel the 10,000 basis points per CPU.
    let denominator = duration_ms * u64::from(vcpus);
    let cpu_bp = add(cpu, denominator / 2)? / denominator;
    if cpu_bp > 10000 {
        return Err(incomplete("CPU exceeds guest capacity"));
    }
    Ok(Window {
        duration_ms,
        cpu_bp,
        private_commit_bytes: median(commit),
        private_ws_bytes: median(ws),
        read_bytes: read,
        write_bytes: written,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn proc(pid: u32, cpu: u64, ws: u64) -> Sample {
        Sample {
            key: ProcessKey {
                boot_id: "boot".into(),
                pid,
                started_100ns: 123,
            },
            attribution: "direct".into(),
            reason: "observed_child".into(),
            exited: false,
            born_in_window: false,
            private_commit_bytes: Some(2 * ws),
            private_ws_bytes: Some(ws),
            cpu_100ns: cpu,
            read_bytes: cpu / 10,
            write_bytes: cpu / 5,
        }
    }
    fn tick(offset_ms: u64, processes: Vec<Sample>) -> Tick {
        Tick {
            offset_ms,
            utc: crate::timestamp(),
            processes,
            issues: Vec::new(),
        }
    }
    #[test]
    fn sums_before_median_and_includes_exit_and_pid_reuse() {
        let mut exit = proc(1, 2_000_000, 20);
        exit.exited = true;
        exit.private_ws_bytes = None;
        let mut replacement = proc(1, 1_000_000, 60);
        replacement.key.started_100ns = 456;
        replacement.born_in_window = true;
        let s = summarize(
            &[
                tick(0, vec![proc(1, 0, 20), proc(2, 0, 30)]),
                tick(1000, vec![proc(1, 1_000_000, 20), proc(2, 500_000, 30)]),
                tick(2000, vec![exit, replacement, proc(2, 1_000_000, 10)]),
            ],
            4,
        )
        .unwrap();
        assert_eq!(
            (
                s.cpu_bp,
                s.private_ws_bytes,
                s.private_commit_bytes,
                s.read_bytes
            ),
            (500, 60, 120, 400_000)
        );
    }
    #[test]
    fn refuses_ambiguous_services_missing_exit_and_clocks() {
        let mut service = proc(3, 0, 32);
        service.attribution = "ambiguous".into();
        assert!(summarize(&[tick(0, vec![service]), tick(1000, vec![])], 4).is_err());
        assert!(summarize(&[tick(0, vec![proc(3, 0, 32)]), tick(1000, vec![])], 4).is_err());
        assert!(summarize(&[tick(0, vec![]), tick(2200, vec![])], 4).is_err());
        assert_eq!(
            summarize(&[tick(0, vec![]), tick(1000, vec![])], 4)
                .unwrap()
                .private_ws_bytes,
            0
        );
    }
}
