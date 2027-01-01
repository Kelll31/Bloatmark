//! This phase creates only powered-off Gen2 devices. No installer is
//! attached, and Windows is never applied or booted during hardware creation.
use crate::inputs::regular;
use crate::platform::{cmd, q, quote};
use crate::trial::Inputs;
use crate::{Audit, Result, ensure, write_new};
use std::fs;
use uuid::Uuid;

const CREATE: &str = r#"
if (Get-VM -Name $name -ErrorAction SilentlyContinue) {throw 'guest name collision'}
$vm=New-VM -Name $name -Generation 2 -MemoryStartupBytes 8GB -NoVHD -Path $folder
$vm.Id.ToString()
"#;
const MATCH_NEW: &str = r#"
$vm=Get-VM -Id $id
if ($vm.Id -ne $id -or $vm.Name -cne $name -or $vm.Generation -ne 2 -or $vm.State -ne 'Off' -or
    ($vm.ConfigurationLocation.TrimEnd('\') -ne $folder.TrimEnd('\') -and
     -not $vm.ConfigurationLocation.StartsWith(($folder.TrimEnd('\') + '\'),[StringComparison]::OrdinalIgnoreCase)) -or
    @(Get-VMHardDiskDrive -VM $vm).Count -ne 0) {throw 'expected the new, powered-off, empty VM under the run folder'}
"#;
const CONFIGURE: &str = r#"
Set-VM -VM $vm -Notes $notes -StaticMemory -ProcessorCount 4 -AutomaticCheckpointsEnabled $false -CheckpointType Disabled -AutomaticStartAction Nothing -AutomaticStopAction ShutDown
Get-VMNetworkAdapter -VM $vm | Remove-VMNetworkAdapter -Confirm:$false
Get-VMDvdDrive -VM $vm | Remove-VMDvdDrive -Confirm:$false
Set-VMVideo -VM $vm -ResolutionType Single -HorizontalResolution 1920 -VerticalResolution 1080
Set-VMKeyProtector -VM $vm -NewLocalKeyProtector
Enable-VMTPM -VM $vm
Set-VMFirmware -VM $vm -EnableSecureBoot On -SecureBootTemplate MicrosoftWindows
"#;
const VERIFY_DEVICE: &str = r#"
$vm=Get-VM -Id $id
$video=Get-VMVideo -VM $vm
$security=Get-VMSecurity -VM $vm
$fw=Get-VMFirmware -VM $vm
if ($vm.Notes -cne $notes -or $vm.ProcessorCount -ne 4 -or $vm.MemoryStartup -ne 8GB -or
    $vm.DynamicMemoryEnabled -or $vm.AutomaticCheckpointsEnabled -or $vm.CheckpointType -ne 'Disabled' -or
    @(Get-VMNetworkAdapter -VM $vm).Count -ne 0 -or @(Get-VMDvdDrive -VM $vm).Count -ne 0 -or
    !$security.TpmEnabled -or $fw.SecureBoot -ne 'On' -or $video.HorizontalResolution -ne 1920 -or
    $video.VerticalResolution -ne 1080 -or $video.ResolutionType -ne 'Single') {throw 'unexpected hardware state'}
"#;
pub(crate) fn name(owner: Uuid, kind: &str) -> String {
    format!("Bloatmark-{kind}-{}", &owner.simple().to_string()[..10])
}
fn prefix(a: &Audit, kind: &str) -> Result<String> {
    Ok(format!(
        "$name={}\n$folder={}\n$notes={}\n",
        quote(&name(a.owner, kind)),
        q(&a.root.join(kind))?,
        quote(&format!("BloatmarkLab/{}/hardware", a.owner))
    ))
}
pub(crate) fn create(a: &Audit, plan: &impl Inputs) -> Result<()> {
    for trial in plan.trials() {
        let kind = trial.name();
        let dir = a.root.join(kind);
        fs::create_dir(&dir)?;
        let p = prefix(a, kind)?;
        let uid = Uuid::parse_str(&cmd(&format!("{p}{CREATE}"))?)?;
        ensure(!uid.is_nil(), "empty Hyper-V ID")?;
        write_new(&dir.join("created.id"), uid.to_string().as_bytes())?;
        a.note(&format!("Created empty {} ({uid})", name(a.owner, kind)))?;
        let description = cmd(&format!(
            r#"
{p}
$id=[guid]'{uid}'
{MATCH_NEW}
{CONFIGURE}
{VERIFY_DEVICE}
@{{id=$vm.Id.ToString();name=$vm.Name;state=[string]$vm.State;ram=$vm.MemoryStartup;generation=$vm.Generation;
 vcpus=$vm.ProcessorCount;network_adapters=@(Get-VMNetworkAdapter -VM $vm).Count;
 disks=@(Get-VMHardDiskDrive -VM $vm).Count;dvd_drives=@(Get-VMDvdDrive -VM $vm).Count;
 secureboot=[string]$fw.SecureBoot;tpm=[bool]$security.TpmEnabled;
 resolution=@($video.HorizontalResolution,$video.VerticalResolution)}}|ConvertTo-Json -Compress
"#
        ))?;
        write_new(&dir.join("hardware.json"), description.as_bytes())?;
        a.note(&format!(
            "Checked {} hardware, no network, disk or media attached",
            kind
        ))?;
    }
    write_new(&a.root.join("hardware.pin"), plan.pin()?.as_bytes())?;
    a.note("All powered-off hardware profiles are ready")
}
pub(crate) fn identity(a: &Audit, kind: &str) -> Result<(Uuid, String)> {
    let id_file = a.root.join(kind).join("created.id");
    regular(&id_file)?;
    let id = Uuid::parse_str(&fs::read_to_string(id_file)?)?;
    ensure(!id.is_nil(), "VM ID missing")?;
    let pre = prefix(a, kind)?;
    Ok((
        id,
        format!("{pre}$id=[guid]'{id}'\n{MATCH_NEW}\n{VERIFY_DEVICE}\n"),
    ))
}
pub(crate) fn verify(a: &Audit, plan: &impl Inputs) -> Result<()> {
    let locked = a.root.join("hardware.pin");
    regular(&locked)?;
    ensure(
        fs::read_to_string(locked)? == plan.pin()?,
        "hardware belongs to another reviewed plan",
    )?;
    for trial in plan.trials() {
        let kind = trial.name();
        let (_, verify) = identity(a, kind)?;
        cmd(&verify)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn hardware_phase_does_not_apply_or_boot_windows() {
        let phases = [
            super::CREATE,
            super::MATCH_NEW,
            super::CONFIGURE,
            super::VERIFY_DEVICE,
        ];
        for p in phases {
            for verb in [
                "Mount-VHD",
                "New-VHD",
                "Start-VM",
                "msiexec",
                "DISM",
                "Invoke-Command",
            ] {
                assert!(!p.contains(verb));
            }
        }
        assert!(super::CREATE.contains("-NoVHD"));
        assert!(super::VERIFY_DEVICE.contains("Get-VMNetworkAdapter"));
    }
}
