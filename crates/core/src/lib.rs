//! Portable series contracts. Only the demo parser accepts a loose input file.
//! Local series are assembled from validated guest inspections by the host.
mod budget;
mod metric;
pub mod pilot;
pub mod projection;
mod stats;
pub use budget::*;
pub use metric::*;
pub use stats::*;

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, MapAccess, Visitor},
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid document: {0}")]
    Invalid(String),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported schema version {0} (expected 1)")]
    Version(u32),
}

pub type Result<T> = std::result::Result<T, Error>;
pub fn require(ok: bool, message: impl Into<String>) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(message.into()))
    }
}

pub fn digest(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}
pub fn valid_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
pub fn valid_id(s: &str) -> bool {
    (2..=64).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_' | b'.')
        })
}
pub fn valid_version(s: &str) -> bool {
    s.len() <= 96
        && s.split('.').count() == 3
        && s.split('.')
            .all(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
}

// Measured series must preserve the collector's release channel, including
// in the public projection. Reject free-form build metadata, which could
// expose a host identifier. The synthetic v1 contract stays numeric.
fn valid_collector_version(kind: Kind, s: &str) -> bool {
    if s.len() > 96 {
        return false;
    }
    let Some((version, suffix)) = s.split_once('-') else {
        return valid_version(s);
    };
    let Some((channel, number)) = suffix.split_once('.') else {
        return false;
    };
    kind == Kind::Local
        && valid_version(version)
        && matches!(channel, "alpha" | "beta" | "rc")
        && !number.is_empty()
        && (number == "0" || !number.starts_with('0'))
        && number.bytes().all(|b| b.is_ascii_digit())
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Synthetic,
    Local,
}
impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Synthetic => "synthetic",
            Self::Local => "local",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub os_build: String,
    pub arch: String,
    pub image_sha256: String,
    pub lab_profile: String,
    pub scenario_id: String,
    pub method_id: String,
    pub collector_version: String,
    pub install_scope: String,
    pub channel: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub host_profile: String,
    pub network: String,
    pub login: String,
    pub coverage: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub pair_id: String,
    pub started_utc: String,
    pub elapsed_ms: u64,
    pub experiment_sha256: String,
    pub control_sha256: String,
    pub phases: Vec<String>,
}

/// Aggregates of a single interval. No PID, wall clock or path can enter the graph.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub elapsed_ms: u64,
    pub cpu_bp: u64,
    pub private_ws_bytes: u64,
    pub private_commit_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Trace {
    pub idle: Vec<Point>,
    pub closed: Vec<Point>,
}

impl Trace {
    pub fn validate(&self) -> Result<()> {
        for window in [&self.idle, &self.closed] {
            require(window.len() == 120, "expected 120 one-second intervals")?;
            let mut last = 0;
            for p in window {
                require(
                    matches!(p.elapsed_ms.checked_sub(last), Some(500..=1500))
                        && p.cpu_bp <= 10000
                        && p.private_ws_bytes <= MAX_SAFE as u64
                        && p.private_commit_bytes <= MAX_SAFE as u64,
                    "invalid time series",
                )?;
                last = p.elapsed_ms;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Complete,
    Partial,
    Failed,
}
impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::Failed => "failed",
        }
    }
}

pub type Measurements = BTreeMap<Metric, Option<i64>>;

// BTreeMap's default deserializer silently keeps the last duplicate key.
fn read_metrics<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Measurements, D::Error> {
    struct MetricsVisitor;
    impl<'de> Visitor<'de> for MetricsVisitor {
        type Value = Measurements;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("one value per metric")
        }
        fn visit_map<A: MapAccess<'de>>(
            self,
            mut a: A,
        ) -> std::result::Result<Measurements, A::Error> {
            let mut out = Measurements::new();
            while let Some((key, value)) = a.next_entry()? {
                if out.insert(key, value).is_some() {
                    return Err(de::Error::custom("duplicate metric"));
                }
            }
            Ok(out)
        }
    }
    d.deserialize_map(MetricsVisitor)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Trial {
    pub run_id: String,
    pub baseline_id: String,
    pub status: Status,
    #[serde(deserialize_with = "read_metrics")]
    pub metrics: Measurements,
    pub issues: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub evidence: Option<Evidence>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub trace: Option<Trace>,
}
// A present extension cannot be null. This also keeps the synthetic schema closed.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Series {
    pub schema_version: u32,
    pub kind: Kind,
    pub app_id: String,
    pub version: String,
    pub artifact_sha256: String,
    pub environment: Environment,
    pub runs: Vec<Trial>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub context: Option<Context>,
}

impl Series {
    pub fn parse_demo(bytes: &[u8]) -> Result<Self> {
        require(bytes.len() <= 2 * 1024 * 1024, "series exceeds 2 MiB")?;
        let s: Self = serde_json::from_slice(bytes)?;
        require(
            s.kind == Kind::Synthetic,
            "demo series must be synthetic. Use lab import with paired evidence for measurements",
        )?;
        s.validate()?;
        Ok(s)
    }
    pub fn id(&self) -> String {
        let json = serde_json::to_vec(self).expect("series has only serializable fields");
        format!("{}-{}", self.kind.key(), digest(&json))
    }
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1 {
            return Err(Error::Version(self.schema_version));
        }
        let e = &self.environment;
        let local = self.kind == Kind::Local;
        require(!pilot::reserved(self), "display-only pilot")?;
        require(valid_id(&self.app_id), "app_id")?;
        require(
            valid_version(&self.version)
                && valid_collector_version(self.kind, &e.collector_version),
            "version or collector_version",
        )?;
        require(
            valid_sha(&self.artifact_sha256) && valid_sha(&e.image_sha256),
            "artifact or image SHA-256",
        )?;
        require(
            matches!(e.arch.as_str(), "x86" | "x64" | "arm64")
                && matches!(e.install_scope.as_str(), "machine" | "user"),
            "arch or install_scope",
        )?;
        for (key, v) in [
            ("lab_profile", &e.lab_profile),
            ("scenario_id", &e.scenario_id),
            ("method_id", &e.method_id),
            ("channel", &e.channel),
        ] {
            require(valid_id(v), key)?;
        }
        require(
            valid_id(&e.os_build) || (local && code(&e.os_build)),
            "os_build",
        )?;
        require(
            (1..=256).contains(&self.runs.len()),
            "expected 1–256 trials",
        )?;
        require(
            self.context.is_some() == local,
            "context required only for local evidence",
        )?;
        if let Some(ctx) = &self.context {
            require(
                [&ctx.host_profile, &ctx.network, &ctx.login]
                    .into_iter()
                    .all(|s| code(s))
                    && !ctx.coverage.is_empty()
                    && ctx.coverage.len() <= 256
                    && ctx.coverage.iter().all(|c| code(c)),
                "local context",
            )?;
        }
        let mut ids = BTreeSet::new();
        let mut evidence_ids = BTreeSet::new();
        for r in &self.runs {
            for id in [&r.run_id, &r.baseline_id] {
                require(
                    (if local { code(id) } else { valid_id(id) }) && ids.insert(id),
                    "invalid or reused run/control ID",
                )?;
            }
            require(
                r.evidence.is_some() == local,
                "evidence required only for local trials",
            )?;
            if let Some(trace) = &r.trace {
                require(local, "demo series cannot contain guest samples")?;
                trace.validate()?;
            }
            if let Some(ev) = &r.evidence {
                require(
                    ev.elapsed_ms > 0
                        && ev.elapsed_ms <= 86400000
                        && code(&ev.pair_id)
                        && evidence_ids.insert(&ev.pair_id),
                    "duration or pair ID",
                )?;
                require(
                    ev.started_utc.ends_with('Z')
                        && OffsetDateTime::parse(&ev.started_utc, &Rfc3339).is_ok(),
                    "UTC start time",
                )?;
                for hash in [&ev.experiment_sha256, &ev.control_sha256] {
                    require(
                        valid_sha(hash) && evidence_ids.insert(hash),
                        "missing or duplicate evidence digest",
                    )?;
                }
                require(
                    !ev.phases.is_empty()
                        && ev.phases.len() <= 128
                        && ev.phases.iter().all(|s| code(s)),
                    "phases",
                )?;
            }
            require(
                r.issues.len() <= 256
                    && r.issues.iter().collect::<BTreeSet<_>>().len() == r.issues.len(),
                "duplicate or excessive issues",
            )?;
            for issue in &r.issues {
                require(
                    if local {
                        code(issue)
                    } else {
                        matches!(
                            issue.as_str(),
                            "collector_gap"
                                | "unknown_attribution"
                                | "timeout"
                                | "vm_reset_failed"
                                | "no_window"
                        )
                    },
                    "unknown issue",
                )?;
            }
            require(
                r.metrics.len() == Metric::for_kind(self.kind).count(),
                "wrong metric set",
            )?;
            for k in Metric::for_kind(self.kind) {
                let v = r
                    .metrics
                    .get(&k)
                    .ok_or_else(|| Error::Invalid(format!("missing metric {k}")))?;
                require(
                    v.is_none_or(|x| k.valid(x, local)),
                    format!("out of range {k}"),
                )?;
            }
        }
        Ok(())
    }
}

fn code(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'))
}

pub const DEMO_A: &[u8] = include_bytes!("../../../tests/vectors/v1/examples/v1.json");
pub const DEMO_B: &[u8] = include_bytes!("../../../tests/vectors/v1/examples/v2.json");
pub const DEMO_PLAN: &[u8] = include_bytes!("../../../tests/vectors/v1/examples/plan.json");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collector_versions_preserve_release_channels_only_for_measurements() {
        assert!(valid_collector_version(
            Kind::Local,
            env!("CARGO_PKG_VERSION")
        ));
        assert!(valid_collector_version(Kind::Local, "1.2.3"));
        assert!(valid_collector_version(Kind::Synthetic, "1.2.3"));
        for version in ["0.1.0-alpha.1", "1.0.0-beta.0", "2.0.0-rc.12"] {
            assert!(valid_collector_version(Kind::Local, version));
            assert!(!valid_collector_version(Kind::Synthetic, version));
            assert!(!valid_version(version));
        }
    }

    #[test]
    fn collector_rejects_malformed_or_identifying_suffixes() {
        for bad in [
            "1.2-alpha.1",
            "1.2.3-rc.",
            "1.2.3-beta.01",
            "1.2.3-alpha.1.1",
            "1.2.3+host",
            "1.2.3-alpha.1+host",
            "1.2.3-personal.1",
            "1.2.3-rc.-1",
            "1.2.3-alpha.1/extra",
            "1.2.3-rc.١",
        ] {
            assert!(!valid_collector_version(Kind::Local, bad), "{bad}");
        }
        assert!(!valid_collector_version(
            Kind::Local,
            &format!("1.2.3-rc.{}", "7".repeat(90))
        ));
    }
}
