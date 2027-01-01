//! Apply a trusted Microsoft image to an unused, dynamically expanding VHDX.
//! Only the new VHDX returned by Hyper-V may be initialized or formatted. No
//! disk number from a file, command line, or inventory is accepted.
use crate::inputs::{self, ISO_DIGEST, ISO_SIZE, PARENT_BYTES};
use crate::platform::{cmd, native, path_text, q};
use crate::{Audit, Result, ensure};
use serde::Deserialize;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

struct Mount {
    path: PathBuf,
    iso: bool,
    attached: bool,
}
impl Mount {
    fn open(path: &Path, iso: bool, read_only: bool) -> Result<Self> {
        inputs::regular(path)?;
        let p = q(path)?;
        let script = if iso {
            format!(
                r#"
$img=Get-DiskImage -ImagePath {p}
if ($img.Attached) {{ throw 'ISO already in use' }}
Mount-DiskImage -ImagePath {p} -StorageType ISO -Access ReadOnly -ErrorAction Stop | Out-Null
"#
            )
        } else {
            let mode = if read_only { "-ReadOnly" } else { "" };
            format!(
                r#"
$disk=Get-VHD -Path {p}
if ($disk.Attached -or $disk.Size -ne 100GB) {{ throw 'unexpected VHD' }}
Mount-VHD -Path {p} -NoDriveLetter {mode} -ErrorAction Stop
"#
            )
        };
        cmd(&script)?;
        Ok(Self {
            path: path.to_owned(),
            iso,
            attached: true,
        })
    }
    fn close(&mut self) -> Result<()> {
        if self.attached {
            let p = q(&self.path)?;
            if self.iso {
                cmd(&format!("Dismount-DiskImage -ImagePath {p} | Out-Null"))?;
            } else {
                cmd(&format!("Dismount-VHD -Path {p}"))?;
            }
            self.attached = false;
        }
        Ok(())
    }
}
impl Drop for Mount {
    fn drop(&mut self) {
        if let Err(e) = self.close() {
            eprintln!("{} may still be attached: {e}", self.path.display());
        }
    }
}

#[derive(Deserialize)]
struct Volumes {
    os: String,
    esp: String,
}

fn volume(letter: &str) -> Result<PathBuf> {
    // The host OS is on C:. The Windows storage provider assigns free letters.
    ensure(
        letter.len() == 1 && matches!(letter.as_bytes()[0], b'D'..=b'Z'),
        "Hyper-V disk has no unique, non-system drive letter",
    )?;
    Ok(PathBuf::from(format!("{letter}:\\")))
}

const DISK_IDENTITY: &str = r#"
$v=Get-VHD -Path $path
if (!$v.Attached -or $null -eq $v.DiskNumber -or $v.Size -ne 100GB) {throw 'not the attached lab VHD'}
$d=Get-Disk -Number $v.DiskNumber
if ($d.IsSystem -or $d.IsBoot -or $d.Size -ne 100GB -or
      (Get-VHD -DiskNumber $d.Number).Path -ne $path) {throw 'lab VHD identity mismatch'}
"#;

const PARTITION: &str = r#"
if ($v.VhdType -ne 'Dynamic' -or $d.PartitionStyle -ne 'RAW' -or $d.NumberOfPartitions -ne 0) {
  throw 'refusing any disk other than the newly created blank dynamic VHD'
}
if($d.IsOffline) { Set-Disk -InputObject $d -IsOffline $false }
$d=Get-Disk -Number $v.DiskNumber
if ($d.IsReadOnly -or $d.IsBoot -or $d.IsSystem -or (Get-VHD -DiskNumber $d.Number).Path -ne $path) {throw 'wrong disk'}
Initialize-Disk -InputObject $d -PartitionStyle GPT -Confirm:$false
$esp=New-Partition -DiskNumber $d.Number -Size 320MB -GptType '{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}' -AssignDriveLetter
if (!(Get-Partition -DiskNumber $d.Number | Where-Object {$_.GptType -eq '{e3c9e316-0b5c-4db8-817d-f92df00215ae}'})) {
    New-Partition -DiskNumber $d.Number -Size 16MB -GptType '{e3c9e316-0b5c-4db8-817d-f92df00215ae}' | Out-Null
}
$os=New-Partition -DiskNumber $d.Number -UseMaximumSize -AssignDriveLetter
if($esp.DiskNumber -ne $d.Number -or $os.DiskNumber -ne $d.Number -or
   $esp.Size -ne 320MB -or $os.Size -lt 99GB -or (Get-VHD -DiskNumber $d.Number).Path -ne $path) {
    throw 'unexpected extent'
}
Format-Volume -Partition $esp -FileSystem FAT32 -NewFileSystemLabel BMEFI -Confirm:$false -Force | Out-Null
Format-Volume -Partition $os -FileSystem NTFS -NewFileSystemLabel BMWindows -Confirm:$false -Force | Out-Null
$esp=Get-Partition -DiskNumber $d.Number -PartitionNumber $esp.PartitionNumber
$os=Get-Partition -DiskNumber $d.Number -PartitionNumber $os.PartitionNumber
if(!$esp.DriveLetter -or !$os.DriveLetter -or $esp.DriveLetter -eq $os.DriveLetter){throw 'missing drive letters'}
@{os=[string]$os.DriveLetter;esp=[string]$esp.DriveLetter}|ConvertTo-Json -Compress
"#;

fn inspect_media(iso: &Path) -> Result<PathBuf> {
    let p = q(iso)?;
    let letter = cmd(&format!(
        r#"
$vol=@(Get-DiskImage -ImagePath {p} | Get-Volume)
if($vol.Count -ne 1 -or !$vol[0].DriveLetter) {{throw 'missing ISO volume'}}
[string]$vol[0].DriveLetter
"#
    ))?;
    let image = volume(&letter)?.join(r"sources\install.wim");
    ensure(image.is_file(), "installation image is missing")?;
    let i = q(&image)?;
    cmd(&format!(
        r#"
$im=Get-WindowsImage -ImagePath {i} -Index 1
if ($im.EditionId -ne 'EnterpriseEval' -or $im.Version -notlike '10.0.26300.*') {{
  throw 'unexpected Windows edition or build'
}}
"#
    ))?;
    Ok(image)
}

pub(crate) struct Base {
    pub(crate) path: PathBuf,
    pub(crate) digest: String,
}
pub(crate) fn prepare(a: &Audit) -> Result<Base> {
    let iso = std::env::current_dir()?.join(inputs::ISO);
    inputs::regular(&iso)?;
    a.note("Verifying the complete Microsoft ISO before mounting it")?;
    #[cfg(windows)]
    let mut handle = {
        use std::os::windows::fs::OpenOptionsExt;
        File::options().read(true).share_mode(1).open(&iso)?
    };
    #[cfg(not(windows))]
    let mut handle = File::open(&iso)?;
    ensure(
        handle.metadata()?.len() == ISO_SIZE && inputs::file_digest(&mut handle)? == ISO_DIGEST,
        "Microsoft ISO failed SHA-256 verification",
    )?;
    let mut installation = Mount::open(&iso, true, true)?;
    let wim = inspect_media(&iso)?;
    let parent = a.root.join("Base.vhdx");
    ensure(!parent.try_exists()?, "base already exists")?;
    let qpath = q(&parent)?;
    cmd(&format!(
        "New-VHD -Path {qpath} -Dynamic -SizeBytes {PARENT_BYTES} | Out-Null"
    ))?;
    let mut mount = Mount::open(&parent, false, false)?;
    let volumes: Volumes = serde_json::from_str(&cmd(&format!(
        "$path={qpath}\n{DISK_IDENTITY}\n{PARTITION}"
    ))?)?;
    let os = volume(&volumes.os)?;
    let esp = volume(&volumes.esp)?;
    ensure(
        os != esp && os != Path::new(r"C:\") && esp != Path::new(r"C:\"),
        "unsafe volume mapping",
    )?;
    let confirm_volumes = || -> Result<()> {
        cmd(&format!(
            r#"
$path={qpath}
{DISK_IDENTITY}
if((Get-Partition -DriveLetter '{s}').DiskNumber -ne $d.Number -or
    (Get-Partition -DriveLetter '{w}').DiskNumber -ne $d.Number -or
    (Get-Volume -DriveLetter '{s}').FileSystemLabel -ne 'BMEFI' -or
    (Get-Volume -DriveLetter '{w}').FileSystemLabel -ne 'BMWindows'){{throw 'unrelated EFI partition'}}
"#,
            s = volumes.esp,
            w = volumes.os
        ))?;
        Ok(())
    };
    confirm_volumes()?;
    let scratch = a.root.join("scratch");
    fs::create_dir(&scratch)?;
    let log = a.root.join("apply.log");
    a.note("Applying Windows to the new 100 GiB disk with DISM")?;
    native(
        "dism.exe",
        &[
            "/English",
            "/Apply-Image",
            &format!("/ImageFile:{}", path_text(&wim)?),
            "/Index:1",
            &format!("/ApplyDir:{}", path_text(&os)?),
            "/CheckIntegrity",
            "/Verify",
            &format!("/LogPath:{}", path_text(&log)?),
            &format!("/ScratchDir:{}", path_text(&scratch)?),
        ],
    )?;
    ensure(
        os.join(r"Windows\System32\winload.efi").is_file(),
        "incomplete OS apply",
    )?;
    // /s is mandatory, including on UEFI hosts. Never target the host ESP.
    let system = format!("{}:", volumes.esp);
    confirm_volumes()?;
    native(
        "bcdboot.exe",
        &[
            path_text(&os.join("Windows"))?,
            "/s",
            &system,
            "/f",
            "UEFI",
            "/l",
            "en-US",
        ],
    )?;
    ensure(
        esp.join(r"EFI\Microsoft\Boot\BCD").is_file(),
        "UEFI BCD store missing on guest disk",
    )?;
    mount.close()?;
    installation.close()?;
    drop(handle);
    a.note("Computing the disk digest before creating independent copies")?;
    let digest = inputs::sha(&parent)?;
    Ok(Base {
        path: parent,
        digest,
    })
}

pub(crate) fn inspect_base(path: &Path) -> Result<()> {
    inputs::regular(path)?;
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

pub(crate) fn child(disk: &Path, base: &Base) -> Result<()> {
    ensure(!disk.try_exists()?, "child already exists")?;
    let d = q(disk)?;
    let p = q(&base.path)?;
    cmd(&format!(
        "New-VHD -Path {d} -ParentPath {p} -Differencing | Out-Null"
    ))?;
    Ok(())
}

pub(crate) fn with_volume<T>(
    disk: &Path,
    base: &Base,
    readonly: bool,
    f: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let mut mount = Mount::open(disk, false, readonly)?;
    let path = q(disk)?;
    let parent = q(&base.path)?;
    let expect_readonly = if readonly { "$true" } else { "$false" };
    let drive = cmd(&format!(
        r#"
$path={path}
{DISK_IDENTITY}
if ($v.VhdType -ne 'Differencing' -or $v.ParentPath -ne {parent}) {{throw 'unexpected VHDX chain'}}
if($d.IsOffline) {{ Set-Disk -InputObject $d -IsOffline $false }}
$d=Get-Disk -Number $v.DiskNumber
if ($d.IsSystem -or $d.IsBoot -or $d.IsOffline -or $d.IsReadOnly -ne {expect_readonly} -or
    (Get-VHD -DiskNumber $d.Number).Path -ne $path){{throw 'guest disk state mismatch'}}
$part=@(Get-Partition -DiskNumber $d.Number | Where-Object {{$_.Size -gt 99GB}})
if($part.Count -ne 1){{throw 'missing Bloatmark guest volume'}}
$p=$part[0]
if(!$p.DriveLetter -or [int]$p.DriveLetter -eq 0) {{
    Add-PartitionAccessPath -DiskNumber $d.Number -PartitionNumber $p.PartitionNumber -AssignDriveLetter
    $p=Get-Partition -DiskNumber $d.Number -PartitionNumber $p.PartitionNumber
}}
if ((Get-Volume -Partition $p).FileSystemLabel -ne 'BMWindows' -or
    (Get-Partition -DriveLetter $p.DriveLetter).DiskNumber -ne $d.Number){{throw 'unexpected child volume'}}
[string]$p.DriveLetter
"#
    ))?;
    let result = f(&volume(&drive)?)?;
    mount.close()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    #[test]
    fn host_and_invalid_drives_are_rejected() {
        for value in ["", "C", "C:", "D:\\", "d", "0", "H;", "AA", "\0"] {
            assert!(super::volume(value).is_err());
        }
        assert!(super::volume("Z").is_ok());
    }
    #[test]
    fn raw_disk_guard_precedes_all_initialization() {
        let src = super::PARTITION;
        assert!(
            src.find("PartitionStyle -ne 'RAW'").unwrap() < src.find("Initialize-Disk").unwrap()
        );
        assert_eq!(src.matches("Format-Volume -Partition ").count(), 2);
        assert!(super::DISK_IDENTITY.contains("IsSystem"));
        assert!(super::DISK_IDENTITY.contains("Get-VHD -DiskNumber"));
    }
}
