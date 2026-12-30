# Performance notes

The numbers here describe local Windows x64 observations with synthetic inputs. They measure Bloatmark itself or the generated datasets. Cedar example values are separate. All file sizes use bytes. One MiB is 1,048,576 bytes.

## Desktop rendering

Windows 11 Pro x64 26300.10251, 28 logical processors, Rust 1.101.0 MSVC, Iced 0.14. A hidden 1366 × 840 window at scale 1.0 displayed the same Russian Report with the synthetic Cedar pair. `lab self-profile` took a first and repeated readback before measuring the observation window. A fresh process was used for every row repetition. The operating system's file cache was left alone. There is no reboot-cold launch claim. See [the measurement contract](SELF-PROFILE.md).

### Renderer selection

An initial dual-renderer release was run with each `ICED_BACKEND` setting. Each cell below is the median of three four-second processes in the stated motion mode. WS is the largest sampled private working set in each process, then the median across those processes. CPU is process time normalized over all logical CPUs.

| Renderer | Motion | WS, MiB | Repeated readback, ms | CPU |
| --- | --- | ---: | ---: | ---: |
| tiny-skia | Off | 10.25 | 4.25 | 0.00% |
| wgpu / DX12 | Off | 106.25 | 4.80 | 0.00% |
| tiny-skia | On | 10.41 | 4.89 | 0.14% |
| wgpu / DX12 | On | 106.75 | 5.56 | 0.13% |

The large working-set gap determined the portable default. Concurrent build activity made startup readings unreliable in this trial. One software first readback took 20.93 s. A motion run recorded 58 of 80 scheduled advances. These observations are retained in the data. A separate six-second DX12 observation with optional GPU counters recorded busiest-engine usage of 18.87%, 30.67%, 0.75%, 1.67%, 1.55% and 1.54%. This includes initialization and the counter worker. It cannot establish a typical GPU or energy figure.

### Compiler profile selection

Three software builds were interleaved on the same host. There were three stationary and three animated processes per build, each observed for three seconds. The rows use medians. The three release trial binaries predate the final small presentation fixes.

| Profile | Reader size | First readback, still | Repeat, still | Repeat, motion | Motion CPU |
| --- | ---: | ---: | ---: | ---: | ---: |
| Standard optimized and stripped | 17,849,344 | 44.31 ms | 4.30 ms | 4.38 ms | 0.20% |
| Size optimisation, thin LTO, one codegen unit | 13,285,888 | 68.00 ms | 8.20 ms | 7.86 ms | 0.35% |
| Same settings with fast raster and text dependencies | 13,484,032 | 45.86 ms | 4.62 ms | 4.53 ms | 0.22% |

The final profile uses the third configuration. It restores optimization level 3 on tiny-skia, tiny-skia-path, iced_tiny_skia, swash, resvg and cosmic-text. The relative difference from the standard optimized trial is 4,365,312 bytes, about 24.5%. The static CPU median was 0.00% in each trial. A short interval can round an idle process to zero. The first runs of the two LTO profiles had outliers of 431 and 192 ms.

### Local candidate

| Windows x64 binary | Bytes |
| --- | ---: |
| Reader with native GUI | 13,480,960 |
| Studio launcher with the shared native UI | 10,321,920 |
| Standalone command-line build | 6,104,576 |
| Contributor tools | 1,493,504 |

The release profile uses `trim-paths = "all"` to remove local build paths from diagnostics. We checked the resulting binaries for workspace and user profile paths. The command-line dependency tree excludes Iced and wgpu. The normal desktop tree excludes wgpu. The optional GPU feature includes both rendering paths. PE import checks found no dependency on a separately installed MSVC runtime in these files.

The final desktop executable was launched six times, alternating still and animated five-second intervals. Each row is the median of three new processes. All 100 scheduled animation updates arrived in each motion run. No cadence gap was flagged.

| Mode | First readback | Repeat readback | Max observed private WS | Max observed private commit | CPU |
| --- | ---: | ---: | ---: | ---: | ---: |
| Still | 41.01 ms | 4.67 ms | 10.26 MiB | 11.69 MiB | 0.00% |
| Animated | 41.04 ms | 4.58 ms | 10.44 MiB | 11.88 MiB | 0.26% |

Across the six launches the first readback ranged from 39.74 to 42.30 ms. The motion runs used 0.25% to 0.29% of available CPU time. Compare motion within the same series. Background load, power state, Windows timer accounting and scheduling vary between sessions. A full-size working set includes shared memory in addition to the private pages shown here.

## Search, tables and storage

* Across three release runs, building a catalog of 1000 synthetic versions took a median of 11.94 ms. Each run issued 1000 searches. The medians of the per-run p50 and p95 were 33.3 µs and 37.1 µs. The slowest search took 153.6 µs. Filtering takes place in memory and excludes disk and rendering time.
* Studio validated and indexed 100,000 generated rows in 126.83 ms. One filter took 1.20 ms. Constructing 90 widget trees took 10.97 ms. Ninety layout and draw-command passes took 57.95 ms. Each figure is the median of three release runs. A simulated click checked the ID at position 89,000. The pass excludes rasterization, monitor presentation, guest access and file I/O. See [the controlled index comparison](STUDIO.md).
* SQLite streamed two snapshots of one million paths each. It detected exactly 100,000 modified paths. An earlier run took 3658 ms to ingest both and 1208 ms to compare, with a 247,033,856-byte database. The whole process reached a sampled working set of 24,842,240 bytes at 50 ms sampling. The final release profile repeated that workload in 3099 ms for ingest and 1172 ms for comparison, with the same database size and exact result counts.
* The process observer took a median 495 µs for 1000 calls in a separate five-run microbenchmark. The empty loop was under one microsecond. This timing covers the counter calls alone. See [observer limits](LAB.md).

## Repeat

```console
cargo build --release --locked -p bloatmark
target/release/bloatmark.exe lab self-profile --screen report --seconds 5 --lang ru --out out/idle
target/release/bloatmark.exe lab self-profile --screen report --seconds 5 --lang ru --motion --out out/motion
cargo test --release --locked -p bloatmark-studio --lib catalog_search_benchmark -- --ignored --nocapture
cargo test --release --locked -p bloatmark-studio --lib virtual_table_benchmark -- --ignored --nocapture
cargo run --release --locked -p bloatmark-storage --example scale
```

Record the window dimensions, effective scale, theme, input data, renderer, processor count and sampling period. Use separate output paths and alternate the order of builds. Record outliers and the actual number of animation updates. The frame timer includes GPU or software readback, and the final PNG encoding happens outside the measured interval.
