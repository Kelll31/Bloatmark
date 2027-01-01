# Bloatmark Lab on Windows

**Experimental.** The Rust collector and coordination tests run locally. A complete guest trial, the Hyper-V socket transport, and a checkpoint restore still require an enrolled lab. No result from those paths is claimed here. The MSI lifecycle checks used a separate runner. See [packaging](PACKAGING.md) and the [Alpha 1 installer](ALPHA1-MSI.md).

The supported measurement route is the two owned Cedar installers. Each is a native Rust GUI executable with a fixed set of actions. No path, script, command line or download URL can be specified by a contributed recipe. The public CLI has no fallback that runs the subject on the host.

## Safe checks on a development machine

```text
cargo build --release --locked -p bloatmark-lab --bins
cargo test --locked -p bloatmark-lab -- --nocapture
cargo run --locked -- doctor --json
cargo run --locked -- lab validate labs/win11.toml --json
cargo run --locked -- lab plan recipes/cedar-v2.toml --lab labs/win11.toml --repeat 3 --json
```

Validation accepts only the versioned profile. The returned `backend` object separately reports prerequisites and interruptions. Planning expands a schedule without requiring Hyper-V. One pair is exploratory. Three repetitions require six different disposable VMs. The control runs first in odd pairs and second in even pairs. Each control follows the same observation windows and restarts without installing Cedar. No automatic retries are requested by these recipes.

Build output includes `bloatmark-guest.exe`, `cedar-v1.exe` and `cedar-v2.exe` in `target/release`. Copy exactly the binaries whose SHA-256 digests the operator recorded. A new compilation may produce different digests. Plan, build and test commands above do not launch the subjects or create virtual machines.

## Contribute a recipe

Start with a change that can be reviewed and tested on any machine with the workspace Rust toolchain. The check below reads the recipe collection and the fixed lab profile. It does not need Windows, a VM, network access to an installer or any Cedar binary.

```text
cargo test --locked -p bloatmark-lab --lib config::tests::contributed_recipes -- --nocapture
```

Every regular `recipes/*.toml` file must produce a unique control and experiment pair using the same planner as the CLI. The check rejects extra files, directories, links, duplicate scenarios for the same artifact and malformed configurations. TOML files must be UTF-8 and at most 64 KiB. Use lowercase letters, digits, hyphens or underscores for the filename stem, beginning with a letter. With a populated dependency cache, add `--offline` to Cargo.

### First contribution · test a reboot on Cedar 1.0

1. Check whether a `cedar-v1` / `reboot` pair already exists in the command output. If it does, choose another missing pair, for example `cedar-v1` / `reject`.
2. Copy [cedar-v1.toml](../recipes/cedar-v1.toml) to `recipes/cedar-v1-reboot.toml`. Change only `scenario = "normal"` to `scenario = "reboot"`. The existing reboot case uses Cedar 1.1. Version 1.0 has no login helper, which makes the extra restart useful for checking that startup attribution stays empty.
3. Preview just your new pair, then run the collection check above.

```text
cargo run --locked -- lab plan recipes/cedar-v1-reboot.toml --lab labs/win11.toml --repeat 1 --json
```

4. Check for `dry_run = true`, `scenario_id = "cedar-reboot-v1"` and two roles under `cedar-v1-cedar-reboot-v1-01`. A maintainer can later check installer exit 3010, a new boot before S1, the matched restart in the control, an enabled Save button and zero Cedar startup entries on the dedicated lab.
5. Submit only the recipe and a short description of the expected observations and the check you ran. Describe the output as a plan. An actual measurement requires the enrolled lab and independent control evidence.

Version 1 accepts only `lab.cedar` from `Bloatmark Lab`. Pair `cedar-v1` with `1.0.0` or `cedar-v2` with `1.1.0`. Choose one of `normal`, `reboot`, `reject` or `unattributed`. Keep `cedar-save-enabled-v1`, `user`, `offline-exe` and zero retries unchanged. The reviewed binary digests belong to the private operator inventory. Paths, URLs, executable arguments, hooks and custom commands have no fields in this format. A different product or readiness signal requires a reviewed Rust implementation and tests. Keep personal data, credentials, raw results and installers out of contributions.

## Local collector checks

On Windows 11 Pro x64 build 26300.10251 with Rust 1.101.0, five consecutive runs of the release test executable gave the following elapsed times in microseconds. The disabled loop calls `black_box` on the iteration counter. The enabled loop also reads the test process's own CPU times, private working set, private commit and I/O counters through a borrowed handle.

| 1,000 iterations | Runs in µs | Median |
| --- | --- | --- |
| Disabled | <1, <1, <1, <1, <1 | <1 µs |
| Enabled | 497, 492, 495, 488, 651 | 495 µs |

Repeat the command below five times. The recorded values are wall times inside the test, excluding Cargo and test process startup. A second check in the same process touches 16 MiB of pages and checks that private commit and resident private bytes reflect the allocation.

```text
cargo test --locked --release -p bloatmark-lab --lib win::process::tests -- --nocapture --test-threads=1
```

The NTFS tests used temporary files below `target/lab-tests`. They covered two names for one file, a third name outside coverage, a junction, a sparse file, an alternate data stream, a locked file, a Unicode name and a rename. Run them on a local NTFS volume that allows junctions and hard links. A restricted environment may print a `SKIP` for these operations. The cost of the full guest collector, its influence on Cedar, and host load during a VM run remain unmeasured.

## Prepare the guest image

Use a dedicated Windows 11 Pro x64 Hyper-V lab. Start with an offline, clean image, installed operating-system security updates and normal protection enabled. Record the base image SHA-256 before cloning. Keep a private inventory of CPU and storage class, power plan, GPU, background updates, protection, OS build, locale and deviations. Assign an anonymous `host_profile` to those fixed conditions.

1. Provision disposable copies from that image. Set 4 vCPU, fixed 8192 MiB RAM, one 100 GiB VHDX, no attached installation media, no virtual network adapters and no automatic checkpoints. Use the local basic-session console, 1920 × 1080 at 100% and an en-US user locale. Do not mount personal folders, CI credentials, signing keys, host clipboard or network shares.
2. Keep the Hyper-V [data exchange integration service](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/integration-services-data-exchange) available for guest identity. The guard checks the Hyper-V machine model, guest ID, OS build and revision, processor count, memory, interactive console, display parameters and absence of IP-enabled adapters. Missing information blocks the run.
3. For **measurement** create one disposable standard user. Only a lab administrator may write `C:\ProgramData\BloatmarkLab`, the guest marker or the executables in it. Grant read and execute access to the standard account. Put the three binaries there under their original names. Do not elevate the agent or Cedar.
4. For **verification** create an independent image that has never run the source installer. Use a disposable administrator for installer stages and a separate standard user for application stages. The verifier and two approved MSI files are the only required program inputs. Follow [the packaging guide](PACKAGING.md) for directory permissions and the six interactive steps. The measurement coordinator rejects `labs/verify.toml`.
5. Before checkpointing, create `C:\ProgramData\BloatmarkLab\guest.toml` with the appropriate purpose. Each placeholder below must be replaced with a real, operator-checked value. Record the VM ID from the Hyper-V VM identity, never its display name. GUIDs use canonical hyphenated form without braces. All digests are 64 lowercase hexadecimal characters.

```toml
schema_version = 1
purpose = "measurement"
owner_id = "<dedicated lab owner UUID>"
vm_id = "<this disposable VM UUID>"
image_sha256 = "<base image digest>"
agent_sha256 = "<bloatmark-guest.exe digest>"
cedar_v1_sha256 = "<cedar-v1.exe digest>"
cedar_v2_sha256 = "<cedar-v2.exe digest>"
```

For the separate verification guest set `purpose = "verification"` and pin `agent_sha256` to `bloatmark-verify-guest.exe`. Both Cedar executable hashes are still required. The verification guest can use the hashes to check embedded files without running the source installers.

## Manual measurement in the guest

Use independent VMs with the same base image for the following commands. Place the reviewed recipe beside the guest agent. Run the first command in the control VM, and the second in the experiment VM. Both examples assume the guest installation directory is the current directory.

```text
bloatmark-guest record cedar-v1.toml --role control --pair-id cedar-a-01 --host-profile lab-host-v1
bloatmark-guest record cedar-v1.toml --role experiment --pair-id cedar-a-01 --host-profile lab-host-v1
```

On each checkpoint prompt restart that guest, sign in again as the same standard user and run `bloatmark-guest resume` within five minutes. Only an acknowledged handoff with a changed boot identity can resume. A missing result or an uncertain stage requires preserving the diagnostic journal and using a fresh VM. Never repeat an installation in the interrupted copy.

Collect `%LOCALAPPDATA%\BloatmarkLab\result.json` and `journal.jsonl` privately from each completed guest. Retrieve the evidence after shutdown using the lab's own offline transfer procedure. Keep the host and guest directories separate. Discard used copies according to the operator's VM ownership policy. No target is selected for deletion by name.

## Automated measurement on the dedicated host

The Rust backend uses the [Hyper-V WMI provider](https://learn.microsoft.com/en-us/windows/win32/hyperv_v2/msvm-settingsdefinestate) and [Hyper-V sockets](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/make-integration-service). It leases a pool of **pre-provisioned copies**. Creation of VMs, registration of a service, unattended sign-in and provisioning of accounts remain administrator tasks. The application never changes host features, registers a service or accepts credentials.

1. On the dedicated host, register the private Hyper-V socket service `73BAFF9F-5FD1-4DC5-9CFB-4A68E9198B5C` with the friendly name `Bloatmark Lab` using Microsoft's Hyper-V socket instructions. The guest binds only to its parent partition. No IP transport is used.
2. In each measurement copy arrange interactive sign-in for the disposable test account. Start `C:\ProgramData\BloatmarkLab\bloatmark-guest.exe serve` at each sign-in in that account's interactive session. For the automated route only, allow the guest account to request a planned local restart. The guest never requests a remote restart. Use the manual route if interactive session provisioning is unavailable.
3. Set the single VM Notes value to `BloatmarkLab/<owner_id>/<image_sha256>` with the actual values. Shut down the clean copy. Take exactly one clean offline checkpoint per copy, retaining the notes on the checkpoint. Record its [`Msvm_VirtualSystemSettingData.ConfigurationID`](https://learn.microsoft.com/en-us/windows/win32/hyperv_v2/msvm-virtualsystemsettingdata) via the [snapshot association](https://learn.microsoft.com/en-us/windows/win32/hyperv_v2/msvm-snapshotofvirtualsystem). Do not use any existing personal VM.
4. On the host set `BLOATMARK_LAB_HOME` to a private absolute local directory outside the checkout. Restrict its ACL and the output directory's parent ACL to lab operators. Create `enrollment.toml` there with the same reviewed values as the guest markers. Use distinct slots. The example shows the two needed for a single pair.

```toml
schema_version = 1
lab_profile = "win11-x64-v1"
owner_id = "<dedicated lab owner UUID>"
host_profile = "lab-host-v1"
os_build = "win11-<build>-<revision>"
image_sha256 = "<base image digest>"
agent_sha256 = "<bloatmark-guest.exe digest>"
cedar_v1_sha256 = "<cedar-v1.exe digest>"
cedar_v2_sha256 = "<cedar-v2.exe digest>"

[[slots]]
vm_id = "<first VM UUID>"
checkpoint_id = "<first clean checkpoint UUID>"

[[slots]]
vm_id = "<second VM UUID>"
checkpoint_id = "<second clean checkpoint UUID>"
```

5. Run `bloatmark doctor --json` and check the returned blockers. Supply at least six slots for `--repeat 3`. Only on that dedicated host, begin the actual experiments with separate new output directories.

```text
bloatmark lab run recipes/cedar-v1.toml --lab labs/win11.toml --repeat 3 --out out/cedar-a --json
bloatmark lab run recipes/cedar-v2.toml --lab labs/win11.toml --repeat 3 --out out/cedar-b --json
```

The coordinator obtains an exclusive `pool.lease.json`, checks current and checkpoint owner markers, validates the hardware profile and [restores the clean checkpoint](https://learn.microsoft.com/en-us/windows/win32/hyperv_v2/applysnapshot-msvm-virtualsystemsnapshotservice). It starts only the specific enrolled copy. One request carries a closed recipe and digest binding. Each restart resumes a distinct stage, with a five-minute connection deadline. The 45-minute overall deadline uses monotonic host time. A started VM is powered off and restored before release. Ctrl+C requests cancellation. A lost operation outcome, failed reset or changed lease leaves the reservation quarantined.

Recovery is deliberately manual. Preserve `journal.jsonl` and the private lease. Verify the owner, VM UUID, checkpoint UUID and current WMI jobs against the operator inventory. The administrator must confirm that no coordinator is active and that the correct disposable copy has been restored or retired before clearing its lease. `doctor` reports an interrupted lease without exposing private identifiers. No automatic deletion of foreign resources occurs.

## What to inspect

```text
bloatmark lab inspect out/experiment.json --json
bloatmark lab diff out/experiment.json --before 0 --after 1 --json
bloatmark lab diff out/experiment.json --before 1 --after 2 --json
bloatmark lab import out/control.json out/experiment.json --json
```

Replace the example paths with the actual private documents. Supply all experiment/control files in the same import for a multi-pair series. Retain the source JSON, event journal and artifact digests together under restricted permissions. Remove private results and retired lab directories only under the operator's retention policy. The guest document is bounded to 16 MiB. Validation and aggregation run again on the receiving side. Local data cannot confer catalog verification.

| Stage | Expected evidence |
| --- | --- |
| Baseline and S0 | CPU below 5% over a 30-second gate, no pending Windows Installer key, then 60 one-second CPU observations and empty Cedar roots |
| Install and S1 | Copied executable, version value under HKCU and Start menu shortcut. Version 1.1 adds a visible helper shortcut in Startup, 16 MiB cache and a 3 MiB retained test file |
| First launch and S2 | Monotonic time to a visible, enabled Save button owned by the launched PID. The first launch creates `preferences.ini`. Cedar touches 48 or 72 MiB of private pages. Actual working set and commit are measured independently |
| Idle, workload and S3 | 30-second settling and 120 one-second observations. Save `project.txt` with known bytes, ordinary window close, then the same settling and observation period |
| Login and S4 | A confirmed new boot and a separate check for the visible helper. A Startup entry alone is insufficient |
| Uninstall, S5 and S6 | Uninstall exit, immediate snapshot, 30-second stabilization and a retained user project check. Version 1.1 leaves `leftover.bin` intentionally |

The fixed scope includes only the Cedar app and profile trees, its two link locations and the default and version values of its product key in HKCU/HKLM, in both registry views. File identity uses [volume and file IDs](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info) plus creation time. [Allocation](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_standard_info) is counted once when all hard-link names are present. A link outside the observed roots or an unstable link count makes storage attribution ambiguous. Reparse points, alternate streams and access failures reduce coverage. CPU uses [process times](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes) and memory uses [private working set and private commit](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2). The closed window starts after the tracked process has exited, and the sampler looks for no other process. Its memory, CPU and I/O values are therefore always zero and do not show that nothing was left running. No ETW, general service or task inventory, network counters, installation peak or whole-disk ownership is claimed. Input and output bytes reflect process counters. An absent observation remains distinct from zero. The one-second sampling interval allows 500 ms of jitter. An invalid UTC interval rejects the document. A gap in monotonic offsets makes the affected window unavailable. Neither qualifies for a complete measurement.

| Additional recipe | Contract |
| --- | --- |
| `recipes/cedar-reject.toml` | Expected exit 42, installation refused. Keep the failed attempt |
| `recipes/cedar-reboot.toml` | Installer exit 3010, a second planned restart before the first launch, matched restarts in the control |
| `recipes/cedar-unattributed.toml` | A separate background witness, unresolved ownership and a partial idle observation |

The rejection and background cases test reporting. They do not qualify as clean performance observations. The VM owner marker and image digest are operator declarations, not cryptographic attestation. The backend does not recalculate a running VHDX's image digest. Host load, update activity, untracked background work and VM isolation still need independent validation before any pilot publication.
