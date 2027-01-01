//! One-shot Hyper-V verification host. This tool is not linked into the
//! distributed reader. Only fresh local disks and newly created VMs are used.
#![forbid(unsafe_code)]
mod alpha;
mod disks;
mod evidence;
mod exam;
mod folder;
mod hardware;
mod inputs;
mod platform;
mod recovery;
mod release;
mod repeat;
mod reuse;
mod stage;
mod transfer;
mod trial;
mod vm;

use inputs::{Pair, Plan, regular};
use platform::{cmd, full_access, native, path_text};
use reuse::Donor;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use trial::Inputs;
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
/// The disks of a run stay on the local volume that the build names.
fn confirm_location(root: &Path, id: Uuid) -> Result<()> {
    let letter = path_text(root)?.get(..1).ok_or("missing drive")?;
    let drive = PathBuf::from(format!(r"{letter}:\"));
    regular(&drive)?;
    ensure(
        root == selected_root(letter, id)?
            && path_text(&drive.canonicalize()?)?.eq_ignore_ascii_case(&format!(r"\\?\{letter}:\")),
        "verification disks must reside on the reviewed volume",
    )
}
fn owner_id(pin: &str, owner: &str) -> Result<Uuid> {
    ensure(
        cfg!(all(windows, target_arch = "x86_64")) && inputs::hex_digest(pin),
        "expected Windows x64 and a reviewed input digest",
    )?;
    let id = Uuid::parse_str(owner)?;
    ensure(
        id.to_string() == owner && !id.is_nil(),
        "expected canonical run ID",
    )?;
    Ok(id)
}
/// Only the controller that was built here and reviewed works as administrator.
fn enter_home() -> Result<()> {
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
    Ok(())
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

fn provision(
    a: &Audit,
    plan: &impl Inputs,
    pin: &str,
    hardware_only: bool,
    existing: bool,
    donor: Option<&Donor>,
) -> Result<()> {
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
    a.note("Verified local resources, packages and tool digests")?;
    if !existing {
        hardware::create(a, plan)?;
    }
    hardware::verify(a, plan)?;
    if hardware_only {
        return Ok(());
    }
    write_new(&a.root.join("deployment.started"), pin.as_bytes())?;
    let base = match donor {
        Some(donor) => donor.copy(a)?,
        None => disks::prepare(a)?,
    };
    write_new(
        &a.root.join("base.sha256"),
        format!("{}  Base.vhdx\n", base.digest).as_bytes(),
    )?;
    exercise(a, &base, plan)
}

fn exercise(a: &Audit, base: &disks::Base, plan: &impl Inputs) -> Result<()> {
    exercise_with_profiles(a, base, plan, None)
}
fn exercise_with_profiles(
    a: &Audit,
    base: &disks::Base,
    plan: &impl Inputs,
    replace: Option<&Audit>,
) -> Result<()> {
    let trials = plan.trials();
    let mut guests: Vec<Guest> = vec![];
    for trial in &trials {
        guests.push(Guest::new(a, base, trial.as_ref(), replace)?);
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
            if let Err(err) = guest.step(a, base) {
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
    let goal = plan.goal();
    let passed = clean
        && problems.is_empty()
        && !guests.is_empty()
        && guests.len() == trials.len()
        && guests.iter().all(|g| g.outcome == goal);
    let mut results = serde_json::json!({
        "schema_version":1,
        "run_id":a.owner.to_string(),
        "base_unchanged":clean,
        (goal):passed
    });
    for guest in &guests {
        results[guest.sample] = guest.outcome.as_str().into();
    }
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
    Release,
    Folder,
}

impl Suite {
    fn pairs(self) -> Result<[Pair; 2]> {
        match self {
            Self::Lab => inputs::pairs(),
            Self::Alpha => alpha::pairs(),
            Self::Release => release::pairs(),
            Self::Folder => folder::pairs(),
        }
    }

    fn print_packages(self) -> Result<()> {
        println!("{}", serde_json::to_string_pretty(&self.pairs()?)?);
        Ok(())
    }

    // Every complete application keeps the drive that was reviewed for Alpha 1.
    fn check_drive(self, letter: Option<&str>) -> Result<()> {
        match self {
            Self::Lab => Ok(()),
            Self::Alpha | Self::Release | Self::Folder => alpha::check_drive(letter),
        }
    }

    fn check_fresh(self, existing: bool, hardware_only: bool) -> Result<()> {
        ensure(
            self == Self::Lab || (!existing && !hardware_only),
            "alpha, release and folder require a fresh run ID and two new hardware profiles",
        )
    }

    fn destination(self, id: Uuid) -> Result<PathBuf> {
        let cwd = std::env::current_dir()?;
        let root = location(&cwd, id)?;
        self.check_drive(option_env!("BLOATMARK_LAB_DISK"))?;
        if self != Self::Lab {
            regular(&cwd)?;
            ensure(
                root == selected_root("G", id)?,
                "verification disks must reside on the reviewed G volume",
            )?;
            confirm_location(&root, id)?;
        }
        Ok(root)
    }

    fn donor(self, run: &str, digest: &str, media: &str) -> Result<Donor> {
        let id = Uuid::parse_str(run)?;
        ensure(id.to_string() == run, "expected canonical base run ID")?;
        Donor::approved(&self.destination(id)?, id, digest, media)
    }

    fn print_plan(self) -> Result<()> {
        let owner = Uuid::new_v4();
        let root = self.destination(owner)?;
        ensure(!root.try_exists()?, "destination already in use")?;
        let plan = Plan::with_pairs(self.pairs()?)?;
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

    fn launch(
        self,
        pin: &str,
        owner: &str,
        hardware_only: bool,
        donor: Option<(&str, &str)>,
    ) -> Result<()> {
        let id = owner_id(pin, owner)?;
        enter_home()?;
        let root = self.destination(id)?;
        let existing = !hardware_only && root.try_exists()?;
        self.check_fresh(existing, hardware_only)?;
        let plan = Plan::with_pairs(self.pairs()?)?;
        ensure(
            plan.pin()? == pin,
            "package, guest agent, or controller changed after operator review",
        )?;
        let donor = donor
            .map(|(run, digest)| self.donor(run, digest, plan.media))
            .transpose()?;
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
        match provision(&audit, &plan, pin, hardware_only, existing, donor.as_ref()) {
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
        ["release-audit-msi",pin,owner] => evidence::audit::run(pin,owner,Suite::Release),
        ["folder-audit-msi",pin,owner] => evidence::audit::run(pin,owner,Suite::Folder),
        ["packages"] => Suite::Lab.print_packages(),
        ["alpha-packages"] => Suite::Alpha.print_packages(),
        ["release-packages"] => Suite::Release.print_packages(),
        ["folder-packages"] => Suite::Folder.print_packages(),
        ["plan"] => Suite::Lab.print_plan(),
        ["alpha-plan"] => Suite::Alpha.print_plan(),
        ["release-plan"] => Suite::Release.print_plan(),
        ["folder-plan"] => Suite::Folder.print_plan(),
        ["repeat","--windows-evaluation-accepted",pin,owner,previous] => repeat::run(pin,owner,previous),
        ["recover","--read-only",pin,owner,previous] => recovery::run(pin,owner,previous),
        ["transfer","--windows-evaluation-accepted",pin,owner,previous] => transfer::run(pin,owner,previous),
        ["prepare","--hardware-only",pin,owner] => Suite::Lab.launch(pin,owner,true,None),
        ["run","--windows-evaluation-accepted",pin,owner] => Suite::Lab.launch(pin,owner,false,None),
        ["alpha-run","--windows-evaluation-accepted",pin,owner] => Suite::Alpha.launch(pin,owner,false,None),
        ["release-run","--windows-evaluation-accepted",pin,owner] => Suite::Release.launch(pin,owner,false,None),
        ["release-run","--windows-evaluation-accepted",pin,owner,"--base",run,digest] => Suite::Release.launch(pin,owner,false,Some((run,digest))),
        ["folder-run","--windows-evaluation-accepted",pin,owner] => Suite::Folder.launch(pin,owner,false,None),
        ["folder-run","--windows-evaluation-accepted",pin,owner,"--base",run,digest] => Suite::Folder.launch(pin,owner,false,Some((run,digest))),
        ["exam-plan",name] => exam::print_plan(name),
        ["exam-run","--windows-evaluation-accepted",name,pin,owner] => exam::launch(name,pin,owner,None),
        ["exam-run","--windows-evaluation-accepted",name,pin,owner,"--base",run,digest] => exam::launch(name,pin,owner,Some((run,digest))),
        ["exam-audit",name,pin,owner] => exam::audit(name,pin,owner),
        _=>Err("Usage: bloatmark-hyperv packages | plan | audit-msi <plan-pin> <owner-UUID> | prepare --hardware-only <plan-pin> <new-UUID> | run --windows-evaluation-accepted <plan-pin> <new-UUID> | alpha-packages | alpha-plan | alpha-run --windows-evaluation-accepted <plan-pin> <new-UUID> | alpha-audit-msi <plan-pin> <owner-UUID> | release-packages | release-plan | release-run --windows-evaluation-accepted <plan-pin> <new-UUID> [--base <passed-run-UUID> <base-sha256>] | release-audit-msi <plan-pin> <owner-UUID> | folder-packages | folder-plan | folder-run --windows-evaluation-accepted <plan-pin> <new-UUID> [--base <passed-run-UUID> <base-sha256>] | folder-audit-msi <plan-pin> <owner-UUID> | exam-plan <name> | exam-run --windows-evaluation-accepted <name> <plan-pin> <new-UUID> [--base <passed-run-UUID> <base-sha256>] | exam-audit <name> <plan-pin> <owner-UUID>".into())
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
    fn release_trials_need_the_reviewed_drive_and_a_fresh_run() {
        for suite in [Suite::Alpha, Suite::Release, Suite::Folder] {
            for drive in [None, Some("C"), Some("E"), Some("g"), Some("G:")] {
                assert!(suite.check_drive(drive).is_err());
            }
            assert!(suite.check_drive(Some("G")).is_ok());
            assert!(suite.check_fresh(false, false).is_ok());
            for (existing, hardware_only) in [(true, false), (false, true), (true, true)] {
                assert!(suite.check_fresh(existing, hardware_only).is_err());
            }
        }
        assert!(Suite::Lab.check_drive(None).is_ok());
        assert!(Suite::Lab.check_fresh(true, false).is_ok());
        assert!(Suite::Lab.check_fresh(false, true).is_ok());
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
