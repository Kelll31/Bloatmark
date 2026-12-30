# Local Hyper-V launcher

This Windows-only Rust application is an optional UI for the [verification host](../hyperv/README.md). It shares the desktop reader's native widgets and fonts. Keep it outside release downloads. It requires the complete local checkout, binaries, owned package inputs, build manifests and operator-supplied evaluation media. It cannot run arbitrary commands, select an external VM or elevate on startup.

## Build

Build the [guest session](../hyperv-session/README.md), pinned verifier and controller first. Verify all four packages, the image and the generated plan as described in the host documentation. Place the original English license document from the selected Windows image at `target/hyperv-lab/media/inspection/license.rtf`. The launcher verifies its digest before opening it. In a Windows PowerShell or PowerShell 7 session at the checkout root, preserve the reviewed plan as UTF-8.

```powershell
$plan = & .\target\hyperv-controller\release\bloatmark-hyperv.exe plan
if ($LASTEXITCODE -ne 0) { throw 'Preflight failed' }
$plan | Set-Content -Encoding utf8 -LiteralPath target/hyperv-lab/hardware-plan.json
cargo build --manifest-path tools/hyperv-launcher/Cargo.toml --release --locked --target-dir target/hyperv-launcher
```

Check the output for errors before copying the executable. Install the local copy as `out/hyperv/Bloatmark-Lab.exe`. The reviewed manifest is embedded at build time. Any change to the verification inputs, including a rebuild that changes an executable, requires reviewing the new manifest and rebuilding this launcher. A launcher built without the manifest refuses to start the lab.

## Operation

Launch the UI normally. The optional argument `--check` only runs the input review, returns 0 on success and never starts the UI or requests elevation. The read-only `--status` option returns 0 when a verified local run bookmark is available. Other arguments are refused. The launcher verifies the reviewed controller before calling its read-only plan operation. It compares all fields of the input manifest and constructs a fresh canonical local UUID and path for every attempt.

The operator can review the terms at any time. Only an explicit checkmark and a separate launch click allow the Windows UAC prompt. A declined prompt clears the checkmark. The signed-in operator supplies the administrator consent. No UAC setting, personal account, recovery key or stored password is used by this UI. Automatic retries are disabled.

The normal process writes a local `run-<UUID>.json` bookmark after starting the controller. Opening the UI again displays the most recent matching run without triggering another elevation prompt. The bookmark alone cannot select a folder or a controller. The path is derived from the reviewed local drive and the canonical UUID. Both the hardware pin and input manifest must match. A previous run requires a successful terminal event and matching final results before it is shown as passed. Creating a new run after a terminal result requires a fresh input check and new consent. It polls the controller's local progress log and displays validated matrices following evidence retrieval. The only success path requires exit code zero, a matching run ID, the unchanged base image, two passed product statuses and both package pairs' validated reports. The independent administrator process continues if the UI is closed. Review the [evidence layout](../hyperv/README.md#evidence-and-limits) before starting another run.

## Tests

```console
cargo test --manifest-path tools/hyperv-launcher/Cargo.toml --release --locked --target-dir target/hyperv-launcher
cargo clippy --manifest-path tools/hyperv-launcher/Cargo.toml --release --locked --target-dir target/hyperv-launcher --all-targets -- -D warnings
```

Set `BLOATMARK_LAUNCHER_CHECK=1` to include the full real-media read-only check. Set `BLOATMARK_LAUNCHER_RECONNECT=1` to exercise read-only reconnect with an existing reviewed bookmark. Set `BLOATMARK_LAUNCHER_PREVIEW` to an existing directory to save offscreen frames. Interaction tests inspect the real Iced widget tree and messages without launching the controller, accepting terms or requesting UAC. The temporary test-only plan is deliberately unusable.
