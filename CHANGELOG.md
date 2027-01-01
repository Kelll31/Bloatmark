# Changelog

## [0.1.0-alpha.2](https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.2) · 2027-01-01

The desktop, command-line example and offline pages now compare [7-Zip 26.06 and 26.07](docs/7ZIP.md). The data comes from six fresh Windows 11 guests. Use `demo --fixture cedar` for the separate synthetic database, training plan and budget checks. Previously published Alpha 1 packages are unchanged.

* Studio and the command line now package [ordinary folders](docs/STUDIO.md#create-and-build-an-owned-portable-application). Names may contain spaces, parentheses, Cyrillic and other scripts. Set the product name, publisher, links, icon and several Start menu shortcuts. Two test applications, one with Russian names and one with mixed scripts, passed installation, repair, upgrade and removal in Windows 11 virtual machines.
* Studio and the command line now [open any MSI and compare two](docs/STUDIO.md#open-and-compare-msi-packages): files, registry, services, shortcuts, setup actions, upgrade rules and all tables. They say what happens when one is installed over the other, and save the result as an HTML report. The packages are only read.
* Any MSI can now be [checked in virtual machines](docs/STUDIO.md#check-an-msi-in-virtual-machines): installation, start, repair, upgrade with the program open, removal and leftovers. Studio and the command line prepare the check and turn its result into a report. A separate Hyper-V tool runs it.
* Added a [developer mode](docs/WINDOWS-TESTS.md#developer-mode) that plays scripts of clicks and typing on the real pages and saves pictures.
* Studio now says in the chosen language that a plan file already exists, and names the source digest as such.
* The private file store moved to the Windows profile and is shared by Studio and the command line. Plans with files in an older project store still build.
* An import error now names every file that cannot be packaged, and the build page lists what was left out.
* Added a release builder for the [installer](docs/ALPHA2-MSI.md). It takes the file list from a verified portable directory. The UpgradeCode is the one Alpha 1 was published with.
* Gave every prerelease its own Windows Installer number and file version, so Windows can order them.
* Corrected the text about the time after the window closes. The lab does not look for background processes there yet, so its zeros prove nothing.
* Stopped ranking and highlighting changes whose observed ranges overlap. The command-line comparison now prints both ranges for them.
* Added a note about disk encryption and Windows setup during the 7-Zip measurements to the comparison window, the offline report and the [method](docs/7ZIP.md#windows-activity-during-the-measurements).
* Made keyboard shortcuts work with Caps Lock and a Russian layout.
* The command line now says when an input file is missing, or when it is the read-only 7-Zip study.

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
