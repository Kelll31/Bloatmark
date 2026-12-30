//! The only shape accepted by the static index. It has no path, actor, process,
//! registry, free-form label, external URL or arbitrary extension fields.
use super::*;
use serde::{Deserialize, Serialize};

pub trait Publisher {
    fn project(&self, series: &Series) -> Result<PublicSeries>;
}
pub struct Catalog;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PublicSeries {
    pub schema_version: u32,
    pub kind: Kind,
    pub app_id: String,
    pub version: String,
    pub artifact_sha256: String,
    pub profile_sha256: String,
    pub method_id: String,
    pub scenario_id: String,
    pub arch: String,
    pub collector_version: String,
    pub install_scope: String,
    pub channel: String,
    pub date: Option<String>,
    pub trials: Vec<PublicTrial>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PublicTrial {
    pub status: Status,
    #[serde(deserialize_with = "read_metrics")]
    pub metrics: Measurements,
    pub quality_issue: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<Trace>,
}

impl Publisher for Catalog {
    fn project(&self, s: &Series) -> Result<PublicSeries> {
        s.validate()?;
        let e = &s.environment;
        let profile_sha256 = digest(&serde_json::to_vec(&(e, &s.context))?);
        let date = s
            .runs
            .iter()
            .filter_map(|r| r.evidence.as_ref())
            .map(|ev| ev.started_utc[..10].to_string())
            .max();
        let representative = s
            .runs
            .iter()
            .position(|t| t.trace.is_some() && t.status == Status::Complete && t.issues.is_empty());
        let data = PublicSeries {
            schema_version: 1,
            kind: s.kind,
            app_id: s.app_id.clone(),
            version: s.version.clone(),
            artifact_sha256: s.artifact_sha256.clone(),
            profile_sha256,
            method_id: e.method_id.clone(),
            scenario_id: e.scenario_id.clone(),
            arch: e.arch.clone(),
            collector_version: e.collector_version.clone(),
            install_scope: e.install_scope.clone(),
            channel: e.channel.clone(),
            date,
            trials: s
                .runs
                .iter()
                .enumerate()
                .map(|(i, r)| PublicTrial {
                    trace: if representative == Some(i) {
                        r.trace.clone()
                    } else {
                        None
                    },
                    status: r.status,
                    metrics: r.metrics.clone(),
                    quality_issue: !r.issues.is_empty(),
                })
                .collect(),
        };
        data.validate()?;
        Ok(data)
    }
}

impl PublicSeries {
    pub fn id(&self) -> String {
        digest(&serde_json::to_vec(self).expect("serializable projection"))
    }
    pub fn validate(&self) -> Result<()> {
        require(self.schema_version == 1, "unsupported public schema")?;
        require(
            !pilot::reserved_identity(
                &self.app_id,
                &self.method_id,
                &self.scenario_id,
                &self.artifact_sha256,
            ),
            "display-only pilot",
        )?;
        // Product metadata must be onboarded explicitly before export.
        require(
            matches!(
                (self.kind, self.app_id.as_str()),
                (Kind::Synthetic, "demo.cedar") | (Kind::Local, "lab.cedar")
            ),
            "product is not in the public allowlist",
        )?;
        require(
            valid_version(&self.version)
                && valid_sha(&self.artifact_sha256)
                && valid_sha(&self.profile_sha256),
            "public identity",
        )?;
        require(
            self.method_id == "lab-v1"
                && matches!(
                    (self.kind, self.scenario_id.as_str()),
                    (Kind::Synthetic, "idle-closedoc-v1")
                        | (
                            Kind::Local,
                            "cedar-normal-v1"
                                | "cedar-reboot-v1"
                                | "cedar-reject-v1"
                                | "cedar-unattributed-v1"
                        )
                )
                && self.channel == "offline-exe"
                && matches!(self.arch.as_str(), "x64" | "arm64" | "x86")
                && matches!(self.install_scope.as_str(), "user" | "machine")
                && valid_collector_version(self.kind, &self.collector_version),
            "unsupported method or profile",
        )?;
        match (self.kind, &self.date) {
            (Kind::Synthetic, None) => {}
            (Kind::Local, Some(d))
                if d.len() == 10
                    && OffsetDateTime::parse(&format!("{d}T00:00:00Z"), &Rfc3339).is_ok() => {}
            _ => return Err(Error::Invalid("public date".into())),
        }
        require((1..=256).contains(&self.trials.len()), "public trial count")?;
        let mut observed = false;
        for t in &self.trials {
            if let Some(trace) = &t.trace {
                require(
                    !observed
                        && self.kind == Kind::Local
                        && t.status == Status::Complete
                        && !t.quality_issue,
                    "invalid trace provenance",
                )?;
                trace.validate()?;
                observed = true;
            }
            require(
                t.metrics.len() == Metric::for_kind(self.kind).count(),
                "wrong public metric set",
            )?;
            for k in Metric::for_kind(self.kind) {
                require(
                    t.metrics
                        .get(&k)
                        .is_some_and(|x| x.is_none_or(|v| k.valid(v, self.kind == Kind::Local))),
                    "invalid public metric",
                )?;
            }
        }
        Ok(())
    }
    /// Ephemeral view for the shared statistics engine. Its identifiers are
    /// ordinal labels, never evidence IDs. It must not be persisted as a trial.
    pub fn view(&self) -> Series {
        let prefix = &self.id()[..16];
        Series {
            schema_version: 1,
            kind: self.kind,
            app_id: self.app_id.clone(),
            version: self.version.clone(),
            artifact_sha256: self.artifact_sha256.clone(),
            environment: Environment {
                os_build: "redacted".into(),
                lab_profile: format!("profile-{}", &self.profile_sha256[..12]),
                image_sha256: self.profile_sha256.clone(),
                method_id: self.method_id.clone(),
                arch: self.arch.clone(),
                channel: self.channel.clone(),
                install_scope: self.install_scope.clone(),
                scenario_id: self.scenario_id.clone(),
                collector_version: self.collector_version.clone(),
            },
            context: None,
            runs: self
                .trials
                .iter()
                .enumerate()
                .map(|(i, t)| Trial {
                    run_id: format!("r-{prefix}-{i}"),
                    baseline_id: format!("c-{prefix}-{i}"),
                    status: t.status,
                    metrics: t.metrics.clone(),
                    issues: if t.quality_issue {
                        vec!["quality_issue".into()]
                    } else {
                        vec![]
                    },
                    evidence: None,
                    trace: t.trace.clone(),
                })
                .collect(),
        }
    }
}
