# Puff desktop · 1.2

Bloatmark is a landscape, keyboard-operable data reader for Windows. The five primary views share one bar, one content width and the same meaning for each metric. The owner selected this direction after reviewing the first Puff prototype.

![The comparison workspace with row-aligned measures](images/compare-en.png)

## Layout

* Keep the selected versions, controls and observed deltas close together. Give numeric columns stable positions, align digits to the right and group related rows by lifecycle stage. A label, value, unit, trial coverage and provenance should travel together.
* Index combines a search field, sort, filters, rows and two pinned versions. A check mark changes the comparison. The name opens the report. Selections survive search. Shortened long identifiers preserve their beginning and end.
* Report groups observations by phase. Source values let readers check the median. Compare uses one scale per row. The length of a disk bar has no cross-row meaning. A and B have their own labels, numbers and consistent colors.
* Lab keeps the stage list, paired runs and current evidence side by side. The replay has a persistent DEMO label. A real job requires a separate readiness check.
* Studio keeps project filters, changes and an inspector in three panes. Fixed-height virtualized rows use stable IDs. Scroll the inspection evidence independently of the change list. Export preserves the fingerprint in the confirmation window.

![Studio with an outstanding decision](images/studio-en.png)

## Type, color and motion

The heavy display face belongs to the supplied Puff mark. Software controls use embedded Inter Regular and Bold. DM Mono renders numeric columns and machine IDs. The input Fraunces and Lora files and font licenses are preserved. The dense desktop uses Inter headings in all three languages.

| Dimension | Desktop rule |
| --- | --- |
| Content | Up to 1920 logical pixels, 24 px horizontal insets in the standard layout |
| Navigation | 52 px standard header, compact labels below 1240 logical pixels |
| Baseline workspace | 1060 × 620 logical pixels, fit to available pixels when the monitor scale leaves less room |
| Dark surface | `#101216` with `#e9edf3` text and `#9ba6b4` secondary text |
| Light surface | `#ffffff` with `#1b232c` text and `#566475` secondary text |
| Mark and selection | Original Puff yellow `#ffcf47`, strong ink text on yellow controls |
| Data | Blue for A, gold for B, explicit signs and coverage labels for the change |

The application follows the OS theme until overridden. The display scale is capped when needed to preserve column relationships. A portrait window keeps a horizontal work area. No mobile layout is shipped. The preview tool rejects portrait frames. The offline pages retain their desktop tables on small viewports.

The [fish model](FUGU.md) uses the current memory measurement. Zero has a drawn silhouette. An unknown measurement has no silhouette. Size is clamped between 32 and 8192 MiB while the exact number remains in the view. A transition lasts 480 ms. Reduced motion, an inactive window and frozen previews suppress the animation clock. Offscreen reports and comparisons suspend their regular animation ticks. The supplied 512 MiB outline is the midpoint. The header mark, printouts, exported cards and badges stay still.

[Open the standalone animation](../assets/motion/fugu-loop.svg) · [Light theme](images/compare-light-ru.png) · [Lab](images/lab-ru.png) · [Report](images/report-ru.png) · [Index](images/index-ru.png)

## Working with the source

Edit `design/tokens.json` and the matching static variables in `assets/ui/tokens.css`. The Studio build generates typed Rust values. `cargo xtask kit <unpacked-kit>` validates the supplied archive tree against its 122-entry manifest and checks the local material against the input. The manifest root is the directory containing `MANIFEST.sha256`. Keep `design/reference` unchanged when altering the desktop. Archive inputs include the original palette, page layouts, mobile cases and scripts. They are historical inputs. The application uses Rust for the corresponding geometry, state changes, kit checks and rendering.

The current desktop supersedes the original large display headings, spacious panels and phone layouts. The product mark, specimen silhouettes, memory scale, sample contracts and scenario meanings remain intact. The visual baseline is the approved horizontal desktop. See [UI evidence](UI-ACCEPTANCE.md) and [renderer decision](decisions/0002-desktop.md).
