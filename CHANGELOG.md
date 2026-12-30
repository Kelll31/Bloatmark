# Changelog

## Unreleased

The desktop, command-line example and offline pages now compare [7-Zip 26.06 and 26.07](docs/7ZIP.md). The data comes from six fresh Windows 11 guests. Use `demo --fixture cedar` for the separate synthetic database, training plan and budget checks. Previously published Alpha 1 packages are unchanged.

## [0.1.0-alpha.1](https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.1) · 2026-12-30

First public alpha for Windows x64. Use the [Alpha 1 installer](docs/ALPHA1-MSI.md) or extract the portable archive, then choose **Open demo**. Cedar measurements are synthetic. The MSI and EXEs have no Authenticode signature.

The installer was added to the release after the original tag. It contains the original Windows application files. Its own SHA-256 and Windows 11 verification are recorded separately.

* Added an offline Cedar comparison, SQLite storage, metric-level eligibility, budgets, evidence inspection and script-free HTML reports.
* Added the horizontal Iced desktop for Index, Report, Compare, Lab and Studio, plus diagnostic and review tools. The desktop supports English, Russian and Spanish, two themes, reduced motion and keyboard navigation.
* Added the Puff memory indicator, a five-state reference set, comparison SVGs, badges and frozen native previews.
* Added an explicit self-profile command for process counters, native frames and optional Windows GPU sampling.
* Added separate guest coordination and verification paths, controlled Cedar recipes, package plans, WiX export, native MSI creation, restricted transforms and compatible MSIX exports.
* Added contribution templates, an offline preview, traceable English awards and profile Markdown.
* Added local portable and source archive tools with read-back checks.
* Licensed Bloatmark source, code contributions and original [artwork](docs/LICENSING.md) under [MIT](LICENSE). Both archives include the notice, the About page copies its full text and the Windows bundle carries separate third-party notices.
* Preserved the pre-release collector version through measured-series import, storage and public export. Product versions and synthetic examples retain their numeric format.
* Added a release build that packages the source, Windows x64 reader and checksum file. A separate GitHub Actions job attests them after the main branch checks pass.
* Verified installation, repair, upgrade, downgrade refusal and removal of two digest-bound MSI pairs in offline Windows 11 Hyper-V guests. Added independent log checks and post-shutdown inspection of saved user data.

The [status report](docs/STATUS.md) distinguishes local checks from pending measurement and deployment trials.
