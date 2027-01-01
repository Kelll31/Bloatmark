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
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/Bloatmark-0.1.0-alpha.2-windows-x64.zip"><img src="docs/readme/download-en.svg" alt="Download Bloatmark for Windows x64 (ZIP)"></a>&nbsp;
  <a href="docs/METHOD.md"><img src="docs/readme/method-en.svg" alt="Measurement method"></a>&nbsp;
  <a href="CONTRIBUTING.md"><img src="docs/readme/contribute-en.svg" alt="Contribute to Bloatmark"></a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/Bloatmark-0.1.0-alpha.2-windows-x64.msi"><b>Windows x64 installer · Alpha 2 (MSI)</b></a> · <a href="docs/ALPHA2-MSI.md">Install and remove</a>
</p>

<p align="center">
  <a href="https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.2"><img src="docs/readme/release.svg" alt="Release notes for v0.1.0-alpha.2"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/SHA256SUMS"><img src="docs/readme/sha256.svg" alt="Download SHA-256 checksums"></a>
  <a href="docs/STATUS.md"><img src="docs/readme/status-en.svg" alt="Project status"></a>
  <a href="LICENSE"><img src="docs/readme/license.svg" alt="MIT license"></a>
  <br><a href="https://rustyard.store/apps/bloatmark/"><img src="https://rustyard.store/badge.svg" width="139" height="24" alt="Listed on Rustyard"></a>
  <a href="https://github.com/jaywcjlove/awesome-rust-apps#system-monitoring--management"><img src="https://awesome.re/mentioned-badge-flat.svg" width="132" height="24" alt="Mentioned in Awesome Rust Apps"></a>
  <a href="https://github.com/Kelll31/Bloatmark/graphs/contributors"><img src="docs/readme/team.svg" alt="Bloatmark Team · View contributors"></a>
  <a href="https://github.com/Kelll31/Bloatmark/releases"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/downloads-en.svg" alt="Windows x64 ZIP downloads across all releases"></a>
  <a href="https://github.com/Kelll31/Bloatmark/stargazers"><img src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/stars-en.svg" alt="GitHub stars"></a>
</p>

<p align="center">
  <b>English</b> · <a href="README.ru.md">Русский</a> · <a href="README.es.md">Español</a>
</p>

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/compare-en.png">
  <img src="docs/images/compare-en.gif" alt="7-Zip 26.06 and 26.07 on Windows 11. Swapping the baseline changes the installer difference from +3 KiB to −3 KiB.">
</picture>

### 7-Zip on Windows 11

Three clean virtual machines per release. Each ran the official x64 MSI and opened an empty folder in the 7-Zip File Manager. The download grew by **3 KiB**. See [the measurements and their limits](docs/7ZIP.md).

| 7-Zip x64 | 26.06 | 26.07 | Change |
| --- | ---: | ---: | ---: |
| Offline MSI | 1.911 MiB | 1.914 MiB | +3 KiB |
| Space allocated on NTFS | 5.832 MiB | 5.84 MiB | +8 KiB |
| First window response | 3428 ms | 695 ms | −2733 ms |
| Private working set | 2.195 MiB | 2.16 MiB | −36 KiB |

The first launch of 26.06 took **0.71 s, 6.67 s and 3.43 s** across three guests. With this much variation, a median alone cannot establish a speedup.

Start `bloatmark.exe` and choose **Compare 7-Zip**. Select a metric to inspect the individual observations. Press **X** to swap A and B. The report uses the first launch after each clean install and 120 seconds of idle measurements. A dash means no usable observation.

**The MSI and the portable ZIP above include this comparison.** It works offline. You can also build it [from source](#from-source).

### Try Bloatmark Alpha 2

The MSI and Windows executables are unsigned. Check the [MSI checksum](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.2/Bloatmark-0.1.0-alpha.2-windows-x64.msi.sha256) before installing or compare the portable ZIP with `SHA256SUMS`.

- **MSI** · Run the installer with administrator approval. Open **Bloatmark** or **Bloatmark Studio** from Start. Save projects and imported objects to a writable folder.
- **Portable ZIP** · Extract the whole archive into a writable folder. The demo runs offline without installation or administrator privileges.

Open **bloatmark.exe** and choose **Compare 7-Zip**. Use **bloatmark-studio.exe** for the separate 14-entry plan exercise. Both applications work offline. **START.html** also links to the prebuilt report, catalog and recognition gallery.

### From source

Install rustup, MSVC Build Tools and a Windows SDK. The workspace pins Rust in `rust-toolchain.toml`. The first build needs registry access or a populated Cargo cache. Run the entire offline example without building the desktop.

```console
cargo run --locked --no-default-features -- demo --out out/demo
```

Open `out/demo/index.html` from disk. Each export requires a new directory. No installer runs and no VM is needed to view the embedded results. Start the native reader or build the local site with the following commands.

```console
cargo run --locked
cargo run --locked -- index build --out out/site
```

The [CLI guide](docs/DATA.md) covers the separate synthetic exercise, including package plans and budget checks. Run `cargo run --release --locked -- lab self-profile --screen report --seconds 5 --out out/self` to measure the desktop's own process on Windows.

### A desktop for reviewing evidence

![Training plan in Studio](docs/images/studio-en.png)

The Rust desktop uses Iced with tiny-skia by default. Build with `cargo build --release --locked -p bloatmark --features gpu` for the optional hardware renderer. The same typed calculations power the CLI, native views and static HTML. The desktop and offline pages use a horizontal workspace. English, Russian and Spanish are bundled.

1. Check the [support matrix](docs/SUPPORT.md) and run `bloatmark doctor --json`. A local demo or self-profile needs no VM.
2. See [the Windows lab guide](docs/LAB.md) for controlled measurements. The built-in lab runs fixed test recipes in dedicated Hyper-V guests. The 7-Zip measurements were collected separately. The app cannot run an arbitrary installer. Studio can [open and compare any MSI](docs/STUDIO.md#open-and-compare-msi-packages) without installing it.
3. For an owned portable payload, read [packaging](docs/PACKAGING.md) and [Studio](docs/STUDIO.md). Package creation and lifecycle verification are separate operations. Test installation, repair, upgrade and removal separately for each MSI. Record its SHA-256 with the results.

### Contribute

![Bloatmark Navigator](community/levels/navigator.svg)

Send a correction, translation, test, idea or Rust change. [Recognition](docs/RECOGNITION.md) covers five merge milestones, credited ideas and twelve contribution tracks. English badges and cards include profile README Markdown. The offline preview uses fictional people. Publishing earned profiles requires a public repository and maintainer opt-in.

[CLI and data](docs/DATA.md) · [Catalog](docs/CATALOG-UI.md) · [Offline exports](docs/WEB.md) · [Architecture](docs/ARCHITECTURE.md) · [Performance](docs/PERFORMANCE.md) · [Design](docs/DESIGN.md) · [Security](SECURITY.md)

Bloatmark’s source code and original artwork are licensed under [MIT](LICENSE). Kelll31 created the pufferfish SVG. Keep the copyright and permission notices with copies. Do not present a fork as an official Bloatmark release.

Bundled fonts retain their OFL licenses. Other third-party components retain their own terms. [Artwork and third-party credits](docs/LICENSING.md)

To remove the tools, close the windows and remove the extracted directory after preserving any evidence, plans, databases and project objects you need. Preferences and the files you import into Studio are stored under `%LOCALAPPDATA%\Bloatmark`. Guest enrollment and installed applications have separate lifecycles.
