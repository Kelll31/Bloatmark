# Reproducing the Windows checks

Use a Windows x64 development machine with MSVC, Windows SDK and rustup. The checked-in toolchain is Rust 1.101.0. Run the commands from the workspace. Use fresh destinations for all generated files. The portable build reads the default Windows dependency graph with offline Cargo commands. Keep Cargo on PATH and retain the locked registry sources for that target. Add `--offline` to Cargo commands only if the dependencies have already been fetched.

## No installation required

Use the portable ZIP of Alpha 2 or a bundle built from this checkout. The [Alpha 1 release](ALPHA1-MSI.md) predates the 7-Zip comparison and has a different file inventory.

1. Extract the Windows ZIP into its own folder. Windows Explorer must finish extracting before launching an executable. Open `START.html`, `START.ru.html` or `START.es.html` for the offline guide.
2. Run `bloatmark.exe` without arguments. The ordinary catalog starts empty. Choose **Compare 7-Zip**. Inspect the installer size for 26.06 and 26.07. Press **X** to change the baseline. The difference changes from +3 KiB to −3 KiB.
3. Switch theme with **Alt+T** and language with **Alt+L**. Use **Alt+M** for tools. In the Lab replay start and cancel the demo. This does not install Cedar.
4. Open `bloatmark-studio.exe`. Select the pending preset, record a reason, exclude it and save a copy. Reopen the result. The demo remains ineligible for a package.
5. The gallery in `community` uses fictional examples. Check that the labels surrounding the cards follow the locale and that all award artwork remains in English.

## Developer checks

```console
cargo fmt --all -- --check
rustfmt --edition 2024 --check tools/windows.rs
cargo fmt --manifest-path tools/brand/Cargo.toml -- --check
cargo clippy --locked --manifest-path tools/brand/Cargo.toml -- -D warnings
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo clippy --locked -p bloatmark --no-default-features --all-targets -- -D warnings
cargo test --locked --workspace --all-features
cargo test --locked -p bloatmark --no-default-features --bins
cargo test --locked -p bloatmark-studio --lib
cargo run --locked -p bloatmark-community -- translations
cargo run --locked -p bloatmark --example ci_summary
cargo deny --all-features --locked check --hide-inclusion-graph
```

Dependency checks used cargo-deny 0.22.3. The local offline advisory cache is a point-in-time check. Refresh it before a release. The summary example expects two synthetic budget failures. A direct budget check returns a nonzero exit code for that pair.

The following test writes synthetic evidence to a **new** `target/test-lab-fixtures` directory. Run it once in a clean checkout. Do not mix these test files with real evidence.

```console
cargo test --locked -p bloatmark-lab --lib write_test_fixtures -- --ignored
cargo test --locked -p bloatmark --test user_path -- --include-ignored --test-threads=2
cargo test --locked -p bloatmark --no-default-features --test user_path -- --include-ignored --test-threads=2
cargo test --release --locked -p bloatmark-studio --lib -- --include-ignored --test-threads=1 --nocapture
```

To exercise the optional Studio evidence import, set the process environment variable `BLOATMARK_TEST_EVIDENCE` to the absolute path of `target/test-lab-fixtures/v1/cedar-v1-cedar-normal-v1-01-experiment.json` before the last command. The only other ignored tests run benchmark loops or render long identifiers. For large database tests see [performance](PERFORMANCE.md).

## Desktop matrix

The default catalog, report and comparison previews use the [7-Zip study](7ZIP.md). The explicit `*.cedar` variants and the two phase checks `report.closed` and `report.uninstall` use the labeled training exercise. The study has no comparable data for those phases.

```console
cargo xtask gui-preview --list --json
cargo xtask gui-preview --scenario all --matrix --out out/matrix
cargo xtask gui-preview --scenario all --locale ru --theme both --out out/repeat --reference out/matrix
cargo xtask gui-preview --scenario extra --locale ru --theme both --out out/extra-ru
cargo xtask gui-preview --scenario variants --width 1366 --height 768 --scale 1.25 --locale ru --theme both --out out/states-ru
```

Repeat the last two commands with `en` and `es` and different output paths. For faster full runs build `xtask` in release mode and call `target/release/xtask.exe` directly. The optional external kit check takes the unmodified unpacked directory containing `MANIFEST.sha256`. It reads data files and runs no supplied scripts.

```console
cargo xtask kit path/to/Bloatmark
cargo run --locked -p bloatmark-puff --example fugu -- out/loop.svg
```

## Developer mode

`cargo xtask dev` plays a script on the real pages without opening a window. It finds controls by their visible text, sends pointer and keyboard events through the same widgets and background jobs, and saves pictures.

```console
cargo xtask dev script.json --out out/walk
cargo xtask dev script.json --out out/walk-every --every
```

```json
{
  "screen": "studio", "locale": "en", "width": 1440, "height": 900,
  "steps": [
    {"click": "From folder"},
    {"choose": "My application"},
    {"click": "Choose application folder…"},
    {"fill": {"field": "Publisher", "text": "Example"}},
    {"shot": "form"}
  ]
}
```

| Step | Meaning |
|---|---|
| `open` | Open a screen named by `gui-preview --list` |
| `click` | Visible text, `{"text": "Include", "nth": 1}` or `{"at": [x, y]}` |
| `fill` | Replace the text of a field, named by its label or placeholder |
| `key` | For example `escape`, `ctrl+a` or `alt+i` |
| `scroll` | `{"over": "text", "lines": 3}`, positive lines move down |
| `choose` | Answer the next system file dialog. `null` cancels it. Relative paths start at the script |
| `drop` | Drop a file on the window. Relative paths start at the script |
| `expect`, `absent` | Text that must or must not be visible |
| `shot` | Save a picture |

The output directory must be new. It receives the pictures, a private file store and `run.json` with the visible text at each picture. A missing, ambiguous or disabled control, a file dialog without an answer and an unused answer all stop the run with an error. While a dialog is open, only its own controls can be found.

The mode belongs to `xtask` and is absent from the command line of the application. It does not read or save preferences. It does not test the Windows file dialogs, the operating system window, real input devices or the GPU renderer.

## Portable build and read-back

The independent CLI shares the executable name with the desktop. Use a separate target directory. The source ZIP command needs a Git checkout. Building from an already extracted source ZIP does not need Git.

```console
cargo build --release --locked -p bloatmark --no-default-features --target-dir target/cli
cargo build --release --locked -p bloatmark -p bloatmark-community -p bloatmark-studio -p xtask --bins
target/release/xtask.exe bundle --bin-dir target/release --out out/Bloatmark-windows-x64
target/release/xtask.exe source --out out/Bloatmark-source.zip
```

Both archives include the project’s [MIT License](../LICENSE). The portable archive also includes `THIRD-PARTY-NOTICES.txt` for the default Windows targets. Version-specific upstream supplements are documented under `assets/licenses` in the source tree. The inventory includes procedural macro dependencies. See [Licensing and credits](LICENSING.md) for the artwork, Iced and font review. Review optional features separately.

To assemble both archives and their SHA-256 file in a fresh directory, use the same local Rust command as the Windows CI job.

```console
target/release/xtask.exe dist --bin-dir target/release --out out/dist
```

On a push to the public main branch, the Linux provenance job downloads only those three files from the Windows job in the same run. It runs after the Windows, portable and dependency jobs. It does not check out repository code, execute the files, create tags or publish a release. To verify a downloaded build against the project's GitHub attestation, use the [GitHub CLI](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations).

```console
gh attestation verify Bloatmark-0.1.0-alpha.2-windows-x64.zip --repo Kelll31/Bloatmark --signer-workflow Kelll31/Bloatmark/.github/workflows/checks.yml
```

Extract the portable ZIP with Explorer to a fresh directory, here called `out/check`. Verify before adding exports to this directory. Verification compares the exact file list and SHA-256 values, checks local HTML destinations and Markdown links, checks that the catalog directory is empty and compares both report directions to the pinned study. An untrusted party could replace both a file and its checksum. Verify the downloaded archive against a trusted checksum or its build attestation before extracting it. Build provenance is separate from Windows Authenticode signing.

```console
target/release/xtask.exe verify out/check
out/check/bloatmark.exe index search out/check/site 7-Zip --json
out/check/bloatmark.exe demo --out out/check-seven --json
out/check/bloatmark.exe demo --fixture cedar --out out/check-training
out/check/bloatmark.exe plan lint out/check-training/plan.json --json
out/check/bloatmark.exe lab self-profile --screen report --lang ru --seconds 5 --out out/check-frame
```

The public search returns an empty result until independent measurements exist. The 7-Zip study is separate from the public index. The unresolved plan returns code 6. The final command creates a frame and an observation of the reader process only.

## Isolation boundary

Real lab work requires [enrolled disposable guests](LAB.md). Keep the host, control, experiment and package verification roles distinct. The [package checks](PACKAGING.md) distinguish building and opening the database from installing an artifact. The portable and developer checks above require no VM. The separate Rust installer controller in `tools/hyperv` uses two networkless Windows 11 Enterprise Evaluation guests, one per product family. Run it only on an approved Hyper-V host with the required test media. It creates private disk images and logs. Review `tools/hyperv/README.md` in the source tree before running it. The installer exercise does not enroll measurement guests, sign packages, send submissions or publish releases. The [December 2026 results](PACKAGING.md#test-status) cover exactly four SHA-256-identified packages. Use `audit-msi` from the controller to cross-check a private run’s logs.
