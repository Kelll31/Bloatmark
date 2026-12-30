//! One-shot Hyper-V verification host. This tool is not linked into the
//! distributed reader. Only fresh local disks and newly created VMs are used.
#![forbid(unsafe_code)]
mod alpha;
mod disks;
mod evidence;
mod hardware;
mod inputs;
mod platform;
mod recovery;
mod repeat;
mod stage;
mod transfer;
mod vm;

use inputs::{Plan, regular};
use platform::{cmd, full_access, native, path_text};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;
use vm::Guest;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn ensure(test: bool, reason: &'static str) -> Result<()> {
    if !test {
        return Err(reason.into());
    }
    Ok(())
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
fn root_for(repo: &Path, id: Uuid) -> Result<PathBuf> {
    let s = path_text(repo)?.as_bytes();
    ensure(
        s.len() > 3 && s[0].is_ascii_alphabetic() && s[1..3] == *b":\\" && !id.is_nil(),
        "local Windows drive required",
    )?;
    Ok(PathBuf::from(format!(
        "{}:\\Bloatmark-Lab-{id}",
        char::from(s[0])
    )))
}
// Pin the drive in the local operator build. A process environment cannot
// silently move the elevated controller to a different target at run time.
fn location(repo: &Path, id: Uuid) -> Result<PathBuf> {
    match option_env!("BLOATMARK_LAB_DISK") {
        None => root_for(repo, id),
        Some(letter) => selected_root(letter, id),
    }
}
fn selected_root(letter: &str, id: Uuid) -> Result<PathBuf> {
    ensure(
        letter.len() == 1 && matches!(letter.as_bytes()[0], b'D'..=b'Z') && !id.is_nil(),
        "expected a local non-system volume",
    )?;
    Ok(PathBuf::from(format!(r"{letter}:\Bloatmark-Lab-{id}")))
}
struct Audit {
    owner: Uuid,
    root: PathBuf,
}
impl Audit {
    fn new(owner: Uuid) -> Result<Self> {
        let cwd = std::env::current_dir()?;
        regular(&cwd)?;
        let dest = location(&cwd, owner)?;
        let who = cmd(r#"
$identity=[Security.Principal.WindowsIdentity]::GetCurrent()
if (![Security.Principal.WindowsPrincipal]::new($identity).IsInRole([Security.Principal.WindowsBuiltinRole]::Administrator)) {throw 'Hyper-V administration requires UAC'}
$identity.User.Value
"#)?;
        ensure(
            who.starts_with("S-1-")
                && who
                    .bytes()
                    .all(|v| v.is_ascii_digit() || v == b'S' || v == b'-'),
            "local account SID unavailable",
        )?;
        fs::create_dir(&dest)?;
        regular(&dest)?;
        full_access(&dest, false, true)?;
        native(
            "icacls.exe",
            &[path_text(&dest)?, "/grant:r", &format!("*{who}:(OI)(CI)RX")],
        )?;
        let a = Self { owner, root: dest };
        a.note("Created private operator directory")?;
        Ok(a)
    }
    fn note(&self, msg: &str) -> Result<()> {
        let now = OffsetDateTime::now_utc().format(&Rfc3339)?;
        let mut f = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.root.join("events.log"))?;
        writeln!(f, "{now} {msg}")?;
        f.sync_all()?;
        Ok(())
    }
}

fn provision(a: &Audit, plan: &Plan, pin: &str, hardware_only: bool, existing: bool) -> Result<()> {
    if !existing {
        write_new(
            &a.root.join("inputs.json"),
            &serde_json::to_vec_pretty(plan)?,
        )?;
    }
    let host = cmd(&format!(
        r#"
$null=Get-Command New-VM,Get-VMHost,Get-VHD,Set-VMVideo,New-Partition,Format-Volume,Get-WindowsImage,Set-VMKeyProtector,Enable-VMTPM,Add-VMHardDiskDrive
if (!(Get-Command Invoke-Command).Parameters.ContainsKey('VMId')){{throw 'PowerShell Direct unavailable'}}
$null=Get-VMHost
$os=Get-CimInstance Win32_OperatingSystem
$vol=Get-Volume -DriveLetter '{}'
if ($vol.FileSystem -ne 'NTFS' -or $vol.DriveType -ne 'Fixed' -or $vol.HealthStatus -ne 'Healthy' -or $vol.SizeRemaining -lt 65GB -or $os.FreePhysicalMemory -lt 22MB){{
  throw 'need 65 GiB available local NTFS storage and 22 GiB available RAM'
}}
@{{build=$os.Version;ram_free_kib=$os.FreePhysicalMemory;drive_free_bytes=$vol.SizeRemaining;hyperv=(Get-Service vmms).Status.ToString()}}|ConvertTo-Json -Compress
"#,
        char::from(path_text(&a.root)?.as_bytes()[0])
    ))?;
    if !existing {
        write_new(&a.root.join("host.json"), host.as_bytes())?;
    }
    a.note("Verified local resources, both MSI pairs, payloads and tool digests")?;
    if !existing {
        hardware::create(a, plan)?;
    }
    hardware::verify(a, plan)?;
    if hardware_only {
        return Ok(());
    }
    write_new(&a.root.join("deployment.started"), pin.as_bytes())?;
    let base = disks::prepare(a)?;
    write_new(
        &a.root.join("base.sha256"),
        format!("{}  Base.vhdx\n", base.digest).as_bytes(),
    )?;
    exercise(a, &base, plan)
}

fn exercise(a: &Audit, base: &disks::Base, plan: &Plan) -> Result<()> {
    exercise_with_profiles(a, base, plan, None)
}
fn exercise_with_profiles(
    a: &Audit,
    base: &disks::Base,
    plan: &Plan,
    replace: Option<&Audit>,
) -> Result<()> {
    let mut guests: Vec<Guest> = vec![];
    for pair in &plan.pairs {
        guests.push(Guest::new(a, base, plan, pair, replace)?);
    }
    let mut problems = Vec::new();
    for g in &mut guests {
        if let Err(e) = g.start(base) {
            if let Err(stop) = g.shutdown_created() {
                a.note(&format!("{} stop after start failure: {stop}", g.sample))?;
            }
            g.outcome = "start_failed".into();
            g.finished = true;
            a.note(&format!("{} failed to start: {e}", g.sample))?;
            problems.push(g.sample);
        } else {
            a.note(&format!(
                "{} started, awaiting first interactive sign-in",
                g.sample
            ))?;
        }
    }
    while guests.iter().any(|g| !g.finished) {
        for guest in guests.iter_mut().filter(|g| !g.finished) {
            if let Err(err) = guest.step(a, base, plan) {
                a.note(&format!("{} error: {err}", guest.sample))?;
                if let Err(e) = guest.shutdown_created() {
                    a.note(&format!("{} graceful stop error: {e}", guest.sample))?;
                }
                problems.push(guest.sample);
                guest.outcome = "incomplete".into();
                guest.finished = true;
            }
        }
        if guests.iter().any(|g| !g.finished) {
            std::thread::sleep(Duration::from_secs(12));
        }
    }
    let clean = inputs::sha(&base.path)? == base.digest;
    let passed = clean
        && problems.is_empty()
        && guests.len() == 2
        && guests.iter().all(|g| g.outcome == "passed");
    let results = serde_json::json!({
        "schema_version":1,
        "run_id":a.owner.to_string(),
        "base_unchanged":clean,
        (guests[0].sample):guests[0].outcome,
        (guests[1].sample):guests[1].outcome,
        "passed":passed
    });
    write_new(
        &a.root.join("result.json"),
        &serde_json::to_vec_pretty(&results)?,
    )?;
    ensure(
        passed,
        "incomplete or failed matrix, inspect private evidence",
    )
}

fn main() -> std::process::ExitCode {
    match dispatch() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Suite {
    Lab,
    Alpha,
}

impl Suite {
    fn plan(self) -> Result<Plan> {
        match self {
            Self::Lab => Plan::load(),
            Self::Alpha => Plan::with_pairs(alpha::pairs()?),
        }
    }

    fn destination(self, id: Uuid) -> Result<PathBuf> {
        let cwd = std::env::current_dir()?;
        let root = location(&cwd, id)?;
        if self == Self::Alpha {
            alpha::check_drive(option_env!("BLOATMARK_LAB_DISK"))?;
            regular(&cwd)?;
            let drive = Path::new(r"G:\");
            regular(drive)?;
            ensure(
                root == selected_root("G", id)?
                    && path_text(&drive.canonicalize()?)?.eq_ignore_ascii_case(r"\\?\G:\"),
                "alpha disks must reside on the reviewed G volume",
            )?;
        }
        Ok(root)
    }

    fn print_plan(self) -> Result<()> {
        let owner = Uuid::new_v4();
        let root = self.destination(owner)?;
        ensure(!root.try_exists()?, "destination already in use")?;
        let plan = self.plan()?;
        ensure(
            inputs::sha(Path::new(inputs::ISO))? == plan.media,
            "Microsoft ISO checksum mismatch",
        )?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "inputs":plan,"pin":plan.pin()?,"owner":owner.to_string(),"destination":root
            }))?
        );
        Ok(())
    }

    fn launch(self, pin: &str, owner: &str, hardware_only: bool) -> Result<()> {
        ensure(
            cfg!(all(windows, target_arch = "x86_64")) && inputs::hex_digest(pin),
            "expected Windows x64 and a reviewed input digest",
        )?;
        let id = Uuid::parse_str(owner)?;
        ensure(
            id.to_string() == owner && !id.is_nil(),
            "expected canonical run ID",
        )?;
        let exe = std::env::current_exe()?;
        let repo = exe
            .ancestors()
            .nth(4)
            .ok_or("build in target/hyperv-controller")?;
        ensure(
            exe == repo.join(r"target\hyperv-controller\release\bloatmark-hyperv.exe"),
            "unexpected controller location",
        )?;
        std::env::set_current_dir(repo)?;
        let root = self.destination(id)?;
        let existing = !hardware_only && root.try_exists()?;
        ensure(
            self != Self::Alpha || (!existing && !hardware_only),
            "alpha requires a fresh run ID and two new hardware profiles",
        )?;
        let plan = self.plan()?;
        ensure(
            plan.pin()? == pin,
            "package, guest agent, or controller changed after operator review",
        )?;
        let audit = if existing {
            regular(&root)?;
            ensure(
                !root.join("deployment.started").try_exists()?,
                "this run has already begun",
            )?;
            let locked = root.join("hardware.pin");
            regular(&locked)?;
            ensure(
                fs::read_to_string(&locked)? == pin,
                "wrong staged hardware plan",
            )?;
            Audit { root, owner: id }
        } else {
            Audit::new(id)?
        };
        match provision(&audit, &plan, pin, hardware_only, existing) {
            Ok(()) => audit.note(if hardware_only {
                "Hardware verified. Windows has not been deployed"
            } else {
                "Both independent MSI verification matrices passed"
            }),
            Err(err) => {
                audit.note(&format!("FAILED: {err}"))?;
                Err(err)
            }
        }
    }
}

fn dispatch() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let slice = args.iter().map(String::as_str).collect::<Vec<_>>();
    match slice.as_slice() {
        ["audit-msi",pin,owner] => evidence::audit::run(pin,owner,Suite::Lab),
        ["alpha-audit-msi",pin,owner] => evidence::audit::run(pin,owner,Suite::Alpha),
        ["packages"] | ["alpha-packages"] => {
            let pairs = if slice[0] == "alpha-packages" { alpha::pairs()? } else { inputs::pairs()? };
            println!("{}",serde_json::to_string_pretty(&pairs)?);
            Ok(())
        },
        ["plan"] => Suite::Lab.print_plan(),
        ["alpha-plan"] => Suite::Alpha.print_plan(),
        ["repeat","--windows-evaluation-accepted",pin,owner,previous] => repeat::run(pin,owner,previous),
        ["recover","--read-only",pin,owner,previous] => recovery::run(pin,owner,previous),
        ["transfer","--windows-evaluation-accepted",pin,owner,previous] => transfer::run(pin,owner,previous),
        ["prepare","--hardware-only",pin,owner] => Suite::Lab.launch(pin,owner,true),
        ["run","--windows-evaluation-accepted",pin,owner] => Suite::Lab.launch(pin,owner,false),
        ["alpha-run","--windows-evaluation-accepted",pin,owner] => Suite::Alpha.launch(pin,owner,false),
        _=>Err("Usage: bloatmark-hyperv packages | plan | audit-msi <plan-pin> <owner-UUID> | prepare --hardware-only <plan-pin> <new-UUID> | run --windows-evaluation-accepted <plan-pin> <new-UUID> | alpha-packages | alpha-plan | alpha-run --windows-evaluation-accepted <plan-pin> <new-UUID> | alpha-audit-msi <plan-pin> <owner-UUID>".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_storage_to_an_explicit_local_drive() {
        let id = Uuid::new_v4();
        for bad in ["C", "", r"G:\", "g", "G:", "../", "GG", "é", "E;"] {
            assert!(selected_root(bad, id).is_err());
        }
        assert!(selected_root("H", Uuid::nil()).is_err());
        assert_eq!(
            selected_root("G", id).unwrap(),
            PathBuf::from(format!(r"G:\Bloatmark-Lab-{id}"))
        );
    }
    #[test]
    fn isolated_output_is_outside_checkout() {
        let id = Uuid::new_v4();
        let p = root_for(Path::new(r"E:\src\project"), id).unwrap();
        assert_eq!(p, PathBuf::from(format!("E:\\Bloatmark-Lab-{id}")));
        assert!(root_for(Path::new(r"\\server\share"), id).is_err());
        assert!(root_for(Path::new(r"E:\src"), Uuid::nil()).is_err());
    }
}
