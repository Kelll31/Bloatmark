//! Only the two VMs that this process creates may be started or stopped.
//! All later operations match both the unique VM ID and the private inventory.
use crate::disks::{self, Base};
use crate::inputs::{Pair, Plan};
use crate::platform::{cmd, powershell, q, quote};
use crate::stage::{Accounts, Injection};
use crate::{Audit, Result, ensure, write_new};
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const ATTACH: &str = r#"
Add-VMHardDiskDrive -VM $vm -Path $disk
$boot=Get-VMHardDiskDrive -VM $vm
if ($boot.Path -ne $disk) {throw 'wrong boot device'}
Set-VM -VM $vm -Notes $stagedNotes
Set-VMFirmware -VM $vm -FirstBootDevice $boot
"#;

pub(crate) const CHECK: &str = r#"
$vm=Get-VM -Id $id
$hdds=@(Get-VMHardDiskDrive -VM $vm)
if ($vm.Notes -cne $notes -or $vm.Name -cne $name -or $vm.Id -ne $id -or
   $hdds.Count -ne 1 -or $hdds[0].Path -ne $disk) {throw 'VM ownership or disk changed'}
if ($vm.Generation -ne 2 -or $vm.MemoryStartup -ne 8GB -or $vm.DynamicMemoryEnabled -or
    $vm.ProcessorCount -ne 4 -or $vm.AutomaticCheckpointsEnabled -or
    @(Get-VMNetworkAdapter -VM $vm).Count -ne 0 -or @(Get-VMDvdDrive -VM $vm).Count -ne 0){
    throw 'unexpected guest profile'
}
"#;
pub(crate) const SNAPSHOT: &str = r#"
$video=Get-VMVideo -VM $vm
$sec=Get-VMSecurity -VM $vm
$fw=Get-VMFirmware -VM $vm
$vh=Get-VHD -Path $disk
if (!$sec.TpmEnabled -or $fw.SecureBoot -ne 'On' -or
   $video.HorizontalResolution -ne 1920 -or $video.VerticalResolution -ne 1080 -or
   $video.ResolutionType -ne 'Single' -or $vh.Size -ne 100GB -or $vh.ParentPath -ne $base -or
   $vm.State -ne 'Off') {throw 'guest must be offline and match verification settings'}
@{profile='win11-verify-v1';generation=$vm.Generation;processor_count=$vm.ProcessorCount;
  dynamic=[bool]$vm.DynamicMemoryEnabled;memory=[long]$vm.MemoryStartup;
  resolution=@($video.HorizontalResolution,$video.VerticalResolution);
  tpm=[bool]$sec.TpmEnabled;secure_boot=[string]$fw.SecureBoot;
  network_adapters=@(Get-VMNetworkAdapter -VM $vm).Count;
  dvd_drives=@(Get-VMDvdDrive -VM $vm).Count;
  disk_bytes=$vh.Size;checkpoint=[string]$vm.CheckpointType;
  integration=@(Get-VMIntegrationService -VM $vm | ForEach-Object {
     @{name=$_.Name;enabled=$_.Enabled}
  })}|ConvertTo-Json -Compress -Depth 4
"#;

// Read progress only. The verifier is launched by first sign-in within the
// guest. No installer is dispatched with PowerShell Direct or from the host.
const OBSERVE: &str = r#"
$password=ConvertTo-SecureString -String ([Console]::In.ReadLine()) -AsPlainText -Force
$auth=[System.Management.Automation.PSCredential]::new($guestAccount,$password)
try {
$progress=Invoke-Command -VMId $id -Credential $auth -ErrorAction Stop -ScriptBlock {
    $dir='C:\ProgramData\BloatmarkLab\verification'
    if(Test-Path -LiteralPath "$dir\logs\session.json" -PathType Leaf){return 'complete'}
    if(Test-Path -LiteralPath "$dir\reports\verification.json" -PathType Leaf){return 'report'}
    foreach($s in 'residue','uninstall','relaunch','upgrade','launch','install') {
        if(Test-Path -LiteralPath "$dir\reports\$s.started" -PathType Leaf){return $s}
    }
    if ((Test-Path -LiteralPath "$dir\logs\bootstrap.log" -PathType Leaf) -and
       !(Get-Process -Name bloatmark-lab-session -ErrorAction SilentlyContinue) -and
       (Get-Item -LiteralPath "$dir\logs\bootstrap.log").Length -gt 0){return 'bootstrap failed'}
    return 'preparing'
}
[string]$progress
} catch {
    $idText=[string]$_.FullyQualifiedErrorId
    if($idText -match 'InvalidCredential|Authentication|AccessDenied|LogonFailure'){'guest account pending'}
    elseif($idText -match 'VMNotRunning|PSDirect|PSSession|Transport|VMNotFound'){'guest transport pending'}
    else {'guest query pending'}
}
"#;

// An orderly shutdown can spend several minutes flushing a differencing
// disk. Its timeout belongs to this VM alone, separate from the test deadline.
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(25 * 60);

// A cold Windows setup shares one HDD with the other fresh guest. Give
// first sign-in 30 minutes, then the runner's 32-minute session allowance
// plus a short interval for first-logon transport and polling.
fn run_limit(kind: &str) -> Duration {
    Duration::from_secs(if crate::alpha::profile(kind) {
        65 * 60
    } else {
        45 * 60
    })
}

fn terminal(kind: &str, status: &str, elapsed: Duration, inactive: &mut Option<Duration>) -> bool {
    if matches!(status, "complete" | "bootstrap failed") || elapsed >= run_limit(kind) {
        return true;
    }
    if matches!(status, "off" | "stopping") {
        // Setup may briefly reboot before the verifier has even started.
        // Never issue a stop on the first observation of a transient state.
        return !crate::alpha::profile(kind)
            || elapsed.saturating_sub(*inactive.get_or_insert(elapsed))
                >= Duration::from_secs(120);
    }
    *inactive = None;
    false
}

fn shutdown_script(identity: &str) -> String {
    format!(
        r#"{identity}
if ($vm.State -eq 'Running') {{
    Stop-VM -VM $vm -Confirm:$false -ErrorAction Stop
}}
while ((Get-VM -Id $id -ErrorAction Stop).State -eq 'Stopping') {{
    Start-Sleep -Seconds 5
}}
{CHECK}
if ($vm.State -ne 'Off') {{throw 'guest did not shut down normally'}}
"#
    )
}

enum Shutdown {
    Idle,
    Waiting(JoinHandle<Result<()>>),
    Off,
    Failed(String),
}

impl Shutdown {
    fn begin(&mut self, work: impl FnOnce() -> Result<()> + Send + 'static) -> Result<()> {
        ensure(matches!(self, Self::Idle), "shutdown already requested")?;
        *self = Self::Waiting(
            thread::Builder::new()
                .name("guest-shutdown".into())
                .spawn(work)?,
        );
        Ok(())
    }

    fn poll(&mut self) -> Result<bool> {
        if matches!(self, Self::Waiting(worker) if !worker.is_finished()) {
            return Ok(false);
        }
        self.wait().map(|()| true)
    }

    fn wait(&mut self) -> Result<()> {
        match self {
            Self::Idle => return Err("shutdown has not been requested".into()),
            Self::Off => return Ok(()),
            Self::Failed(error) => return Err(error.clone().into()),
            Self::Waiting(_) => {}
        }
        let Self::Waiting(worker) = std::mem::replace(self, Self::Off) else {
            unreachable!("only a pending shutdown reaches join")
        };
        let outcome = worker
            .join()
            .unwrap_or_else(|_| Err("shutdown worker panicked".into()));
        if let Err(error) = &outcome {
            *self = Self::Failed(error.to_string());
        }
        outcome
    }
}

#[derive(Serialize)]
struct Record {
    owner: String,
    vm_id: String,
    name: String,
    image_sha256: String,
    disk: PathBuf,
    guest: Value,
}
pub(crate) struct Guest {
    record: Record,
    accounts: Accounts,
    pub(crate) sample: &'static str,
    pub(crate) evidence: PathBuf,
    started: Option<Instant>,
    previous: String,
    inactive_since: Option<Duration>,
    next_probe: Duration,
    shutdown: Shutdown,
    pub(crate) finished: bool,
    pub(crate) outcome: String,
}
impl Guest {
    pub(crate) fn new(
        a: &Audit,
        base: &Base,
        plan: &Plan,
        pair: &Pair,
        previous: Option<&Audit>,
    ) -> Result<Self> {
        let name = crate::hardware::name(a.owner, pair.name);
        let dir = a.root.join(pair.name);
        let (id, validated) = if let Some(source) = previous {
            ensure(source.owner == a.owner, "different hardware owner")?;
            crate::recovery::Attached::approved(source, base, pair.name)?.offline_identity()
        } else {
            crate::hardware::identity(a, pair.name)?
        };
        cmd(&validated)?;
        let evidence = dir.join("evidence");
        fs::create_dir(&evidence)?;
        let disk = dir.join("Windows.vhdx");
        disks::child(&disk, base)?;
        let notes = format!("BloatmarkLab/{}/{}", a.owner, base.digest);

        let mut guest = Self {
            record: Record {
                owner: a.owner.to_string(),
                vm_id: id.to_string(),
                name,
                image_sha256: base.digest.clone(),
                disk,
                guest: Value::Null,
            },
            accounts: Accounts::new(id),
            sample: pair.name,
            evidence,
            started: None,
            previous: String::new(),
            inactive_since: None,
            next_probe: Duration::from_secs(90),
            shutdown: Shutdown::Idle,
            finished: false,
            outcome: "not_run".into(),
        };

        let injection = Injection {
            plan,
            pair,
            owner: a.owner,
            vm: id,
            base: &base.digest,
            accounts: &guest.accounts,
        };
        disks::with_volume(&guest.record.disk, base, false, |root| {
            injection.stage_disk(root)
        })?;
        if previous.is_some() {
            crate::repeat::replace_drive(&validated, &guest.record.disk)?;
        } else {
            cmd(&format!(
                "{validated}\n$disk={}\n$stagedNotes={}\n{ATTACH}",
                q(&guest.record.disk)?,
                quote(&notes)
            ))?;
        }
        let details = guest.invoke(&format!("$base={}\n{SNAPSHOT}", q(&base.path)?))?;
        guest.record.guest = serde_json::from_str(&details)?;
        write_new(
            &dir.join("inventory.json"),
            &serde_json::to_vec_pretty(&guest.record)?,
        )?;
        a.note(&format!("{} guest staged with an isolated disk", pair.name))?;
        Ok(guest)
    }
    fn identity(&self) -> Result<String> {
        let r = &self.record;
        let notes = format!("BloatmarkLab/{}/{}", r.owner, r.image_sha256);
        Ok(format!(
            "$name={}\n$id=[guid]{}\n$disk={}\n$notes={}\n{CHECK}\n",
            quote(&r.name),
            quote(&r.vm_id),
            q(&r.disk)?,
            quote(&notes)
        ))
    }
    fn invoke(&self, op: &str) -> Result<String> {
        cmd(&format!("{}{op}", self.identity()?))
    }
    pub(crate) fn start(&mut self, base: &Base) -> Result<()> {
        ensure(self.started.is_none(), "VM already started")?;
        self.started = Some(Instant::now());
        self.invoke(&format!(
            "$base={}\n{SNAPSHOT}\nStart-VM -VM $vm | Out-Null",
            q(&base.path)?
        ))?;

        self.outcome = "in_progress".into();
        Ok(())
    }
    fn observe(&self) -> Result<String> {
        let account = quote(&format!(r"{}\BmOperator", self.accounts.hostname));
        let query = format!("{}$guestAccount={account}\n{OBSERVE}", self.identity()?);
        let progress = powershell(
            &query,
            Some(&self.accounts.operator),
            Duration::from_secs(30),
        )?;
        ensure(
            matches!(
                progress.as_str(),
                "complete"
                    | "preparing"
                    | "install"
                    | "launch"
                    | "upgrade"
                    | "relaunch"
                    | "uninstall"
                    | "residue"
                    | "report"
                    | "bootstrap failed"
                    | "guest account pending"
                    | "guest transport pending"
                    | "guest query pending"
            ),
            "unknown guest response",
        )?;
        Ok(progress)
    }
    fn request_shutdown(&mut self) -> Result<()> {
        let script = shutdown_script(&self.identity()?);
        self.shutdown
            .begin(move || powershell(&script, None, SHUTDOWN_LIMIT).map(|_| ()))
    }

    pub(crate) fn shutdown_created(&mut self) -> Result<()> {
        if self.started.is_none() || self.finished {
            return Ok(());
        }
        // Error cleanup and Drop must join an existing request. A timeout
        // or a failed join must never issue a second Stop-VM.
        if matches!(self.shutdown, Shutdown::Idle) {
            self.request_shutdown()?;
        }
        self.shutdown.wait()
    }

    pub(crate) fn step(&mut self, a: &Audit, base: &Base, plan: &Plan) -> Result<()> {
        let elapsed = self.started.ok_or("VM has not been started")?.elapsed();
        if !matches!(self.shutdown, Shutdown::Idle) {
            if self.shutdown.poll()? {
                self.collect(a, base, plan)?;
            }
            return Ok(());
        }
        let state = self.invoke(
            r#"
if ($vm.State -eq 'Off') {'off'}
elseif ($vm.State -eq 'Stopping') {'stopping'}
elseif ($vm.State -ne 'Running') {'starting'}
elseif ([string]$vm.Heartbeat -in 'OkApplicationsHealthy','OkApplicationsUnknown') {'ready'}
else {'waiting for heartbeat'}
"#,
        )?;
        let status = if state != "ready" {
            state
        } else if elapsed < self.next_probe {
            if matches!(
                self.previous.as_str(),
                "" | "waiting for heartbeat" | "off" | "stopping"
            ) {
                "starting".to_owned()
            } else {
                self.previous.clone()
            }
        } else {
            // Running is not a guarantee of an initialized guest account.
            // Back off during setup. Once signed in, only read progress.
            let reply = self
                .observe()
                .unwrap_or_else(|_| "waiting for guest".into());
            let delay = match reply.as_str() {
                "guest account pending" => 90,
                "guest transport pending" | "guest query pending" | "waiting for guest" => 45,
                _ => 12,
            };
            self.next_probe = elapsed + Duration::from_secs(delay);
            reply
        };
        let expire = elapsed >= run_limit(self.sample);
        if self.previous != status || expire {
            a.note(&format!(
                "{} after {} s: {status}",
                self.sample,
                elapsed.as_secs()
            ))?;
            self.previous = status.clone();
        }
        if !terminal(self.sample, &status, elapsed, &mut self.inactive_since) {
            return Ok(());
        }
        if expire && status != "complete" {
            a.note(&format!("{} verification time limit reached", self.sample))?;
        }
        a.note(&format!(
            "{} awaiting normal shutdown (25 minute limit)",
            self.sample
        ))?;
        self.request_shutdown()
    }

    fn collect(&mut self, a: &Audit, base: &Base, plan: &Plan) -> Result<()> {
        // Only the controller thread mounts a disk. Refresh both ownership
        // and the full hardware profile immediately before the read-only mount.
        ensure(
            matches!(self.shutdown, Shutdown::Off),
            "shutdown is not confirmed",
        )?;
        self.invoke(&format!("$base={}\n{SNAPSHOT}", q(&base.path)?))?;
        self.finished = true;
        self.outcome = "incomplete".into();
        let pair = plan
            .pairs
            .iter()
            .find(|p| p.name == self.sample)
            .ok_or("pair missing")?;
        self.outcome = disks::with_volume(&self.record.disk, base, true, |root| {
            crate::evidence::collect(
                root,
                &self.evidence,
                pair,
                &self.record.owner,
                &self.record.vm_id,
                &plan.agent,
            )
        })?;
        a.note(&format!("{} evidence: {}", self.sample, self.outcome))?;
        Ok(())
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        if let Err(e) = self.shutdown_created() {
            eprintln!("{} needs manual shutdown inspection: {e}", self.sample);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CHECK, SHUTDOWN_LIMIT, Shutdown, shutdown_script};
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn cold_alpha_guests_get_a_full_session_after_oobe() {
        for kind in [crate::alpha::INSTALL, crate::alpha::UPGRADE] {
            let mut inactive = None;
            let mut done = |time, status| {
                super::terminal(kind, status, Duration::from_secs(time), &mut inactive)
            };
            for (time, state) in [
                (138, "guest transport pending"),
                (380, "stopping"),
                (408, "off"),
                (430, "waiting for heartbeat"),
                (650, "guest account pending"),
                (900, "preparing"),
                (1760, "starting"),
                (1810, "install"),
                (2701, "upgrade"),
                (3720, "report"),
            ] {
                assert!(!done(time, state), "{time}: {state}");
            }
            assert!(done(3750, "complete"));
            assert!(done(3900, "waiting for heartbeat"));
            assert!(done(100, "bootstrap failed"));
        }
        assert!(super::terminal(
            "cedar",
            "preparing",
            Duration::from_secs(2700),
            &mut None
        ));
    }

    #[test]
    fn slow_shutdown_does_not_block_another_guest() {
        let (release, hold) = mpsc::channel();
        let mut slow = Shutdown::Idle;
        slow.begin(move || {
            hold.recv_timeout(Duration::from_secs(5))?;
            Ok(())
        })
        .unwrap();
        assert!(!slow.poll().unwrap());
        let mut fast = Shutdown::Idle;
        fast.begin(|| Ok(())).unwrap();
        fast.wait().unwrap();
        assert!(fast.poll().unwrap());
        assert!(!slow.poll().unwrap());
        release.send(()).unwrap();
        slow.wait().unwrap();
        assert!(slow.poll().unwrap());
    }

    #[test]
    fn shutdown_failure_is_reported_without_reissuing_stop() {
        let mut shutdown = Shutdown::Idle;
        shutdown.begin(|| Err("synthetic timeout".into())).unwrap();
        assert_eq!(
            shutdown.wait().unwrap_err().to_string(),
            "synthetic timeout"
        );
        assert!(shutdown.begin(|| Ok(())).is_err());
        assert_eq!(
            shutdown.poll().unwrap_err().to_string(),
            "synthetic timeout"
        );
        assert_eq!(
            shutdown.wait().unwrap_err().to_string(),
            "synthetic timeout"
        );
    }

    #[test]
    fn only_a_running_owned_guest_gets_one_normal_stop() {
        let script = shutdown_script(CHECK);
        assert!(SHUTDOWN_LIMIT >= Duration::from_secs(20 * 60));
        assert!(SHUTDOWN_LIMIT <= Duration::from_secs(30 * 60));
        assert_eq!(script.matches("Stop-VM ").count(), 1);
        assert!(script.contains("if ($vm.State -eq 'Running') {\n    Stop-VM -VM $vm"));
        assert!(script.contains("while ((Get-VM -Id $id -ErrorAction Stop).State -eq 'Stopping')"));
        assert!(script.starts_with(CHECK));
        assert!(script.rfind(CHECK).unwrap() > script.find("Stop-VM ").unwrap());
        assert!(script.find("$vm.State -ne 'Off'").unwrap() > script.rfind(CHECK).unwrap());
        for forbidden in ["-Force", "-TurnOff", "-Save", "Mount-VHD"] {
            assert!(!script.contains(forbidden));
        }
    }

    #[test]
    fn management_has_no_remote_install_path() {
        assert!(!super::OBSERVE.contains("msiexec"));
        assert!(!super::OBSERVE.contains("Start-Process"));
        assert!(super::OBSERVE.contains("-VMId $id"));
        assert!(super::CHECK.contains("$vm.Notes -cne $notes"));
        assert!(super::CHECK.contains("$hdds[0].Path -ne $disk"));
        assert!(super::CHECK.contains("Get-VMNetworkAdapter"));
        assert!(super::SNAPSHOT.contains("$vh.ParentPath -ne $base"));
    }
}
