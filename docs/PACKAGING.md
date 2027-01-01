# Packaging and independent verification

For the [Bloatmark Alpha 1 installer](ALPHA1-MSI.md), see the download, checksum, public build command and Windows 11 verification. Later releases use the [release builder and version numbers](ALPHA2-MSI.md) of the current source tree. The examples below use separate lab packages.

Bloatmark imports an owned portable directory into a private SHA-256 object store. The editor and CLI share the same review, source integrity and build checks. The host can inspect and compile packages without installing anything. Only the separate verifier in an enrolled, disposable Windows guest runs a package.

## Reproduce the Cedar pair

In a fresh checkout on Windows x64, build the local fixtures, verifier and packaging example. Choose a new output directory for each run.

```text
cargo build --release --locked -p bloatmark-lab --bin cedar-v1 --bin cedar-v2
cargo build --release --locked -p bloatmark-packaging --bin bloatmark-verify-guest
cargo run --locked -p bloatmark-packaging --example cedar_packages -- target/release target/cedar-packages
```

The example is intentionally scoped to the two workspace-built Cedar binaries. It stages each as `Cedar.exe`, makes a file-only plan and creates a second plan that adds a Start menu link and a product version value. The latter is the approved MSI layout for the verification guest. No fixture is launched by this command.

| Output under `target/cedar-packages` | Purpose |
| --- | --- |
| `objects/` | Private canonical manifests and binary objects named by SHA-256 |
| `v1/files.json`, `v2/files.json` | File-only decisions for the optional MSIX route |
| `v1/plan.json`, `v2/plan.json` | Reviewed MSI decisions with a fixed operator alias, UTC times and SHA-256 references |
| `v1/wix/`, `v2/wix/` | Editable WiX projects with private payload subdirectories |
| `v1/build/`, `v2/build/` | Unsigned `package.msi` and `build.json` with structural checks and pending verification |
| `v1/mst/`, `v2/mst/` | Windows-only metadata transforms checked on disposable database copies |
| `v1/msix/`, `v2/msix/` | Unsigned MSIX and layout if the Windows SDK compiler is available |
| `v1/intune/`, `v2/intune/` | Local deployment notes and byte-identical MSI copies |
| `v1/guest-preflight.json`, `v2/guest-preflight.json` | Host read-back of the exact layout and embedded Cedar digest expected by the guest |
| `job.json` | Baseline and candidate MSI digests for a separate, controlled guest |

Inspect the generated data without administrator rights. The last command reports exit code 3 when the guest result is absent. Its HTML and JSON still show the pending matrix.

```text
cargo run --locked -- package inspect target/cedar-packages/v1/build/package.msi --json
cargo run --locked -- --store target/cedar-packages/objects studio open target/cedar-packages/v2/plan.json
cargo run --locked -- package verify target/cedar-packages/v2/build --lab labs/verify.toml --out target/cedar-verification
```

## Package Bloatmark as a second owned Win32 example

The second example uses the workspace CLI with Studio, its Cargo version and the distinct product ID `local.bloatmark`. It reopens its plan before building, checks the MSI product and payload and creates a separate unsigned MSIX when the SDK is installed. On Windows, opening Bloatmark without arguments launches the Index. The MSI plan includes a Start menu link named `Bloatmark` and keeps the optional product registry value excluded. A separate `files.json` supplies the MSIX, which registers its own entry point. The build only checks structure. Use the separate Bloatmark verification route below for an installation trial.

For `local.bloatmark` and `app/bloatmark.exe`, both MSI backends use the supplied fugu artwork. The WiX export includes `Bloatmark.ico` and an [Icon element](https://docs.firegiant.com/wix/schema/wxs/icon/). The native MSI stores the same file in its [Icon table](https://learn.microsoft.com/en-us/windows/win32/msi/icon-table) and sets [ARPPRODUCTICON](https://learn.microsoft.com/en-us/windows/win32/msi/arpproducticon). The build reads the icon back through the Rust reader and, on Windows, the Windows Installer API. The MSIX uses the transparent 44, 50 and 150 pixel assets with a `#091820` tile background. Cedar and other applications retain their own generic package artwork.

```text
cargo build --release --locked -p bloatmark
cargo run --locked -p bloatmark-packaging --example bloatmark_package -- target/release target/bloatmark-package
cargo run --locked -- package inspect target/bloatmark-package/build/package.msi --json
```

## Review a local capture

```text
bloatmark package plan --series <local-series-id> --out out/capture.json
bloatmark plan lint out/capture.json --json
bloatmark studio open out/capture.json
```

A `capture` plan refers to one private experiment by the SHA-256 of its full evidence document. Its scope and architecture stay as observed, including per-user x64 Cedar installations. The source must be a complete or partial local experiment with changes. Control runs, failed installations and public projections cannot supply the evidence for this route.

Each ID combines the layer (`s01` for installation or `s12` for first launch), operation and original evidence ID. A corroborated new application file with a safe path and digest starts in review. Ambiguous changes need review and cannot be included. Profile data and first-launch changes start excluded. Unsupported actions remain visible. Protected paths and names outside the target grammar use an opaque reference back to the local observation. The planner reads no file named by a change.

Review decisions can be saved and reopened. Lint always reports `capture_no_payload` because the digest of an observation cannot establish ownership or supply bytes. To build, import the authorized original files with `package portable`, compare their hashes and destinations against the capture and review the new plan. Decisions cannot transfer across these origins.

## Review your own application

Only use this route if you have the right to redistribute the files. Preserve vendor installers as received. Inspect an existing MSI in read-only mode. For an EXE with a documented silent mode, prefer a vendor recipe. Bloatmark does not execute arbitrary EXE recipes or reconstruct installers from a list of changes.

The following example assumes a folder named `owned` containing one file, `Editor.exe`. Use [Studio](STUDIO.md) for a larger review. The default private store is in your Windows profile and is shared by the command line and Studio. A plan that the profile store does not hold still builds from an older `.bloatmark/objects` store of the project. If you set `--store`, use the same value at import, export and build time.

```text
bloatmark package portable owned --app-id local.example --version 1.0.0 --name "Example Editor" --publisher "Example" --authorized --out out/review.json
bloatmark plan lint out/review.json --json
bloatmark plan decide out/review.json f00001 include --actor reviewer --note "Approved owned application" --out out/approved.json
bloatmark plan product out/approved.json --shortcut "Example Editor|app/Editor.exe|" --out out/product.json
bloatmark plan lint out/product.json --json
bloatmark package export out/product.json --format wix --out out/source
bloatmark package build out/product.json --backend native --out out/build
bloatmark package inspect out/build/package.msi --json
```

Use `plan decide-pending` to include all undecided files at once. It skips entries that cannot be packaged and lists their IDs. The import and this command also list, under `left_out`, every file that no decision can bring into the package, with the reason.

1. The source and store must be separate local directories. The importer refuses reparse points, symbolic links, reserved Windows names, alternate streams, path traversal and ambiguous destinations. File and folder names may contain spaces, punctuation that Windows allows and non-Latin scripts. Control characters and characters that reverse the text direction are refused. A name has at most 200 UTF-16 units. The target has at most 224 units and 24 components, and the installed path at most 259 units. If any file or folder is refused or cannot be read, the error names all of them and nothing is imported. Empty folders are not packaged. The portable route has limits of 4,096 files, 8,192 objects, 128 MiB per file and 256 MiB in total.
2. Files start in review. Sensitive or machine-specific names such as profile directories, caches, private keys and history databases are excluded without storing their contents. This is a conservative name filter. A reviewer must still check the contents of every approved object. Drivers block the portable route. No service, task, shell command, custom action or arbitrary registry value is generated.
3. New plans use schema version 2 and carry the product name, publisher, optional links and icon, and up to 32 Start menu shortcuts. Windows Installer allows [63 characters](https://learn.microsoft.com/en-us/windows/win32/msi/productname) in a product name. A folder with a single executable gets one suggested shortcut. Version 1 plans keep their optional `menu` entry and still build. The optional `version` entry writes a string to `HKLM\Software\Bloatmark\<app_id>\ProductVersion`. These optional entries start excluded. Include them only for the MSI route. In a plan, `reason` describes the original classification. The current choice is `decision`.
4. The source digest identifies a canonical manifest of product identity, destination, classification and each object's digest. An approved plan must match both that manifest and the local store. An edited path or digest invalidates the approval. Changing the original directory after import does not modify the captured bytes. Re-import a new release, then use `bloatmark plan reapply new.json previous.json --out reviewed.json` to reuse matching decisions. The earlier product data and shortcuts replace those of the new import, including the options given to `package portable`. The result reports this as `product_replaced`. Run `bloatmark plan product` afterwards to change them.
5. The supplied synthetic plan follows the demo contract. A local edited copy adds a `history` array with the old and new decisions, target, digest, operator alias, note and UTC time. Imported community results are not a source of payload bytes. Demo lint returns code 6 even after resolving `f03` because no real payload exists.
6. Keep object stores, edited plans, logs and output folders private. A project under private version control only needs reviewed metadata and source definitions. Do not commit the `payload` collection. The alias history is local audit information. It is not a signature or an authorization credential.

## What the builders check

The native Rust backend uses [msi](https://docs.rs/msi/0.11.1/msi/) and [cab](https://docs.rs/cab/0.6.0/cab/) under the MIT license. It targets machine-wide x64 and Windows Installer 5.0. It accepts a canonical three-field MSI version up to `255.255.65535`. The app ID and architecture define the upgrade family. Product codes include the version and approved contents. Each key path keeps its own component GUID across compatible versions. Package codes are freshly generated, so compare plans and normalized project files when checking reproducibility.

Native packages record the executable's version and language in the [File table](https://learn.microsoft.com/en-us/windows/win32/msi/file-table). On Windows the engine reads a pinned copy of the exact payload with [MsiGetFileVersionW](https://learn.microsoft.com/en-us/windows/win32/api/msi/nf-msi-msigetfileversionw). On other platforms it reads a supported PE version resource in Rust. Files without a version stay unversioned. The language column holds 20 characters, so a longer list keeps its first whole identifiers. Reopening the package checks both fields. Two legacy lab MSIs retain empty fields only when the package and payload digests both match the original fixtures.

The [upgrade rules](https://learn.microsoft.com/en-us/windows/win32/msi/upgrade-table) distinguish older versions from equal or newer packages. The native sequence locates related products before checking launch conditions and schedules [removal of the previous release](https://learn.microsoft.com/en-us/windows/win32/msi/removeexistingproducts-action) inside the transaction. An upgrade requires a new version.

**Do not lower the file version of a program or library between releases.** Windows Installer decides which files to copy before it removes the previous release. If the installed copy has a higher version than the new one, the new copy can be skipped and the old one removed, which leaves the file missing. The builder cannot see your earlier package and does not warn about this. The case has not been reproduced in the lab.

Generated packages are reopened for checks of product identity, files, component key paths, feature references, directory layout, shortcut and registry settings, upgrade conditions and embedded cabinet contents. The Windows build also compares identity fields using the read-only Windows Installer API.

When the Windows SDK supplies [Msival2.exe](https://learn.microsoft.com/en-us/windows/win32/msi/msival2-exe) and `darice.cub` together in a versioned SDK tools directory, the builder runs the standard evaluator and leaves `ice.log` for review. Otherwise the manifest records an explicit skip. ICE diagnostics and the installation matrix are separate checks. The build always starts as `built_unverified`.

The text of a package is stored in the first single-byte Windows code page that keeps all of it, such as 1252 for Spanish or 1251 for Russian. Text that needs several scripts at once uses UTF-8. In a UTF-8 package with non-ASCII file names, `ICE30` stops with `Internal Error 23`, so the evaluator does not check such a package for colliding files. The same kind of names passes in a single-byte package. Bloatmark refuses duplicate destinations by itself at import. One UTF-8 application has passed installation, repair, upgrade and removal in a [Windows 11 guest](https://github.com/Kelll31/Bloatmark/blob/main/tools/hyperv/README.md#folder-suite). Prefer names in one script if you can. Windows Installer adds NUL characters after each non-ASCII text that it reads from a UTF-8 package. Its log shows them as `[~]`. The installed names, links and product details were correct in the guest, but other tools that read these values have not been tested.

The [summary information](https://learn.microsoft.com/en-us/windows/win32/msi/codepage-summary) has a code page of its own and is never written in UTF-8. If no single-byte page keeps both the product name and the publisher, both summary fields carry the product ID instead. The database, the installer window and the list of installed apps still use the full texts. Windows Installer refused an earlier test package with a UTF-8 summary, exit code 1620. The same database with a single-byte summary installed normally.

The native writer declares compression once in the package summary (`WordCount=2`). Its `File.Attributes` field is the integer zero. Repeating the compression bit in every row produces [ICE39](https://learn.microsoft.com/en-us/windows/win32/msi/ice39). Seven earlier lab artifacts still require their original file attributes during inspection. These exceptions match exact package and payload digests, application ID, version and installation path. Only the two original Bloatmark artifacts permit missing version columns for a versioned executable.

WiX source export works offline. The optional WiX backend expects `BLOATMARK_WIX` to name an absolute path to the installed WiX 7.0.1 compiler. Review [the WiX terms](https://docs.firegiant.com/wix/osmf/) before using that backend. Bloatmark never downloads WiX, accepts its EULA or changes license settings. The native backend has no WiX dependency.

## Independent Cedar guest

Only carry out the following steps in a fresh, isolated **verification** guest. The example verifies a portable Cedar pair. It does not claim that the separate measurement installer, including its 1.1 helper and cache, has been repackaged.

1. Prepare a dedicated disposable guest following [the lab guide](LAB.md) and `labs/verify.toml`. Use the verification purpose, set `agent_sha256` to the digest of `bloatmark-verify-guest.exe` and bind both release executable digests in the enrollment. Use a fresh standard account for both launches and an elevated lab administrator for the installer steps. Keep the network off, the interactive console at 1920 × 1080 with 100% scaling and an en-US user locale. Do not share source directories, personal data or credentials with the guest.
2. Put the verifier and the approved inputs in an administrator-controlled local directory. Create `C:\ProgramData\BloatmarkLab\verification` with read access for the standard test account. Copy `job.json` there and rename the two MSI copies to `baseline.msi` and `candidate.msi`. Under that directory, prepare empty `logs` and `reports` directories. Only the lab administrator should be able to modify the inputs, verifier or logs. Grant the standard test user write access to the reports directory only. Check both package digests independently.
3. Run each stage exactly once, in order, at the interactive console. Switch accounts between stages. The verifier checks the guest identity and token level. The job hashes, embedded executable digest and complete expected MSI tables must match before an installer can start. The verifier has no caller-supplied paths, arbitrary commands or general-purpose installer support.

| Account | Guest command | Evidence |
| --- | --- | --- |
| Administrator | `bloatmark-verify-guest install` | Empty product scope, baseline install, executable digest, version, service registration fingerprint and Start menu shortcut |
| Standard | `bloatmark-verify-guest launch` | Visible Save control, first-launch settings, saved user project and normal close |
| Administrator | `bloatmark-verify-guest upgrade` | Repair of the missing, digest-checked test file, major upgrade, replacement link and downgrade refusal |
| Same standard user | `bloatmark-verify-guest relaunch` | The newer program opens and preserves the earlier project |
| Administrator | `bloatmark-verify-guest uninstall` | Removal of application files, shortcut, version value and product registrations with a 30-second wait and another service check |
| Same standard user | `bloatmark-verify-guest residue` | User project contents after removal |

Each phase writes a start marker before acting. An interrupted or failed stage must not be replayed in that guest. Keep the diagnostic files and start a fresh disposable copy. The verifier preserves Windows Installer exit codes, including 3010 and 1641. It stops on either reboot condition. Resuming a rebooted verification VM is not implemented. Dispose of the guest after collecting evidence using the lab's ownership controls.

Copy the final `reports/verification.json` into the candidate's `v2/build` folder, preserving the original `build.json`. Use the host verification command above or Studio to view it. An interim stage JSON can be read separately as incomplete evidence. The reader binds a matrix to the MSI digest and checks the order, result and exit codes. A report remains local. This flow does not grant catalog verification status.

## Independent Bloatmark guest

Use a **different disposable VM** from the Cedar trial. The approved `local.bloatmark` versions are 0.1.0 and 0.1.1. The latter is a lab-only upgrade fixture. Build both with the GUI feature and the matching workspace version using the `bloatmark_package` example above. Each package must have a distinct MSI digest, embedded program digest and ProductCode. The UpgradeCode is shared. `bloatmark_packaging::check_bloatmark_artifact(path, version, executable_sha256)` checks the database, embedded CAB and original icon on the host without installing the product.

Use the same verification marker and two accounts described for Cedar. Keep the two existing Cedar executable pins in `guest.toml`, even in this guest. The agent checks its own digest and the verification purpose before reading a job. Create a fresh `C:\ProgramData\BloatmarkLab\verification` with the permissions, filenames and empty directories specified above. The administrator controls both MSI files, `job.json`, `logs` and the verifier. Only `reports` needs write access for the standard user.

The Bloatmark job is a UTF-8 JSON object with exactly these five fields. Each digest is a lowercase SHA-256 string of 64 hexadecimal digits. Use the actual files from one generation of the two builds.

| Field | Source |
| --- | --- |
| `schema_version` | Integer `1` |
| `baseline_sha256` | `baseline.msi` for Bloatmark 0.1.0 |
| `candidate_sha256` | `candidate.msi` for Bloatmark 0.1.1 |
| `baseline_exe_sha256` | Original `bloatmark.exe` supplied to the 0.1.0 build |
| `candidate_exe_sha256` | Original `bloatmark.exe` supplied to the 0.1.1 build |

This job format and the original three-field Cedar format are deliberately disjoint. Both routes restrict the layout to the exact application, version and files. Only the verifier in the enrolled guest invokes Windows Installer. It uses a fixed local installation path and records verbose MSI logs for install, repair, upgrade, attempted downgrade and removal.

Run each stage once in the active console, in order. Change accounts at each row. A failed stage or reboot condition ends the trial.

| Account | Guest command | Number of completed checks on success |
| --- | --- | --- |
| Elevated lab administrator | `bloatmark-verify-guest bloatmark install` | 3 |
| Standard test user | `bloatmark-verify-guest bloatmark launch` | 5 |
| Elevated lab administrator | `bloatmark-verify-guest bloatmark upgrade` | 8 |
| Same standard user | `bloatmark-verify-guest bloatmark relaunch` | 9 |
| Elevated lab administrator | `bloatmark-verify-guest bloatmark uninstall` | 11 |
| Same standard user | `bloatmark-verify-guest bloatmark residue` | 12 |

The guest reads advertised shortcuts in a separate single-threaded COM apartment through [MsiGetShortcutTargetW](https://learn.microsoft.com/en-us/windows/win32/api/msi/nf-msi-msigetshortcuttargetw). Windows Installer can [omit the component identifier](https://learn.microsoft.com/en-us/windows/win32/msi/installer-shortcuttarget). For the single-component Bloatmark template the guest can verify a compact descriptor against the exact ProductCode, working directory and bytes, then check the single installed Application feature and executable key path. Cedar's registry component makes its feature multi-component, so its shortcut must identify the executable explicitly.

The installation checks cover the product family, Windows Installer registration and version, `C:\Program Files\local.bloatmark\bloatmark.exe`, the advertised `Bloatmark.lnk` component target and the cached primary icon. The installed version and icon are queried through [MsiGetProductInfoW](https://learn.microsoft.com/en-us/windows/win32/api/msi/nf-msi-msigetproductinfow). The service-name inventory keeps persistent registrations and templates. It filters transient [per-user service instances](https://learn.microsoft.com/en-us/windows/application-management/per-user-services-in-windows) only when both the name suffix and registry type identify an instance, so switching accounts can be distinguished from installing services.

The standard user generates a demo through the installed CLI, validates its HTML, database header and plan, and records the exclusion of `f03` through `plan decide`. The saved copy stays in `%LOCALAPPDATA%\Bloatmark.Verification\reviewed.json`. The verifier records its SHA-256 in `reports\reviewed.sha256`. Both application versions open `--lang en index open`. The verifier waits for a visible, responsive Index window owned by the launched process and requests a normal close. The upgraded CLI reopens the existing project through `plan lint`, which must continue to reject synthetic builds with exit code 6.

The repair removes only the known test executable after a matching digest check. Upgrade requires the exact new executable and removal of the earlier product. Rejection of the downgrade must leave the newer product and shortcut intact. After uninstall the verifier waits 30 seconds, checks the program directory, shortcut, product family and service registrations, then rechecks the standard user's saved plan and original digest. User-created demo files are retained in the test profile.

Collect `reports\verification.json` and the five logs from this VM separately. Place the completed report beside `build.json` for the **0.1.1 candidate**. Preserve both MSI files, the approved job and the original build manifests. A local report applies to the matching package digest only.

## Additional local exports

```text
bloatmark package transform out/build/package.msi --property ARPCOMMENTS --value "Internal build" --out out/transform
bloatmark package export out/approved.json --format msix --executable app/Program.exe --out out/msix
bloatmark package intune out/build/package.msi --out out/intune
```

- **MST** uses the Windows Installer API to change `ARPCOMMENTS` or `ARPCONTACT` in a temporary copy. It [generates a transform](https://learn.microsoft.com/en-us/windows/win32/api/msiquery/nf-msiquery-msidatabasegeneratetransformw), applies it to a third copy and checks the selected property. The original MSI remains byte-identical. This tests the database transform without installing it.
- **MSIX** requires a file-only x64 plan and the Windows SDK [MakeAppx compiler](https://learn.microsoft.com/en-us/windows/msix/package/create-app-package-with-makeappx-tool). It prepares a desktop manifest and local placeholder publisher, packs the layout, unpacks it into a fresh directory and checks payload hashes and all packaged logos. The output is unsigned. Runtime compatibility, signing and deployment need separate verification.
- **Intune** exports a local MSI copy and JSON with detection by product code and version, installation and removal command strings and return-code meanings. The exporter never executes them. It does not create an `.intunewin` archive, access a tenant, publish a package or assign devices.

## Test status

On Windows 11 Pro build 26300.10251 with Rust 1.101.0 and Windows SDK 10.0.22621.0, local checks exercised native MSI creation, Windows Installer database reads, WiX source export, MST application to a copy, MSIX packing and extraction, Intune material export, product icon read-back and both synthetic and capture plan gates. Both Cedar release executables and the Bloatmark CLI with Studio were packaged without launching the payloads. The host checks included complete preflight read-back of Cedar 1.0.0 and 1.1.0 alongside Bloatmark 0.1.0 and the lab-only 0.1.1 build. WiX compiler output remains untested. The initial local build recorded an ICE skip because the evaluator and validation suite were absent from the installed tools directory. A separate Windows SDK 10.0.22621.0 validation pass used MsiVal2 and `darice.cub` with private EvalCom2 activation on copies of the four Hyper-V inputs. Each produced 102 distinct ICE checks, zero errors and a single ICE39 warning. All four fresh native builds with the same executable payloads passed those 102 checks without errors or warnings. The original MSIs were unchanged. Each guest result applies only to its own two package digests. A build manifest alone reports `not_run`.

On 30 December 2026, two clean, offline Hyper-V guests with Windows 11 Enterprise Evaluation x64 build 26300.9457 completed 12 checks each. Both products installed, launched under a standard account, saved user data, recovered a deliberately missing executable, upgraded, rejected the older version, launched again and uninstalled. Each outer installer returned `0`, `0`, `0`, `1603`, `0` for install, repair, upgrade, downgrade and removal. In both downgrade logs, `BM_NEWER` named the installed candidate and `LaunchConditions` stopped the request before the execution phase. The old version’s nested removal and registration of the new version were verified independently in each upgrade log.

| Application | Baseline SHA-256 | Upgrade SHA-256 |
| --- | --- | --- |
| Cedar 1.0.0 → 1.1.0 | `8e094fff582247cf5188fc290076ad39fb8d13be1349c3dc1a8b2415a0f43ed1` | `9d9851697a79136d8ae58369221f186b62a5955b73774458807c5b309ffcecd4` |
| Bloatmark 0.1.0 → 0.1.1 | `06120b94aff96a547438e2cf3550015f7704af9167ae6d27fc3a194b60b2b418` | `1b5eabf87688c56875a1c2149c48c4fae72cb6b4b46ebb744445684f198c51f5` |

After shutdown the host checked each guest disk read-only. The installed directory and Start menu shortcut were absent. The Bloatmark plan, Cedar project and Cedar preferences matched their expected contents. The service comparison covered persistent service names. The images, 71 guest evidence files and personal paths remain private. The result does not cover subsequent rebuilds, other Windows versions, signing or arbitrary third-party installers. Bloatmark 0.1.1 was an upgrade fixture only.

```text
cargo test --locked -p bloatmark-packaging
cargo clippy --locked -p bloatmark-packaging --all-targets -- -D warnings
```
