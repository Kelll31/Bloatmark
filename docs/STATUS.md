# Implementation status

[0.1.0-alpha.1 for Windows x64](https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.1), 30 December 2026 UTC. [Run and verify](WINDOWS-TESTS.md) · [Desktop evidence](UI-ACCEPTANCE.md) · [Measurements](PERFORMANCE.md) · [Next checks](IMPLEMENTATION_PLAN.md).

| Stage | Available in this tree | Evidence still needed |
| --- | --- | --- |
| Bundled pilot | [7-Zip 26.06 and 26.07](7ZIP.md) on clean Windows 11 guests, with a reversible desktop comparison and an offline report | Repeat on independent hardware. No claim of lab-v1 verification |
| M0 · reproducible pair | Cedar v1 inputs, typed observations, medians, CLI, budget gates, standalone reports, plan export and blocking. The reversed comparison uses the new denominator | Synthetic pair only |
| M1 · Windows collection | Guest sampler, paired scheduling, own Cedar fixtures, Windows process and NTFS checks | First enrolled disposable guest through S0–S6 |
| M2 · Lab | Host capability report, control and experiment planning, evidence validation, checkpoint flow, leases and fault tests | Hyper-V restart and recovery with independent clean guests |
| M3 · Index | Public projection, digest verification, static catalog, local search and comparison, 1000-version fixture | Real submissions and independent pilot measurements |
| M4 · Studio | Review decisions, inspection, snapshots, history, immutable export, 100,000-item exercise | Operator trial on a separately captured application |
| M5 · MSI | WiX source, Rust MSI and cabinet writer, Windows database read-back, Windows SDK ICE checks and 24 passed lifecycle checks on two Windows 11 guests | WiX compiler and independent validation of future release artifacts |
| M6 · Distribution | [Bloatmark Alpha 1 MSI](ALPHA1-MSI.md), portable and source archives with MIT, Windows dependency notices, three languages, contribution guides, screened submissions, English awards and CI definitions | Broader Windows testing, Authenticode signing and independent review of future public measurements |
| M7 · Additional formats | MSIX payload checks via Windows SDK, restricted property MST, Intune material export | Signing, isolated deployment, vendor pilots and an authorized tenant |

## Desktop

The owner selected the horizontal Puff desktop 1.2. The window, CLI and authoring tools are Rust. The reader and editor use Iced 0.14, tiny-skia by default and optional wgpu/DX12. A separate command-line build omits the GUI. Offline reports, the public catalog and the contributor gallery are static local documents. The embedded comparison needs no service, administrator access or internet connection. [Architecture](ARCHITECTURE.md) and [renderer decision](decisions/0002-desktop.md) cover the boundaries.

The supplied Puff 1.1 manifest has 122 matching entries. The standalone design HTML matches the archive copy. Reference scripts are inputs only. The Rust suite exercises the original measurements and silhouettes. Current visual checks use both themes, three languages, horizontal workspaces and the current layout. English, Russian and Spanish use matching message keys and placeholders. The same English award graphics and shareable snippets appear across locales.

## Original Alpha 1 validation

* On Windows 11 Pro x64 build 26300.10251, Rust 1.101.0, MSVC 14.44 and SDK 10.0.22621.0 the all-feature workspace suite passed 202 tests. Five long-running or fixture-specific tests are opt-in. The fixture writer was run separately. Both configurations passed all ten user-path tests with those synthetic records. All 56 release Studio tests passed, including the three large or graphical cases. F1 opens the contribution guide from either entry point and returns to the previous view in each language.
* Formatting, all-target Clippy with warnings denied, standalone CLI Clippy, brand-tool checks and the cached cargo-deny check passed. Duplicate transitive packages are still reported as warnings. [Hosted checks](https://github.com/Kelll31/Bloatmark/actions/workflows/checks.yml) are reported separately. GUI verification covers Windows only.
* The portable build checks checksums and file inventory, offline links, the separate empty public catalog, the unchanged sample pair and preview-only award data. ZIP extraction needs the explicit empty `site/v1/series` directory. A regression test covers this.
* The initial Windows SDK checks covered three unsigned MSIX payloads. Fresh MSI builds report `not_run` until their own guest records are attached. A separate [Windows 11 trial](PACKAGING.md#test-status) verified Bloatmark 0.1.0 → 0.1.1 and Cedar 1.0.0 → 1.1.0. Both products passed all 12 stages. The portable archive has no installers or guest executables.
* The About page copied the full MIT notice in widget tests using both themes and all three languages. The preview matrix rendered 96 About frames successfully. The portable package carries the MIT text and third-party notices separately. The separate source archive admits only the reviewed, unexpanded Windows Setup template at its expected path. A changed or populated answer file fails the archive check.

## Lab status and privacy

The local doctor found the Hyper-V provider, Windows Installer, MakeAppx and SQLite. No enrollment directory or Bloatmark Hyper-V socket service was present. A three-repetition dry run scheduled six jobs. The dry run did not provision guests or install applications. Separate, offline Hyper-V guests were subsequently provisioned to verify two native MSI upgrade paths on Windows 11 Enterprise Evaluation x64. No test product was installed on the host. The installer trials do not provide control or experiment measurements for the public catalog. The demo, simulated transports, self-profiles, test evidence and fictional contributor records remain separate from public measured data.

The next independent milestone is a clean control and experiment on explicitly enrolled disposable guests. See [the lab boundary](LAB.md). Bloatmark code and [original artwork](LICENSING.md) use the [MIT license](../LICENSE). Fonts and third-party components keep their own terms. The published Alpha 1 contains the original synthetic comparison. The source tree adds a 7-Zip pilot for viewing locally. Guest configuration and raw records remain private. The bundled comparison stays outside the public catalog. The Windows executables are unsigned.
