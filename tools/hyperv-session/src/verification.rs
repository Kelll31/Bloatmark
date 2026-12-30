//! Each role validates the report chain. In particular the operator reads
//! the verifier's own output and immutable stage files after every reply.
//! No signal alone can advance to an elevated phase.
use crate::{
    files::{self, AGENT, Inputs, Pin, ROOT, io_error, output, report_path},
    protocol::{Kind, Marker, Result, Role, STAGES, Stage, digest},
    session::Journal,
};
use bloatmark_packaging::Verification;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const REPORT_LIMIT: u64 = 1024 * 1024;

fn trace(stage: Stage, suffix: &str) -> PathBuf {
    output(stage.role).join(format!("session-{}.{suffix}", stage.name))
}

fn report(stage: Stage, suffix: &str) -> PathBuf {
    report_path(&format!("{}.{suffix}", stage.name))
}

pub fn fresh() -> Result<()> {
    for stage in STAGES {
        unused(stage)?;
    }
    for file in [
        "verification.json",
        "reader.jsonl",
        "services.sha256",
        "reviewed.sha256",
    ] {
        files::absent(&report_path(file))?;
    }
    for file in [
        "install.log",
        "upgrade.log",
        "repair.log",
        "downgrade.log",
        "uninstall.log",
    ] {
        files::absent(&output(Role::Operator).join(file))?;
    }
    Ok(())
}

pub fn unused(stage: Stage) -> Result<()> {
    for path in [
        report(stage, "started"),
        report(stage, "json"),
        trace(stage, "stdout"),
        trace(stage, "stderr"),
    ] {
        files::absent(&path)?;
    }
    files::absent(&report_path("verification.json"))
}

fn parse(pin: &Pin) -> Result<Verification> {
    serde_json::from_slice(&pin.bytes(REPORT_LIMIT)?).map_err(|_| "invalid verifier JSON".into())
}

#[derive(Default)]
pub struct History {
    pins: Vec<Pin>,
    last: Option<Verification>,
    index: usize,
}

impl History {
    fn fingerprint(&mut self, name: &str) -> Result<()> {
        let pin = Pin::open(report_path(name))?;
        let data = pin.bytes(64)?;
        if !std::str::from_utf8(&data).is_ok_and(digest) {
            return Err(format!("invalid {name}"));
        }
        self.pins.push(pin);
        Ok(())
    }

    pub fn accept(&mut self, role: Role, inputs: &Inputs, stage: Stage) -> Result<()> {
        if STAGES.get(self.index) != Some(&stage) {
            return Err("attempt to skip or replay a verification stage".into());
        }
        let started = Pin::open(report(stage, "started"))?;
        if started.bytes(64)? != inputs.job.candidate_sha256.as_bytes() {
            return Err("wrong MSI in stage marker".into());
        }
        let file = Pin::open(report(stage, "json"))?;
        let result = parse(&file)?;
        stage.check(&inputs.job, self.last.as_ref(), &result)?;
        if role == Role::Operator || stage.role == Role::Reader {
            let stdout = Pin::open(trace(stage, "stdout"))?;
            if parse(&stdout)? != result {
                return Err("verifier stdout disagrees with stage file".into());
            }
            self.pins.push(stdout);
        }
        if self.index == 0 {
            self.fingerprint("services.sha256")?;
        }
        if self.index == 1 && inputs.kind == Kind::Bloatmark {
            self.fingerprint("reviewed.sha256")?;
        }
        if stage == STAGES[5] {
            let final_report = Pin::open(report_path("verification.json"))?;
            if parse(&final_report)? != result {
                return Err("aggregate and residue reports disagree".into());
            }
            self.pins.push(final_report);
        } else {
            files::absent(&report_path("verification.json"))?;
        }
        self.pins.extend([started, file]);
        self.last = Some(result);
        self.index += 1;
        Ok(())
    }
}

pub fn invoke(journal: &mut Journal, marker: &Marker, inputs: &Inputs, stage: Stage) -> Result<()> {
    if journal.role() != stage.role {
        return Err("stage requested by wrong role".into());
    }
    unused(stage)?;
    journal.check(marker, inputs)?;
    journal.note(format!(
        "starting {} {} as {}",
        inputs.kind.name(),
        stage.name,
        stage.role.name()
    ))?;
    let stdout = files::create(&trace(stage, "stdout"))?;
    let stderr = files::create(&trace(stage, "stderr"))?;
    let mut child = Command::new(AGENT)
        .current_dir(ROOT)
        .args(inputs.kind.args(stage))
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            stdout
                .try_clone()
                .map_err(io_error("open verifier stdout"))?,
        ))
        .stderr(Stdio::from(
            stderr
                .try_clone()
                .map_err(io_error("open verifier stderr"))?,
        ))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(io_error("start pinned verifier"))?;
    let pid = child.id();
    // Once an installer may be running, wait for the verifier's own bounded
    // timeout. Never kill a process or start a second copy on a failed log.
    let mut progress = journal.note(format!("{} verifier pid {pid}", stage.name));
    let mut next = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(io_error("wait for verifier"))? {
            break status;
        }
        if next.elapsed().as_secs() >= 15 && progress.is_ok() {
            progress = journal.note(format!("{} verifier pid {pid} still running", stage.name));
            next = std::time::Instant::now();
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    };
    stdout
        .sync_all()
        .and_then(|_| stderr.sync_all())
        .map_err(io_error("flush stage transcript"))?;
    drop((stdout, stderr));
    progress?;
    journal.note(format!("{} verifier pid {pid} exited {status}", stage.name))?;
    if !status.success() {
        return Err(format!(
            "{} failed ({status}), inspect session-{}.stderr and stage report",
            stage.name, stage.name
        ));
    }
    Ok(())
}
