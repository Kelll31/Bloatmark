<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/puff-on-dark.svg">
    <img src="assets/brand/puff-on-light.svg" alt="Bloatmark" width="320">
  </picture>
</h1>

<p align="center">
  <b>How much heavier is the new version?</b><br>
  Compare disk usage, memory and startup time across two versions of a Windows app.
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.zip"><img src="docs/readme/download-en.svg" alt="Download Bloatmark for Windows x64 (ZIP)"></a>&nbsp;
  <a href="docs/METHOD.md"><img src="docs/readme/method-en.svg" alt="Measurement method"></a>&nbsp;
  <a href="CONTRIBUTING.md"><img src="docs/readme/contribute-en.svg" alt="Contribute to Bloatmark"></a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.msi"><b>Windows x64 installer · Alpha 1 (MSI)</b></a> · <a href="docs/ALPHA1-MSI.md">Install and remove</a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.1"><img src="docs/readme/release.svg" alt="Release notes for v0.1.0-alpha.1"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/SHA256SUMS"><img src="docs/readme/sha256.svg" alt="Download SHA-256 checksums"></a>
  <a href="docs/STATUS.md"><img src="docs/readme/status-en.svg" alt="Project status"></a>
  <a href="LICENSE"><img src="docs/readme/license.svg" alt="MIT license"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/downloads-en.svg" alt="Windows x64 ZIP downloads across all releases"></a>
  <a href="https://github.com/Kelll31/Bloatmark/stargazers"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/stars-en.svg" alt="GitHub stars"></a>
  <a href="https://github.com/Kelll31/Bloatmark/graphs/contributors"><img src="docs/readme/team.svg" alt="Bloatmark Team · View contributors"></a>
</p>

<p align="center">
  <b>English</b> · <a href="README.ru.md">Русский</a> · <a href="README.es.md">Español</a>
</p>

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/compare-en.png">
  <img src="docs/images/compare-en.gif" alt="Cedar demo. Reversing the comparison changes disk usage from +25% to −20%. The newer version uses 10% more idle RAM, with a median of 88 MiB across three trials.">
</picture>

The demo compares two versions of Cedar and shows what each leaves behind after uninstall. Open a row to inspect individual trials. Use Studio to review which changes belong in a deployment package.

### Try Bloatmark Alpha 1

The MSI and Windows executables are unsigned. Check the [MSI checksum](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.msi.sha256) before installing or compare the portable ZIP with `SHA256SUMS`.

- **MSI** · Run the installer with administrator approval. Open **Bloatmark** or **Bloatmark Studio** from Start. Save projects and imported objects to a writable folder.
- **Portable ZIP** · Extract the whole archive into a writable folder. The demo runs offline without installation or administrator privileges.

Open **bloatmark.exe** and choose **Open demo**. Select Cedar 1.1.0, open **Compare** and press **X** to switch the baseline. Open **bloatmark-studio.exe** for the separate 14-entry plan exercise. Both applications work offline. **START.html** also links to the prebuilt report, catalog and recognition gallery.

| Cedar DEMO | 1.0.0 | 1.1.0 | Change |
| --- | ---: | ---: | ---: |
| Installed allocation | 100 MiB | 125 MiB | +25% |
| Private working set | 80 MiB | 88 MiB | +10% |
| Private commit | 120 MiB | 144 MiB | +20% |
| Startup entries | 0 | 1 | +1 |
| Program files after removal | 0 MiB | 3 MiB | +3 MiB |
| Retained user data | 2 MiB | 2 MiB | 0 |

All six rows are synthetic. Reversing the disk comparison gives −20%. The newer version's three resident samples are 87, 88 and 89 MiB. Neither version has after-close observations. A dash means unavailable.

### From source

Install rustup, MSVC Build Tools and a Windows SDK. The workspace pins Rust in `rust-toolchain.toml`. The first build needs registry access or a populated Cargo cache. Run the entire offline example without building the desktop.

```console
cargo run --locked --no-default-features -- demo --out out/demo
```

Open `out/demo/index.html` from disk. Each export requires a new directory. The supplied plan has three entries and one undecided preset. Even after review it has no installable payload.

```console
cargo run --locked
cargo run --locked -- studio open out/demo/plan.json
cargo run --locked -- compare out/demo/v1.json out/demo/v2.json --json
cargo run --locked -- budget check --base out/demo/v1.json --candidate out/demo/v2.json --rules budgets.toml --json
cargo run --locked -- plan lint out/demo/plan.json --json
cargo run --locked -- index build --out out/site
```

The example budget intentionally exits **5** for disk and startup. Lint exits **6** while the plan is blocked. Run `cargo run --release --locked -- lab self-profile --screen report --seconds 5 --out out/self` to measure the desktop's own process on Windows.

### A desktop for reviewing evidence

![Cedar plan in Studio](docs/images/studio-en.png)

The Rust desktop uses Iced with tiny-skia by default. Build with `cargo build --release --locked -p bloatmark --features gpu` for the optional hardware renderer. The same typed calculations power the CLI, native views and static HTML. The desktop and offline pages use a horizontal workspace. English, Russian and Spanish are bundled.

1. Check the [support matrix](docs/SUPPORT.md) and run `bloatmark doctor --json`. A local demo or self-profile needs no VM.
2. See [the Windows lab guide](docs/LAB.md) for controlled measurements. This alpha runs only the bundled Cedar test recipes in dedicated Hyper-V guests. The lab does not yet support testing other applications.
3. For an owned portable payload, read [packaging](docs/PACKAGING.md) and [Studio](docs/STUDIO.md). Package creation and lifecycle verification are separate operations. Test installation, repair, upgrade and removal separately for each MSI. Record its SHA-256 with the results.

### Contribute

![Bloatmark Navigator](community/levels/navigator.svg)

Send a correction, translation, test, idea or Rust change. [Recognition](docs/RECOGNITION.md) covers five merge milestones, credited ideas and twelve contribution tracks. English badges and cards include profile README Markdown. The offline preview uses fictional people. Publishing earned profiles requires a public repository and maintainer opt-in.

[CLI and data](docs/DATA.md) · [Catalog](docs/CATALOG-UI.md) · [Offline exports](docs/WEB.md) · [Architecture](docs/ARCHITECTURE.md) · [Performance](docs/PERFORMANCE.md) · [Design](docs/DESIGN.md) · [Security](SECURITY.md)

Bloatmark’s source code and original artwork are licensed under [MIT](LICENSE). Kelll31 created the pufferfish SVG. Keep the copyright and permission notices with copies. Do not present a fork as an official Bloatmark release.

Bundled fonts retain their OFL licenses. Other third-party components retain their own terms. [Artwork and third-party credits](docs/LICENSING.md)

To remove the tools, close the windows and remove the extracted directory after preserving any evidence, plans, databases and project objects you need. Preferences are stored under `%LOCALAPPDATA%\Bloatmark`. Guest enrollment and installed applications have separate lifecycles.
