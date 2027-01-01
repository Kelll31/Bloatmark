# Offline reports and the static catalog

Bloatmark writes a directory you can open from disk. Every HTML page contains its own styles, values and inline SVG. The directory adds the approved fonts with their OFL licenses, alternate languages, downloads and links between results. Keep it together when moving a report. A detached page falls back to system fonts and its sibling links need the rest of the directory.

## Try it locally

In the extracted Windows bundle, open `START.html`, `START.ru.html` or `START.es.html`. The start page shows the installer size, NTFS allocation, first window response and idle memory from the [7-Zip pilot](7ZIP.md) and links to the full report, the SVG card, the empty catalog and the fictional contributor gallery. Open the two desktop apps from the extracted folder.

To generate your own files, run the CLI from a terminal.

```text
bloatmark demo --out seven-zip --lang en
bloatmark demo --fixture cedar --out cedar-demo --lang en
bloatmark report cedar-demo/v2.json --out cedar-report --lang es
bloatmark compare cedar-demo/v1.json cedar-demo/v2.json --out cedar-pair --lang ru
bloatmark index build --out catalog
```

Open `index.html` in each new directory. Output paths must be fresh. The index starts empty. Its `demo/` route opens the 7-Zip comparison on Windows 11. The synthetic training pair is only available through the explicit fixture command above. Neither pair enters the catalog, search or release history.

The layout targets landscape desktop displays from 1060 CSS pixels wide. Narrower windows keep the desktop layout and scroll horizontally. Print uses landscape pages.

Use `Tab` to reach the language menu, theme switch, phase selector, source links and measurement rows. Choose a phase with the arrow keys. Press `Enter` or `Space` on a measurement row to see its definition, units, range and individual trial values. The print stylesheet shows all five phases on white, hides navigation and controls, and repeats table headers. All silhouettes are stationary.

## Interpret the numbers

The table describes a full lab-v1 report. The 7-Zip comparison covers the download, allocated space for the installed program files, first window response and five idle counters. It leaves the closed and uninstall phases without a delta.

| Phase | Primary observation | Additional context |
| --- | --- | --- |
| Download | Offline artifact length | Later downloads are outside this metric |
| Install | Change in allocated disk space, S0 to S1 | New services and startup entries |
| Running | Private resident memory at idle | Private commit, CPU and first launch |
| Closed | Private resident memory after closing the window | A missing sample says nothing about whether processes exited |
| Uninstall | Allocated program files remaining at S6 | User data and unclassified files remain separate |

[Puff](FUGU.md) uses the unrounded RAM median in MiB on the same logarithmic scale for both releases. Missing RAM has no silhouette. Measured zero has a small silhouette and an explicit numeric zero. A figure never represents disk usage. If a permitted trace exists, the charts use one complete trial per release. Each open and closed window has its own time origin. The accompanying tables include every observed interval in milliseconds, bytes and basis points. The public projection contains no process names or IDs.

For lab-v1, a delta requires three usable experiment/control pairs per version with matching conditions. The 7-Zip pilot compares three clean Windows guests per version without blank controls. When the ranges overlap, the row carries a warning. A positive baseline permits a relative percentage. The main CPU change is in percentage points. The largest change uses the absolute percentage among eligible, positive-baseline metrics excluding CPU. Metrics with overlapping ranges are never highlighted. See the [method](METHOD.md) for limitations.

## Exports and stable links

`index.html` uses the selected language. Existing EN/RU bookmarks to `alternate.html` are preserved. Other translations use the language code. Follow the generated `hreflang` links to avoid guessing which language is the default.

| Relative file | Use |
| --- | --- |
| `comparison.json` | Machine-readable statistics for this direction. The 7-Zip comparison carries `report_only: true` |
| `comparison.svg` | 1200 × 630 comparison card for allocated disk space |
| `badge.svg` | Compact installed-size badge for the current candidate |
| `reverse/index.html` | B as the new baseline with recalculated statistics and localized downloads |
| `series.json` | Single local report data, including its original provenance |
| `fonts/` | Original local typefaces, stylesheet and licenses shared by the tree |

The reverse action runs the same comparison engine with exchanged arguments. The 7-Zip MSI grows by 3 KiB. Reversing the comparison gives −3 KiB with 26.07 as the denominator. An unavailable result stays unavailable. The SVG card includes the method, profile, measurement date when supplied, usable count, versions and origin. Additional SVG languages use `.ru.svg`, `.en.svg` or `.es.svg` according to the default.

Only the validated [public projection](INTEGRATION.md) is suitable for the static catalog. Local reports can contain source identifiers, environmental details and evidence hashes. Keep local reports private. Review each export before sharing it.

```text
bloatmark index build public --out site
bloatmark index search site cedar
bloatmark index compare site <public-id-a> <public-id-b> --out selected-pair
```

The catalog groups results by profile and scenario. Use the profile links or the browser’s Find command. The CLI also matches aliases, publisher, category, channel, architecture and scope. Release history generates only adjacent comparisons within a product and profile. Generate any other pair on demand with two distinct public IDs. A standalone pair carries the two public JSON records under `series/`.

When using an SVG in an article, accompany it with a relative link to `compare/{id_a}/{id_b}/index.html` or its `reverse/` counterpart. Link badges to `runs/{public_id}/index.html`. The report lists each public ID and immutable source record. A changed record receives a new ID. Follow [corrections](CORRECTIONS.md) for withdrawn results. The CLI does not upload data or assign independent verification.

## Regression checks

```text
cargo test -p bloatmark --no-default-features --locked --offline --test user_path
cargo test -p bloatmark-lab --lib write_test_fixtures -- --ignored
cargo test -p bloatmark --no-default-features --locked --offline --test user_path -- --include-ignored
```

The optional fixture path checks panel values, trace counts, public IDs, source links, local fonts and private markers. The fixtures exercise the serialization and rendering path without a VM. They provide no benchmark evidence.
