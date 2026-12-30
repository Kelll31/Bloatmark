//! Windows counters on explicit process handles only. We do not enumerate
//! unrelated processes or attribute an entire shared service to Cedar.
use crate::{ProcessKey, ResourceSampler, Result, Sample, Tick, incomplete, timestamp};
use std::io;
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::process::Child;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows_sys::Win32::System::Threading::{
    GetProcessIoCounters, GetProcessTimes, GetSystemTimes, IO_COUNTERS,
};

fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

pub(super) fn system_times() -> Result<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: all three FILETIMEs are distinct writable values. No thread
    // or process handle is acquired. Kernel time includes idle time.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok((ticks(idle), ticks(kernel) + ticks(user)))
}

pub(super) fn usage(before: (u64, u64), after: (u64, u64)) -> Result<u16> {
    let total = after
        .1
        .checked_sub(before.1)
        .filter(|v| *v != 0)
        .ok_or_else(|| incomplete("no guest CPU time elapsed"))?;
    let idle = after
        .0
        .checked_sub(before.0)
        .filter(|v| *v <= total)
        .ok_or_else(|| incomplete("guest CPU clock regression"))?;
    Ok(((u128::from(total - idle) * 10000 + u128::from(total / 2)) / u128::from(total)) as u16)
}

fn counters(handle: RawHandle, pid: u32, boot_id: &str, exited: bool) -> Result<Sample> {
    counters_and_peak(handle, pid, boot_id, exited).map(|(sample, _)| sample)
}

impl crate::self_profile::Profiler {
    pub(crate) fn read_current() -> Result<(Sample, u64)> {
        // SAFETY: GetCurrentProcess returns a borrowed pseudohandle for the
        // caller. It cannot designate a target chosen by any input.
        let own = unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() };
        let (sample, peak) = counters_and_peak(own, std::process::id(), "self", false)?;
        Ok((
            sample,
            peak.ok_or_else(|| incomplete("process peak unavailable"))?,
        ))
    }
}

fn counters_and_peak(
    handle: RawHandle,
    pid: u32,
    boot_id: &str,
    exited: bool,
) -> Result<(Sample, Option<u64>)> {
    let (mut created, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let mut io = IO_COUNTERS::default();
    // SAFETY: the caller keeps the child (or test process pseudohandle)
    // alive throughout this call, including after process termination.
    // Failed queries produce a gap rather than a fabricated zero.
    unsafe {
        if GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user) == 0
            || GetProcessIoCounters(handle, &mut io) == 0
        {
            return Err(io::Error::last_os_error().into());
        }
    }
    let memory = if exited {
        None
    } else {
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let mut memory = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: size,
            ..Default::default()
        };
        // SAFETY: EX2 begins with PROCESS_MEMORY_COUNTERS and the count
        // is the full initialized structure size. A truncated API response
        // cannot supply PrivateWorkingSetSize and is not accepted.
        if unsafe { K32GetProcessMemoryInfo(handle, std::ptr::addr_of_mut!(memory).cast(), size) }
            == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        if memory.cb != size {
            return Err(incomplete("PROCESS_MEMORY_COUNTERS_EX2 unavailable"));
        }
        Some(memory)
    };
    let peak = memory.as_ref().map(|m| m.PeakWorkingSetSize as u64);
    let sample = Sample {
        key: ProcessKey {
            boot_id: boot_id.into(),
            pid,
            started_100ns: ticks(created),
        },
        attribution: "direct".into(),
        reason: "owned_process_handle".into(),
        exited,
        born_in_window: false,
        private_commit_bytes: memory.as_ref().map(|m| m.PrivateUsage as u64),
        private_ws_bytes: memory.as_ref().map(|m| m.PrivateWorkingSetSize as u64),
        cpu_100ns: ticks(kernel) + ticks(user),
        read_bytes: io.ReadTransferCount,
        write_bytes: io.WriteTransferCount,
    };
    Ok((sample, peak))
}

pub(super) struct Collector<'a> {
    pub boot_id: &'a str,
    pub participant: Option<&'a mut Child>,
    pub ambiguous: bool,
}

impl ResourceSampler for Collector<'_> {
    fn sample(&mut self, offset_ms: u64) -> Result<Tick> {
        let mut tick = Tick {
            offset_ms,
            utc: timestamp(),
            processes: Vec::new(),
            issues: Vec::new(),
        };
        if let Some(child) = self.participant.as_deref_mut() {
            let exited = child.try_wait()?.is_some();
            match counters(child.as_raw_handle(), child.id(), self.boot_id, exited) {
                Ok(row) => tick.processes.push(row),
                Err(_) => tick.issues.push("process_counters_unavailable".into()),
            }
            if exited {
                self.participant = None;
            }
        }
        if self.ambiguous {
            tick.issues.push("unknown_attribution".into());
        }
        Ok(tick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    #[test]
    fn win32_reads_own_private_pages_and_clock() {
        // SAFETY: process pseudohandles are borrowed and never closed.
        let own = unsafe { GetCurrentProcess() };
        let mut pages = vec![0u8; 16 * 1024 * 1024];
        for byte in pages.iter_mut().step_by(4096) {
            *byte = 0x5a;
        }
        let start = system_times().unwrap();
        let process = counters(own, std::process::id(), "test", false).unwrap();
        std::hint::black_box(&pages);
        assert!(process.private_commit_bytes.unwrap() >= pages.len() as u64);
        assert!(process.private_ws_bytes.unwrap() >= pages.len() as u64 / 2);
        assert_ne!(process.key.started_100ns, 0);
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(usage(start, system_times().unwrap()).unwrap() <= 10000);
        println!(
            "Win32 process counters, 16 MiB touched: commit={:?}, private_ws={:?}",
            process.private_commit_bytes, process.private_ws_bytes
        );
    }

    #[test]
    fn win32_observer_cost() {
        use std::time::Instant;
        // SAFETY: this test only reads its own pseudohandle.
        let own = unsafe { GetCurrentProcess() };
        let mut timings = Vec::new();
        for enabled in [false, true] {
            let start = Instant::now();
            for index in 0..1000 {
                std::hint::black_box(index);
                if enabled {
                    std::hint::black_box(counters(own, std::process::id(), "test", false).unwrap());
                }
            }
            timings.push(start.elapsed().as_micros());
        }
        println!(
            "1000 local process reads in us, disabled={}, enabled={}",
            timings[0], timings[1]
        );
    }
}
