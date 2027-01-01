//! Repeat a failed lab trial on the same two Hyper-V machines using new
//! differencing disks. Old disks and reports stay at their original paths.
//! The base digest, both run pins, IDs, old attachments and guest profiles
//! must agree before the host may point either machine at a fresh disk.
use crate::trial::Inputs;
use crate::{
    Audit, Result, ensure, exercise_with_profiles,
    inputs::{self, Plan, regular},
    location,
    platform::{cmd, q},
    recovery, write_new,
};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const REPLACE: &str = r#"
$v=Get-VHD -Path $new
if ($v.VhdType -ne 'Differencing' -or $v.Path -ne $new -or $v.Attached -or
    $v.Size -ne 100GB -or $v.ParentPath -ne $base -or $new -eq $disk -or
    !(Test-VHD -Path $new) -or $hdds.Count -ne 1 -or $hdds[0].Path -ne $disk -or
    (Get-VM -Id $id).State -ne 'Off'){throw 'unsafe disk substitution'}
Set-VMHardDiskDrive -VMHardDiskDrive $hdds[0] -Path $new -Confirm:$false
$boot=@(Get-VMHardDiskDrive -VM $vm)
if ($boot.Count -ne 1 -or $boot[0].Path -ne $new -or (Get-VHD -Path $disk).Attached){
    throw 'unexpected attachment after switching the test disk'
}
Set-VMFirmware -VM $vm -FirstBootDevice $boot[0]
"#;
pub(crate) fn replace_drive(checked: &str, disk: &Path) -> Result<()> {
    regular(disk)?;
    ensure(
        disk.file_name().and_then(|n| n.to_str()) == Some("Windows.vhdx"),
        "expected a new lab disk",
    )?;
    cmd(&format!("{checked}\n$new={}\n{REPLACE}", q(disk)?))?;
    Ok(())
}
fn trial_dir(root: &Path, pin: &str) -> Result<PathBuf> {
    ensure(inputs::hex_digest(pin), "reviewed pin required")?;
    Ok(root.join(format!("trial-{}", &pin[..12])))
}
pub(crate) fn from_root(root: &Path, owner: Uuid, previous: &str) -> Result<Audit> {
    let original = root.join("hardware.pin");
    regular(&original)?;
    let dir = if fs::read_to_string(original)? == previous {
        root.to_path_buf()
    } else {
        trial_dir(root, previous)?
    };
    regular(&dir)?;
    Ok(Audit { owner, root: dir })
}
fn prepare(
    a: &Audit,
    source: &Audit,
    previous: &str,
    pin: &str,
    plan: &Plan,
    old: &Plan,
    base: &crate::disks::Base,
) -> Result<()> {
    let drive = a
        .root
        .to_str()
        .and_then(|s| s.chars().next())
        .filter(|c| matches!(c, 'D'..='Z'))
        .ok_or("bad lab drive")?;
    let host = cmd(&format!(
        r#"
$vol=Get-Volume -DriveLetter '{drive}'
$os=Get-CimInstance Win32_OperatingSystem
if ($vol.DriveType -ne 'Fixed' -or $vol.FileSystem -ne 'NTFS' -or $vol.HealthStatus -ne 'Healthy' -or
    $vol.SizeRemaining -lt 65GB -or $os.FreePhysicalMemory -lt 22MB){{throw 'target resources insufficient'}}
@{{build=$os.Version;ram_free_kib=$os.FreePhysicalMemory;drive_free_bytes=$vol.SizeRemaining;hyperv=(Get-Service vmms).Status.ToString();volume='{drive}'}} | ConvertTo-Json -Compress
"#
    ))?;
    write_new(&a.root.join("host.json"), host.as_bytes())?;
    write_new(
        &a.root.join("inputs.json"),
        &serde_json::to_vec_pretty(plan)?,
    )?;
    write_new(&a.root.join("hardware.pin"), pin.as_bytes())?;
    write_new(
        &a.root.join("base.sha256"),
        format!("{}  Base.vhdx\n", base.digest).as_bytes(),
    )?;
    let history = json!({"run_id":a.owner.to_string(),"previous":source.root,"source_pin":previous,"target_pin":pin,"base":base.path,
        "previous_verifier":old.agent,"current_verifier":plan.agent});
    write_new(
        &a.root.join("retry.json"),
        &serde_json::to_vec_pretty(&history)?,
    )?;
    a.note("Reading prior evidence from the powered-off guests")?;
    let audit = Audit {
        owner: a.owner,
        root: a.root.join("prior"),
    };
    fs::create_dir(&audit.root)?;
    write_new(
        &audit.root.join("inputs.json"),
        &serde_json::to_vec_pretty(old)?,
    )?;
    // Retrieval uses only read-only mounts and the original verifier digest.
    // A previous failed check is preserved and never counted as a new pass.
    let complete = recovery::inspect(&audit, source, old, base)?;
    ensure(!complete, "both original reports already passed")?;
    for pair in &plan.pairs {
        let dir = a.root.join(pair.name);
        fs::create_dir(&dir)?;
        let identity = recovery::Attached::approved(source, base, pair.name)?;
        let (id, validated) = identity.offline_identity();
        cmd(&validated)?;
        write_new(&dir.join("created.id"), id.to_string().as_bytes())?;
    }
    write_new(&a.root.join("deployment.started"), pin.as_bytes())?;
    a.note("Original evidence retained. Preparing fresh Windows disks")?;
    exercise_with_profiles(a, base, plan, Some(source))
}
pub(crate) fn run(pin: &str, owner: &str, previous: &str) -> Result<()> {
    ensure(
        cfg!(all(windows, target_arch = "x86_64"))
            && inputs::hex_digest(pin)
            && inputs::hex_digest(previous)
            && pin != previous,
        "expected two distinct reviewed plans",
    )?;
    let id = Uuid::parse_str(owner)?;
    ensure(
        !id.is_nil() && id.to_string() == owner,
        "canonical run UUID required",
    )?;
    let exe = std::env::current_exe()?;
    let repo = exe.ancestors().nth(4).ok_or("missing project root")?;
    ensure(
        exe == repo.join(r"target\hyperv-controller\release\bloatmark-hyperv.exe"),
        "unexpected review binary",
    )?;
    std::env::set_current_dir(repo)?;
    regular(repo)?;
    let root = location(repo, id)?;
    regular(&root)?;
    let source = from_root(&root, id, previous)?;
    let plan = Plan::load()?;
    ensure(plan.pin()? == pin, "inputs changed since review")?;
    let (old, base) = recovery::prior(&source, Plan::load()?, previous, true)?;
    let trial = Audit {
        root: trial_dir(&root, pin)?,
        owner: id,
    };
    fs::create_dir(&trial.root)?;
    regular(&trial.root)?;
    match prepare(&trial, &source, previous, pin, &plan, &old, &base) {
        Ok(()) => trial.note("Both independent MSI verification matrices passed"),
        Err(e) => {
            trial.note(&format!("FAILED: {e}"))?;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_trial_paths_are_bounded_by_an_approved_pin() {
        let root = Path::new(r"G:\Bloatmark-Lab-test");
        assert_eq!(
            trial_dir(root, &"a".repeat(64)).unwrap(),
            root.join("trial-aaaaaaaaaaaa")
        );
        for bad in ["..", r"C:\", "", &"Z".repeat(64), &"0".repeat(65)] {
            assert!(trial_dir(root, bad).is_err());
        }
    }
    #[test]
    fn replace_only_an_offline_attachment_never_remove_a_vm_or_file() {
        for expected in [
            "$hdds[0].Path -ne $disk",
            "$v.ParentPath -ne $base",
            "State -ne 'Off'",
            "Test-VHD",
            "$v.Attached",
            "Set-VMHardDiskDrive",
        ] {
            assert!(REPLACE.contains(expected));
        }
        for word in [
            "Remove-", "Start-VM", "Stop-VM", "New-VM ", "-Force", "-TurnOff",
        ] {
            assert!(!REPLACE.contains(word));
        }
    }
}
