//! Retrieve a small allow-list of data from a powered-off, read-only child.
//! No VHD contents are loaded as host code.
pub(crate) mod audit;
pub(crate) mod offline;
use crate::{
    Result, ensure,
    inputs::{self, Pair},
    write_new,
};
use bloatmark_packaging::Verification;
use serde_json::Value;
use std::fs;
use std::path::Path;

const STAGES: [(&str, usize); 6] = [
    ("install", 3),
    ("launch", 5),
    ("upgrade", 8),
    ("relaunch", 9),
    ("uninstall", 11),
    ("residue", 12),
];
const LOGS: [&str; 5] = [
    "install.log",
    "repair.log",
    "upgrade.log",
    "downgrade.log",
    "uninstall.log",
];
const LIMIT: u64 = 16 * 1024 * 1024;

/// A missing file fits as well. Nothing is copied for it.
pub(crate) fn fits(path: &Path) -> Result<bool> {
    Ok(!path.try_exists()? || path.symlink_metadata()?.len() <= LIMIT)
}
pub(crate) fn retrieve(from: &Path, to: &Path, file: &str) -> Result<()> {
    let source = from.join(file);
    if !source.try_exists()? {
        return Ok(());
    }
    inputs::regular(&source)?;
    let md = source.metadata()?;
    ensure(
        md.is_file() && md.len() <= LIMIT,
        "unexpected result type or size",
    )?;
    let dst = to.join(file);
    write_new(&dst, &fs::read(&source)?)?;
    Ok(())
}
/// A copy of the account answer file or the one-time passwords must never
/// be retrieved, even for diagnosing a failed Windows setup.
pub(crate) fn ledger(out: &Path) -> Result<()> {
    let mut list = String::new();
    for dir in ["logs", "reports"] {
        let mut files = fs::read_dir(out.join(dir))?.collect::<std::io::Result<Vec<_>>>()?;
        files.sort_by_key(|x| x.file_name());
        for entry in files {
            list.push_str(&format!(
                "{}  {}/{}\n",
                inputs::sha(&entry.path())?,
                dir,
                entry.file_name().to_string_lossy()
            ));
        }
    }
    write_new(&out.join("SHA256SUMS"), list.as_bytes())
}
pub(crate) fn collect(
    drive: &Path,
    out: &Path,
    pair: &Pair,
    owner: &str,
    vm: &str,
    agent: &str,
) -> Result<String> {
    let dir = drive.join(r"ProgramData\BloatmarkLab\verification");
    inputs::regular(&dir)?;
    inputs::regular(out)?;
    let logs = out.join("logs");
    let reports = out.join("reports");
    fs::create_dir(&logs)?;
    fs::create_dir(&reports)?;
    for item in LOGS
        .into_iter()
        .chain(["session.json", "session.jsonl", "bootstrap.log"])
    {
        retrieve(&dir.join("logs"), &logs, item)?;
    }
    for item in [
        "verification.json",
        "reader.jsonl",
        "services.sha256",
        "reviewed.sha256",
    ] {
        retrieve(&dir.join("reports"), &reports, item)?;
    }
    for (stage, _) in STAGES {
        for ext in ["json", "started"] {
            retrieve(&dir.join("reports"), &reports, &format!("{stage}.{ext}"))?;
        }
        let role = if matches!(stage, "install" | "upgrade" | "uninstall") {
            "logs"
        } else {
            "reports"
        };
        for ext in ["stderr", "stdout"] {
            retrieve(
                &dir.join(role),
                &out.join(role),
                &format!("session-{stage}.{ext}"),
            )?;
        }
    }
    ledger(out)?;
    let status = validate(&logs, &reports, &pair.a.sha256, &pair.b.sha256)?;
    if status == "passed" {
        let summary: Value = serde_json::from_slice(&fs::read(logs.join("session.json"))?)?;
        confirm(
            &summary,
            owner,
            vm,
            agent,
            pair.name,
            &pair.a.sha256,
            &pair.b.sha256,
        )?;
        offline::confirm(drive, out, pair.name)?;
    }
    Ok(status)
}

fn confirm(
    v: &Value,
    owner: &str,
    vm: &str,
    agent: &str,
    kind: &str,
    a: &str,
    b: &str,
) -> Result<()> {
    ensure(
        v["schema_version"] == 1
            && v["owner_id"] == owner
            && v["vm_id"] == vm
            && v["kind"] == kind
            && v["agent_sha256"] == agent
            && v["baseline_sha256"] == a
            && v["candidate_sha256"] == b
            && v["stages"] == serde_json::json!(STAGES.map(|e| e.0))
            && v["reader_pid"] != v["operator_pid"]
            && ["reader_pid", "operator_pid", "console"]
                .iter()
                .all(|k| v[k].as_u64().unwrap_or(0) > 0),
        "guest summary belongs to another VM, run, tool or package pair",
    )
}
fn validate(logs: &Path, reports: &Path, baseline: &str, candidate: &str) -> Result<String> {
    let summary = logs.join("session.json");
    let path = reports.join("verification.json");
    if !path.try_exists()? {
        return Ok(if summary.try_exists()? {
            "failed"
        } else {
            "incomplete"
        }
        .to_owned());
    }
    let report: Verification = serde_json::from_slice(&fs::read(path)?)?;
    report.validate(candidate)?;
    ensure(
        report.baseline_sha256.as_deref() == Some(baseline),
        "wrong baseline",
    )?;
    if report.status != "passed" {
        return Ok(report.status);
    }
    let session: Value = serde_json::from_slice(&fs::read(summary)?)?;
    ensure(
        session["status"] == "passed",
        "guest session did not finish normally",
    )?;
    for (stage, count) in STAGES {
        let marker = fs::read(reports.join(format!("{stage}.started")))?;
        ensure(marker == candidate.as_bytes(), "wrong stage identity")?;
        let data = fs::read(reports.join(format!("{stage}.json")))?;
        let prior: Verification = serde_json::from_slice(&data)?;
        prior.validate(candidate)?;
        ensure(
            prior.baseline_sha256.as_deref() == Some(baseline)
                && prior.checks[..count] == report.checks[..count]
                && prior.checks[count..].iter().all(|c| c.status == "pending"),
            "inconsistent stage history",
        )?;
    }
    for log in LOGS {
        ensure(
            fs::metadata(logs.join(log))?.len() > 0,
            "missing Windows Installer evidence",
        )?;
    }
    Ok(report.status)
}

#[cfg(test)]
mod chain_tests;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_the_reviewed_session() {
        let sample = serde_json::json!({"schema_version":1,"owner_id":"owner","vm_id":"vm","agent_sha256":"agent",
          "kind":"cedar","baseline_sha256":"a","candidate_sha256":"b","reader_pid":22,"operator_pid":11,
          "console":1,"stages":STAGES.map(|t|t.0)});
        let ok = |s: &Value| confirm(s, "owner", "vm", "agent", "cedar", "a", "b").is_ok();
        assert!(ok(&sample));
        for key in [
            "schema_version",
            "owner_id",
            "vm_id",
            "agent_sha256",
            "kind",
            "baseline_sha256",
            "candidate_sha256",
            "operator_pid",
            "reader_pid",
            "console",
            "stages",
        ] {
            let mut broken = sample.clone();
            broken[key] = Value::Null;
            assert!(!ok(&broken), "accepted missing {key}");
        }
    }
    #[test]
    fn checks_cover_immutable_prefixes() {
        assert_eq!(STAGES.last().unwrap().1, bloatmark_packaging::MATRIX.len());
        assert!(STAGES.windows(2).all(|p| p[0].1 < p[1].1));
    }
}
