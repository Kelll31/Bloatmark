# Bloatmark Hyper-V verification host

This Windows x64 tool drives the [MSI checks](../../docs/PACKAGING.md) in disposable Hyper-V guests. It runs separately from the reader and the [interactive guest session](../hyperv-session/README.md). Nothing in the portable distribution elevates Windows or installs this controller.

## Scope

* Each run owns a new UUID, a private directory on a local NTFS volume and two uniquely named Gen2 guests. [Any MSI](#any-msi) uses just one guest when no previous package is supplied. The default volume is the checkout drive. To use a different local drive, set `BLOATMARK_LAB_DISK` to its uppercase drive letter without punctuation **when building** the controller. The executable and input manifest bind the choice. Review the printed `destination` before launching. Use a short local checkout path and allow at least 65 GiB of free space. More is needed to retain multiple runs.
* Each VM uses four CPUs, a fixed 8192 MiB of RAM, vTPM, Secure Boot, a 1920 × 1080 basic console and no virtual network adapter. No host folder or personal credential is supplied to the guest. The verification profile is [win11-verify-v1](../../labs/verify.toml). The current image is Enterprise Evaluation, a different edition from the Pro measurement reference. This operation does not enroll any VM in the measurement pool.
* Only Windows' built-in administration cmdlets, DISM, BCDBoot and ACL utilities are used for provisioning. The Rust host checks identity and the state of the disk before initialization and formatting. The EFI partition for BCDBoot must belong to that same fresh virtual disk. Existing disks and unrelated VMs are outside the tool's scope.
* No activation key is needed for the [Microsoft evaluation image](https://www.microsoft.com/en-us/evalcenter/download-windows-11-enterprise). Use the official English (US) 26H2 media and review Microsoft's terms before deployment. Both the ISO size and the [published SHA-256](https://support.microsoft.com/en-us/servicing/os/windows/docs/2026/09/verify-the-authenticity-of-a-windows-11-enterprise-evaluation-iso-file) are pinned. A different image needs a new review. The controller does not download the OS.

## Inputs and build

Use the repository's pinned MSVC toolchain and a Windows SDK. Build the two helpers and the controller from the workspace root.

```console
cargo build --release --locked -p bloatmark-packaging --bin bloatmark-verify-guest
cargo build --release --locked --manifest-path tools/hyperv-session/Cargo.toml --target-dir target/hyperv-session
cargo build --release --locked --manifest-path tools/hyperv/Cargo.toml --target-dir target/hyperv-controller
cargo test --release --locked --manifest-path tools/hyperv/Cargo.toml --target-dir target/hyperv-controller
```

The operator supplies all inputs locally. Bloatmark's original portable reader and CLI release ZIP remain unchanged.

| Input | Location |
| --- | --- |
| 26H2 Enterprise Evaluation x64 en-US, 26300.9457 | `target/hyperv-lab/media/win11-eval-x64.iso` |
| Cedar 1.0.0 and 1.1.0 | `out/lab-only/cedar/{v1,v2}/build/package.msi` |
| Bloatmark 0.1.0 | `out/lab-only/bloatmark/build/package.msi` |
| Bloatmark 0.1.1 lab fixture | `target/hyperv-lab/candidate/build/package.msi` |

Retain each native builder's plan, manifest and object store. Generate the Cedar pair and Bloatmark package with the repository's Rust packaging examples as documented in [Packaging](../../docs/PACKAGING.md). Build 0.1.1 in a separate copy of the same source by changing the workspace version, leaving path dependency constraints intact and updating only the workspace package versions in the lockfile. Build the CLI and the `bloatmark_package` example there. Supply its release directory and the fresh candidate destination to that example. The version change exercises MSI major upgrade, PE replacement and profile preservation. It is not a feature release.

## Start

From a normal terminal verify the four MSI files, embedded executable digests, Windows Installer tables, upgrade families and the ISO. Review the printed plan and note its UUID and digest. A plan binds the tool binaries and the package contents.

```console
target\hyperv-controller\release\bloatmark-hyperv.exe packages
target\hyperv-controller\release\bloatmark-hyperv.exe plan
```

The next two commands require the same operator's elevated Windows terminal after UAC. The first is optional. It creates **only powered-off hardware** without virtual hard disks or installation media. The second may use that same UUID and configuration, or an unused UUID if the hardware step was omitted. Replace the placeholders with the literal values from the reviewed plan.

```console
target\hyperv-controller\release\bloatmark-hyperv.exe prepare --hardware-only <pin> <owner>
```

Only after the operator has accepted the Windows Evaluation terms for these two disposable machines may the following deployment command be used. It prepares the unattended first boot and acknowledges the setup license screen for that test environment.

```console
target\hyperv-controller\release\bloatmark-hyperv.exe run --windows-evaluation-accepted <pin> <owner>
```

The base VHDX has a 100 GiB virtual size and grows as Windows writes data. The logical limit does not reserve 100 GiB up front. Separate differencing disks use the same unbooted image. Each gets its own guest UUID, fresh local accounts, protected files, approved product pair and logs. The assigned administrator runs the installation stages. A standard account launches the installed applications, saves a project and verifies it after upgrade and removal. Windows setup and the six stages occur entirely in the offline guest. Only progress is read through [PowerShell Direct](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/powershell-direct). The host never starts an MSI or either payload.

## Transfer during image application

The [native launcher](../hyperv-launcher/README.md) uses the drive in the reviewed controller build. If the destination changes **during** the first application of Windows, an operator can use the separate transfer build under `target/hyperv-move`. It accepts only the original UUID, the original and new pins, unchanged application and guest inputs, and two empty Gen2 machines still at their registered source paths. UAC and the original evaluation authorization are required. Transfer is unavailable for a running or previously provisioned guest.

The transfer controller uses [Move-VMStorage](https://learn.microsoft.com/en-us/powershell/module/hyper-v/move-vmstorage) on these two empty configurations. The source process completes DISM, sets up the guest EFI partition, detaches the disk and writes the base digest. Its original location check then stops it before guest provisioning. That stop is recorded in `origin.log`. It is separate from the MSI verdict. The destination controller requires a valid detached standalone parent, matching SHA-256 after copying, the same VM IDs, no attached disks and the reviewed hardware in the new location. Only then can it create child disks and launch the verification pair. Preserve `transfer.json`, `origin.log` and both `storage.json` files as part of the run. The old staging copy stays intact until the destination and guest state have been verified.

## Repeat after a failed trial

A repeat uses the same two powered-off Gen2 machines and two **new** differencing disks. The old guest disks, receipts and failed reports stay intact. The approved parent image never boots. Keep the original artifacts until the last trial has finished.

1. Record the failed run's full `hardware.pin` and owner UUID. Check the original `result.json` and guest evidence. A repeat requires a finished failed or incomplete result with an unchanged base.
2. Build the corrected helpers and controller. The compile-time setting `BLOATMARK_LAB_FIXTURES` defaults to `original`. The `profile` setting selects both rebuilt Cedar fixtures under `out/hyperv/fixtures/cedar`. The `versioned` setting additionally selects the rebuilt upgrade candidate under `out/hyperv/fixtures/bloatmark-0.1.1`. Every set keeps the original Bloatmark 0.1.0 baseline. Keep plans, payload stores, build records and MSI files together. Cedar also needs its paired `job.json`.
3. Run `packages` and `plan` again. Review the new digests, storage volume and both package pairs. Keep the original owner UUID for the following command. The new input pin must differ from the old pin. Use the same approved evaluation terms and a local administrator session.

```console
target\hyperv-controller\release\bloatmark-hyperv.exe repeat --windows-evaluation-accepted <new-pin> <original-owner> <previous-pin>
```

The controller first reopens the prior evidence read-only using its original package and guest verifier identities. It checks the base digest, both attached disks and hardware profiles before replacing the attachments. It writes the new run under `trial-<first 12 characters of new pin>`. The `prior` folder documents the previous run. A newly retrieved failure stays a failure. Only the new `result.json` represents the new pair of disks.

If Cedar exits before displaying Save, the verifier records elapsed time, decimal and hexadecimal exit status and whether preferences were created. Rebuilt Cedar fixtures use codes 10–14 for guest identity, LocalAppData, profile validation, directory creation and preferences, respectively. Codes 15–21 identify allocation, module handle, window class, window, label, Save button or the message loop. A write failure during Save can emit diagnostic 22 without closing the window.

## Release suite

The release suite checks the MSI of the **current workspace version** in two fresh guests. Both use the same package bytes. The commands mirror the Alpha 1 suite (`alpha-packages`, `alpha-plan`, `alpha-run`, `alpha-audit-msi`), which stays unchanged so that its published evidence can still be audited.

| Guest | Baseline | Candidate |
| --- | --- | --- |
| `release-upgrade` | Published Alpha 1 | Current release |
| `release-next` | Current release, with clean install, repair and launch | Private lab build of the next prerelease |

| Input | Location |
| --- | --- |
| Published Alpha 1 MSI, SHA-256 compiled into the controller | `out/alpha1-msi/public/Bloatmark-0.1.0-alpha.1-windows-x64.msi` |
| Current release | `out/release-msi/current/build/{package.msi,build.json}` |
| Next prerelease | `out/release-msi/next/build/{package.msi,build.json}` |

Rebuild the guest verifier, the session runner and the controller from the same workspace version before `release-plan`. The plan pins the digests of both helpers, but it cannot tell whether an old helper supports this suite. Build the controller with `BLOATMARK_LAB_DISK=G`. Any other drive is refused. The suite has no hardware-only step and no repeat, so every run needs an unused UUID.

```console
target\hyperv-controller\release\bloatmark-hyperv.exe release-packages
target\hyperv-controller\release\bloatmark-hyperv.exe release-plan
target\hyperv-controller\release\bloatmark-hyperv.exe release-run --windows-evaluation-accepted <pin> <owner>
target\hyperv-controller\release\bloatmark-hyperv.exe release-audit-msi <pin> <owner>
```

`release-run` normally applies Windows to a new disk. If `bcdboot` fails there with `Failed to create a new system store. Status = [c0000035]`, no guest has started and the MSI has not been tested. The status means a name collision. Other projects report the same status when the new boot store collides with the loaded store of the host. Start again with an unused UUID and the base of an earlier passed run on the same drive:

```console
target\hyperv-controller\release\bloatmark-hyperv.exe release-run --windows-evaluation-accepted <pin> <new-owner> --base <passed-owner> <base-sha256>
```

Take the digest from `base.sha256` of the passed run. The controller requires a passed result, an unchanged base and the same Windows image. It copies the parent disk, checks the SHA-256 of the copy and records the source in `base-origin.json`. The earlier run is only read, and its parent disk has never booted.

A release is identified by the SHA-256 of its `SHA256SUMS` file, which lists every other file. The plan prints it as `sums_sha256` for each package. Only the Alpha 1 value is compiled in. The other two come from the local `build.json` files, so **compare them with the reviewed release directories before using the pin**. The pin binds these digests, and each guest receives them in `job.json`.

The [Alpha 2 development runs](ALPHA2-RESULTS.md) illustrate how to read the evidence. A long `waiting for guest` in `events.log` does not mean that the guest has stopped. The guest can finish its checks after the controller has lost contact with it. Let the controller reach its limit. It then reads the reports from the powered-off disk. Each new cause of a failed query is logged once as `progress query failed`.

Each guest has 65 minutes from start, as in the Alpha 1 suite, because a cold Windows setup shares the disk with the other guest. The audit takes the expected product names and versions from the packaging library. Run it with a controller built from the same workspace version. After a version bump the packages and names of an older run no longer match. A rebuilt MSI of the same version also has other digests. Finish the audit of a run before replacing its packages. Move the old `current` and `next` directories aside whole, because a repeated audit needs them back in place.

## Folder suite

The folder suite checks MSIs that Bloatmark made from **ordinary folders**. Each guest has its own application and upgrade family.

| Guest | Application | Database code page |
| --- | --- | --- |
| `folder-cyrillic` | Russian product, file, folder and shortcut names | 1251 |
| `folder-mixed` | Russian, Japanese, Greek and Spanish names in one package | UTF-8 |

The program in both folders is the real `bloatmark.exe`. The Russian and mixed names, the short text documents and the product data were chosen for this test. Version 1.1.0 removes one document and adds another. The verifier compares every installed file, both Start menu links with their arguments, and the name, publisher and links that Windows registers. It reads this description from its own code, not from the package.

Build the four packages from two different versions of the program. The second one must be the later version. The output directory must not exist.

```console
cargo run --locked -p bloatmark-packaging --example folder_msi -- <bloatmark.exe> <later-bloatmark.exe> out/folder-msi
target\hyperv-controller\release\bloatmark-hyperv.exe folder-packages
target\hyperv-controller\release\bloatmark-hyperv.exe folder-plan
target\hyperv-controller\release\bloatmark-hyperv.exe folder-run --windows-evaluation-accepted <pin> <owner> [--base <passed-owner> <base-sha256>]
target\hyperv-controller\release\bloatmark-hyperv.exe folder-audit-msi <pin> <owner>
```

The rules for rebuilding the three tools, the `G` drive, a fresh UUID, `--base` and the 65-minute limit are the same as in the release suite. The program digests come from the local build folders, so compare them with the reviewed programs before using the pin.

**The last run passed.** On 31 December 2026 both guests of run `d2749c99` completed all 12 checks, and the audit exited with code 0. Each guest is one trial on one Windows 11 build.

| Guest | First package, SHA-256 | Later package, SHA-256 |
| --- | --- | --- |
| `folder-cyrillic` | `8e95b0832ccb0a93fbeae114e9962e41da7b9fab03a1e032f49a9ef43fb794bd` | `42aac360d7f03700d2267c33cd314c65aacea787fe5d048210c116e2c638cead` |
| `folder-mixed` | `556d15c2a5c34a5eacff83a79f31fc59f6b4621c52459cd88622ac42cd3a42dd` | `4b2aefbbe8b707c331a03c067b58f663d524e8bb5b31fed065294293c47412f1` |

**The audit was corrected after this run.** It first refused the UTF-8 pair because the installer log shows `[~]`, a NUL character, after every non-ASCII text from the package. The number of NULs equals the difference between the UTF-8 and UTF-16 lengths of the text. The audit now requires exactly this number for a UTF-8 package and none for any other. The guest reports and logs were not changed.

**The first run did not pass.** In run `a836c8a1`, earlier the same day, the packages had their summary information in UTF-8.

* `folder-mixed`: Windows Installer refused the first package, SHA-256 `35e89e1a…`, with exit code 1620. The database tables of the passed package are byte-identical to it. Only the summary and the cabinet differ, and the cabinet holds the same files. The UTF-8 summary is therefore the cause we accept.
* `folder-cyrillic`: the guest stopped answering during preparation and ignored two normal shutdown requests. Its power was cut later. BitLocker had locked its Windows volume, so its logs have not been read. The cause is not known. The package was not judged.

## Any MSI

This suite checks a package that Bloatmark did not build. It makes no assumption about its files. What to expect is read from the tables of the package itself.

| Guest | Steps |
| --- | --- |
| `exam-clean` | Install, list of installed apps, files, start the programs, repair a deleted file, uninstall, leftovers |
| `exam-upgrade` | Install the earlier version, open it, upgrade while it is open, list of installed apps, files, start, uninstall, leftovers. Only for a check with two versions |

Prepare the check on the [MSI page](../../docs/STUDIO.md#check-an-msi-in-virtual-machines) or with `bloatmark package exam prepare`. Its folder must be in `out/exam`. Then build the guest program and the controller, print the plan and review it.

```console
cargo build --release --locked -p bloatmark-packaging --bin bloatmark-exam-guest
set BLOATMARK_LAB_DISK=G
cargo build --release --locked --manifest-path tools/hyperv/Cargo.toml --target-dir target/hyperv-controller
target\hyperv-controller\release\bloatmark-hyperv.exe exam-plan <name>
target\hyperv-controller\release\bloatmark-hyperv.exe exam-run --windows-evaluation-accepted <name> <pin> <owner> [--base <passed-owner> <base-sha256>]
target\hyperv-controller\release\bloatmark-hyperv.exe exam-audit <name> <pin> <owner>
```

Only `exam-run` needs an elevated console. The pin covers the packages, the parameters, both programs and the Windows image.

When Windows Installer asks for a restart, the guest restarts and goes on with the next step. An unexpected stop ends the check of that guest. The step that was cut off is reported as not done. If the upgrade leaves the earlier version installed, the uninstall step removes that one too and says so. Each guest has 150 minutes. After shutdown the controller mounts the disk read-only and looks again for the files that the guest reported as removed. Files that it cannot look for are counted in the result.

A run is **finished** when every guest brought back its whole report. What the report says about the package is a separate matter. The result is saved as `out/exam/<name>/results/<owner>.json`, also when a guest did not finish. It then names the reason that the guest gave or the first error of the run. A guest with a complete report still counts as not finished when the controller could not stop it in order or when the Windows image changed during the run. Logs larger than 16 MiB stay on the disk of the guest and are named in `too-large.json`. A finished check cannot serve as `--base` for another run.

### 7-Zip guest check

On 1 January 2027, run `cd6ef79e` checked the two official x64 MSIs on Windows 11 Enterprise Evaluation build 26300.9457. Each guest restarted once between two baseline scans before installing anything. Both finished, the base image stayed unchanged and `exam-audit` reproduced the result digest `e88e76ca9456d2cc5c554e458afc9da9ec920e3a9d1f0734e92efa8882c255e5`. The overall result was **Needs attention**.

| Guest | Passed | Needs attention |
| --- | --- | --- |
| Clean install of 26.07 | 6 of 7, including launch and repair of a deleted `7z.exe` with the original SHA-256 | Removal left profile settings and the scan had blind spots |
| Upgrade from 26.06 to 26.07 | 7 of 9, including replacement of the earlier registration and launch of the installed version | The earlier File Manager process stayed open across the upgrade. The final scan had the same limitations as the clean install |

All six Windows Installer operations returned 0. Both guests found all 106 files at the expected paths and sizes. After removal the controller checked those paths on each powered-off disk. None remained and none were skipped. Both final scans recorded `HKCU\Software\7-Zip` and 50 unreadable locations. The check did not establish the version of the process that stayed open.

Both original reports also listed the empty `C:\Windows\assembly\temp\` directory as an addition. The change lists show .NET native image generation around the same time but do not identify the process that created the directory. Subsequent code treats just the `assembly\temp\` and `assembly\tmp\` directory entries as Windows activity. A regression test keeps files inside them visible for review. The recorded reports are unchanged. This check is separate from the [measurement pilot](../../docs/7ZIP.md).

## Evidence and limits

Read `events.log` in the run directory. The original matrix allows 45 minutes per guest, the Alpha 1, release and folder suites allow 65, and Any MSI allows 150. The host requests a single graceful shutdown per guest and allows up to 25 minutes for that operation. The requests run independently. After shutdown the controller mounts only that guest's child disk read-only and retrieves an allow-list of files. The following records describe the original matrix.

| File or directory | Purpose |
| --- | --- |
| `inputs.json`, `host.json`, `base.sha256` | Input binding, resource inventory and unbooted OS disk digest |
| `<product>/hardware.json`, `<product>/inventory.json` | Initial VM hardware and the configuration before first start |
| `<product>/evidence/logs/` | Guest session data and five verbose Windows Installer logs |
| `<product>/evidence/reports/` | Six stage records, their markers, reader data and the final verification matrix |
| `<product>/evidence/SHA256SUMS` | Digests of the guest files under `logs` and `reports` |
| `<product>/evidence/disk-check.json` | Independent check of the removed program directory, removed shortcut and saved project hash after shutdown |
| `result.json` | Outcome for both families and confirmation that the shared base did not change |

A passing result requires 12 checks for each product, the correct operator and VM identifiers, both installation digests, the exact guest agent, an ordered report chain, normal successful Windows Installer results, an explicitly refused downgrade, and all five MSI logs. A missing stage, interrupted run, requested reboot or service inventory change cannot pass. For a human-readable report, put the candidate `build.json`, `package.msi` and that run's `reports/verification.json` together in a fresh directory, then run `bloatmark package verify <directory> --lab labs/verify.toml --out <new-directory>`.

### Cross-check completed installer logs

Use the reviewed plan pin and the VM owner UUID from the completed run. From the repository root, use a controller built for the same lab volume. The following command reads existing reports without starting Windows Installer, opening a virtual disk or changing VM state.

```text
target\hyperv-controller\release\bloatmark-hyperv.exe audit-msi <plan-pin> <owner-UUID>
```

The command reopens the enrolled package pairs, checks their pin, replays the guest report chain and verifies the guest file digests. It compares all ten English-language Windows Installer logs against the expected products, versions and outer client exit codes. It also checks the independent disk receipts. A successful command prints JSON with the log and receipt digests. Store this output separately from the original guest files. The check corroborates local evidence and supplies no digital signature.

For this profile, refusal of a downgrade must identify the installed candidate, fail the expected [LaunchConditions action](https://learn.microsoft.com/en-us/windows/win32/msi/launchconditions-action) and stop before installation begins. [Windows Installer status 1638](https://learn.microsoft.com/en-us/windows/win32/msi/error-codes) can indicate an earlier refusal. That case needs separate review and does not prove execution of the authored launch condition. The upgrade also requires evidence of the [removal of the prior product](https://learn.microsoft.com/en-us/windows/win32/msi/removeexistingproducts-action).

An interrupted installation is never retried on its original Windows disk. Retain the logs and use a fresh plan and disk for a new run. The controller attempts a graceful shutdown on exit. Check the actual state after a power loss, forced termination or management error. Guests, the base image and diagnostics are private artifacts. Do not share disks or unattend files. Keep the parent and child disks together until the operator explicitly retires the run.
