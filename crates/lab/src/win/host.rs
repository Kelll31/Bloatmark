//! Pre-provisioned disposable copies. A single persistent lease serializes
//! work and survives interruption. A mismatched or uncertain lease is
//! quarantined, not automatically removed by name.
use super::{
    channel::{self, Request},
    files,
    hyperv::{OFF, ON, Provider},
};
use crate::{
    Doctor, Job, LabBackend, Reply, Result, Schedule, Segment, bytes,
    config::{Recipe, is_id, is_sha, lab_home, toml_file},
    digest,
    evidence::{Binding, guid},
    incomplete, invalid, timestamp, unavailable,
};
use serde::Deserialize;
use std::collections::{BTreeSet, VecDeque};
use std::fs::{self, File};
use std::io::Write;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};

const LEASE: &str = "pool.lease.json";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Slot {
    pub vm_id: String,
    pub checkpoint_id: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Enrollment {
    schema_version: u32,
    lab_profile: String,
    pub owner_id: String,
    pub image_sha256: String,
    os_build: String,
    host_profile: String,
    agent_sha256: String,
    cedar_v1_sha256: String,
    cedar_v2_sha256: String,
    slots: Vec<Slot>,
}

fn local_directory(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(unavailable("lab enrollment must be on a local disk"));
    }
    for p in path.ancestors() {
        if p.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(unavailable("refusing redirected lab enrollment"));
        }
    }
    Ok(())
}
impl Enrollment {
    fn load(home: &Path) -> Result<Self> {
        local_directory(home)?;
        let file = home.join("enrollment.toml");
        if !file.is_file()
            || file.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(unavailable("missing or redirected enrollment.toml"));
        }
        let env: Self = toml_file(&file)?;
        env.check()?;
        Ok(env)
    }
    fn check(&self) -> Result<()> {
        if self.schema_version != 1
            || self.lab_profile != "win11-x64-v1"
            || !guid(&self.owner_id)
            || !is_id(&self.host_profile)
            || !is_id(&self.os_build)
            || !self.os_build.starts_with("win11-")
            || !is_sha(&self.image_sha256)
            || !is_sha(&self.agent_sha256)
            || !is_sha(&self.cedar_v1_sha256)
            || !is_sha(&self.cedar_v2_sha256)
            || self.cedar_v1_sha256 == self.cedar_v2_sha256
            || !(2..=64).contains(&self.slots.len())
        {
            return Err(invalid("incomplete or incompatible private enrollment"));
        }
        let mut identities = BTreeSet::from([self.owner_id.to_ascii_lowercase()]);
        for slot in &self.slots {
            for id in [&slot.vm_id, &slot.checkpoint_id] {
                if !guid(id) || !identities.insert(id.to_ascii_lowercase()) {
                    return Err(invalid("invalid or reused VM or checkpoint identity"));
                }
            }
        }
        Ok(())
    }
}

static CANCELLED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn cancel(kind: u32) -> i32 {
    if matches!(kind, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        CANCELLED.store(true, Ordering::SeqCst);
        1
    } else {
        0
    }
}
struct Cancellation;
impl Cancellation {
    fn install() -> Result<Self> {
        if RUNNING.swap(true, Ordering::SeqCst) {
            return Err(unavailable("a lab run is already active"));
        }
        CANCELLED.store(false, Ordering::SeqCst);
        // SAFETY: the handler is a static callback using only atomics.
        // Registration is removed at scope exit, before another run starts.
        if unsafe { SetConsoleCtrlHandler(Some(cancel), 1) } == 0 {
            RUNNING.store(false, Ordering::SeqCst);
            return Err(unavailable("cannot install the lab cancellation handler"));
        }
        Ok(Self)
    }
}
impl Drop for Cancellation {
    fn drop(&mut self) {
        // SAFETY: unregister this exact static callback only.
        unsafe {
            SetConsoleCtrlHandler(Some(cancel), 0);
        }
        RUNNING.store(false, Ordering::SeqCst);
    }
}

pub(super) fn diagnose(report: &mut Doctor) {
    let home = match lab_home() {
        Ok(home) => home,
        Err(_) => {
            report.available_bytes = std::env::current_dir()
                .ok()
                .and_then(|path| files::capacity(&path).ok())
                .map(|(free, _)| free);
            return;
        }
    };
    report.pending_leases = usize::from(home.join(LEASE).exists());
    report.available_bytes = files::capacity(&home).ok().map(|(free, _)| free);
    if report.pending_leases > 0 {
        report.blockers.push(
            "active or interrupted lab lease. Inspect the journal before operator recovery".into(),
        );
    }
    if report
        .available_bytes
        .is_none_or(|value| value < 4 * 1024 * 1024 * 1024)
    {
        report
            .blockers
            .push("less than 4 GiB available or disk space unknown".into());
    }
    if report.blockers.is_empty() {
        match Enrollment::load(&home).and_then(|env| {
            let provider = Provider::open()?;
            for slot in &env.slots {
                provider.preflight(&env, slot)?;
            }
            Ok(())
        }) {
            Ok(()) => report.lab_ready = true,
            Err(error) => report.blockers.push(error.to_string()),
        }
    }
}

struct Lease {
    slot: Slot,
    binding: Binding,
    started: bool,
    uncertain: bool,
    deadline: Instant,
}

pub(crate) struct HyperV {
    home: PathBuf,
    env: Enrollment,
    recipe: Recipe,
    provider: Provider,
    remaining: VecDeque<Slot>,
    lease: Option<Lease>,
    _cancel: Cancellation,
    control: crate::RunControl,
}

impl HyperV {
    pub(crate) fn open(schedule: &Schedule, control: crate::RunControl) -> Result<Self> {
        if !cfg!(target_arch = "x86_64") {
            return Err(unavailable("Hyper-V lab requires an x64 Windows host"));
        }
        let home = lab_home()?;
        let env = Enrollment::load(&home)?;
        if env.slots.len() < schedule.jobs.len() {
            return Err(unavailable(format!(
                "{} distinct enrolled guests required for {} pairs",
                schedule.jobs.len(),
                schedule.repeat
            )));
        }
        if !crate::doctor().lab_ready {
            return Err(unavailable(
                "Hyper-V pool preflight failed. See doctor for the missing capabilities",
            ));
        }
        let provider = Provider::open()?;
        let cancel = Cancellation::install()?;
        Ok(Self {
            home,
            remaining: env.slots.clone().into(),
            env,
            recipe: schedule.recipe.clone(),
            provider,
            lease: None,
            _cancel: cancel,
            control,
        })
    }

    fn check_lease(&self) -> Result<&Lease> {
        let lease = self
            .lease
            .as_ref()
            .ok_or_else(|| incomplete("no owned VM lease"))?;
        let path = self.home.join(LEASE);
        if path.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || bytes(&path, 65536)? != serde_json::to_vec(&lease.binding)?
        {
            return Err(incomplete(
                "lease identity changed. No VM operation permitted",
            ));
        }
        Ok(lease)
    }
}

impl LabBackend for HyperV {
    fn reserve(&mut self, job: &Job) -> Result<()> {
        self.control.report("reserving", Some(&job.role), false);
        if self.lease.is_some() {
            return Err(incomplete("duplicate reservation"));
        }
        let slot = self
            .remaining
            .pop_front()
            .ok_or_else(|| unavailable("no disposable guest left"))?;
        self.provider.preflight(&self.env, &slot)?;
        let artifact = if self.recipe.version == "1.0.0" {
            &self.env.cedar_v1_sha256
        } else {
            &self.env.cedar_v2_sha256
        };
        let binding = Binding {
            job: job.clone(),
            recipe: self.recipe.clone(),
            vm_id: slot.vm_id.clone(),
            owner_id: self.env.owner_id.clone(),
            artifact_sha256: artifact.clone(),
            agent_sha256: self.env.agent_sha256.clone(),
            image_sha256: self.env.image_sha256.clone(),
            host_profile: self.env.host_profile.clone(),
            os_build: self.env.os_build.clone(),
            nonce: digest(format!("{}-{}-{}", job.run_id, slot.vm_id, timestamp()).as_bytes()),
        };
        binding.check()?;
        let mut claim = File::create_new(self.home.join(LEASE))
            .map_err(|_| unavailable("pool already leased, quarantined or not writable"))?;
        claim.write_all(&serde_json::to_vec(&binding)?)?;
        claim.sync_all()?;
        self.lease = Some(Lease {
            slot,
            binding,
            started: false,
            uncertain: false,
            deadline: Instant::now() + Duration::from_secs(2700),
        });
        Ok(())
    }
    fn prepare(&mut self) -> Result<()> {
        self.control.report("prepare", None, false);
        let slot = self.check_lease()?.slot.clone();
        self.provider.preflight(&self.env, &slot)?;
        if self.cancelled() {
            return Err(incomplete("cancelled before VM start"));
        }
        self.lease.as_mut().unwrap().uncertain = true;
        self.provider.restore(&self.env, &slot)?;
        self.check_lease()?;
        self.provider.power(&self.env, &slot, ON)?;
        let lease = self.lease.as_mut().unwrap();
        lease.started = true;
        lease.uncertain = false;
        Ok(())
    }
    fn execute(&mut self, segment: Segment) -> Result<Reply> {
        let lease = self.check_lease()?;
        if !lease.started || lease.uncertain {
            return Err(incomplete("guest not in a confirmed running state"));
        }
        self.control.report(
            match segment {
                Segment::Start => "start",
                Segment::AfterInstallRestart => "resume_after_install_restart",
                Segment::AfterLogon => "resume_after_logon",
            },
            None,
            false,
        );
        let reply = channel::exchange(
            Request {
                binding: lease.binding.clone(),
                segment,
            },
            lease.deadline,
            || self.cancelled(),
        )?;
        self.control.report("guest_reply", None, true);
        Ok(reply)
    }
    fn release(&mut self) -> Result<()> {
        self.control.report("release", None, false);
        let lease = self.check_lease()?;
        if lease.uncertain {
            return Err(incomplete(
                "Hyper-V operation outcome unknown, lease retained",
            ));
        }
        if lease.started {
            self.provider.power(&self.env, &lease.slot, OFF)?;
            self.check_lease()?;
            self.provider.restore(&self.env, &lease.slot)?;
        }
        self.check_lease()?;
        fs::remove_file(self.home.join(LEASE))?;
        self.lease = None;
        Ok(())
    }
    fn cancelled(&self) -> bool {
        self.control.requested() || CANCELLED.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enrollment() -> Enrollment {
        Enrollment {
            schema_version: 1,
            lab_profile: "win11-x64-v1".into(),
            owner_id: "a0000000-0000-4000-8000-000000000001".into(),
            image_sha256: digest(b"image"),
            os_build: "win11-test".into(),
            host_profile: "test-only".into(),
            agent_sha256: digest(b"test-agent"),
            cedar_v1_sha256: digest(b"version-1"),
            cedar_v2_sha256: digest(b"version-2"),
            slots: (1..=2)
                .map(|id| Slot {
                    vm_id: format!("b0000000-0000-4000-8000-{id:012x}"),
                    checkpoint_id: format!("c0000000-0000-4000-8000-{id:012x}"),
                })
                .collect(),
        }
    }

    #[test]
    fn enrollment_rejects_reuse_across_roles_and_slots() {
        let mut env = enrollment();
        env.check().unwrap();
        env.slots[1].vm_id = env.slots[0].vm_id.to_ascii_uppercase();
        assert!(env.check().is_err());
        env = enrollment();
        env.slots[0].checkpoint_id = env.owner_id.clone();
        assert!(env.check().is_err());
        env = enrollment();
        env.slots[0].checkpoint_id = env.slots[1].vm_id.clone();
        assert!(env.check().is_err());
        env = enrollment();
        env.slots.pop();
        assert!(env.check().is_err());
        env = enrollment();
        env.cedar_v2_sha256 = env.cedar_v1_sha256.clone();
        assert!(env.check().is_err());
    }

    #[test]
    fn enrollment_does_not_accept_relative_or_network_roots() {
        for name in [r".\lab", r"\\invalid.test\share", r"C:\private\..\lab"] {
            assert!(local_directory(Path::new(name)).is_err());
        }
    }
}
