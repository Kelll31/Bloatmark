//! The guest ships observations. Validation, aggregation and attribution happen
//! again on the receiving side. This format has no "verified" input bit.
use crate::{
    Change, Result, Snapshot, Tick, bytes,
    config::{Job, PHASES, Recipe, Scenario, is_id, is_sha},
    diff, digest, incomplete, invalid, summarize,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(crate) const MAX_EVIDENCE: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binding {
    pub job: Job,
    pub recipe: Recipe,
    pub vm_id: String,
    pub owner_id: String,
    pub artifact_sha256: String,
    pub agent_sha256: String,
    pub image_sha256: String,
    pub host_profile: String,
    pub os_build: String,
    pub nonce: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Phase {
    pub name: String,
    pub started_utc: String,
    pub duration_ms: u64,
    pub boot_id: String,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Evidence {
    pub schema_version: u32,
    pub kind: String,
    pub binding: Binding,
    pub started_utc: String,
    pub elapsed_ms: u64,
    pub collector_version: String,
    pub artifact_bytes: u64,
    pub phases: Vec<Phase>,
    pub snapshots: Vec<Snapshot>,
    pub baseline_cpu_bp: Vec<u16>,
    pub first_launch_ms: Option<u64>,
    pub idle: Vec<Tick>,
    pub closed: Vec<Tick>,
    pub helper_started: bool,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Inspection {
    pub schema_version: u32,
    pub kind: String,
    pub run_id: String,
    pub pair_id: String,
    pub role: String,
    pub app_id: String,
    pub version: String,
    pub artifact_sha256: String,
    pub evidence_sha256: String,
    pub image_sha256: String,
    pub os_build: String,
    pub arch: String,
    pub lab_profile: String,
    pub host_profile: String,
    pub scenario_id: String,
    pub method_id: String,
    pub collector_version: String,
    pub install_scope: String,
    pub channel: String,
    pub network: String,
    pub login: String,
    pub started_utc: String,
    pub status: String,
    pub elapsed_ms: u64,
    pub phases: Vec<String>,
    pub coverage: Vec<String>,
    pub issues: Vec<String>,
    pub metrics: BTreeMap<String, Option<i64>>,
}

fn utc(value: &str) -> Result<OffsetDateTime> {
    OffsetDateTime::parse(value, &Rfc3339)
        .ok()
        .filter(|v| v.offset().is_utc())
        .ok_or_else(|| invalid("invalid UTC observation timestamp"))
}

impl Binding {
    pub(crate) fn check(&self) -> Result<()> {
        self.recipe.check()?;
        if !is_id(&self.job.run_id)
            || !is_id(&self.job.pair_id)
            || self.job.run_id != format!("{}-{}", self.job.pair_id, self.job.role)
            || !matches!(self.job.role.as_str(), "experiment" | "control")
            || !is_sha(&self.artifact_sha256)
            || !is_sha(&self.agent_sha256)
            || !is_sha(&self.image_sha256)
            || !is_sha(&self.nonce)
            || !is_id(&self.host_profile)
            || !is_id(&self.os_build)
            || !guid(&self.vm_id)
            || !guid(&self.owner_id)
            || self.vm_id == self.owner_id
        {
            return Err(invalid(
                "invalid private binding, role, identity or SHA-256",
            ));
        }
        Ok(())
    }
}

pub(crate) fn guid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, c)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
        && value.bytes().any(|c| c != b'0' && c != b'-')
}

impl Evidence {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.schema_version != 1
            || self.kind != "local"
            || self.collector_version != env!("CARGO_PKG_VERSION")
        {
            return Err(invalid(
                "unsupported local evidence schema, kind or collector version",
            ));
        }
        self.binding.check()?;
        let started = utc(&self.started_utc)?;
        if self.phases.len() != PHASES.len()
            || self.snapshots.len() != 7
            || self.elapsed_ms == 0
            || self.elapsed_ms > 2_700_000
            || self.artifact_bytes == 0
            || self.artifact_bytes > 256 * 1024 * 1024
            || self.issues.len() > 64
            || !self.issues.iter().all(|issue| is_id(issue))
        {
            return Err(incomplete("incomplete or over-limit lab-v1 evidence"));
        }
        let mut previous = started;
        let mut previous_duration = 0;
        let experiment = self.binding.job.role == "experiment";
        let requested_reboot = self.binding.recipe.scenario == Scenario::Reboot;
        let rejected = experiment && self.binding.recipe.scenario == Scenario::Reject;
        let installed = experiment && !rejected;
        for (phase, expected) in self.phases.iter().zip(PHASES) {
            let when = utc(&phase.started_utc)?;
            if phase.name != expected
                || when < previous
                || phase.duration_ms > self.elapsed_ms
                || !is_sha(&phase.boot_id)
            {
                return Err(invalid("phase order, clock or boot identity mismatch"));
            }
            let minimum = match expected {
                "baseline" => 89_500,
                "idle_open" | "closed" => 149_500,
                "logon" | "residue" => 29_500,
                _ => 0,
            };
            let offset = (when - started).whole_milliseconds();
            let gap = (when - previous).whole_milliseconds() - previous_duration;
            if phase.duration_ms < minimum
                || offset + i128::from(phase.duration_ms) > i128::from(self.elapsed_ms) + 500
                || !(-500..=300_500).contains(&gap)
                || (expected == "install" && phase.duration_ms > 900_000)
                || (!matches!(expected, "install" | "uninstall") && phase.exit_code.is_some())
            {
                return Err(incomplete(
                    "phase duration, gap or exit code outside the lab-v1 protocol",
                ));
            }
            previous_duration = i128::from(phase.duration_ms);
            previous = when;
        }
        if requested_reboot && self.phases[7].boot_id == self.phases[0].boot_id {
            return Err(incomplete("guest boot identity was reused"));
        }
        let expected_exit = if !experiment {
            None
        } else if rejected {
            Some(42)
        } else if requested_reboot {
            Some(3010)
        } else {
            Some(0)
        };
        if self.phases[2].exit_code != expected_exit
            || self.phases[8].exit_code != installed.then_some(0)
            || self.first_launch_ms.is_some() != installed
            || self
                .first_launch_ms
                .is_some_and(|ms| ms > 120_000 || ms > self.phases[3].duration_ms)
        {
            return Err(incomplete("unexpected installer result or readiness event"));
        }
        for (index, phase) in self.phases.iter().enumerate().skip(1) {
            let must_change = index == 7 || (index == 3 && requested_reboot);
            if must_change == (self.phases[index - 1].boot_id == phase.boot_id) {
                return Err(incomplete("unexpected restart or replayed guest stage"));
            }
        }
        let mut previous = started;
        for (number, snapshot) in self.snapshots.iter().enumerate() {
            let when = utc(&snapshot.utc)?;
            let index = [1, 2, 3, 6, 7, 8, 9][number];
            let phase = &self.phases[index];
            let offset = (when - utc(&phase.started_utc)?).whole_milliseconds();
            let upper = if number == 1 && requested_reboot {
                300_500
            } else {
                500
            };
            // The snapshot clock is recorded at the beginning of each scan.
            // A valid S0 cannot precede baseline collection, and an S2 must
            // already reflect the measured readiness event.
            let minimum_offset = match number {
                0 => 89_500,
                2 => i128::from(self.first_launch_ms.unwrap_or(0)) - 500,
                3 => 149_500,
                4 | 6 => 29_500,
                _ => -500,
            };
            if snapshot.number as usize != number
                || when < previous
                || offset < minimum_offset
                || offset > i128::from(phase.duration_ms) + upper
            {
                return Err(invalid("invalid snapshot order or timestamp"));
            }
            previous = when;
            snapshot.check()?;
        }
        if !self.snapshots[0].entries.is_empty() || !self.snapshots[0].issues.is_empty() {
            return Err(incomplete("Cedar baseline is not clean"));
        }
        if self.baseline_cpu_bp.len() != 60 || self.baseline_cpu_bp.iter().any(|v| *v > 10000) {
            return Err(incomplete("incomplete baseline CPU series"));
        }
        if self.idle.len() != 121 || self.closed.len() != 121 {
            return Err(incomplete(
                "expected 120 one-second observations plus a baseline tick",
            ));
        }
        for (phase_index, ticks) in [(4, &self.idle), (6, &self.closed)] {
            let phase = &self.phases[phase_index];
            let phase_start = utc(&phase.started_utc)?;
            let origin = utc(&ticks[0].utc)?;
            if (origin - phase_start).whole_milliseconds() < 29_500
                || ticks[0].offset_ms > 500
                || ticks[120].offset_ms.abs_diff(120_000) > 1500
            {
                return Err(incomplete(
                    "invalid stabilization or process observation window",
                ));
            }
            let mut last_utc = None;
            for tick in ticks {
                let when = utc(&tick.utc)?;
                if let Some(previous) = last_utc.replace(when)
                    && !(500..=1500).contains(&(when - previous).whole_milliseconds())
                {
                    return Err(incomplete("gap or repetition in UTC observations"));
                }
                let error = (when - origin).whole_milliseconds() - i128::from(tick.offset_ms);
                if error.abs() > 1000
                    || (when - phase_start).whole_milliseconds()
                        > i128::from(phase.duration_ms) + 500
                    || tick.processes.len() > 256
                    || tick.issues.len() > 32
                    || tick.processes.iter().any(|process| {
                        process.key.boot_id != phase.boot_id
                            || process.key.started_100ns == 0
                            || !is_id(&process.reason)
                    })
                {
                    return Err(invalid("invalid process observation identity or clock"));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn inspect(&self, evidence_sha256: String) -> Result<Inspection> {
        self.validate()?;
        let binding = &self.binding;
        let recipe = &binding.recipe;
        let installed = binding.job.role == "experiment" && recipe.scenario != Scenario::Reject;
        let mut issues = self.issues.clone();
        let mut metrics = BTreeMap::<String, Option<i64>>::new();
        let mut set = |name: &str, value: Option<u64>| {
            metrics.insert(name.into(), value.and_then(|v| v.try_into().ok()));
        };
        set("download_bytes", installed.then_some(self.artifact_bytes));
        set("first_launch_ms", self.first_launch_ms);
        let s = &self.snapshots;
        if s.iter().any(Snapshot::has_coverage_gap) {
            issues.push("snapshot_gap".into());
        }
        let program = &["app", "shortcut", "startup"];
        let delta = |from: usize, to: usize, categories: &[&str]| {
            s[to]
                .allocated(categories)
                .ok()?
                .checked_sub(s[from].allocated(categories).ok()?)
        };
        set("installed_allocated_bytes", delta(0, 1, program));
        set("residual_program_bytes", delta(0, 6, program));
        set("residual_user_bytes", delta(0, 6, &["profile"]));
        // No whole-volume ETW attribution is inferred from Cedar's own roots.
        set("residual_unclassified_bytes", None);
        set("services_added", None);
        let count = |index: usize| {
            s[index]
                .entries
                .iter()
                .filter(|entry| entry.category == "startup")
                .count() as u64
        };
        let autoruns = if !s[0].has_coverage_gap() && !s[1].has_coverage_gap() {
            count(1).checked_sub(count(0))
        } else {
            None
        };
        set("autoruns_added", autoruns);
        if installed
            && (autoruns != Some(u64::from(recipe.version == "1.1.0"))
                || self.helper_started != (recipe.version == "1.1.0"))
        {
            issues.push("helper_mismatch".into());
        }
        if installed {
            let has =
                |index: usize, path: &str| s[index].entries.iter().any(|entry| entry.path == path);
            if !has(1, "shortcut/Bloatmark Cedar.lnk")
                || !has(2, "profile/preferences.ini")
                || has(5, "app/Cedar.exe")
                || has(6, "app/Cedar.exe")
                || has(6, "shortcut/Bloatmark Cedar.lnk")
                || has(6, "startup/Bloatmark Cedar Helper.lnk")
                || !has(6, "profile/project.txt")
                || has(6, "app/leftover.bin") != (recipe.version == "1.1.0")
            {
                issues.push("cedar_state_mismatch".into());
            }
        }
        if installed
            && !s[1].entries.iter().any(|entry| {
                entry.path == "app/Cedar.exe"
                    && entry.sha256.as_deref() == Some(binding.artifact_sha256.as_str())
            })
        {
            issues.push("source_or_payload_mismatch".into());
        }
        if !installed && s.iter().any(|snap| !snap.entries.is_empty()) {
            issues.push("unexpected_cedar_state".into());
        }
        for (prefix, ticks) in [("idle", &self.idle), ("closed", &self.closed)] {
            let has_subject = prefix == "idle" && installed;
            let missing = ticks.iter().any(|t| {
                t.processes
                    .iter()
                    .any(|p| !p.exited && p.attribution == "direct")
                    != has_subject
            });
            let summary = if missing || (has_subject && recipe.scenario == Scenario::Unattributed) {
                None
            } else {
                summarize(ticks, 4).ok()
            };
            if summary.is_none() {
                issues.push(format!("{prefix}_gap"));
            }
            for (name, value) in [
                (
                    "private_commit_bytes",
                    summary.as_ref().map(|s| s.private_commit_bytes),
                ),
                (
                    "private_ws_bytes",
                    summary.as_ref().map(|s| s.private_ws_bytes),
                ),
                ("cpu_bp", summary.as_ref().map(|s| s.cpu_bp)),
                ("read_bytes", summary.as_ref().map(|s| s.read_bytes)),
                ("write_bytes", summary.as_ref().map(|s| s.write_bytes)),
            ] {
                set(&format!("{prefix}_{name}"), value);
            }
        }
        if recipe.scenario == Scenario::Unattributed && installed {
            issues.push("unknown_attribution".into());
        }
        if recipe.scenario == Scenario::Reject && binding.job.role == "experiment" {
            issues.push("expected_refusal".into());
        }
        issues.sort();
        issues.dedup();
        let status = if issues.is_empty() {
            "complete"
        } else if issues.iter().any(|s| s == "expected_refusal") {
            "failed"
        } else {
            "partial"
        };
        Ok(Inspection {
            schema_version: 1,
            kind: "local".into(),
            run_id: binding.job.run_id.clone(),
            pair_id: binding.job.pair_id.clone(),
            role: binding.job.role.clone(),
            app_id: recipe.app_id.clone(),
            version: recipe.version.clone(),
            artifact_sha256: binding.artifact_sha256.clone(),
            evidence_sha256,
            image_sha256: binding.image_sha256.clone(),
            os_build: binding.os_build.clone(),
            arch: "x64".into(),
            lab_profile: "win11-x64-v1".into(),
            host_profile: binding.host_profile.clone(),
            scenario_id: recipe.scenario.id().into(),
            method_id: "lab-v1".into(),
            collector_version: self.collector_version.clone(),
            install_scope: recipe.install_scope.clone(),
            channel: recipe.channel.clone(),
            network: "offline".into(),
            login: "interactive".into(),
            started_utc: self.started_utc.clone(),
            status: status.into(),
            elapsed_ms: self.elapsed_ms,
            phases: self.phases.iter().map(|p| p.name.clone()).collect(),
            coverage: vec![
                "cedar_owned_files".into(),
                "cedar_hkcu_32_64".into(),
                "cedar_start_menu".into(),
                "cedar_startup".into(),
                "direct_process_handles".into(),
                "no_etw".into(),
                "no_general_services_or_tasks".into(),
            ],
            issues,
            metrics,
        })
    }
}

pub fn inspect(path: &Path) -> Result<Inspection> {
    let raw = bytes(path, MAX_EVIDENCE)?;
    serde_json::from_slice::<Evidence>(&raw)?.inspect(digest(&raw))
}

pub fn changes(path: &Path, before: u8, after: u8) -> Result<Vec<Change>> {
    if before >= after || after > 6 {
        return Err(invalid(
            "expected two increasing snapshots in S0 through S6",
        ));
    }
    let evidence: Evidence = serde_json::from_slice(&bytes(path, MAX_EVIDENCE)?)?;
    evidence.validate()?;
    diff(
        &evidence.snapshots[before as usize],
        &evidence.snapshots[after as usize],
    )
}

/// Read one immutable buffer for both Studio layers and the inspection.
pub fn inspect_layers(path: &Path) -> Result<(Inspection, Vec<Change>, Vec<Change>)> {
    let raw = bytes(path, MAX_EVIDENCE)?;
    let document: Evidence = serde_json::from_slice(&raw)?;
    let inspection = document.inspect(digest(&raw))?;
    let snapshots = &document.snapshots;
    Ok((
        inspection,
        diff(&snapshots[0], &snapshots[1])?,
        diff(&snapshots[1], &snapshots[2])?,
    ))
}
