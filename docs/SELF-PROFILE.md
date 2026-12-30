# Measuring Bloatmark's own process

This Windows-only observation has a dedicated JSON shape with `kind = "self_profile"`, `scope = "current_process"` and `lab_eligible = false`. It cannot serve as a Cedar report, a controlled experiment or an S0–S6 lab result. No installer, external command, VM, service or process enumeration is involved.

## Measure the desktop

Build the Windows reader and choose a new directory per run. The same commands work with the Windows portable archive without the build step.

```console
cargo build --release --locked -p bloatmark
target/release/bloatmark.exe lab self-profile --screen report --lang ru --seconds 5 --out out/report-idle
target/release/bloatmark.exe lab self-profile --screen report --lang ru --seconds 5 --motion --out out/report-swim
target/release/bloatmark.exe lab self-profile --screen studio --seconds 6 --gpu --out out/studio-counters
```

Use `index`, `report`, `compare`, `lab` or `studio` and 1–300 seconds. The hidden Iced window uses the same bundled examples as the desktop. The `content` field identifies the input. Report and Compare show the [7-Zip study](7ZIP.md) with `bundled_7zip_pilot`. Index starts with `empty_index`. Lab and Studio retain `synthetic_workspace`. This measures Bloatmark's renderer. It never launches 7-Zip. Compare profiles only when the screen, input, settings and environment match.

The observer requests pixels from that window alone. The compositor returns the first and repeated frames before interval sampling. The observer writes the final image to `frame.png` and data to `self-profile.json`. PNG compression and file writes are outside the observation interval. A regular desktop launch has no profiling timer.

The outer record uses `kind = "desktop_self_profile"`. Both `startup` and `interval` contain process reports as described below. `startup.frames.first_frame_us` starts at entry into the measurement function, after command parsing. OS process creation, login, display scan-out and physical input latency are outside this figure. `startup.frames.warm_render_us` measures another readback in the same process. A repeated process launch is a separate observation. `animation_updates` counts advancement of the animation clock. Counted updates do not measure display refresh rate.

Rendering uses tiny-skia by default. Compile with `--features gpu` for the additional DX12 renderer. In a dual-backend build set `ICED_BACKEND=tiny-skia` or `ICED_BACKEND=wgpu` for an explicit comparison. The runtime flag `--gpu` requests Windows engine counters on either build. Missing readings remain null. Enabling this flag can add work, so use the same setting throughout a comparison. See [measurements](PERFORMANCE.md).

## Reproduce the observer baseline

From the repository root, build and run the standalone Rust observer.

```text
cargo run --locked --release -p bloatmark-lab --example self_profile -- --seconds 5
cargo test --locked -p bloatmark-lab --lib self_profile
```

The example waits on monotonic one-second deadlines, measures itself and writes one JSON document to standard output after measurement. It accepts a duration of 1–60 seconds. It starts no UI and therefore reports no frame timings. Its result describes an idle command-line observer. Use the desktop command above to measure Studio.

## Instrument a frame

Start `bloatmark_lab::self_profile::Profiler::start()` as early as possible. If a monotonic origin already exists, pass it to `Profiler::start_at(origin)`. Frame offsets use that origin, while resource deltas start with the first counter reading.

- At the first window redraw request call `mark(Landmark::FirstRedraw)`. A later event-loop message may be marked `NextEvent`.
- Only a known completed rendering, such as a returned screenshot, warrants `FirstFrame`. A redraw request or another event does not establish that a frame was presented.
- For a repeated render, mark `WarmRedraw` at the request and `WarmFrame` when the equivalent image is available. `warm_render_us` is the interval between those events. Without both observations it stays null.
- `mark_at(event, duration_since_origin)` records an observed timestamp if delivery was delayed. Counters always retain the actual sampling time. The profiler rejects duplicate, out-of-order and future events.
- Call `sample()` approximately once per second for up to 3,600 intervals. Call `finish()` once to capture final counters and return the serializable report. The process profiler starts no worker or timer.

For comparisons, keep the same build, backend, scale, viewport, catalog, navigation and animation policy. Record multiple fresh starts separately from warm renders. Screenshot completion includes readback overhead. The profiler itself consumes memory and CPU in the observed process.

## Read the numbers

Each reading carries elapsed microseconds and UTC. Win32 `GetCurrentProcess` limits collection to the caller. The shared process adapter uses `GetProcessTimes`, `GetProcessIoCounters` and `K32GetProcessMemoryInfo` with `PROCESS_MEMORY_COUNTERS_EX2`. An unavailable counter fails the observation instead of inserting a zero.

| Field | Interpretation |
| --- | --- |
| `private_ws_bytes` | Current private resident pages |
| `private_commit_bytes` | Current private committed bytes, including nonresident pages |
| `peak_ws_bytes` | Lifetime peak of the entire process working set, including shared pages |
| `max_observed_private_*` | Maximum of the sampled private values. Short intervening peaks may be missed |
| `cpu_100ns` | Cumulative process user and kernel time in a reading, elapsed CPU time in totals |
| `cpu_bp` | Process CPU share normalized by elapsed wall time and all active logical CPUs. 100 bp is 1%. Totals omit this estimate for windows under 500 ms |
| `read_bytes` and `write_bytes` | Logical transfer counters in readings and deltas in totals. Cache activity can contribute |

`periodic` uses the lab's existing one-second summarizer for the baseline and explicit samples only. It excludes frame annotations and the terminal reading. A gap outside 500–1500 ms sets `cadence_gap` and suppresses this periodic summary. `totals` uses actual elapsed time and both endpoint counters. A zero CPU delta can reflect Windows accounting granularity.

Reports omit process IDs, executable paths, machine identifiers and arguments. UTC and logical CPU count are present for local diagnostics. No upload or catalog import occurs.

## Optional GPU observation on Windows

Start `bloatmark_lab::self_profile::Gpu::start()` only when GPU sampling is requested. It schedules a separate worker. A returned handle confirms that the thread started. Driver and provider discovery may still fail. The ordinary `Profiler` does no GPU polling.

The worker uses [PdhAddEnglishCounterW](https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhaddenglishcounterw) to localize the GPU Engine utilization path. A temporary query is used only for translation. [Wildcard expansion](https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhexpandwildcardpathw) returns names. Exact `pid_<current PID>_` matching happens before adding any counter to the sampling query. Names and process identifiers stay out of the report.

Each interval uses two successful collections, following the [PDH rate counter procedure](https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhgetformattedcountervalue). The value is the highest interval-average percentage among this process's GPU engines. It ranges from 0 to 100. Engines can work in parallel, so their percentages are never summed. This observation does not describe total adapter utilization, frame time, video memory or energy.

- Check `is_ready()` without consuming a sample. Allow a bounded warm-up because device creation and the provider may be delayed.
- Poll `sample()` about once per second. It returns the latest completed observation at most once. A slow reader can miss earlier intervals. The worker's clock is independent of CPU and memory sampling.
- `Some(0.0)` means the engines were observed idle. An unsupported provider, missing engines, changed engine set, invalid counter, stale observation or interval outside 500–1500 ms yields no reading. Keep missing values absent.
- Drop the handle to stop polling. No UI operation waits for PDH. Include the worker's own CPU and memory cost when comparing profiling runs. Keep GPU sampling enabled consistently or compare the observer overhead separately.
