# Index, Report and Compare

Run `cargo run --locked -- index open` from the workspace. A bundled `site` opens automatically when present. To choose a local catalog at launch, run `cargo run --locked -- --lang ru index open ./out/public`.

## Try a comparison without a lab

1. Choose **Compare 7-Zip** in the empty catalog. The two measured releases open together in Compare. This uses the [bundled pilot](7ZIP.md) without installing 7-Zip or starting a VM.
2. Open a row to inspect the separate observations. Each version has three fresh Windows guests. Repeat launches in one guest do not count as separate guests.
3. Select **Download** and inspect the x64 installers. Version 26.06 is 2,003,456 bytes and 26.07 is 2,006,528 bytes. Press **X**. With the new release as the baseline, the difference changes from +3 KiB to −3 KiB.
4. Installed space is NTFS allocation under the program folder. Closed-window and post-uninstall measurements are absent for this pair. A dash means unavailable.
5. Return to **Index** and choose **Local index**. The local collection retains its own search and selection. Choosing **Compare 7-Zip** again restores the original order of the two releases.

## Open local measurements

In the CLI-launched catalog, press **Ctrl+O** or drop an export directory containing `v1/series/`. The CLI reader checks file names, digests and the public schema. The whole selection is validated before it replaces the previous catalog. A failed or cancelled import leaves the existing catalog intact. Dropping either a training file or an exported 7-Zip report cannot add a record to the local catalog.

For a folder import the reader accepts only products and scenarios admitted by `PublicSeries::validate`. Local measurements carry an unverified label. Neither an eligible sample count nor a matching profile provides independent verification.

Search matches all words across the app ID, version, date, architecture, digest, method, profile, scenario, scope, channel and collector version. Use **Filters** to select a profile or scenario and require three usable observations for the active metric. The count of eligible releases refers to that metric. A pair still needs compatible conditions.

Use a column heading to sort. A numeric heading changes the active metric. Search preserves the scale of that column within the selected profile and scenario. A measured zero has an empty track, while an unavailable result has no bar. If a disk change is negative, the shared zero moves to the center of the track. Freed space extends left and added space extends right. Missing values sort last in both directions. The table displays up to 40 rows per page. With two releases pinned and up to three visible results, the summary appears immediately below the selection. Its rows open both sets of source measurements.

Check a release to pin it and use its name to open the report. The first pinned release is A. Pinning a third asks which slot to replace. Filtering keeps the two selections, even if a selected release leaves the visible result set. Reloading a catalog retains matching public projection IDs.

## Read the report

The full lab-v1 report has five phases. The [7-Zip pilot](7ZIP.md) shows only the eight measured metrics. It counts allocated space in the installed program folder and uses the first responsive window after setup.

| Phase | What to inspect |
| --- | --- |
| Download | Length of the original offline artifact. Additional downloads are outside this metric. |
| Install | Allocated disk change from S0 to S1, startup registrations, services and the readiness signal. |
| Running | Private resident memory, private commit, CPU and logical I/O. The fish represents resident memory only. |
| Closed | A separate observation window after closing the application window. Exiting from the tray is a distinct action. |
| Uninstall | Allocated program remnants, retained user data and unclassified files reported separately at S6. |

Choose a metric in the left table. The right inspector shows the median across complete trials without quality flags. Its fish appears only beside the measured private working set. The range and `n` use the same observations. The table uses IEC byte units up to GiB. Very large or small numbers use scientific notation. The underlying counters retain their original units in **Source values**. Partial, failed, flagged and missing observations stay visible there.

When available, a time plot comes from one complete trial identified by its public ordinal. It uses elapsed time from the corresponding observation window. The table lists every sample, 12 per page. The lab-v1 schema validates two windows of 120 intervals each and rejects invalid timing. With no trace, up to five trial totals or summaries appear as separate bars. The UI never joins these trial summaries into a time series.

Public projections omit process names, process IDs, private trial identifiers and machine paths. The pilot states the exact process under observation in the method notes. The inspector describes the aggregate counters. No process names, startup targets or timelines are inferred. See [the measurement method](METHOD.md).

**Export report** or **Ctrl+S** opens a folder picker. A new local JSON file contains `schema_version`, `provenance`, `projection_id`, the validated public `series` and per-metric `metrics` summaries. A duplicate target gains a numeric suffix. Existing files are preserved. This report is a document for inspection. Use the public export directory to populate Index.

## Read the comparison

Choose A and B using the two selectors. The same projection cannot occupy both slots. Different measurement conditions leave only independent values, with the differing fields listed above the table. The profile fingerprint represents the public projection of the environment.

The shared statistics engine calculates **B − A**. A percentage requires A > 0. CPU uses percentage points. A new count from zero is labeled **New**. Each side needs three eligible observations per metric. Open the corresponding row to see exact counts and excluded trials.

Filter by phase or direction. **Largest % first** orders comparable relative changes by magnitude. CPU, unavailable metrics, new registrations and changes with overlapping ranges have no percentage rank and follow the ranked rows. Overlapping ranges are marked beside the change. A change alone provides no causal explanation.

## Keyboard

| Keys | Action |
| --- | --- |
| `/` or `Ctrl+F` | Focus Index search outside an input or dialog |
| `Ctrl+O` | Open a local export folder when a loader is available |
| `Tab` / `Shift+Tab` | Move between available actions, column headings, filters and rows |
| Arrow keys on a filter or metric selector | Cycle the available values. Press `Enter` or `Space` to advance, hold `Shift` to go back |
| `Page Up` / `Page Down` | Scroll the current table, report inspector or open dialog |
| `↑` / `↓`, `Home` / `End` | Move through results, including other pages |
| `Space` on a row | Toggle the release for comparison |
| `Enter` on a row | Open its report |
| `←` / `→`, `Home` / `End` in Report | Move the phase focus, then activate with `Enter` or `Space` |
| `↑` / `↓` in Report | Inspect the preceding or following metric |
| `Ctrl+S` | Export the current report |
| `X` or `Ч` | Swap the two releases in Compare |
| `Esc` | Dismiss a dialog or notice, clear a query, or return to Index |

## Offline checks

Run `cargo test --locked -p bloatmark-studio --lib browser::` for the data, keyboard, export, trace and layout tests. To include the 1,000-query synthetic search benchmark, append `-- --include-ignored --nocapture`.

The renderer builds the same Iced view without opening a native window. The interface uses one horizontal desktop layout. Its smallest logical working area is 1060 × 620. Dimensions below are physical pixels, followed by the scale factor.

```text
cargo run --locked -p bloatmark-studio --example render -- target/catalog.png index en dark 1440 900 1.0
cargo run --locked -p bloatmark-studio --example render -- target/closed.png report es light 1060 620 1.0 closed
cargo run --locked -p bloatmark-studio --example render -- target/reversed.png compare ru dark 1366 768 1.25 reversed
```

Useful variants include `empty`, `filters`, `search`, `no-results`, `one` and `none` for Index, `download`, `install`, `cpu`, `closed`, `uninstall` and `confirm` for Report, `choose` and `reversed` for Compare, and `details` on either data screen.

## Local validation, 2026-12-29 UTC

The default software renderer passed all 21 catalog tests including the two opt-in checks. The test run used Rust 1.101.0, Windows x64 build 26300 and an Intel Core i7-14700K with 28 logical processors. No guest or installer was started for these checks.

The tests exercise the real Iced click targets for the first launch, selection and report links. They also cover keyboard navigation across filters and pages, reversed comparisons, incompatible profiles, missing samples, signed disk changes, public exports and 96-character versions. Set `BLOATMARK_BROWSER_TEST_FRAMES=1` when running the opt-in tests to retain the long-version screenshots in `target/catalog-version-test-*.png`. Those test inputs are compiled only in the test build.

| Inspected offscreen at | Coverage |
| --- | --- |
| 1060 × 620 | Russian first launch, English report, Spanish filter panel and reversed comparison. Expanded filters leave lower rows reachable by scrolling. |
| 1366 × 768 at requested scale 1.25 | English report with the horizontal workspace fit applied. |
| 1440 × 900 | Russian empty catalog, demo index, report and comparison in the dark theme. |
| 1920 × 1080 | Spanish demo index and inline comparison in the light theme. |

To repeat just the search measurement, run the following from the workspace.

```text
cargo test --locked --offline -p bloatmark-studio --lib browser::tests::catalog_search_benchmark -- --ignored --nocapture
```

One debug run indexed 1,000 synthetic versions in 120.7 ms. For 1,000 successive single-match queries, filtering took 250.1 µs at p50, 312.0 µs at p95 and 509.3 µs at maximum. This test times in-memory filtering and sorting. It excludes disk access, rendering, event delivery and native dialogs. These local observations are sensitive to build mode and host activity. They do not establish an end-to-end response-time guarantee.
