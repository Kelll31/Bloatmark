//! Native Hyper-V WMI v2. Both the VM UUID and checkpoint association
//! must come from the enrolled slot. No operation accepts a display name.
//! Only ApplySnapshot and RequestStateChange are issued. No VM, disk or
//! checkpoint is ever deleted.
use super::{
    host::{Enrollment, Slot},
    wide,
};
use crate::{Result, incomplete, unavailable};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path, Prefix};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::Vhd::*;
use wmi::WMIConnection;

pub(super) const OFF: u16 = 3;
pub(super) const ON: u16 = 2;

#[derive(Debug, Deserialize)]
#[serde(rename = "Msvm_ComputerSystem")]
struct Machine {
    #[serde(rename = "__PATH")]
    path: String,
    #[serde(rename = "Name")]
    id: String,
    #[serde(rename = "EnabledState")]
    state: u16,
}
#[derive(Debug, Deserialize)]
#[serde(rename = "Msvm_VirtualSystemSettingData")]
struct Settings {
    #[serde(rename = "__PATH")]
    path: String,
    #[serde(rename = "ConfigurationID")]
    id: String,
    #[serde(rename = "VirtualSystemIdentifier")]
    vm_id: String,
    #[serde(rename = "VirtualSystemType")]
    kind: String,
    #[serde(rename = "Notes")]
    notes: Option<Vec<String>>,
    #[serde(rename = "AutomaticSnapshotsEnabled")]
    automatic: Option<bool>,
    #[serde(rename = "IsSaved")]
    saved: Option<bool>,
}
#[derive(Deserialize)]
#[serde(rename = "Msvm_SettingsDefineState")]
struct Current;
#[derive(Deserialize)]
#[serde(rename = "Msvm_SnapshotOfVirtualSystem")]
struct Checkpoint;
#[derive(Deserialize)]
#[serde(rename = "Msvm_VirtualSystemSettingDataComponent")]
struct Device;
#[derive(Deserialize)]
#[serde(rename = "Msvm_ProcessorSettingData")]
struct Cpu {
    #[serde(rename = "VirtualQuantity")]
    count: u64,
}
#[derive(Deserialize)]
#[serde(rename = "Msvm_MemorySettingData")]
struct Memory {
    #[serde(rename = "VirtualQuantity")]
    mib: u64,
    #[serde(rename = "DynamicMemoryEnabled")]
    dynamic: bool,
}
#[derive(Deserialize)]
#[serde(rename = "Msvm_SyntheticEthernetPortSettingData")]
struct Network {
    #[serde(rename = "InstanceID")]
    _id: String,
}
#[derive(Deserialize)]
#[serde(rename = "Msvm_EmulatedEthernetPortSettingData")]
struct LegacyNetwork {
    #[serde(rename = "InstanceID")]
    _id: String,
}
#[derive(Deserialize)]
#[serde(rename = "Msvm_StorageAllocationSettingData")]
struct Storage {
    #[serde(rename = "ResourceSubType")]
    kind: String,
    #[serde(rename = "HostResource")]
    host: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(rename = "Msvm_VirtualSystemSnapshotService")]
struct SnapshotService {
    #[serde(rename = "__PATH")]
    path: String,
}
#[derive(Serialize)]
struct Apply {
    #[serde(rename = "Snapshot")]
    snapshot: String,
}
#[derive(Serialize)]
struct Power {
    #[serde(rename = "RequestedState")]
    requested: u16,
}
#[derive(Deserialize)]
struct Operation {
    #[serde(rename = "ReturnValue")]
    code: u32,
    #[serde(rename = "Job")]
    job: Option<String>,
}
#[derive(Deserialize)]
struct JobState {
    #[serde(rename = "JobState")]
    state: u16,
    #[serde(rename = "ErrorCode")]
    error: Option<u16>,
}

fn one<T>(mut rows: Vec<T>, label: &str) -> Result<T> {
    if rows.len() != 1 {
        return Err(unavailable(format!(
            "expected exactly one enrolled {label}"
        )));
    }
    Ok(rows.pop().unwrap())
}

fn check_storage(disks: Vec<Storage>) -> Result<()> {
    let disk = one(disks, "VHDX with no additional mounted media")?;
    if disk.kind != "Microsoft:Hyper-V:Virtual Hard Disk" {
        return Err(unavailable("only VHDX-backed lab disks supported"));
    }
    let path = one(disk.host.unwrap_or_default(), "local VHDX path")?;
    let file = Path::new(&path);
    if !file.is_absolute()
        || !matches!(file.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || !matches!(
            file.extension()
                .and_then(|v| v.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("vhdx" | "avhdx")
        )
    {
        return Err(unavailable(
            "lab requires a local VHDX or differencing AVHDX",
        ));
    }
    let path = wide(&path);
    let kind = VIRTUAL_STORAGE_TYPE {
        DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_VHDX,
        VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    };
    let options = OPEN_VIRTUAL_DISK_PARAMETERS {
        Version: OPEN_VIRTUAL_DISK_VERSION_2,
        Anonymous: OPEN_VIRTUAL_DISK_PARAMETERS_0 {
            Version2: OPEN_VIRTUAL_DISK_PARAMETERS_0_1 {
                ReadOnly: 1,
                GetInfoOnly: 1,
                ..Default::default()
            },
        },
    };
    let mut raw = std::ptr::null_mut();
    let mut size = size_of::<GET_VIRTUAL_DISK_INFO>() as u32;
    let mut info = GET_VIRTUAL_DISK_INFO {
        Version: GET_VIRTUAL_DISK_INFO_SIZE,
        ..Default::default()
    };
    // SAFETY: local read-only metadata request, no attachment. All buffers
    // are live and version-tagged. A successful handle is immediately owned.
    unsafe {
        if OpenVirtualDisk(
            &kind,
            path.as_ptr(),
            VIRTUAL_DISK_ACCESS_NONE,
            OPEN_VIRTUAL_DISK_FLAG_NONE,
            &options,
            &mut raw,
        ) != 0
        {
            return Err(unavailable("cannot read virtual disk metadata"));
        }
        let handle = OwnedHandle::from_raw_handle(raw);
        if GetVirtualDiskInformation(
            handle.as_raw_handle(),
            &mut size,
            &mut info,
            std::ptr::null_mut(),
        ) != 0
            || info.Anonymous.Size.VirtualSize != 100 * 1024 * 1024 * 1024
        {
            return Err(unavailable("expected a 100 GiB virtual disk"));
        }
    }
    Ok(())
}

pub(super) struct Provider(WMIConnection);

impl Provider {
    pub fn open() -> Result<Self> {
        WMIConnection::with_namespace_path(r"ROOT\virtualization\v2")
            .map(Self)
            .map_err(|_| unavailable("Hyper-V WMI v2 missing or permission denied"))
    }
    fn query<T: DeserializeOwned>(&self, query: &str) -> Result<Vec<T>> {
        self.0
            .raw_query(query)
            .map_err(|_| unavailable("Hyper-V inventory query failed"))
    }
    fn related<T: DeserializeOwned, A: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        self.0
            .associators::<T, A>(path)
            .map_err(|_| unavailable("Hyper-V association query failed"))
    }
    fn machine(&self, slot: &Slot) -> Result<Machine> {
        if !crate::evidence::guid(&slot.vm_id) {
            return Err(unavailable("invalid lab VM ID"));
        }
        let machine: Machine = one(
            self.query(&format!(
                "SELECT * FROM Msvm_ComputerSystem WHERE Name='{}'",
                slot.vm_id
            ))?,
            "VM",
        )?;
        if !machine.id.eq_ignore_ascii_case(&slot.vm_id) {
            return Err(unavailable("VM identity changed"));
        }
        Ok(machine)
    }
    fn resources(&self, path: &str) -> Result<()> {
        let cpu = one(self.related::<Cpu, Device>(path)?, "CPU setting")?;
        let memory = one(self.related::<Memory, Device>(path)?, "memory setting")?;
        if cpu.count != 4 || memory.mib != 8192 || memory.dynamic {
            return Err(unavailable("expected 4 vCPU and 8 GiB fixed memory"));
        }
        if !self.related::<Network, Device>(path)?.is_empty()
            || !self.related::<LegacyNetwork, Device>(path)?.is_empty()
        {
            return Err(unavailable(
                "offline lab guest must have no network adapters",
            ));
        }
        check_storage(self.related::<Storage, Device>(path)?)
    }
    fn owned(&self, env: &Enrollment, slot: &Slot) -> Result<(Machine, Settings, Settings)> {
        let machine = self.machine(slot)?;
        let current = one(
            self.related::<Settings, Current>(&machine.path)?,
            "current VM setting",
        )?;
        let checkpoint = one(
            self.related::<Settings, Checkpoint>(&machine.path)?,
            "dedicated clean checkpoint",
        )?;
        let mark = format!("BloatmarkLab/{}/{}", env.owner_id, env.image_sha256);
        if !current.vm_id.eq_ignore_ascii_case(&slot.vm_id)
            || !checkpoint.vm_id.eq_ignore_ascii_case(&slot.vm_id)
            || !checkpoint.id.eq_ignore_ascii_case(&slot.checkpoint_id)
            || current.kind != "Microsoft:Hyper-V:System:Realized"
            || checkpoint.kind != "Microsoft:Hyper-V:Snapshot:Realized"
            || current.automatic != Some(false)
            || checkpoint.saved != Some(false)
            || !matches!(current.notes.as_deref(),Some([s]) if s==&mark)
            || !matches!(checkpoint.notes.as_deref(),Some([s]) if s==&mark)
        {
            return Err(unavailable(
                "VM owner mark, snapshot UUID, power configuration or image binding mismatch",
            ));
        }
        Ok((machine, current, checkpoint))
    }
    pub fn preflight(&self, env: &Enrollment, slot: &Slot) -> Result<()> {
        let (machine, current, checkpoint) = self.owned(env, slot)?;
        if machine.state != OFF {
            return Err(unavailable("refusing a VM which is not powered off"));
        }
        self.resources(&current.path)?;
        self.resources(&checkpoint.path)?;
        Ok(())
    }
    fn wait_job(&self, operation: Operation) -> Result<()> {
        if operation.code == 0 {
            return Ok(());
        }
        if operation.code != 4096 {
            return Err(incomplete(format!(
                "Hyper-V operation returned {}",
                operation.code
            )));
        }
        let job = operation
            .job
            .ok_or_else(|| incomplete("missing asynchronous Hyper-V job"))?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(300) {
            let state: JobState = self
                .0
                .get_by_path(&job)
                .map_err(|_| incomplete("lost Hyper-V job state"))?;
            match state.state {
                7 if state.error == Some(0) => return Ok(()),
                2..=6 => std::thread::sleep(Duration::from_millis(250)),
                _ => return Err(incomplete("Hyper-V job failed")),
            }
        }
        Err(incomplete("Hyper-V job timed out"))
    }
    pub fn power(&self, env: &Enrollment, slot: &Slot, requested: u16) -> Result<()> {
        let (machine, _, _) = self.owned(env, slot)?;
        if machine.state == requested {
            return Ok(());
        }
        if !matches!((machine.state, requested), (OFF, ON) | (ON, OFF)) {
            return Err(incomplete("unexpected VM power state"));
        }
        let op = self
            .0
            .exec_instance_method::<Machine, Operation>(
                &machine.path,
                "RequestStateChange",
                Power { requested },
            )
            .map_err(|_| incomplete("Hyper-V state transition failed"))?;
        self.wait_job(op)?;
        if self.machine(slot)?.state != requested {
            return Err(incomplete("VM state was not confirmed"));
        }
        Ok(())
    }
    pub fn restore(&self, env: &Enrollment, slot: &Slot) -> Result<()> {
        let (machine, _, checkpoint) = self.owned(env, slot)?;
        if machine.state != OFF {
            return Err(incomplete("restore requires a powered-off enrolled VM"));
        }
        let service: SnapshotService = one(
            self.query("SELECT * FROM Msvm_VirtualSystemSnapshotService")?,
            "snapshot service",
        )?;
        let op = self
            .0
            .exec_instance_method::<SnapshotService, Operation>(
                &service.path,
                "ApplySnapshot",
                Apply {
                    snapshot: checkpoint.path,
                },
            )
            .map_err(|_| incomplete("checkpoint restore failed"))?;
        self.wait_job(op)?;
        self.preflight(env, slot)
    }
}
