# Bloatmark Hyper-V verification host

This private Windows x64 tool drives the [MSI checks](../../docs/PACKAGING.md) through a pair of disposable Hyper-V VMs. It runs separately from the reader and the [interactive guest session](../hyperv-session/README.md). Nothing in the portable distribution elevates Windows or installs this controller.

## Scope

* Each run owns a new UUID, a private directory on a local NTFS volume and two uniquely named Gen2 guests. The default volume is the checkout drive. To use a different local drive, set `BLOATMARK_LAB_DISK` to its uppercase drive letter without punctuation **when building** the controller. The executable and input manifest bind the choice. Review the printed `destination` before launching. Use a short local checkout path and allow at least 65 GiB of free space. More is needed to retain multiple runs.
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

## Evidence and limits

Read `events.log` in the run directory. The host gives each VM 45 minutes from start. It requests a single graceful shutdown per guest and allows up to 25 minutes for that operation. The requests run independently. After shutdown the controller mounts only that guest's child disk read-only and retrieves an allow-list of files. The expected records are as follows.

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
