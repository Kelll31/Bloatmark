//! Optional current-process GPU observation. PDH work stays on its own
//! thread. Nothing is initialized by Profiler or the normal application path.

/// A one-second observer for the busiest GPU engine of this process.
/// No process identifier, device name or performance path leaves this module.
#[derive(Debug)]
pub struct Gpu {
    #[cfg(windows)]
    latest: worker::Latest,
    // Dropping the sender wakes the worker. Never wait for the OS provider on
    // the UI thread, even when a window is closed during initialization.
    #[cfg(windows)]
    _stop: std::sync::mpsc::SyncSender<()>,
    #[cfg(not(windows))]
    _unsupported: (),
}

impl Gpu {
    /// Start a dedicated, unprivileged observer. Provider discovery may take
    /// several seconds. A handle means startup was scheduled, not that any
    /// engine or valid sample has been seen.
    pub fn start() -> Option<Self> {
        #[cfg(windows)]
        {
            worker::start()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// Whether a complete recent interval is available, even if its value has
    /// already been taken. This does not consume the observation.
    pub fn is_ready(&self) -> bool {
        #[cfg(windows)]
        {
            self.latest
                .try_lock()
                .is_ok_and(|slot| slot.as_ref().is_some_and(worker::Observation::fresh))
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Return the maximum interval-average engine percentage exactly once.
    /// No waiting, stale repeats, interpolation or substitution of zero.
    pub fn sample(&mut self) -> Option<f64> {
        #[cfg(windows)]
        {
            self.latest.try_lock().ok()?.as_mut()?.take()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

#[cfg(windows)]
mod worker {
    use super::Gpu;
    use std::{
        ptr::{null, null_mut},
        sync::{
            Arc, Mutex,
            mpsc::{self, RecvTimeoutError},
        },
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::Performance::*;

    const STEP: Duration = Duration::from_secs(1);
    const MIN_INTERVAL: Duration = Duration::from_millis(500);
    const MAX_INTERVAL: Duration = Duration::from_millis(1500);

    pub(super) type Latest = Arc<Mutex<Option<Observation>>>;

    #[derive(Debug)]
    pub(super) struct Observation {
        end: Instant,
        value: Option<f64>,
    }

    impl Observation {
        pub(super) fn fresh(&self) -> bool {
            self.end.elapsed() <= MAX_INTERVAL
        }
        pub(super) fn take(&mut self) -> Option<f64> {
            if self.fresh() {
                self.value.take()
            } else {
                None
            }
        }
    }

    pub(super) fn start() -> Option<Gpu> {
        let latest = Latest::default();
        let slot = Arc::clone(&latest);
        let (stop, shutdown) = mpsc::sync_channel(0);
        std::thread::Builder::new()
            .name("self-gpu".into())
            .spawn(move || {
                let Some(mut discovery) = Discovery::new() else {
                    return;
                };
                let mut active: Option<Engines> = None;
                loop {
                    let started = Instant::now();
                    let paths = discovery.own_paths();
                    let observation = observe(&mut active, paths);
                    if let Ok(mut entry) = slot.lock() {
                        *entry = observation;
                    } else {
                        break;
                    }
                    let wait = STEP
                        .saturating_sub(started.elapsed())
                        .max(Duration::from_millis(100));
                    if !matches!(shutdown.recv_timeout(wait), Err(RecvTimeoutError::Timeout)) {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Gpu {
            latest,
            _stop: stop,
        })
    }

    struct Query(PDH_HQUERY);

    impl Query {
        fn open() -> Option<Self> {
            let mut query = null_mut();
            // SAFETY: null selects the local real-time source. The out pointer
            // remains valid until PDH has initialized the unique query handle.
            let status = unsafe { PdhOpenQueryW(null(), 0, &mut query) };
            if status != 0 || query.is_null() {
                return None;
            }
            Some(Self(query))
        }

        fn collect(&self) -> Option<Instant> {
            // SAFETY: all handles remain on this worker until Query::drop.
            (unsafe { PdhCollectQueryData(self.0) } == 0).then(Instant::now)
        }
    }

    impl Drop for Query {
        fn drop(&mut self) {
            // SAFETY: the unique query owns and releases its counters.
            unsafe {
                PdhCloseQuery(self.0);
            }
        }
    }

    /// The wildcard is used only for translation and name discovery. This
    /// query is never collected. The sampling query adds exact instances
    /// belonging to this PID before its first collection.
    struct Discovery {
        info: Vec<PDH_COUNTER_INFO_W>,
        prefix: Vec<u16>,
    }

    impl Discovery {
        fn new() -> Option<Self> {
            let query = Query::open()?;
            let path = windows_sys::core::w!(r"\GPU Engine(*)\Utilization Percentage");
            let mut counter = null_mut();
            // SAFETY: the path is a NUL-terminated constant. Counter lifetime
            // is contained in the temporary uncollected query.
            if unsafe { PdhAddEnglishCounterW(query.0, path, 0, &mut counter) } != 0 {
                return None;
            }
            let mut bytes = 0;
            // SAFETY: the zero-size probe requests the full byte count.
            if unsafe { PdhGetCounterInfoW(counter, false, &mut bytes, null_mut()) }
                != PDH_MORE_DATA
                || !(size_of::<PDH_COUNTER_INFO_W>()..=65536).contains(&(bytes as usize))
            {
                return None;
            }
            let mut info = vec![
                PDH_COUNTER_INFO_W::default();
                (bytes as usize).div_ceil(size_of::<PDH_COUNTER_INFO_W>())
            ];
            // SAFETY: this aligned allocation has at least bytes bytes.
            // The localized full path points into the same owned buffer.
            if unsafe { PdhGetCounterInfoW(counter, false, &mut bytes, info.as_mut_ptr()) } != 0
                || info[0].szFullPath.is_null()
            {
                return None;
            }
            let prefix = format!("pid_{}_", std::process::id())
                .encode_utf16()
                .collect();
            Some(Self { info, prefix })
        }

        fn own_paths(&mut self) -> Option<Vec<Vec<u16>>> {
            let path = self.info[0].szFullPath;
            let mut capacity = 0;
            // SAFETY: path is a localized NUL-terminated string inside the
            // retained info buffer. A zero-size probe requests UTF-16 units.
            let code = unsafe {
                PdhExpandWildCardPathW(null(), path, null_mut(), &mut capacity, PDH_REFRESHCOUNTERS)
            };
            if code != PDH_MORE_DATA || !(2..=2_097_152).contains(&capacity) {
                return None;
            }
            let mut names = vec![0u16; capacity as usize];
            // SAFETY: capacity is in UTF-16 code units, not bytes. Changes to
            // the list between calls produce a gap and a retry on the next tick.
            if unsafe { PdhExpandWildCardPathW(null(), path, names.as_mut_ptr(), &mut capacity, 0) }
                != 0
            {
                return None;
            }
            let mut paths = Vec::new();
            for name in names.split(|&v| v == 0).take_while(|line| !line.is_empty()) {
                if !owned(name, &self.prefix) {
                    continue;
                }
                if paths.len() >= 1024 {
                    return None;
                }
                let mut exact = name.to_vec();
                exact.push(0);
                paths.push(exact);
            }
            paths.sort_unstable();
            paths.dedup();
            Some(paths)
        }
    }

    fn owned(path: &[u16], prefix: &[u16]) -> bool {
        let Some(open) = path.iter().position(|&x| x == b'(' as u16) else {
            return false;
        };
        let instance = &path[open + 1..];
        instance.starts_with(prefix)
            && instance
                .get(prefix.len())
                .is_some_and(|&ch| ch != b')' as u16)
            && instance
                .windows(2)
                .any(|s| s == [b')' as u16, b'\\' as u16])
            && !path.contains(&(b'*' as u16))
    }

    struct Engines {
        query: Query,
        counters: Vec<PDH_HCOUNTER>,
        paths: Vec<Vec<u16>>,
        previous: Instant,
    }

    impl Engines {
        fn prime(paths: Vec<Vec<u16>>) -> Option<Self> {
            if paths.is_empty() {
                return None;
            }
            let query = Query::open()?;
            let mut counters = Vec::with_capacity(paths.len());
            for exact in &paths {
                let mut counter = null_mut();
                // SAFETY: paths are concrete, localized, NUL-terminated
                // results for this process. Query owns every added counter.
                if unsafe { PdhAddCounterW(query.0, exact.as_ptr(), 0, &mut counter) } != 0 {
                    return None;
                }
                counters.push(counter);
            }
            let previous = query.collect()?;
            Some(Self {
                query,
                counters,
                paths,
                previous,
            })
        }

        fn read(&mut self) -> Option<Observation> {
            let end = self.query.collect()?;
            let elapsed = end.duration_since(self.previous);
            self.previous = end;
            if !(MIN_INTERVAL..=MAX_INTERVAL).contains(&elapsed) {
                return None;
            }
            let mut busiest = 0.0_f64;
            for &counter in &self.counters {
                let mut value = PDH_FMT_COUNTERVALUE::default();
                // SAFETY: the counter is owned by the still-open query,
                // and the optional type pointer is not needed for FMT_DOUBLE.
                if unsafe {
                    PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, null_mut(), &mut value)
                } != 0
                {
                    return None;
                }
                if !matches!(value.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
                    return None;
                }
                // SAFETY: requested PDH_FMT_DOUBLE and checked both statuses.
                let percent = unsafe { value.Anonymous.doubleValue };
                if !(0.0..=100.0).contains(&percent) {
                    return None;
                }
                busiest = busiest.max(percent);
            }
            Some(Observation {
                end,
                value: Some(busiest),
            })
        }
    }

    fn observe(active: &mut Option<Engines>, paths: Option<Vec<Vec<u16>>>) -> Option<Observation> {
        let Some(paths) = paths else {
            *active = None;
            return None;
        };
        if let Some(engines) = active
            && engines.paths == paths
        {
            let value = engines.read();
            if value.is_none() {
                *active = None;
            }
            value
        } else {
            // A changed device or set of engine instances needs a new baseline.
            *active = Engines::prime(paths);
            None
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn current_pid_must_be_an_exact_instance_prefix() {
            let prefix = "pid_123_".encode_utf16().collect::<Vec<_>>();
            let check = |s: &str| owned(&s.encode_utf16().collect::<Vec<_>>(), &prefix);
            assert!(check(
                r"\GPU Engine(pid_123_luid_0x0_eng_0_engtype_3D)\Utilization Percentage"
            ));
            assert!(check(r"\GPU (pid_123_luid_0x0_eng_0_engtype_3D)\Загрузка"));
            assert!(!check(
                r"\GPU Engine(pid_1234_luid_0x0_eng_0)\Utilization Percentage"
            ));
            assert!(!check(
                r"\GPU Engine(pid_234_pid_123_eng_1)\Utilization Percentage"
            ));
            assert!(!check(r"\GPU Engine(pid_123_*)\Utilization Percentage"));
            assert!(!check(r"\GPU Engine(pid_123_)\Utilization Percentage"));
            assert!(!check(r"\GPU Engine(*)\Utilization Percentage"));
        }

        #[test]
        fn zero_is_observed_once_gaps_and_stale_samples_are_absent() {
            let (stop, _rx) = mpsc::sync_channel(0);
            let mut gpu = Gpu {
                latest: Latest::default(),
                _stop: stop,
            };
            assert!(!gpu.is_ready());
            assert_eq!(gpu.sample(), None);
            *gpu.latest.lock().unwrap() = Some(Observation {
                end: Instant::now(),
                value: Some(0.),
            });
            assert!(gpu.is_ready());
            assert_eq!(gpu.sample(), Some(0.));
            assert_eq!(gpu.sample(), None);
            *gpu.latest.lock().unwrap() = Some(Observation {
                end: Instant::now() - STEP * 2,
                value: Some(80.),
            });
            assert!(!gpu.is_ready());
            assert_eq!(gpu.sample(), None);
            let latest = Arc::clone(&gpu.latest);
            let _guard = latest.lock().unwrap();
            assert_eq!(gpu.sample(), None);
        }
    }
}

#[cfg(all(test, not(windows)))]
#[test]
fn no_provider_on_unsupported_platforms() {
    assert!(Gpu::start().is_none());
}
