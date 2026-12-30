//! Guest-only Cedar protocol. Each segment has a create-new claim and a
//! separate immutable handoff to the next boot. It is never safe to re-run
//! an installer whose last result was lost.
use super::{
    GUEST_ROOT, Guest,
    cedar::{self, Paths},
    channel::{self, Request, Response},
    files, guest_guard,
    process::{Collector, system_times, usage},
};
use crate::{
    Job, ResourceSampler, Result, Segment, SnapshotProvider, Tick, bytes,
    config::{PHASES, Purpose, Recipe, Scenario, toml_file},
    digest,
    evidence::{Binding, Evidence, MAX_EVIDENCE, Phase},
    incomplete, invalid, timestamp, unavailable,
};
use clap::{Parser, Subcommand, ValueEnum};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Parser)]
#[command(
    name = "bloatmark-guest",
    about = "Cedar measurements inside an enrolled interactive Hyper-V guest only"
)]
struct Args {
    #[command(subcommand)]
    command: Action,
}
#[derive(Subcommand)]
enum Action {
    /// Handle one bounded command from the parent partition at interactive sign-in.
    Serve,
    /// Start a manual experiment or its matched control. Restart manually when requested.
    Record {
        recipe: PathBuf,
        #[arg(long)]
        pair_id: String,
        #[arg(long, value_enum)]
        role: Role,
        #[arg(long)]
        host_profile: String,
    },
    /// Resume an acknowledged manual restart in the same disposable guest.
    Resume,
    #[command(hide = true)]
    Background,
}
#[derive(Clone, Copy, ValueEnum)]
enum Role {
    Control,
    Experiment,
}

fn store<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut file = File::create_new(path)?;
    serde_json::to_writer(&mut file, value)?;
    file.sync_all()?;
    Ok(())
}

fn log(paths: &Paths, phase: &str, state: &str, code: Option<i32>) -> Result<()> {
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(paths.state.join("journal.jsonl"))?;
    serde_json::to_writer(
        &mut file,
        &serde_json::json!({"utc":timestamp(),"phase":phase,"state":state,"exit_code":code}),
    )?;
    file.write_all(b"\n")?;
    file.sync_data()?;
    Ok(())
}

fn approved(guest: &Guest, recipe: &Recipe) -> Result<String> {
    recipe.check()?;
    let marker = &guest.marker;
    let value = if recipe.version == "1.0.0" {
        &marker.cedar_v1_sha256
    } else {
        &marker.cedar_v2_sha256
    };
    value
        .clone()
        .filter(|v| crate::config::is_sha(v))
        .ok_or_else(|| unavailable("Cedar artifact is not pinned in guest.toml"))
}

fn validate_request(guest: &Guest, request: &Request) -> Result<PathBuf> {
    let b = &request.binding;
    b.check()?;
    if guest.marker.vm_id != b.vm_id
        || guest.marker.owner_id != b.owner_id
        || guest.marker.image_sha256 != b.image_sha256
        || guest.os_build != b.os_build
        || guest.marker.agent_sha256 != b.agent_sha256
        || approved(guest, &b.recipe)? != b.artifact_sha256
        || files::file_hash(&std::env::current_exe()?)? != b.agent_sha256
    {
        return Err(unavailable(
            "guest, image, artifact or agent identity does not match enrollment",
        ));
    }
    let source = Path::new(GUEST_ROOT).join(format!("{}.exe", b.recipe.artifact_id));
    cedar::guard_path(&source)?;
    if files::file_hash(&source)? != b.artifact_sha256 {
        return Err(invalid("Cedar artifact digest mismatch"));
    }
    Ok(source)
}

fn start_manual(
    guest: &Guest,
    recipe: &Path,
    pair_id: String,
    role: Role,
    host_profile: String,
) -> Result<Request> {
    let recipe: Recipe = toml_file(recipe)?;
    let role = match role {
        Role::Control => "control",
        Role::Experiment => "experiment",
    };
    Ok(Request {
        binding: Binding {
            job: Job {
                run_id: format!("{pair_id}-{role}"),
                pair_id,
                role: role.into(),
            },
            artifact_sha256: approved(guest, &recipe)?,
            recipe,
            host_profile,
            vm_id: guest.marker.vm_id.clone(),
            owner_id: guest.marker.owner_id.clone(),
            image_sha256: guest.marker.image_sha256.clone(),
            agent_sha256: guest.marker.agent_sha256.clone(),
            os_build: guest.os_build.clone(),
            nonce: digest(timestamp().as_bytes()),
        },
        segment: Segment::Start,
    })
}

fn resume_manual(paths: &Paths) -> Result<Request> {
    let binding = serde_json::from_slice(&bytes(&paths.state.join("binding.json"), 65536)?)?;
    let segment = if paths.state.join("after-logon.json").is_file() {
        Segment::AfterLogon
    } else {
        Segment::AfterInstallRestart
    };
    Ok(Request { binding, segment })
}

fn run() -> Result<()> {
    let args = Args::parse();
    let guest = guest_guard(Some(Purpose::Measurement))?;
    let paths = Paths::new()?;
    let request = match args.command {
        Action::Serve => {
            return channel::serve_once(|request| {
                let response = execute(&guest, &paths, request)?;
                if matches!(response, Response::Restart { .. }) {
                    // Both the fresh guest guard and the immutable segment handoff
                    // must succeed before a planned restart can be requested.
                    restart(&guest)?;
                }
                Ok(response)
            });
        }
        Action::Record {
            recipe,
            pair_id,
            role,
            host_profile,
        } => start_manual(&guest, &recipe, pair_id, role, host_profile)?,
        Action::Resume => resume_manual(&paths)?,
        Action::Background => {
            // A separate, non-Cedar witness for the unresolved-attribution
            // scenario. No files, network traffic or global registrations.
            let mut pages = vec![0u8; 4 * 1024 * 1024];
            for v in pages.iter_mut().step_by(4096) {
                *v = 0x5a;
            }
            std::thread::sleep(Duration::from_secs(155));
            std::hint::black_box(pages);
            return Ok(());
        }
    };
    match execute(&guest, &paths, request)? {
        Response::Restart { .. } => println!(
            "Checkpoint recorded. Restart this guest, sign in, then run bloatmark-guest resume."
        ),
        Response::Finished { .. } => {
            println!(r"Local evidence saved to %LOCALAPPDATA%\BloatmarkLab\result.json")
        }
        Response::Failed { .. } => return Err(incomplete("guest measurement failed")),
    }
    Ok(())
}
pub fn guest_main() -> u8 {
    match run() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            error.code()
        }
    }
}

fn restart(guest: &Guest) -> Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::{ERROR_SUCCESS, GetLastError},
        Security::*,
        System::{
            Shutdown::{InitiateSystemShutdownExW, SHTDN_REASON_FLAG_PLANNED},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    };
    let current = guest_guard(Some(Purpose::Measurement))?;
    if current.marker.vm_id != guest.marker.vm_id || current.boot_id != guest.boot_id {
        return Err(incomplete("guest identity changed before a planned reboot"));
    }
    let mut handle = null_mut();
    let mut privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        ..Default::default()
    };
    // SAFETY: the current process pseudohandle is borrowed. The token is
    // owned and closed by OwnedHandle. Only an already assigned local
    // shutdown right is enabled in the one-shot interactive guest agent.
    unsafe {
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut handle,
        ) == 0
        {
            return Err(unavailable("guest shutdown right unavailable"));
        }
        let token = OwnedHandle::from_raw_handle(handle);
        privileges.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        if LookupPrivilegeValueW(null(), SE_SHUTDOWN_NAME, &mut privileges.Privileges[0].Luid) == 0
            || AdjustTokenPrivileges(
                token.as_raw_handle(),
                0,
                &privileges,
                0,
                null_mut(),
                null_mut(),
            ) == 0
            || GetLastError() != ERROR_SUCCESS
        {
            return Err(unavailable("guest account lacks the local shutdown right"));
        }
        // A null machine pointer always means the guarded guest itself.
        // Leave time to send the acknowledged checkpoint. Never force-close apps.
        if InitiateSystemShutdownExW(
            null(),
            super::wide("Bloatmark Lab planned guest restart").as_ptr(),
            10,
            0,
            1,
            SHTDN_REASON_FLAG_PLANNED,
        ) == 0
        {
            return Err(incomplete("guest rejected the planned restart"));
        }
    }
    Ok(())
}

fn elapsed(evidence: &Evidence) -> Result<u64> {
    let start = OffsetDateTime::parse(&evidence.started_utc, &Rfc3339)
        .map_err(|_| invalid("invalid start time"))?;
    let millis = (OffsetDateTime::now_utc() - start).whole_milliseconds();
    if !(0..=2_700_000).contains(&millis) {
        return Err(incomplete("guest clock changed or trial deadline exceeded"));
    }
    Ok(millis as u64)
}

fn phase<T>(
    evidence: &mut Evidence,
    paths: &Paths,
    guest: &Guest,
    name: &str,
    step: impl FnOnce(&mut Evidence) -> Result<(T, Option<i32>)>,
) -> Result<T> {
    if PHASES.get(evidence.phases.len()).copied() != Some(name) {
        return Err(incomplete("guest state out of order"));
    }
    elapsed(evidence)?;
    log(paths, name, "begin", None)?;
    let started_utc = timestamp();
    let start = Instant::now();
    let (value, exit_code) = match step(evidence) {
        Ok(result) => result,
        Err(error) => {
            let _ = log(paths, name, "failed", None);
            return Err(match error {
                crate::LabError::Guest { .. } => error,
                _ => crate::LabError::Guest {
                    phase: name.into(),
                    reason: error.reason().into(),
                    guest_code: error.code(),
                    installer_exit_code: None,
                },
            });
        }
    };
    evidence.phases.push(Phase {
        name: name.into(),
        started_utc,
        duration_ms: start.elapsed().as_millis() as u64,
        boot_id: guest.boot_id.clone(),
        exit_code,
    });
    evidence.elapsed_ms = elapsed(evidence)?;
    log(paths, name, "complete", exit_code)?;
    Ok(value)
}

fn cpu_window(n: u32) -> Result<Vec<u16>> {
    let start = Instant::now();
    let mut before = system_times()?;
    let mut values = Vec::new();
    for second in 1..=n {
        std::thread::sleep(Duration::from_secs(u64::from(second)).saturating_sub(start.elapsed()));
        let after = system_times()?;
        values.push(usage(before, after)?);
        before = after;
    }
    Ok(values)
}

fn baseline() -> Result<Vec<u16>> {
    for _ in 0..10 {
        let cpu = cpu_window(30)?;
        if cpu.into_iter().map(u32::from).sum::<u32>() < 30 * 500
            && !super::registry::install_in_progress()?
        {
            return cpu_window(60);
        }
    }
    Err(incomplete("noisy_baseline"))
}

fn sample_window(guest: &Guest, child: Option<&mut Child>, ambiguous: bool) -> Result<Vec<Tick>> {
    std::thread::sleep(Duration::from_secs(30));
    let mut collector = Collector {
        boot_id: &guest.boot_id,
        participant: child,
        ambiguous,
    };
    let mut ticks = Vec::with_capacity(121);
    let start = Instant::now();
    for i in 0..=120 {
        std::thread::sleep(Duration::from_secs(i).saturating_sub(start.elapsed()));
        ticks.push(collector.sample(start.elapsed().as_millis() as u64)?);
    }
    Ok(ticks)
}

fn launch(path: &Path, expected: &str, action: Option<&str>) -> Result<Child> {
    let _locked = files::hold_approved(path, expected)?;
    let mut cmd = Command::new(path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(action) = action {
        cmd.arg(action);
    }
    Ok(cmd.spawn()?)
}

fn wait(child: &mut Child, seconds: u64) -> Result<i32> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        if let Some(status) = child.try_wait()? {
            return status
                .code()
                .ok_or_else(|| incomplete("Cedar exited without an exit code"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(incomplete("process deadline exceeded, fresh VM required"))
}

fn installer(source: &Path, paths: &Paths, hash: &str, action: &str, expected: i32) -> Result<()> {
    let mut child = launch(source, hash, Some(action))?;
    let code = wait(&mut child, 900)?;
    log(paths, "installer", "exit", Some(code))?;
    if code != expected {
        return Err(crate::LabError::Guest {
            phase: if action == "--uninstall" {
                "uninstall"
            } else {
                "install"
            }
            .into(),
            reason: "installer_exit".into(),
            guest_code: 4,
            installer_exit_code: Some(code),
        });
    }
    Ok(())
}

fn execute(guest: &Guest, paths: &Paths, request: Request) -> Result<Response> {
    let source = validate_request(guest, &request)?;
    let b = &request.binding;
    let scenario = b.recipe.scenario;
    let experiment = b.job.role == "experiment";
    let installed = experiment && scenario != Scenario::Reject;
    let version = &b.recipe.version;
    let hash = &b.artifact_sha256;
    let reboot = |evidence: &Evidence, checkpoint: &str, next: Segment| -> Result<Response> {
        store(&paths.state.join(checkpoint), evidence)?;
        log(paths, "reboot", "handoff", None)?;
        Ok(Response::Restart {
            nonce: b.nonce.clone(),
            next,
        })
    };
    let mut evidence = if request.segment == Segment::Start {
        // The entire account is disposable. Existing state always means a
        // repeated or interrupted attempt. Do not retry in this guest.
        fs::create_dir(&paths.state)
            .map_err(|_| incomplete("guest already used or state directory unavailable"))?;
        store(&paths.state.join("binding.json"), b)?;
        Evidence {
            schema_version: 1,
            kind: "local".into(),
            binding: b.clone(),
            started_utc: timestamp(),
            elapsed_ms: 0,
            collector_version: env!("CARGO_PKG_VERSION").into(),
            artifact_bytes: source.metadata()?.len(),
            phases: Vec::new(),
            snapshots: Vec::new(),
            baseline_cpu_bp: Vec::new(),
            first_launch_ms: None,
            idle: Vec::new(),
            closed: Vec::new(),
            helper_started: false,
            issues: Vec::new(),
        }
    } else {
        let (checkpoint, count) = match request.segment {
            Segment::AfterInstallRestart if scenario == Scenario::Reboot => {
                ("after-install.json", 3)
            }
            Segment::AfterLogon => ("after-logon.json", 7),
            _ => return Err(incomplete("unexpected restart")),
        };
        let saved: Evidence =
            serde_json::from_slice(&bytes(&paths.state.join(checkpoint), MAX_EVIDENCE)?)?;
        if saved.phases.len() != count
            || saved
                .phases
                .last()
                .is_none_or(|p| p.boot_id == guest.boot_id)
            || serde_json::to_vec(&saved.binding)? != serde_json::to_vec(b)?
        {
            return Err(incomplete("restart not confirmed or binding changed"));
        }
        let last = saved.phases.last().unwrap();
        let phase_start = OffsetDateTime::parse(&last.started_utc, &Rfc3339)
            .map_err(|_| invalid("invalid phase clock"))?;
        if (OffsetDateTime::now_utc() - phase_start).whole_milliseconds()
            > i128::from(last.duration_ms) + 300_000
        {
            return Err(incomplete("restart exceeded 300 seconds"));
        }
        store(&paths.state.join(format!("{checkpoint}.claimed")), &b.nonce)?;
        saved
    };
    if request.segment == Segment::Start {
        phase(&mut evidence, paths, guest, "prepare", |_| {
            if files::capacity(&paths.state)?.0 < 2 * 1024 * 1024 * 1024 {
                return Err(unavailable("less than 2 GiB free in guest"));
            }
            Ok(((), None))
        })?;
        phase(&mut evidence, paths, guest, "baseline", |e| {
            e.baseline_cpu_bp = baseline()?;
            let s0 = paths.snapshot(0)?;
            if !s0.entries.is_empty() || !s0.issues.is_empty() {
                return Err(incomplete("Cedar roots are not clean or readable"));
            }
            e.snapshots.push(s0);
            Ok(((), None))
        })?;
        phase(&mut evidence, paths, guest, "install", |e| {
            let code = if experiment {
                let (action, code) = match scenario {
                    Scenario::Reboot => ("--request-reboot", 3010),
                    Scenario::Reject => ("--reject", 42),
                    _ => ("--install", 0),
                };
                installer(&source, paths, hash, action, code)?;
                Some(code)
            } else {
                None
            };
            if scenario != Scenario::Reboot {
                e.snapshots.push(paths.snapshot(1)?);
            }
            Ok(((), code))
        })?;
        if scenario == Scenario::Reboot {
            return reboot(
                &evidence,
                "after-install.json",
                Segment::AfterInstallRestart,
            );
        }
    }
    if request.segment != Segment::AfterLogon {
        if request.segment == Segment::AfterInstallRestart {
            evidence.snapshots.push(paths.snapshot(1)?);
        }
        let mut participant = phase(&mut evidence, paths, guest, "first_launch", |e| {
            let child = if installed {
                let file = paths.exe();
                let _locked = files::hold_approved(&file, hash)?;
                // Hash and pin first. Only the initiation of process creation and
                // the wait for the recipe's readiness signal belong in launch time.
                let start = Instant::now();
                let mut child = Command::new(file)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()?;
                while !cedar::cedar_ready(child.id(), version) {
                    if child.try_wait()?.is_some() || start.elapsed() > Duration::from_secs(120) {
                        return Err(incomplete("Cedar never reached enabled Save control"));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                e.first_launch_ms = Some(start.elapsed().as_millis() as u64);
                Some(child)
            } else {
                None
            };
            e.snapshots.push(paths.snapshot(2)?);
            Ok((child, None))
        })?;
        let mut noise = if installed && scenario == Scenario::Unattributed {
            Some(launch(
                &std::env::current_exe()?,
                &b.agent_sha256,
                Some("background"),
            )?)
        } else {
            None
        };
        phase(&mut evidence, paths, guest, "idle_open", |e| {
            e.idle = sample_window(guest, participant.as_mut(), noise.is_some())?;
            Ok(((), None))
        })?;
        phase(&mut evidence, paths, guest, "workload", |_| {
            if let Some(child) = &participant {
                cedar::cedar_save(child.id(), version)?;
            }
            if let Some(child) = &mut noise
                && wait(child, 30)? != 0
            {
                return Err(incomplete("background witness failed"));
            }
            Ok(((), None))
        })?;
        phase(&mut evidence, paths, guest, "closed", |e| {
            if let Some(child) = &mut participant {
                cedar::cedar_close(child.id(), version)?;
                if wait(child, 30)? != 0 {
                    return Err(incomplete("unexpected exit after ordinary close"));
                }
            }
            e.closed = sample_window(guest, None, false)?;
            e.snapshots.push(paths.snapshot(3)?);
            Ok(((), None))
        })?;
        return reboot(&evidence, "after-logon.json", Segment::AfterLogon);
    }
    phase(&mut evidence, paths, guest, "logon", |e| {
        std::thread::sleep(Duration::from_secs(30));
        e.snapshots.push(paths.snapshot(4)?);
        e.helper_started = cedar::close_helper(version)?;
        Ok(((), None))
    })?;
    phase(&mut evidence, paths, guest, "uninstall", |e| {
        if installed {
            installer(&source, paths, hash, "--uninstall", 0)?;
        }
        e.snapshots.push(paths.snapshot(5)?);
        Ok(((), installed.then_some(0)))
    })?;
    phase(&mut evidence, paths, guest, "residue", |e| {
        std::thread::sleep(Duration::from_secs(30));
        e.snapshots.push(paths.snapshot(6)?);
        if installed && bytes(&paths.project(), 4096)? != b"Cedar project\r\n" {
            return Err(incomplete("project was not preserved"));
        }
        Ok(((), None))
    })?;
    phase(&mut evidence, paths, guest, "finalize", |_| Ok(((), None)))?;
    evidence.validate()?;
    store(&paths.state.join("result.json"), &evidence)?;
    Ok(Response::Finished {
        evidence: Box::new(evidence),
    })
}
