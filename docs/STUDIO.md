# Bloatmark Studio and Index

Studio edits local packaging plans. Index compares projected measurements. Both run offline in the same Rust application using Iced. Studio calls the CLI's packaging backend. It never starts a test application, installs an MSI or connects to a VM by itself. Index accepts the restricted public schema and keeps both private evidence and the package store outside the catalog.

## Compare releases in Index

From the repository root, run `cargo run --locked -- index open`. Index opens the bundled `site` when available and starts empty otherwise. To select a catalog at launch, use `cargo run --locked -- --lang es index open ./out/public`.

- Press Ctrl+O or drop an export directory containing `v1/series/`. The same reader as the CLI validates the folder. The synthetic **DEMO** pair has independent search, filters and pinned versions.
- Press / or Ctrl+F and search by application, version, date, architecture, digest, profile or scenario. Narrow the results by scenario, profile or repetition count.
- Use the arrow keys to select a row. Enter opens its report and Space pins that release for comparison. If both slots are taken, choose which item to replace. Press **Compare** to open the result and **X** to swap A and B. Incompatible records retain their individual values without an unsupported delta.

See [the catalog guide](CATALOG-UI.md) for phase filters, traces and raw observations. See [the method](METHOD.md) for definitions and coverage limits.

## Switch between Index and Studio

Choose **Studio** in the Index header to open the plan editor in the same window. This also works with a single `bloatmark.exe` and an empty catalog. The first visit opens a built-in Cedar exercise with 14 synthetic entries. No application files or measurements are bundled with that plan. It can be edited, exported and reopened, with package generation permanently blocked. Choose **Open** to review your own plan. Moving between the two views never copies measurements into the plan.

Choose **Index** to return to the same comparison, filters and selected metric. Language and theme follow you. A notice next to the project title marks an unsaved plan. The editor keeps its draft in memory and requests confirmation if you close the window before exporting.

## Contribute

Press F1 from either view to open the contribution guide. Press F1 again to return. The guide covers translation, bug reports and ideas, Rust changes, tests and reproducible measurements. Its two copy buttons place the contributor guide or issue form URL on the clipboard. Neither button opens a browser, sends data or signs you in.

Bloatmark awards a fugu badge at each milestone. The names stay in English in every interface language. Explorer starts at 1 merged pull request, Diver at 3, Navigator at 10, Captain at 25 and Admiral at 50. These are project awards, separate from GitHub Achievements. Once the gallery is live, find your profile on the `recognition` branch to copy your card's Markdown into your profile README.

## Review a demonstration

From the repository root, run

```text
cargo run --locked -- studio open
cargo run --locked -- --lang ru studio open
cargo run --locked -- studio open tests/vectors/v1/examples/plan.json
```

With no plan argument Studio uses its desktop exercise. It contains nine file targets, two registry targets, one shortcut and two user-profile entries. The repeated digits in the demo hashes are placeholders. The smaller M0 compatibility fixture in the third command contains exactly three entries. Opening an existing file never appends demonstration objects.

In the Windows portable archive, double-click `bloatmark-studio.exe` to open the built-in exercise. The launcher accepts `bloatmark-studio.exe --lang ru my-plan.json` and `bloatmark-studio.exe --lang es my-plan.json`. If a supplied file is absent or invalid, Studio keeps the current draft and shows the error. Choose **Open** to pick another plan. With no `--store` override, Studio uses the private store in your Windows profile, the same one as the command line.

1. **Changes** selects the first blocking entry. In the demo this is `f03`, the optional `app/preset.json` file. Select **Only blockers** to hide approved entries. Use **All** to show both stages.
2. In the inspector, enter an operator alias and an optional note **before** choosing **Exclude** or **Include**. The editor records the change immediately. The two profile entries cannot be included. The inspector stays alongside the table. Select a row to update the details, then press Enter to focus the note field.
3. **Build MSI** opens a review of the current blockers. Choose a blocker with an evidence ID to return to its object. The demo remains blocked after review because no application files were supplied. Its S0 → S1 and S1 → S2 layers illustrate the installation and first-launch split using the fixture's application and user-data entries. They are synthetic.
4. Choose **Export plan → Save a copy** to create a fresh JSON file. Existing files are never overwritten. Choose **Open** or drag the new file into Studio, then read **History**. Operator aliases, notes, UTC times, destinations and referenced hashes travel with the plan. Keep these records private.

The initial operator is the alias `operator`. Studio does not read the Windows account name. The alias is an unsigned statement by the operator.

## Find and revise decisions

- Search by path, object type, evidence ID, reason, decision, origin or object hash. Space-separated terms must all match. Filter by kind or decision in the project tree. S0 → S1 and S1 → S2 show separate observation layers. Choose **Item** or **Decision** to sort. Portable projects also offer **Size**. A second click restores the default order with blockers, pending decisions and larger files first. Wide tables also show the observation source and initial rule. Both remain available in the inspector at every window size. A dash means the size is unavailable. Portable sizes come from the selected local object store. The backend checks each object's digest again at build time.
- Check rows to select a group. **Exclude** in the selection bar opens a preview. Filtering drops any selected rows that become hidden. A failed operation does not leave a partial edit.
- **Undo** records a compensating decision, including for a group. Undo is scoped to the current session. Exported history survives reopening.
- **History** starts with the latest decision. Select any row to read its original destination, operator, UTC timestamp, complete note and digest. **Inspect current entry** returns to the matching plan entry. Undo appends a record and keeps the original decision visible.
- **History → Reuse plan** previews compatible decisions for entries still under review. The preview lists matching targets, changed hashes and the number of entries remaining for review. Cancel to leave the plan and history unchanged. Product identity, destination, kind, reason, digest and evidence are checked in the packaging layer. A changed file remains under review.
- Outside a text field, press / or Ctrl+F to search, Ctrl+O to open a plan, Ctrl+S to export and Ctrl+Z to undo. Use the arrow keys to select a row and Page Up or Page Down to move a screen at a time. Home and End reach the first and last visible object. Space toggles a checkmark, and Ctrl+A selects or clears all visible objects.
- In **Changes**, Alt+I includes the selected entry when allowed, Alt+E excludes it and Alt+R returns it to review. These shortcuts affect just the active entry. They cannot approve a batch or replace a plan in a confirmation dialog. Tab moves between fields. Escape clears a search or cancels a dialog.
- Use the app settings to change language and appearance. The desktop view keeps the project tree, table and inspector side by side from 1060 × 620 logical pixels. The **Project** button opens additional actions. Short lists show a summary of plan checks below the table. The selected theme, local paths and clipboard are never added to an exported plan.

## View local evidence

**Snapshots → Open evidence** accepts a local guest evidence file validated by the lab. Compare the S0 → S1 installation and S1 → S2 first-launch tabs. Ambiguous changes and larger files come first. Filter by operation, object category, attribution or text. Select an entry to review attribution, previous path, before/after byte counts and the digest when present. The coverage panel lists gaps. A dash means no value was available. Opening evidence leaves the existing plan intact.

**Create draft** uses all observed entries from both stages, including rows hidden by filters. If the current plan has unsaved changes, the editor asks before replacing it. The draft can be reviewed and exported with its history. It contains references and metadata only. The MSI and WiX actions remain blocked even after review. Import authorized source files separately to create a buildable plan.

The inspector can reopen an observation when the evidence digest, project identity, operation, identifier and target agree. Reopen the original evidence under **Snapshots** after loading a saved draft. Raw paths, hashes and notes are private. Opening a mismatched report never silently links it to the draft.

## Create and build an owned portable application

Use **From folder** and select a source directory you have permission to package. Enter the product name, publisher, product ID and MSI version, then confirm the authorization. File and folder names may contain spaces, parentheses, plus signs, Cyrillic and other scripts. If some files cannot be packaged, Studio names all of them and imports nothing. The private store must be outside the source directory. The folder and its files remain local. The new project initially exists in memory.

Check the rows you need and choose **Include**. Files that cannot be packaged, such as protected ones, are skipped and counted in the preview. Export the plan to keep your decisions.

**Product and shortcuts** edits what Windows shows in the list of installed apps: name, publisher, website, support page and icon. Add up to 32 Start menu shortcuts, each with its own program, name and arguments. A folder with a single `.exe` gets one suggested shortcut. The product ID also names the folder in Program Files and must stay the same in every version. Plans made before this page existed still open and build as before. Import the folder again to give them product data.

**Build MSI** uses the [packaging backend](PACKAGING.md). Select a parent directory. Each build gets its own new subdirectory named after the product ID and version, for example `my-editor-1.0.0-msi`, then `my-editor-1.0.0-msi-2`. The build page lists the files that were left out. Windows does not install a rebuilt package of the same version over the first one, so raise the version for an update. A WiX export contains sources and private payload files. The native builder creates an unsigned MSI, checks its structure and leaves guest verification pending. The editor never invokes WiX itself. Object integrity is checked during generation, so even a plan that passed lint can still fail if a referenced file has changed.

**Verification → Open build folder** loads the matrix for the selected MSI. The digest identifies that package independently of the open plan. A missing result remains pending. A failed stage displays its diagnostic and return code when supplied. Real verification must run separately on a clean, authorized guest. Studio does not provision guests, grant publishing status or trigger retries.

## Open and compare MSI packages

The **MSI** page explains any MSI file, including packages made by other tools. It only reads the file. Nothing is installed, extracted or run, and no elevation is needed.

Press **Open MSI…** or Ctrl+O, or drop a file on the window. **Compare with a newer one…** adds the second package. Two files dropped together are compared at once, with the lower product version first. **Swap** exchanges them.

- **Overview** says what happens when the second package is installed over the first: it replaces the old version, refuses to install, finds the old version but leaves it, or does not find it. The answer comes from the product and package codes, the `Upgrade` table, the order of the installation steps and the conditions for launch. Setup with a window and a silent installation can end differently, and the page names such a difference. When the tables do not settle the question, the page says so.
- **Files**, **Registry**, **Services**, **Shortcuts**, **Actions during setup**, **Upgrade rules** and **Other properties** list what the package declares, with resolved folders. In a comparison they start with the differences only. Files are matched by their destination, so new internal identifiers alone are not a change.
- **Tables** shows every table exactly as stored, for a check of the sections above.
- Select a row to see its details and its table and key. **Copy** puts them on the clipboard.
- **Save report…** writes one HTML file without scripts or external resources. An existing file is never replaced.

The command line prints the same result as JSON:

```text
bloatmark package show tool-1.0.msi
bloatmark package compare tool-1.0.msi tool-1.1.msi --out difference.html
```

Limits to keep in mind:

- The upgrade prediction uses the package tables. Opening or comparing packages never installs them. Custom actions can change the outcome. Use a [guest check](#check-an-msi-in-virtual-machines) to observe an actual upgrade.
- Folders follow the assignments that apply to a first installation without parameters. A folder that depends on the computer stays as a name in brackets.
- Contents of cabinets are not unpacked. Files that have equal names, sizes and versions but no stored digest are counted as not verified, unless both packages carry the same cabinet.
- Passwords and values that the author hides from the installation log are replaced. Two different hidden values still count as a change.
- A table with more than 65,536 rows, or a package in a code page that the reader does not know, such as Thai 874, does not open. The page names the reason. A file whose texts would grow far beyond its own size is refused too.
- Embedded transforms are compared by digest only. Patches (`.msp`) and separate transforms (`.mst`) are not opened.

## Check an MSI in virtual machines

Opening a package shows what it declares. This check shows what it does. Fresh Windows 11 guests install the package, and the report lists every step with its result.

1. On the **MSI** page open a package. To check an upgrade as well, compare it with the other version.
2. Press **Check in VMs…**. Name the check. Add setup parameters in the form `NAME=VALUE` if the package needs them, and a program to start if it has no shortcuts. Do not enter passwords: the parameters stay in the files of the check.
3. **Prepare the check…** copies the packages into a new folder. It installs and starts nothing.
4. An operator runs the check with the [Hyper-V controller](https://github.com/Kelll31/Bloatmark/blob/main/tools/hyperv/README.md#any-msi). It needs administrator rights and creates virtual machines, so Studio does not do this itself.
5. **Open check result…** reads the JSON file from the `results` folder of the check. **Save report…** writes one HTML file without scripts.

The command line does the same:

```text
bloatmark package exam prepare tool-1.1.msi --previous tool-1.0.msi --name tool-1-1
bloatmark package exam report out/exam/tool-1-1/results/<run>.json --out check.html
```

`report` exits with 0 when nothing failed, 3 when a step was not done and 7 when a step failed. Results that need attention also exit with 0, so read `status`.

| Result | Meaning |
| --- | --- |
| Passed | The step ended as expected |
| Needs attention | Nothing failed, but a person should decide. Examples are a requested restart, a file left behind, a missing shortcut or a dialog window |
| Failed | The package did not do what it declares |
| Not done | The step did not run or was cut off. Nothing is known about it |

Limits to keep in mind:

- Each guest runs once, on one Windows 11 build, without a network. Setup is silent and runs under an administrator account.
- Programs are started and closed, ten at most. Whether they work is not checked. The guests grant administrator rights without a question, because nobody is there to confirm them.
- Signature, SmartScreen and antivirus verdicts are not checked.
- Only shortcuts to an `.exe` file of the package are opened. Shortcuts to other programs are named in the report.
- Some folders and registry names are only known during installation. Files, shortcuts and registry entries that depend on them are listed as not recognized, not as missing.
- Changes that look like the work of Windows are listed apart and can include something of the package.

### Reading a real result

The [7-Zip guest check](https://github.com/Kelll31/Bloatmark/blob/main/tools/hyperv/README.md#7-zip-guest-check) returned **Needs attention**. Both guests launched the File Manager and removed the application. Repair restored the deleted `7z.exe` byte for byte. The earlier File Manager process was still running after the upgrade, and both guests retained settings under `HKCU\Software\7-Zip`. Each final scan also counted 50 places it could not read. A successful installer exit alone cannot answer those questions.

## Language resources

Studio reads its embedded labels from `locales/<code>/editor.toml` and `locales/<code>/studio.toml`. Shared metric names, blockers and verification statuses live in `shared.toml`. Adding a locale to the common catalog makes it available in the launcher and both views on the next build. Set `studio_decimal_separator` for the display locale. The desktop windows remember a language only after a manual switch. On Windows, `%LOCALAPPDATA%/Bloatmark/language.txt` stores the locale code. The optional `appearance.json` in the same folder stores the chosen theme and motion preference. An explicit `--lang` overrides that choice for the current launch and leaves the preference file untouched. Invalid settings fall back to English. Machine identifiers, original measurements, operator notes and backend diagnostics remain unchanged. No translation service or external font request is used.

## Reproduce the checks

```text
cargo test --locked -p bloatmark-studio --lib editor::
cargo test --release --locked -p bloatmark-studio --lib virtual_table_benchmark -- --ignored --nocapture
cargo run --locked -p bloatmark-studio --example render -- target/editor-en.png studio en dark 1440 900 1.0
cargo run --locked -p bloatmark-studio --example render -- target/editor-inspector.png studio ru light 1060 620 1.0 inspector
cargo run --locked -p bloatmark-studio --example render -- target/editor-export.png studio es dark 1920 1080 1.5 export
```

The regular suite sends pointer events through Iced layout and hit testing at 1060 × 620 and 1440 × 900. It also checks keyboard controls, draft protection, stable evidence selection, batch cancellation, undo, digest-sensitive decision reuse, portable import, JSON round trips and the permanent synthetic build restriction. Set `BLOATMARK_TEST_EVIDENCE` to an authorized lab test fixture to include file import and draft construction.

The renderer accepts the optional Studio states `review`, `inspector`, `export`, `history`, `capture`, `build`, `checks`, `portable`, `batch` and `reuse`. Preview states use the bundled demonstration and never launch a file dialog or a package.

The benchmark generates 100,000 synthetic rows without deployable files. It times plan linting and indexing, one search, construction of 90 Iced widget trees and 90 scroll jumps with layout, text shaping and draw commands. A pointer hit after the last jump verifies the evidence ID of the row at offset 89,000. These timings exclude pixel rasterization, presentation, file import and guest operations.

### Local performance check

The figures below are medians of three independent release test processes per build on the same Windows x64 host, using Rust 1.101.0, Iced 0.14 and a 1440 × 900 logical desktop. Search text originally stored the translated terms on each row. The revised index shares those terms between entries with the same type, phase, rule and decision. The fixture has 100,000 distinct paths and IDs but a single shared file rule and decision, which favors reuse. The query is `file-088123`.

| Measurement | Per-row translations | Shared translations |
| --- | ---: | ---: |
| Lint and index | 180.29 ms | 102.49 ms |
| Search | 2.419 ms | 1.188 ms |
| 90 widget trees | 7.99 ms | 7.35 ms |
| 90 scroll layouts and draw commands | 57.50 ms | 57.78 ms |
| Peak process working set | 117.58 MiB | 99.69 MiB |

Windows reported the peak working set of the entire test process, sampled every 5 ms, including the fixture and renderer. Timing varies with hardware, the number of distinct rules and concurrent load. Use the benchmark command above to measure another machine.
