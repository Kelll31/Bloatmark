//! Display-only projection of a reviewed, fixed 7-Zip MSI comparison.
//! These are first launches on fresh machines. There are no empty controls,
//! post-logon observations or closed-window samples in this pilot.
//! Nothing here accepts a runtime file, job, installer or guest evidence.
use crate::{
    Kind, Metric, Result, Series, Status, digest,
    projection::{PublicSeries, PublicTrial},
    require, valid_sha,
};
use bloatmark_i18n::Lang;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub const APP_ID: &str = "7zip.7zip";
pub const METHOD: &str = "seven-msi-pilot-v1";
/// The comparison covers first launches after clean installs. A rejected
/// idle window leaves its five metrics visible but without a value.
pub const METRICS: [Metric; 8] = [
    Metric::Download,
    Metric::Installed,
    Metric::Launch,
    Metric::Resident,
    Metric::Commit,
    Metric::Cpu,
    Metric::Read,
    Metric::Write,
];

/// Keep the measurement protocol identical in native and offline reports.
pub fn definition(metric: Metric, lang: Lang) -> &'static str {
    lang.t(match metric {
        Metric::Download => "report_pilot_download",
        Metric::Installed => "report_pilot_install",
        Metric::Launch => "report_pilot_launch",
        Metric::Resident => "report_pilot_resident",
        Metric::Commit => "report_pilot_commit",
        Metric::Cpu => "report_pilot_cpu",
        Metric::Read | Metric::Write => "report_pilot_io",
        _ => "report_pilot_omitted",
    })
}

/// At n=3 the median alone can hide a long first launch. Show the full
/// observed interval beside it, using the active baseline in both readers.
pub fn launch_ranges(c: &crate::Comparison, lang: Lang) -> Option<String> {
    if !c.display_only || !c.compatible {
        return None;
    }
    let r = c.metrics.get(&Metric::Launch)?;
    let ms = lang.t("report_ms");
    Some(format!(
        "{} · A {}–{}{ms} · B {}–{}{ms}",
        Metric::Launch.title(lang),
        r.base.min?,
        r.base.max?,
        r.candidate.min?,
        r.candidate.max?,
    ))
}

const PROFILE: &str = "win11-eval-x64-4vcpu-8gib-offline-clean-7zfm-30s-120s-v1";
const SCENARIO: &str = "seven-clean-first-window-v1";
const COLLECTOR: &str = "0.1.0"; // The guest session's version, independent of the reader.
const DATA: &[u8] = include_bytes!("pilot/7zip.json");
const PIN: &str = include_str!("pilot/7zip.sha256");

const MSI: [(&str, &str, i64); 2] = [
    (
        "26.06",
        "6dc822569e777d9a3ecd5ffcbc22b55600af87e6c5d9810a64e8566cf5a4af9f",
        2_003_456,
    ),
    (
        "26.07",
        "0b3eed0aafd44d1a22052d84f487ab563fc05ba46260c3181436f2b9f4c3b82b",
        2_006_528,
    ),
];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema_version: u32,
    method: String,
    profile: String,
    date: String,
    versions: [Release; 2],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Release {
    version: String,
    msi_sha256: String,
    download_bytes: i64,
    runs: [Observation; 3],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    pair: u8,
    installed_allocated_bytes: i64,
    first_launch_us: i64,
    idle_cpu_bp: Option<i64>,
    idle_private_commit_bytes: Option<i64>,
    idle_private_ws_bytes: Option<i64>,
    idle_read_bytes: Option<i64>,
    idle_write_bytes: Option<i64>,
}

impl Observation {
    fn trial(self, pair: usize, download: i64) -> Result<PublicTrial> {
        require(
            usize::from(self.pair) == pair
                && (1..=100_i64 << 30).contains(&self.installed_allocated_bytes)
                && (1..61_000_000).contains(&self.first_launch_us),
            "invalid pilot ordinal, allocation or readiness time",
        )?;
        let idle = [
            (Metric::Cpu, self.idle_cpu_bp),
            (Metric::Commit, self.idle_private_commit_bytes),
            (Metric::Resident, self.idle_private_ws_bytes),
            (Metric::Read, self.idle_read_bytes),
            (Metric::Write, self.idle_write_bytes),
        ];
        // A rejected window invalidates all five counters together. It cannot
        // discard separately recorded MSI, file allocation or launch timings.
        require(
            idle.iter().all(|(_, v)| v.is_none())
                || idle
                    .iter()
                    .all(|(m, v)| v.is_some_and(|x| m.valid(x, true)))
                    && self.idle_private_commit_bytes.is_some_and(|v| v > 0)
                    && self
                        .idle_private_ws_bytes
                        .is_some_and(|v| (1..=8_i64 << 30).contains(&v)),
            "incomplete or invalid pilot idle window",
        )?;
        let mut metrics: crate::Measurements = Metric::ALL.into_iter().map(|m| (m, None)).collect();
        metrics.extend([
            (Metric::Download, Some(download)),
            (Metric::Installed, Some(self.installed_allocated_bytes)),
            (Metric::Launch, Some((self.first_launch_us + 500) / 1000)),
        ]);
        metrics.extend(idle);
        Ok(PublicTrial {
            status: Status::Complete,
            metrics,
            quality_issue: false,
            trace: None,
        })
    }
}

impl Release {
    fn project(self, which: usize, date: &str) -> Result<PublicSeries> {
        require(
            (
                self.version.as_str(),
                self.msi_sha256.as_str(),
                self.download_bytes,
            ) == MSI[which],
            "unexpected pilot version, artifact or byte length",
        )?;
        let trials = self
            .runs
            .into_iter()
            .enumerate()
            .map(|(i, r)| r.trial(i + 1, self.download_bytes))
            .collect::<Result<_>>()?;
        Ok(PublicSeries {
            schema_version: 1,
            kind: Kind::Local,
            app_id: APP_ID.into(),
            version: self.version,
            artifact_sha256: self.msi_sha256,
            profile_sha256: digest(PROFILE.as_bytes()),
            method_id: METHOD.into(),
            scenario_id: SCENARIO.into(),
            arch: "x64".into(),
            collector_version: COLLECTOR.into(),
            install_scope: "machine".into(),
            channel: "offline-msi".into(),
            date: Some(date.into()),
            trials,
        })
    }
}

struct Embedded {
    rows: [PublicSeries; 2],
    views: [Series; 2],
}

impl Embedded {
    fn load(bytes: &[u8], checksum: &str) -> Result<Option<Self>> {
        let hash = checksum.strip_suffix('\n').unwrap_or(checksum);
        require(
            bytes.len() <= 16 * 1024 && valid_sha(hash) && digest(bytes) == hash,
            "pilot digest or size mismatch",
        )?;
        if bytes == b"null\n" || bytes == b"null" {
            return Ok(None);
        }
        let doc: Document = serde_json::from_slice(bytes)?;
        // Typed deserialization rejects duplicates. Also require an explicit
        // key for each nullable counter and objects, never positional arrays.
        require(
            serde_json::to_value(&doc)? == serde_json::from_slice::<serde_json::Value>(bytes)?,
            "unexpected pilot document shape",
        )?;
        require(
            doc.schema_version == 1
                && doc.method == METHOD
                && doc.profile == PROFILE
                && doc.date.len() == 10
                && OffsetDateTime::parse(&format!("{}T00:00:00Z", doc.date), &Rfc3339).is_ok(),
            "invalid pilot method, profile or date",
        )?;
        let [a, b] = doc.versions;
        let rows = [a.project(0, &doc.date)?, b.project(1, &doc.date)?];
        let views = rows.each_ref().map(PublicSeries::view);
        Ok(Some(Self { rows, views }))
    }
}

static EMBEDDED: LazyLock<Option<Embedded>> =
    LazyLock::new(|| Embedded::load(DATA, PIN).ok().flatten());

/// Only a complete, pinned projection can replace an unavailable pilot.
pub fn seven_zip() -> Option<&'static [PublicSeries; 2]> {
    EMBEDDED.as_ref().map(|e| &e.rows)
}

/// Exact equality includes the observation values, quality and metadata.
pub fn is_pilot(p: &PublicSeries) -> bool {
    p.method_id == METHOD && p.app_id == APP_ID && seven_zip().is_some_and(|rows| rows.contains(p))
}

/// The engine's temporary views intentionally lack evidence and cannot pass
/// the local-series importer. Their entire contents must match the bundle.
pub fn is_view(s: &Series) -> bool {
    s.environment.method_id == METHOD
        && s.app_id == APP_ID
        && EMBEDDED.as_ref().is_some_and(|data| data.views.contains(s))
}

pub(crate) fn reserved(s: &Series) -> bool {
    reserved_identity(
        &s.app_id,
        &s.environment.method_id,
        &s.environment.scenario_id,
        &s.artifact_sha256,
    )
}

pub(crate) fn reserved_identity(app: &str, method: &str, scenario: &str, artifact: &str) -> bool {
    app == APP_ID
        || method == METHOD
        || scenario == SCENARIO
        || MSI.iter().any(|(_, hash, _)| artifact == *hash)
}

#[cfg(test)]
mod tests;
