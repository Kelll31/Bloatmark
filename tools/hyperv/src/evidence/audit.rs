//! Offline cross-check for the two fixed English-language Windows images.
//! This command never mounts a disk, executes a package or contacts a VM.
mod events;
use crate::{
    Result, ensure,
    inputs::{self, Pair, Plan, regular},
    location,
    recovery::{data, small},
    repeat,
};
use bloatmark_packaging::Verification;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use uuid::Uuid;

fn manifest(dir: &Path) -> Result<usize> {
    let list = small(&dir.join("SHA256SUMS"))?;
    let mut names = BTreeSet::new();
    for row in list.lines() {
        let (hash, name) = row.split_once("  ").ok_or("bad evidence ledger")?;
        let (folder, leaf) = name.split_once('/').ok_or("bad evidence path")?;
        ensure(
            matches!(folder, "reports" | "logs")
                && leaf.starts_with(|c: char| c.is_ascii_lowercase())
                && leaf.len() <= 80
                && leaf.matches('.').count() == 1
                && !leaf.ends_with('.')
                && leaf.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-')
                })
                && inputs::hex_digest(hash)
                && names.insert(name),
            "unexpected or repeated evidence name",
        )?;
        let file = dir.join(name);
        regular(&file)?;
        let m = file.metadata()?;
        ensure(
            m.is_file() && m.len() <= 16 * 1024 * 1024 && inputs::sha(&file)? == hash,
            "evidence digest or size mismatch",
        )?;
    }
    for folder in ["logs", "reports"] {
        let sub = dir.join(folder);
        regular(&sub)?;
        for entry in fs::read_dir(sub)? {
            let item = entry?
                .file_name()
                .into_string()
                .map_err(|_| "invalid evidence name")?;
            ensure(
                names.contains(format!("{folder}/{item}").as_str()),
                "file missing from evidence ledger",
            )?;
        }
    }
    Ok(names.len())
}

fn product(root: &Path, pair: &Pair, owner: &str, agent: &str) -> Result<Value> {
    let folder = root.join(pair.name);
    let id = small(&folder.join("created.id"))?;
    let vm = Uuid::parse_str(&id)?;
    ensure(!vm.is_nil() && vm.to_string() == id, "bad VM ID")?;
    let dir = folder.join("evidence");
    let files = manifest(&dir)?;
    let logs = dir.join("logs");
    let reports = dir.join("reports");
    let status = super::validate(&logs, &reports, &pair.a.sha256, &pair.b.sha256)?;
    ensure(status == "passed", "guest did not pass the complete matrix")?;
    super::confirm(
        &data(&logs.join("session.json"))?,
        owner,
        &id,
        agent,
        pair.name,
        &pair.a.sha256,
        &pair.b.sha256,
    )?;
    let matrix: Verification = serde_json::from_str(&small(&reports.join("verification.json"))?)?;
    let mut steps = Vec::new();
    for (log, i) in super::LOGS.into_iter().zip([0, 5, 6, 7, 9]) {
        let step = &matrix.checks[i];
        let code = step.exit_code.ok_or("missing installer return code")?;
        let path = logs.join(log);
        let text = events::decode(&fs::read(&path)?)?;
        let detail = events::check(&text, pair, log, code)
            .map_err(|e| format!("{} {log}: {e}", pair.name))?;
        steps.push(json!({"step":step.id,"log":log,"client_exit":code,"corroborated":detail,"sha256":inputs::sha(&path)?}));
    }
    // The disk receipt is written on the host after the guest ledger is closed.
    let receipt = dir.join("disk-check.json");
    let disk = data(&receipt)?;
    ensure(
        disk["schema_version"] == 1
            && disk["kind"] == pair.name
            && disk["directory_absent"] == true
            && disk["shortcut_absent"] == true
            && disk["project_sha256"]
                .as_str()
                .is_some_and(inputs::hex_digest),
        "missing offline removal or preservation receipt",
    )?;
    if pair.name == "bloatmark" {
        ensure(
            disk["project_sha256"] == small(&reports.join("reviewed.sha256"))?,
            "offline project hash differs",
        )?;
    } else {
        ensure(
            disk["project_sha256"] == inputs::digest(b"Cedar project\r\n")
                && disk["preferences_sha256"] == inputs::digest(b"[Editor]\r\nWrap=1\r\n"),
            "Cedar user files differ",
        )?;
    }
    Ok(
        json!({"kind":pair.name,"vm":id,"baseline":pair.a.sha256,"candidate":pair.b.sha256,
        "guest_files":files,"disk_receipt_sha256":inputs::sha(&receipt)?,"actions":steps}),
    )
}

pub(crate) fn run(pin: &str, owner: &str) -> Result<()> {
    let id = Uuid::parse_str(owner)?;
    ensure(
        id.to_string() == owner && inputs::hex_digest(pin),
        "expected reviewed pin and canonical owner ID",
    )?;
    let location = location(&std::env::current_dir()?, id)?;
    let root = repeat::from_root(&location, id, pin)?.root;
    let stored = data(&root.join("inputs.json"))?;
    let hash = |name: &str| -> Result<String> {
        Ok(stored[name]
            .as_str()
            .filter(|s| inputs::hex_digest(s))
            .ok_or("missing helper hash")?
            .to_owned())
    };
    // Never open MSI paths from the log or from stored JSON. Reinspect only
    // the local paths selected by the controller's fixed fixture sets.
    let plan = Plan {
        media: inputs::ISO_DIGEST,
        agent: hash("agent")?,
        session: hash("session")?,
        controller: hash("controller")?,
        pairs: inputs::fixed_pairs(inputs::Fixtures::previous(&stored["pairs"])?)?,
    };
    ensure(
        plan.pin()? == pin
            && serde_json::to_value(&plan)? == stored
            && small(&root.join("hardware.pin"))? == pin
            && small(&root.join("deployment.started"))? == pin,
        "reviewed trial and package inputs disagree",
    )?;
    let result = data(&root.join("result.json"))?;
    ensure(
        result["schema_version"] == 1
            && result["run_id"] == owner
            && result["passed"] == true
            && result["base_unchanged"] == true
            && plan.pairs.iter().all(|p| result[p.name] == "passed"),
        "controller did not report two successful matrices",
    )?;
    let products = plan
        .pairs
        .iter()
        .map(|p| product(&root, p, owner, &plan.agent))
        .collect::<Result<Vec<_>>>()?;
    ensure(
        products[0]["vm"] != products[1]["vm"],
        "two different VM IDs required",
    )?;
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"schema_version":1,"pin":pin,"owner":owner,"products":products})
        )?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ledger_requires_exact_consistent_members() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        fs::create_dir(dir.join("logs"))?;
        fs::create_dir(dir.join("reports"))?;
        let log = dir.join("logs/install.log");
        let sums = dir.join("SHA256SUMS");
        fs::write(&log, b"example")?;
        let row = format!("{}  logs/install.log\n", inputs::sha(&log)?);
        fs::write(&sums, &row)?;
        assert_eq!(manifest(dir)?, 1);
        for bad in [
            row.repeat(2),
            row.replace("install.log", "../outside"),
            row.replace("install.log", "install.log:stream"),
            String::new(),
        ] {
            fs::write(&sums, bad)?;
            assert!(manifest(dir).is_err());
        }
        fs::write(&sums, row)?;
        fs::write(log, b"modified")?;
        assert!(manifest(dir).is_err());
        Ok(())
    }
}
