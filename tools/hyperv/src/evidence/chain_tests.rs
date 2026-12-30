//! Synthetic report fragments exist only under private temporary directories.
//! Exercise the evidence reader without booting a guest or running an MSI.
use super::*;
use std::path::PathBuf;
use tempfile::TempDir;

struct Sample {
    _tmp: TempDir,
    logs: PathBuf,
    reports: PathBuf,
    a: String,
    b: String,
}
impl Sample {
    fn new() -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("bloatmark-evidence-test-")
            .tempdir()?;
        let logs = dir.path().join("logs");
        let reports = dir.path().join("reports");
        fs::create_dir(&logs)?;
        fs::create_dir(&reports)?;
        Ok(Self {
            _tmp: dir,
            logs,
            reports,
            a: "a".repeat(64),
            b: "b".repeat(64),
        })
    }
    fn matrix(&self, n: usize) -> Verification {
        let mut v = Verification::pending(&self.b);
        v.baseline_sha256 = Some(self.a.clone());
        v.status = if n == v.checks.len() {
            "passed"
        } else {
            "incomplete"
        }
        .to_owned();
        for c in v.checks.iter_mut().take(n) {
            c.status = "passed".to_owned();
            c.message = "synthetic test only".to_owned();
            c.exit_code = match c.id.as_str() {
                "upgrade" | "uninstall" | "repair" | "clean_install" => Some(0),
                "reject_downgrade" => Some(1603),
                _ => None,
            }
        }
        v
    }
    fn setup(&self) -> Result<()> {
        for (stage, n) in STAGES {
            fs::write(self.reports.join(format!("{stage}.started")), &self.b)?;
            fs::write(
                self.reports.join(format!("{stage}.json")),
                serde_json::to_vec(&self.matrix(n))?,
            )?;
        }
        fs::write(
            self.reports.join("verification.json"),
            serde_json::to_vec(&self.matrix(12))?,
        )?;
        fs::write(
            self.logs.join("session.json"),
            br#"{"status":"passed","synthetic":true}"#,
        )?;
        for name in LOGS {
            fs::write(self.logs.join(name), "test-only log")?;
        }
        Ok(())
    }
    fn check(&self) -> Result<String> {
        validate(&self.logs, &self.reports, &self.a, &self.b)
    }
}
#[test]
fn no_evidence_or_aborted_session_is_never_passed() -> Result<()> {
    let s = Sample::new()?;
    assert_eq!(s.check()?, "incomplete");
    fs::write(s.logs.join("session.json"), br#"{"status":"failed"}"#)?;
    assert_eq!(s.check()?, "failed");
    s.setup()?;
    fs::write(s.logs.join("session.json"), br#"{"status":"failed"}"#)?;
    assert!(s.check().is_err());
    Ok(())
}
#[test]
fn reject_tampered_markers_or_partial_history_in_every_stage() -> Result<()> {
    let s = Sample::new()?;
    s.setup()?;
    assert_eq!(s.check()?, "passed");
    for (stage, n) in STAGES {
        let mark = s.reports.join(format!("{stage}.started"));
        fs::write(&mark, &s.a)?;
        assert!(s.check().is_err(), "accepted another MSI for {stage}");
        fs::write(&mark, &s.b)?;
        let file = s.reports.join(format!("{stage}.json"));
        let mut v = s.matrix(n);
        v.checks[0].message = "history changed".to_owned();
        fs::write(&file, serde_json::to_vec(&v)?)?;
        assert!(
            s.check().is_err(),
            "accepted a changed prior check at {stage}"
        );
        if n < 12 {
            fs::write(&file, serde_json::to_vec(&s.matrix(n + 1))?)?;
            assert!(s.check().is_err(), "accepted a premature check at {stage}");
        }
        fs::write(&file, serde_json::to_vec(&s.matrix(n))?)?;
    }
    assert_eq!(s.check()?, "passed");
    assert!(validate(&s.logs, &s.reports, &"c".repeat(64), &s.b).is_err());
    assert!(validate(&s.logs, &s.reports, &s.a, &"c".repeat(64)).is_err());
    Ok(())
}
#[test]
fn all_five_nonempty_installer_logs_are_required() -> Result<()> {
    let s = Sample::new()?;
    s.setup()?;
    for name in LOGS {
        let path = s.logs.join(name);
        fs::write(&path, "")?;
        assert!(s.check().is_err(), "accepted an empty {name}");
        fs::write(&path, "test-only log")?;
    }
    assert_eq!(s.check()?, "passed");
    Ok(())
}
#[test]
fn a_reboot_or_a_real_downgrade_cannot_look_successful() -> Result<()> {
    let s = Sample::new()?;
    s.setup()?;
    let f = s.reports.join("verification.json");
    for (i, c) in [
        (0, 3010),
        (5, 1641),
        (6, 1603),
        (7, 0),
        (7, 1618),
        (9, 3010),
    ] {
        let mut v = s.matrix(12);
        v.checks[i].exit_code = Some(c);
        fs::write(&f, serde_json::to_vec(&v)?)?;
        assert!(s.check().is_err(), "accepted MSI exit {c} at {i}");
    }
    let mut v = s.matrix(6);
    v.checks[6].status = "reboot_required".into();
    v.status = "reboot_required".into();
    v.checks[6].exit_code = Some(3010);
    fs::write(&f, serde_json::to_vec(&v)?)?;
    assert_eq!(s.check()?, "reboot_required");
    Ok(())
}
