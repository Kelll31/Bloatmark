# Disposable Hyper-V verification session

This private Windows x64 helper coordinates the six fixed stages of the [guest verifier](../../docs/PACKAGING.md). Prepare a **fresh, offline VM for each product**. The host owns enrollment, guest provisioning, evidence collection, shutdown and disposal. The runner has no host mode, remote command facility, command-line options or account provisioning.

## Build and check

From the repository root, with the locked dependencies already cached, run

```text
cargo test --offline --locked --release --manifest-path tools/hyperv-session/Cargo.toml --target-dir target/hyperv-session
cargo clippy --offline --locked --all-targets --manifest-path tools/hyperv-session/Cargo.toml --target-dir target/hyperv-session -- -D warnings
cargo build --offline --locked --release --manifest-path tools/hyperv-session/Cargo.toml --target-dir target/hyperv-session
```

Unit tests exercise the in-memory protocol and mock security descriptors, including partial grants, failures, unwinding and cleanup. Building the executable does not test Windows logon, desktop access or MSI behavior. Keep the helper and all guest inputs outside public distribution.

## Provision the disposable guest

Use the [verification profile](../../labs/verify.toml), one local console and two dedicated local accounts. Configure Windows first logon to start the fixed runner path with no arguments under **BmOperator** with a full elevated administrator token. **BmReader** must be a standard account with its own profile. Both roles require their exact `C:\Users\<account>` profile, en-US locale and access to WinSta0/Default in the same active console session. Keep UAC enabled. The runner never elevates either account. It scopes temporary GUI permissions to the local reader in this guest session.

Use ordinary files with a single link, no redirected paths and no shared folders. Place these inputs under `C:\ProgramData\BloatmarkLab` in the guest.

| Relative path | Content |
| --- | --- |
| `bloatmark-lab-session.exe` | The runner from `target/hyperv-session/release` |
| `bloatmark-verify-guest.exe` | The verifier pinned by `agent_sha256` |
| `guest.toml` | Schema 1, purpose `verification`, owner and VM UUIDs, image and agent digests, two distinct Cedar executable digests for either product |
| `kind.txt` | One ASCII line, `cedar`, `bloatmark`, `alpha-install`, `alpha-upgrade`, `release-upgrade`, `release-next`, `folder-cyrillic` or `folder-mixed` |
| `reader.txt` | One-use guest-only credential, 30–45 printable non-space ASCII bytes without BOM. An optional final LF or CRLF is accepted |
| `verification/job.json` | Schema 1 with `baseline_sha256` and `candidate_sha256`. The Bloatmark, alpha and folder jobs also require `baseline_exe_sha256` and `candidate_exe_sha256`. Release jobs use [file list digests](#release-jobs) instead |
| `verification/baseline.msi`, `verification/candidate.msi` | Distinct approved packages matching the job, for example Cedar 1.0.0 → 1.1.0 or Bloatmark 0.1.0 → 0.1.1 |
| `verification/logs`, `verification/reports` | Empty directories with the permissions below |

All SHA-256 values use 64 lowercase hexadecimal characters. Grant the standard account read and execute access to the runner, verifier, inputs and their directories. Keep them administrator controlled. On `reader.txt` and `verification/logs` use exactly two explicit full-control allow entries for SYSTEM and BUILTIN\Administrators. The logs entries must apply to the folder and inherit onto children. Allow BmReader to read reports, create files in the reports directory and modify its own files. Administrators and SYSTEM must retain access to all reports. The runner never changes those ACLs.

## Release jobs

`release-upgrade` installs the published Alpha 1 and upgrades it to the current release. `release-next` installs the current release and upgrades it to a private build of the next prerelease. Their `job.json` has exactly five fields: `schema_version`, `baseline_sha256`, `candidate_sha256`, `baseline_sums_sha256` and `candidate_sums_sha256`. The last two are the SHA-256 digests of each release's `SHA256SUMS` file, which covers the executables.

The direction is fixed. The baseline list of `release-upgrade` must be the published Alpha 1 list. `release-next` refuses that list on either side. Both digests must differ. A release job with executable digests is refused, and so is any other job with file list digests. The six stages, 12 checks and accounts are the same as for the alpha kinds.

## Temporary reader access

Windows [secondary logon](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-createprocesswithlogonw) can inherit the caller's desktop and station. The application must ensure that the other account can use them. After the enrollment, offline state, active console, desktop, elevated operator token, verifier and approved inputs pass their checks, the operator resolves the exact local BmReader SID. It opens only the interactive station and current Default desktop. It obtains both non-inheritable management handles before changing either DACL.

| Guest object | Temporary local BmReader rights |
| --- | --- |
| [WinSta0](https://learn.microsoft.com/en-us/windows/win32/winstation/window-station-security-and-access-rights) | Read attributes, enumerate desktops and use global atoms (`0x23`) |
| [Default](https://learn.microsoft.com/en-us/windows/win32/winstation/desktop-security-and-access-rights) | Read, write and enumerate desktop objects, create windows and menus (`0xc7`) |

The new entries cannot propagate to other desktops. They grant no clipboard, screen capture, hook, journal, desktop switch, system shutdown or permission management rights. Existing direct reader allows reduce the requested mask. The helper leaves earlier entries intact, refuses a conflicting ACL layout and rechecks the SID before logon. Only one reader runs. Both accounts must independently confirm the active input desktop.

Normal completion and errors both trigger cleanup before the final outcome. The helper reads each live DACL again, removes only its own exact allow entry and verifies the result. Unrelated entries added during the run remain in place. An ambiguous external replacement or failed removal prevents a passing outcome. Windows has no atomic compare-and-swap for this write. Keep this dedicated guest isolated from other desktop administration. An abrupt process termination may prevent cleanup. Treat the guest as disposable and shut it down even if no session outcome was written. No persistent desktop policy, file ACL, account membership or UAC configuration is changed.

## Progress and evidence

Before writing anything the runner checks the fixed path, marker, local account SID, token, active session, profile path, Hyper-V KVP VM UUID and WMI identity, offline network state, CPU count, memory and Windows client build. It buffers transient startup errors in memory. An unconfirmed guest or unsafe log directory may produce only standard error, with no files. The boot allowance is five minutes.

Once confirmed, the operator can test and request a supported temporary 1920 × 1080 mode on the single guest display. No display settings are saved. The full lab guard and pinned verifier checks precede every stage. The one-use guest credential is read through an exclusive file handle, marked for deletion on close and passed to a single local secondary logon with the reader profile loaded. The helper clears the credential buffer immediately after that call. An error after consuming it requires a new guest.

The two processes use local one-way events bound to the VM UUID and reader PID. Each event gives the standard SID only the required wait or signal permission. After both profiles settle for 30 seconds the operator runs install, upgrade and uninstall. The reader runs launch, relaunch and residue in between. The operator checks every marker, package digest, verifier exit, stdout, cumulative report and final aggregate. It retains read locks on evidence during the trial. A stale stage, failed check, requested reboot or out-of-order result stops the run.

* `verification/logs/session.jsonl` and `verification/reports/reader.jsonl` contain synchronized per-role progress and errors. The timestamps use Unix milliseconds and monotonic elapsed milliseconds.
* `session-<stage>.stdout` and `session-<stage>.stderr` live in the corresponding role directory. The verifier also writes its own MSI logs and reports.
* `verification/logs/session.json` is the final operator-owned outcome, committed after flushing the journal. Require `status = passed`, the correct guest identity and digests, all six ordered stages and the matching complete `verification/reports/verification.json` matrix. Failure diagnostics include the phase and reason.

The coordination budget is 32 minutes. A running verifier owns its installer timeout. The host must enforce a separate overall limit and treat a missing final outcome as incomplete. Never replay a stage in the same guest. Session output contains private machine metadata and is local evidence only.
