//! Serial orchestration. The backend owns the VM lease, so cleanup must
//! validate it even when the last guest response never arrived.
use crate::{Inspection, Result, config::Job, plan};
#[cfg(any(windows, test))]
use crate::{
    digest,
    evidence::{Evidence, MAX_EVIDENCE},
    incomplete, invalid, timestamp,
};
use serde::{Deserialize, Serialize};
#[cfg(any(windows, test))]
use std::io::Write;
use std::path::Path;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Segment {
    Start,
    AfterInstallRestart,
    AfterLogon,
}

#[derive(Debug)]
pub enum Reply {
    Restart(Segment),
    Finished(Vec<u8>),
}

/// Reservation is a read-only preflight plus an exclusive claim. It cannot
/// change VM state. All operations that may mutate the guest happen later.
pub trait LabBackend {
    fn reserve(&mut self, job: &Job) -> Result<()>;
    fn prepare(&mut self) -> Result<()>;
    fn execute(&mut self, segment: Segment) -> Result<Reply>;
    fn release(&mut self) -> Result<()>;
    fn cancelled(&self) -> bool;
}

#[derive(Debug, Serialize)]
pub struct RunSummary {
    pub schema_version: u32,
    pub kind: String,
    pub attempted: usize,
    pub complete: usize,
    pub results: Vec<Inspection>,
}

pub fn run(recipe: &Path, lab: &Path, repeat: u16, out: &Path) -> Result<RunSummary> {
    run_monitored(recipe, lab, repeat, out, crate::RunControl::default())
}

/// Keep presentation separate from the durable journal. Progress comes from
/// the same Hyper-V calls as the CLI. No reserved VM is freed by the GUI.
pub fn run_monitored(
    recipe: &Path,
    lab: &Path,
    repeat: u16,
    out: &Path,
    control: crate::RunControl,
) -> Result<RunSummary> {
    if control.requested() {
        return Err(crate::incomplete("cancelled before preflight"));
    }
    let schedule = plan(recipe, lab, repeat)?;
    #[cfg(windows)]
    {
        let backend = crate::win::host::HyperV::open(&schedule, control)?;
        drive(schedule, out, backend)
    }
    #[cfg(not(windows))]
    {
        let _ = (schedule, out);
        Err(crate::unavailable(
            "lab run requires Windows x64, Hyper-V and an enrolled VM pool",
        ))
    }
}

#[cfg(any(windows, test))]
fn record(log: &mut std::fs::File, job: &Job, event: &str) -> Result<()> {
    serde_json::to_writer(
        &mut *log,
        &serde_json::json!({
            "utc":timestamp(),"run_id":job.run_id,"event":event,
        }),
    )?;
    log.write_all(b"\n")?;
    log.sync_data()?;
    Ok(())
}

#[cfg(any(windows, test))]
fn diagnostic(log: &mut std::fs::File, job: &Job, error: &crate::LabError) -> Result<()> {
    let (phase, guest_code, installer_exit_code) = match error {
        crate::LabError::Guest {
            phase,
            guest_code,
            installer_exit_code,
            ..
        } => (phase.as_str(), Some(*guest_code), *installer_exit_code),
        _ => ("coordinator", None, None),
    };
    serde_json::to_writer(
        &mut *log,
        &serde_json::json!({
            "utc":timestamp(),"run_id":job.run_id,"event":"diagnostic","phase":phase,
            "error":error.reason(),"code":error.code(),"guest_code":guest_code,"installer_exit_code":installer_exit_code,
        }),
    )?;
    log.write_all(b"\n")?;
    log.sync_data()?;
    Ok(())
}

#[cfg(any(windows, test))]
fn with_lease(
    backend: &mut impl LabBackend,
    job: &Job,
    log: &mut std::fs::File,
    restart: bool,
    out: &Path,
) -> Result<Inspection> {
    record(log, job, "reserving")?;
    let reservation = if backend.cancelled() {
        Err(incomplete("cancelled before reservation"))
    } else {
        backend.reserve(job)
    };
    if let Err(error) = reservation {
        let _ = diagnostic(log, job, &error);
        return Err(error);
    }
    let result = (|| {
        record(log, job, "reserved")?;
        backend.prepare()?;
        let mut segment = Segment::Start;
        loop {
            if backend.cancelled() {
                return Err(incomplete("cancelled"));
            }
            record(
                log,
                job,
                match segment {
                    Segment::Start => "start",
                    Segment::AfterInstallRestart => "resume_after_install_restart",
                    Segment::AfterLogon => "resume_after_logon",
                },
            )?;
            let reply = backend.execute(segment)?;
            match reply {
                Reply::Restart(Segment::AfterInstallRestart)
                    if segment == Segment::Start && restart =>
                {
                    segment = Segment::AfterInstallRestart;
                }
                Reply::Restart(Segment::AfterLogon)
                    if segment
                        == if restart {
                            Segment::AfterInstallRestart
                        } else {
                            Segment::Start
                        } =>
                {
                    segment = Segment::AfterLogon;
                }
                Reply::Finished(raw) if segment == Segment::AfterLogon => {
                    if raw.len() as u64 > MAX_EVIDENCE {
                        return Err(invalid("guest output exceeds limit"));
                    }
                    let evidence: Evidence = serde_json::from_slice(&raw)?;
                    let inspection = evidence.inspect(digest(&raw))?;
                    if inspection.run_id != job.run_id
                        || inspection.pair_id != job.pair_id
                        || inspection.role != job.role
                    {
                        return Err(invalid("guest result does not match the reserved job"));
                    }
                    let mut file =
                        std::fs::File::create_new(out.join(format!("{}.json", job.run_id)))?;
                    file.write_all(&raw)?;
                    file.sync_all()?;
                    record(log, job, "recorded")?;
                    return Ok(inspection);
                }
                _ => {
                    return Err(incomplete(
                        "unexpected guest transition, the installer will not be retried",
                    ));
                }
            }
        }
    })();
    // Never let an earlier guest or journal error short-circuit lease release.
    if let Err(error) = &result {
        let _ = diagnostic(log, job, error);
    }
    if let Err(error) = backend.release() {
        let _ = diagnostic(log, job, &error);
        let _ = record(log, job, "release_failed");
        return Err(incomplete(
            "VM reset failed. Keep the lease quarantined for operator recovery",
        ));
    }
    record(
        log,
        job,
        if result.is_err() {
            "failed_released"
        } else {
            "released"
        },
    )?;
    result
}

#[cfg(any(windows, test))]
fn drive(
    mut schedule: crate::Schedule,
    out: &Path,
    mut backend: impl LabBackend,
) -> Result<RunSummary> {
    if out.exists() {
        return Err(invalid("lab output already exists. Use a new directory"));
    }
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(out)?;
    let mut log = std::fs::File::create_new(out.join("journal.jsonl"))?;
    let run_tag = &digest(format!("{}-{}", timestamp(), std::process::id()).as_bytes())[..12];
    let mut results = Vec::new();
    for job in &mut schedule.jobs {
        job.run_id = format!("r{run_tag}-{}", job.run_id);
        job.pair_id = format!("r{run_tag}-{}", job.pair_id);
        results.push(with_lease(
            &mut backend,
            job,
            &mut log,
            schedule.recipe.scenario == crate::config::Scenario::Reboot,
            out,
        )?);
    }
    Ok(RunSummary {
        schema_version: 1,
        kind: "local".into(),
        attempted: results.len(),
        complete: results.iter().filter(|r| r.status == "complete").count(),
        results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{Recipe, Scenario},
        test_data::{fixture, schedule},
    };
    use std::{cell::RefCell, rc::Rc};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Failure {
        None,
        NoBackend,
        NoSpace,
        Launch,
        Cancel,
        LostAfterStart,
        LostAfterRestart,
        InvalidRestart,
        Reset,
    }
    struct Fake {
        recipe: Recipe,
        job: Option<Job>,
        fault: Failure,
        trace: Rc<RefCell<Vec<String>>>,
        count: u16,
    }
    impl Fake {
        fn note(&self, name: &str) {
            self.trace.borrow_mut().push(name.into());
        }
    }
    impl LabBackend for Fake {
        fn reserve(&mut self, job: &Job) -> Result<()> {
            assert!(self.job.is_none());
            self.note("reserve");
            if self.fault == Failure::NoBackend {
                return Err(crate::unavailable("no hypervisor"));
            }
            self.job = Some(job.clone());
            self.count += 1;
            Ok(())
        }
        fn prepare(&mut self) -> Result<()> {
            self.note("prepare");
            match self.fault {
                Failure::NoSpace => Err(crate::unavailable("no space")),
                Failure::Launch => Err(incomplete("launch failed")),
                _ => Ok(()),
            }
        }
        fn execute(&mut self, segment: Segment) -> Result<Reply> {
            self.note(&format!("{segment:?}"));
            match (segment, self.fault) {
                (Segment::Start, Failure::LostAfterStart)
                | (Segment::AfterLogon, Failure::LostAfterRestart) => {
                    Err(incomplete("connection lost"))
                }
                (Segment::Start, Failure::InvalidRestart) => Ok(Reply::Restart(Segment::Start)),
                (Segment::Start, _) if self.recipe.scenario == Scenario::Reboot => {
                    Ok(Reply::Restart(Segment::AfterInstallRestart))
                }
                (Segment::Start | Segment::AfterInstallRestart, _) => {
                    Ok(Reply::Restart(Segment::AfterLogon))
                }
                (Segment::AfterLogon, _) => {
                    let result =
                        fixture(self.recipe.clone(), self.job.clone().unwrap(), self.count);
                    Ok(Reply::Finished(serde_json::to_vec(&result)?))
                }
            }
        }
        fn cancelled(&self) -> bool {
            self.fault == Failure::Cancel && self.job.is_some()
        }
        fn release(&mut self) -> Result<()> {
            self.note("release");
            assert!(self.job.take().is_some());
            if self.fault == Failure::Reset {
                return Err(incomplete("reset failed"));
            }
            Ok(())
        }
    }

    fn fake(schedule: &crate::Schedule, fault: Failure) -> Fake {
        Fake {
            recipe: schedule.recipe.clone(),
            job: None,
            fault,
            trace: Rc::default(),
            count: 0,
        }
    }

    #[test]
    fn predeclared_pairs_have_distinct_controls_and_reversed_order() {
        let s = schedule("v1", 3);
        assert!(s.dry_run);
        assert_eq!(
            s.jobs.iter().map(|j| j.role.as_str()).collect::<Vec<_>>(),
            [
                "control",
                "experiment",
                "experiment",
                "control",
                "control",
                "experiment"
            ]
        );
        for pair in s.jobs.as_chunks::<2>().0 {
            assert_eq!(pair[0].pair_id, pair[1].pair_id);
            assert_ne!(pair[0].run_id, pair[1].run_id);
        }
        let ids = s
            .jobs
            .iter()
            .map(|j| &j.run_id)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids.len(), 6);
    }

    #[test]
    fn restart_handoff_is_once_per_stage_and_output_is_immutable() {
        let dir = tempfile::tempdir_in(crate::test_target()).unwrap();
        let out = dir.path().join("series");
        let s = schedule("reboot", 1);
        let backend = fake(&s, Failure::None);
        let trace = backend.trace.clone();
        let result = drive(s.clone(), &out, backend).unwrap();
        assert_eq!((result.attempted, result.complete), (2, 2));
        let expected = [
            "reserve",
            "prepare",
            "Start",
            "AfterInstallRestart",
            "AfterLogon",
            "release",
        ];
        assert_eq!(trace.borrow().as_slice(), expected.repeat(2));
        for row in result.results {
            let inspection = crate::inspect(&out.join(format!("{}.json", row.run_id))).unwrap();
            assert_eq!(inspection.evidence_sha256, row.evidence_sha256);
        }
        assert_eq!(
            drive(s.clone(), &out, fake(&s, Failure::None))
                .unwrap_err()
                .code(),
            2
        );
    }

    #[test]
    fn faults_release_only_owned_resources_without_a_second_install() {
        let s = schedule("v1", 1);
        for fault in [
            Failure::NoBackend,
            Failure::NoSpace,
            Failure::Launch,
            Failure::Cancel,
            Failure::LostAfterStart,
            Failure::LostAfterRestart,
            Failure::InvalidRestart,
            Failure::Reset,
        ] {
            let dir = tempfile::tempdir_in(crate::test_target()).unwrap();
            let out = dir.path().join("attempt");
            let backend = fake(&s, fault);
            let trace = backend.trace.clone();
            let error = drive(s.clone(), &out, backend).unwrap_err();
            assert!(matches!(error.code(), 3 | 4), "{fault:?}: {error}");
            let trace = trace.borrow();
            assert!(trace.iter().filter(|v| *v == "Start").count() <= 1);
            assert_eq!(
                trace.iter().filter(|v| *v == "release").count(),
                usize::from(fault != Failure::NoBackend)
            );
            let journal = std::fs::read_to_string(out.join("journal.jsonl")).unwrap();
            assert!(journal.contains("diagnostic"));
            assert_eq!(journal.contains("release_failed"), fault == Failure::Reset);
        }
    }
}
