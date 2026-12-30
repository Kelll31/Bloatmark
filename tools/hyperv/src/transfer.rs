//! Transfer only the two unused, powered-off hardware definitions from a
//! reviewed run that is still applying the base image. No VM is recreated.
//! The original controller will refuse to attach disks after a storage move.
//! It must finish writing and detach its parent before any byte is copied.
use crate::{
    Audit, Result,
    disks::Base,
    ensure, exercise, hardware,
    inputs::{self, Plan, regular},
    location,
    platform::{cmd, path_text, q},
    root_for, write_new,
};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use uuid::Uuid;

const TRANSFER: &str = r#"
if ($vm.State -ne 'Off' -or @(Get-VMHardDiskDrive -VM $vm).Count -ne 0 -or
    @(Get-VMSnapshot -VM $vm).Count -ne 0 -or $vm.Uptime.TotalSeconds -ne 0) {
    throw 'only unused hardware without disks or checkpoints can be transferred'
}
if (Test-Path -LiteralPath $to) {throw 'target already exists'}
if (!(Test-Path -LiteralPath $folder -PathType Container)) {throw 'missing source'}
$src=(Resolve-Path -LiteralPath $folder).ProviderPath
$dst=(Resolve-Path -LiteralPath (Split-Path -Parent $to)).ProviderPath
if ($src -ne $folder -or $dst -ne $expected -or
    $src.Substring(0,2) -eq $dst.Substring(0,2) -or
    [IO.Path]::GetFullPath($to) -ne ($dst.TrimEnd('\') + '\HyperV')) {throw 'storage roots do not match'}
Move-VMStorage -VM $vm -DestinationStoragePath $to -Confirm:$false
"#;

fn small(path: &Path) -> Result<String> {
    regular(path)?;
    ensure(
        path.is_file() && path.metadata()?.len() < 1024 * 1024,
        "unexpected transfer manifest",
    )?;
    Ok(fs::read_to_string(path)?)
}
fn empty(a: &Audit, plan: &Plan) -> Result<()> {
    for pair in &plan.pairs {
        let dir = a.root.join(pair.name);
        regular(&dir)?;
        for leaf in ["Windows.vhdx", "inventory.json", "evidence"] {
            ensure(
                !dir.join(leaf).try_exists()?,
                "a guest has already been provisioned",
            )?;
        }
    }
    ensure(
        !a.root.join("result.json").try_exists()?,
        "there is already a run result",
    )
}
fn origin(old: &Audit, previous: &str) -> Result<Plan> {
    regular(&old.root)?;
    let mut plan = Plan::load()?;
    plan.controller = inputs::sha(Path::new(
        r"target\hyperv-controller\release\bloatmark-hyperv.exe",
    ))?;
    ensure(
        plan.pin()? == previous
            && small(&old.root.join("hardware.pin"))? == previous
            && small(&old.root.join("deployment.started"))? == previous
            && small(&old.root.join("inputs.json"))? == serde_json::to_string_pretty(&plan)?,
        "approved source host and requested package set do not match",
    )?;
    empty(old, &plan)?;
    let log = small(&old.root.join("events.log"))?;
    ensure(
        log.lines()
            .last()
            .is_some_and(|s| s.ends_with("Applying Windows to the new 100 GiB disk with DISM"))
            && !old.root.join("base.sha256").try_exists()?,
        "requires the original Windows application phase",
    )?;
    regular(&old.root.join("Base.vhdx"))?;
    hardware::verify(old, &plan)?;
    Ok(plan)
}
fn move_profiles(old: &Audit, new: &Audit, plan: &Plan) -> Result<()> {
    for pair in &plan.pairs {
        let kind = pair.name;
        let (id, checks) = hardware::identity(old, kind)?;
        let folder = new.root.join(kind);
        fs::create_dir(&folder)?;
        regular(&folder)?;
        let dst = folder.join("HyperV");
        write_new(&folder.join("created.id"), id.to_string().as_bytes())?;
        let description = small(&old.root.join(kind).join("hardware.json"))?;
        write_new(&folder.join("hardware.json"), description.as_bytes())?;
        new.note(&format!("Relocating empty {} VM {id} using Hyper-V", kind))?;
        cmd(&format!(
            "{checks}\n$to={}\n$expected={}\n{TRANSFER}",
            q(&dst)?,
            q(&folder)?
        ))?;
        let (_, verify) = hardware::identity(new, kind)?;
        let actual = cmd(&format!(
            r#"{verify}
@{{id=$vm.Id.ToString();path=$vm.ConfigurationLocation;name=$vm.Name;state=[string]$vm.State;disks=@(Get-VMHardDiskDrive -VM $vm).Count}} | ConvertTo-Json -Compress"#
        ))?;
        write_new(&folder.join("storage.json"), actual.as_bytes())?;
        new.note(&format!(
            "{} configuration on target verified, VM remains off",
            kind
        ))?;
    }
    write_new(&new.root.join("hardware.pin"), plan.pin()?.as_bytes())?;
    hardware::verify(new, plan)
}
fn original_digest(old: &Audit) -> Result<String> {
    let line = small(&old.root.join("base.sha256"))?;
    let hash = line
        .strip_suffix("  Base.vhdx\n")
        .ok_or("malformed original digest")?;
    ensure(inputs::hex_digest(hash), "unexpected base checksum")?;
    Ok(hash.to_owned())
}
fn inspect_base(path: &Path) -> Result<()> {
    regular(path)?;
    cmd(&format!(
        r#"
$path={}
$v=Get-VHD -Path $path
if ($v.Path -ne $path -or $v.VhdType -ne 'Dynamic' -or $v.Attached -or $v.Size -ne 100GB -or
    $v.ParentPath -or !(Test-VHD -Path $path)){{throw 'source needs to be a detached, valid standalone parent'}}
"#,
        q(path)?
    ))?;
    Ok(())
}
fn await_parent(old: &Audit, new: &Audit, plan: &Plan) -> Result<Base> {
    new.note("Waiting for DISM, verified UEFI setup and unmount on the original drive")?;
    let start = Instant::now();
    loop {
        let log = small(&old.root.join("events.log"))?;
        if log.contains(" FAILED:") {
            // After Move-VMStorage, the original run can no longer provision
            // these VMs. Require successful completion of the independent base.
            ensure(
                log.contains("Computing the disk digest before creating independent copies")
                    && old.root.join("base.sha256").try_exists()?,
                "the original base did not finish, inspect its DISM log",
            )?;
            write_new(&new.root.join("origin.log"), log.as_bytes())?;
            break;
        }
        ensure(
            start.elapsed() < Duration::from_secs(3 * 60 * 60),
            "original image application did not complete",
        )?;
        std::thread::sleep(Duration::from_secs(5));
    }
    let digest = original_digest(old)?;
    hardware::verify(new, plan)?;
    empty(old, plan)?;
    empty(new, plan)?;
    let source = old.root.join("Base.vhdx");
    let target = new.root.join("Base.vhdx");
    inspect_base(&source)?;
    new.note(
        "Original controller has stopped before first guest boot. Copying the detached parent",
    )?;
    inputs::checked_copy(&source, &target, &digest)?;
    inspect_base(&target)?;
    write_new(
        &new.root.join("base.sha256"),
        format!("{digest}  Base.vhdx\n").as_bytes(),
    )?;
    new.note("Destination base SHA-256 verified. Both child disks will use the new drive")?;
    Ok(Base {
        path: target,
        digest,
    })
}
fn handoff(old: &Audit, new: &Audit, plan: &Plan, previous: &str) -> Result<()> {
    write_new(
        &new.root.join("inputs.json"),
        &serde_json::to_vec_pretty(plan)?,
    )?;
    let letter = char::from(path_text(&new.root)?.as_bytes()[0]);
    let details = cmd(&format!(
        r#"
$null=Get-Command Move-VMStorage,Get-VMSnapshot,Test-VHD,Get-VHD
$vol=Get-Volume -DriveLetter '{letter}'
$os=Get-CimInstance Win32_OperatingSystem
if ($vol.DriveType -ne 'Fixed' -or $vol.FileSystem -ne 'NTFS' -or $vol.HealthStatus -ne 'Healthy' -or
    $vol.SizeRemaining -lt 65GB -or $os.FreePhysicalMemory -lt 22MB){{throw 'target resources insufficient'}}
@{{build=$os.Version;ram_free_kib=$os.FreePhysicalMemory;drive_free_bytes=$vol.SizeRemaining;hyperv=(Get-Service vmms).Status.ToString();volume='{letter}'}} | ConvertTo-Json -Compress
"#
    ))?;
    write_new(&new.root.join("host.json"), details.as_bytes())?;
    let transfer = serde_json::json!({"origin":old.root,"source_pin":previous,"target_pin":plan.pin()?,
          "destination":new.root,"owner":new.owner.to_string()});
    write_new(
        &new.root.join("transfer.json"),
        &serde_json::to_vec_pretty(&transfer)?,
    )?;
    move_profiles(old, new, plan)?;
    write_new(&new.root.join("deployment.started"), plan.pin()?.as_bytes())?;
    let base = await_parent(old, new, plan)?;
    hardware::verify(new, plan)?;
    ensure(
        Plan::load()?.pin()? == plan.pin()?,
        "an input changed during the storage move",
    )?;
    exercise(new, &base, plan)
}
pub(super) fn run(pin: &str, owner: &str, previous: &str) -> Result<()> {
    ensure(
        cfg!(all(windows, target_arch = "x86_64"))
            && inputs::hex_digest(pin)
            && inputs::hex_digest(previous),
        "invalid transfer arguments",
    )?;
    let id = Uuid::parse_str(owner)?;
    ensure(!id.is_nil() && id.to_string() == owner, "invalid run UUID")?;
    let exe = std::env::current_exe()?;
    let repo = exe.ancestors().nth(4).ok_or("bad location")?;
    ensure(
        exe == repo.join(r"target\hyperv-move\release\bloatmark-hyperv.exe"),
        "unexpected transfer controller location",
    )?;
    regular(&exe)?;
    std::env::set_current_dir(repo)?;
    let src = root_for(repo, id)?;
    let dst = location(repo, id)?;
    ensure(
        src != dst && !dst.try_exists()?,
        "expected a fresh run directory on a different drive",
    )?;
    let plan = Plan::load()?;
    ensure(plan.pin()? == pin, "changed transfer manifest")?;
    let old = Audit {
        owner: id,
        root: src,
    };
    origin(&old, previous)?;
    let new = Audit::new(id)?;
    ensure(new.root == dst, "operator root mismatch")?;
    match handoff(&old, &new, &plan, previous) {
        Ok(()) => new.note("Both independent MSI verification matrices passed"),
        Err(err) => {
            new.note(&format!("FAILED: {err}"))?;
            Err(err)
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn only_move_unused_virtual_hardware() {
        let script = super::TRANSFER;
        for check in [
            "'Off'",
            "Get-VMHardDiskDrive",
            "Get-VMSnapshot",
            "Resolve-Path",
            "$vm.Uptime",
            "GetFullPath",
        ] {
            assert!(script.find(check).unwrap() < script.find("Move-VMStorage").unwrap());
        }
        for op in [
            "Stop-VM",
            "Remove-VM",
            "Start-VM",
            "Remove-Item",
            "Stop-Process",
        ] {
            assert!(!script.contains(op));
        }
    }
}
