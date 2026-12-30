use crate::{Failure, Result, files};
use bloatmark_core::{
    Context, Environment, Evidence, Kind, Metric, Point, Series, Status, Trace, Trial,
};
use bloatmark_lab::{self as lab, Inspection};
use bloatmark_storage::{ArtifactStore, Objects};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(serde::Deserialize)]
struct Raw {
    binding: RawBinding,
    idle: Vec<lab::Tick>,
    closed: Vec<lab::Tick>,
}
#[derive(serde::Deserialize)]
struct RawBinding {
    vm_id: String,
    nonce: String,
    owner_id: String,
    agent_sha256: String,
}

fn time_series(ticks: &[lab::Tick]) -> Option<Vec<Point>> {
    let first = ticks.first()?.offset_ms;
    lab::summarize(ticks, 4).ok()?;
    ticks
        .windows(2)
        .map(|pair| {
            let t = lab::summarize(pair, 4).ok()?;
            Some(Point {
                elapsed_ms: pair[1].offset_ms.checked_sub(first)?,
                cpu_bp: t.cpu_bp,
                private_ws_bytes: t.private_ws_bytes,
                private_commit_bytes: t.private_commit_bytes,
            })
        })
        .collect()
}

fn environment(s: &Inspection) -> Environment {
    Environment {
        os_build: s.os_build.clone(),
        arch: s.arch.clone(),
        image_sha256: s.image_sha256.clone(),
        lab_profile: s.lab_profile.clone(),
        scenario_id: s.scenario_id.clone(),
        method_id: s.method_id.clone(),
        collector_version: s.collector_version.clone(),
        install_scope: s.install_scope.clone(),
        channel: s.channel.clone(),
    }
}
fn context(s: &Inspection) -> Context {
    Context {
        host_profile: s.host_profile.clone(),
        network: s.network.clone(),
        login: s.login.clone(),
        coverage: s.coverage.clone(),
    }
}

// The experiment and control must both be raw guest envelopes. A flat JSON
// series, even with kind changed to local, never crosses this boundary.
pub fn ingest(files_in: &[PathBuf], vault: &Objects) -> Result<Series> {
    if files_in.len() > 512 || !files_in.len().is_multiple_of(2) {
        return Err(Failure::input(
            "expected one experiment and one control per pair",
        ));
    }
    let mut groups = BTreeMap::new();
    let mut machines = BTreeSet::new();
    let mut nonces = BTreeSet::new();
    let mut origin = None;
    let mut traces = BTreeMap::new();
    let mut series: Option<Series> = None;
    for path in files_in {
        let s = lab::inspect(path)?;
        if s.kind != "local"
            || s.schema_version != 1
            || !matches!(s.role.as_str(), "control" | "experiment")
        {
            return Err(Failure::input("invalid guest observation"));
        }
        let env = environment(&s);
        let ctx = context(&s);
        if let Some(first) = &series {
            if env != first.environment
                || first.context.as_ref() != Some(&ctx)
                || first.app_id != s.app_id
                || first.version != s.version
                || first.artifact_sha256 != s.artifact_sha256
            {
                return Err(Failure::incomplete(
                    "pairs differ in product, artifact, coverage or environment",
                ));
            }
        } else {
            series = Some(Series {
                schema_version: 1,
                kind: Kind::Local,
                app_id: s.app_id.clone(),
                version: s.version.clone(),
                artifact_sha256: s.artifact_sha256.clone(),
                environment: env,
                context: Some(ctx),
                runs: vec![],
            });
        }
        let bytes = files::read(path, 16 << 20)?;
        let raw: Raw = serde_json::from_slice(&bytes)?;
        let binding = raw.binding;
        if !machines.insert(binding.vm_id.to_ascii_lowercase()) || !nonces.insert(binding.nonce) {
            return Err(Failure::incomplete("reused VM or guest nonce"));
        }
        let identity = (binding.owner_id.to_ascii_lowercase(), binding.agent_sha256);
        if origin.as_ref().is_some_and(|first| first != &identity) {
            return Err(Failure::incomplete(
                "agent or lab owner changed within series",
            ));
        }
        origin = Some(identity);
        if s.role == "experiment"
            && let (Some(idle), Some(closed)) = (time_series(&raw.idle), time_series(&raw.closed))
        {
            traces.insert(s.pair_id.clone(), Trace { idle, closed });
        }
        vault.put(&s.evidence_sha256, &bytes)?;
        let group = groups
            .entry(s.pair_id.clone())
            .or_insert_with(BTreeMap::new);
        if group.insert(s.role.clone(), s).is_some() {
            return Err(Failure::incomplete("duplicate role within pair"));
        }
    }
    let mut series = series.ok_or_else(|| Failure::input("no evidence"))?;
    for (pair_id, mut group) in groups {
        let a = group
            .remove("experiment")
            .ok_or_else(|| Failure::incomplete("missing experiment"))?;
        let b = group
            .remove("control")
            .ok_or_else(|| Failure::incomplete("missing control"))?;
        let mut issues = a.issues;
        issues.extend(b.issues.into_iter().map(|issue| format!("control_{issue}")));
        if a.phases != b.phases {
            issues.push("mismatched_phases".into())
        }
        let status = match (a.status.as_str(), b.status.as_str()) {
            ("complete", "complete") if issues.is_empty() => Status::Complete,
            ("failed", _) | (_, "failed") => Status::Failed,
            _ => Status::Partial,
        };
        let metrics = Metric::ALL
            .into_iter()
            .map(|m| {
                a.metrics
                    .get(m.key())
                    .map(|v| (m, *v))
                    .ok_or_else(|| Failure::input("incomplete collector contract"))
            })
            .collect::<Result<_>>()?;
        series.runs.push(Trial {
            trace: traces.remove(&pair_id),
            run_id: a.run_id,
            baseline_id: b.run_id,
            status,
            metrics,
            issues,
            evidence: Some(Evidence {
                pair_id,
                started_utc: a.started_utc,
                elapsed_ms: a.elapsed_ms,
                experiment_sha256: a.evidence_sha256,
                control_sha256: b.evidence_sha256,
                phases: a.phases,
            }),
        });
    }
    series.validate()?;
    Ok(series)
}
