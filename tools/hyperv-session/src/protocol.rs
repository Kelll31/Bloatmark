//! Accept only predefined verification jobs. Never derive paths, processes,
//! users, commands, or privilege decisions from a guest-generated report.
use bloatmark_packaging::release::{
    ALPHA_SHA256, NEXT_SHA256, PREVIOUS_SHA256, PUBLISHED_SUMS_SHA256,
};
use bloatmark_packaging::{MATRIX, Verification};
use serde::Deserialize;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Operator,
    Reader,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Self::Operator => "BmOperator",
            Self::Reader => "BmReader",
        }
    }

    pub fn from_token(
        name: &str,
        administrator: bool,
        elevated: bool,
        split: bool,
    ) -> Result<Self> {
        match (name, administrator, elevated, split) {
            ("BmOperator", true, true, true) => Ok(Self::Operator),
            ("BmReader", false, false, false) => Ok(Self::Reader),
            _ => Err(
                "expected the local elevated BmOperator or unsplit standard BmReader token".into(),
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Cedar,
    Bloatmark,
    AlphaInstall,
    AlphaUpgrade,
    ReleaseUpgrade,
    ReleaseNext,
    FolderCyrillic,
    FolderMixed,
}

fn single_line(bytes: &[u8]) -> &[u8] {
    bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(bytes)
}

impl Kind {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        match single_line(bytes) {
            b"cedar" => Ok(Self::Cedar),
            b"bloatmark" => Ok(Self::Bloatmark),
            b"alpha-install" => Ok(Self::AlphaInstall),
            b"alpha-upgrade" => Ok(Self::AlphaUpgrade),
            b"release-upgrade" => Ok(Self::ReleaseUpgrade),
            b"release-next" => Ok(Self::ReleaseNext),
            b"folder-cyrillic" => Ok(Self::FolderCyrillic),
            b"folder-mixed" => Ok(Self::FolderMixed),
            _ => Err("invalid product selector".into()),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Cedar => "cedar",
            Self::Bloatmark => "bloatmark",
            Self::AlphaInstall => "alpha-install",
            Self::AlphaUpgrade => "alpha-upgrade",
            Self::ReleaseUpgrade => "release-upgrade",
            Self::ReleaseNext => "release-next",
            Self::FolderCyrillic => "folder-cyrillic",
            Self::FolderMixed => "folder-mixed",
        }
    }
    pub fn args(self, stage: Stage) -> Vec<&'static str> {
        match self {
            Self::Cedar => vec![stage.name],
            _ => vec![self.name(), stage.name],
        }
    }
}

pub fn credential(bytes: &[u8]) -> Result<&[u8]> {
    let line = single_line(bytes);
    if !(30..=45).contains(&line.len()) || !line.iter().all(u8::is_ascii_graphic) {
        return Err("invalid one-use reader credential format".into());
    }
    Ok(line)
}

pub fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn guid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().any(|b| !matches!(b, b'0' | b'-'))
        && value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    schema_version: u32,
    pub vm_id: String,
    pub owner_id: String,
    purpose: String,
    image_sha256: String,
    pub agent_sha256: String,
    cedar_v1_sha256: String,
    cedar_v2_sha256: String,
}

impl Marker {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let marker: Self = toml::from_str(
            std::str::from_utf8(bytes).map_err(|_| "invalid guest marker encoding")?,
        )
        .map_err(|_| "invalid guest marker schema")?;
        if marker.schema_version != 1
            || marker.purpose != "verification"
            || !guid(&marker.vm_id)
            || !guid(&marker.owner_id)
            || ![
                &marker.image_sha256,
                &marker.agent_sha256,
                &marker.cedar_v1_sha256,
                &marker.cedar_v2_sha256,
            ]
            .iter()
            .all(|s| digest(s))
            || marker.cedar_v1_sha256 == marker.cedar_v2_sha256
        {
            return Err("a pinned verification enrollment is required".into());
        }
        Ok(marker)
    }

    pub fn matches_vm(&self, reported: &str) -> bool {
        let value = reported
            .strip_prefix('{')
            .and_then(|v| v.strip_suffix('}'))
            .unwrap_or(reported);
        self.vm_id.eq_ignore_ascii_case(value)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    schema_version: u32,
    pub baseline_sha256: String,
    pub candidate_sha256: String,
    baseline_exe_sha256: Option<String>,
    candidate_exe_sha256: Option<String>,
    baseline_sums_sha256: Option<String>,
    candidate_sums_sha256: Option<String>,
}

impl Job {
    pub fn parse(kind: Kind, bytes: &[u8]) -> Result<Self> {
        let job: Self = serde_json::from_slice(bytes).map_err(|_| "invalid job schema")?;
        // An explicit null reads as an absent field, so count the fields too.
        let raw: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| "invalid job schema")?;
        let fields = if kind == Kind::Cedar { 3 } else { 5 };
        if raw.as_object().is_none_or(|o| o.len() != fields)
            || !job.pair_matches(kind)
            || job.schema_version != 1
            || job.baseline_sha256 == job.candidate_sha256
            || !digest(&job.baseline_sha256)
            || !digest(&job.candidate_sha256)
        {
            return Err(
                "job does not match the selected product and baseline/candidate pins".into(),
            );
        }
        Ok(job)
    }

    fn pair_matches(&self, kind: Kind) -> bool {
        let exe = (&self.baseline_exe_sha256, &self.candidate_exe_sha256);
        let sums = (&self.baseline_sums_sha256, &self.candidate_sums_sha256);
        match (kind, exe, sums) {
            (Kind::Cedar, (None, None), (None, None)) => true,
            (
                Kind::Bloatmark | Kind::FolderCyrillic | Kind::FolderMixed,
                (Some(a), Some(b)),
                (None, None),
            ) => a != b && digest(a) && digest(b),
            // These are directional. A test of replacing Alpha 1 cannot count
            // as an upgrade to Alpha 1 or vice versa.
            (Kind::AlphaInstall, (Some(a), Some(b)), (None, None)) => {
                a == ALPHA_SHA256 && b == NEXT_SHA256
            }
            (Kind::AlphaUpgrade, (Some(a), Some(b)), (None, None)) => {
                a == PREVIOUS_SHA256 && b == ALPHA_SHA256
            }
            // Only the published list is known in advance. The operator's pin
            // approves the other two, so a job may not swap in Alpha 1 there.
            (Kind::ReleaseUpgrade, (None, None), (Some(a), Some(b))) => {
                a == PUBLISHED_SUMS_SHA256 && b != a && digest(b)
            }
            (Kind::ReleaseNext, (None, None), (Some(a), Some(b))) => {
                a != b
                    && [a, b]
                        .iter()
                        .all(|s| digest(s) && *s != PUBLISHED_SUMS_SHA256)
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stage {
    pub name: &'static str,
    pub role: Role,
    pub start: usize,
    pub end: usize,
}

impl Stage {
    const fn new(name: &'static str, role: Role, start: usize, end: usize) -> Self {
        Self {
            name,
            role,
            start,
            end,
        }
    }

    pub fn check(
        self,
        job: &Job,
        previous: Option<&Verification>,
        report: &Verification,
    ) -> Result<()> {
        report
            .validate(&job.candidate_sha256)
            .map_err(|_| "bad verification matrix, schema or digest")?;
        let expected = if self.end == MATRIX.len() {
            "passed"
        } else {
            "incomplete"
        };
        if report.status != expected
            || report.baseline_sha256.as_deref() != Some(&job.baseline_sha256)
        {
            return Err(format!(
                "{}: status or approved baseline differs",
                self.name
            ));
        }
        match previous {
            None if self.start == 0 => (),
            Some(previous)
                if self.start > 0
                    && previous.checks.len() == MATRIX.len()
                    && previous.checks[..self.start] == report.checks[..self.start]
                    && previous.checks[self.end..] == report.checks[self.end..] => {}
            _ => {
                return Err(format!(
                    "{}: report history was rewritten or skipped",
                    self.name
                ));
            }
        }
        for (i, c) in report.checks.iter().enumerate() {
            let valid = if i < self.end {
                c.status == "passed"
                    && !c.message.is_empty()
                    && match c.id.as_str() {
                        "clean_install" | "repair" | "upgrade" | "uninstall" => {
                            c.exit_code == Some(0)
                        }
                        "reject_downgrade" => matches!(c.exit_code, Some(1603 | 1638)),
                        _ => c.exit_code.is_none_or(|v| v == 0),
                    }
            } else {
                c.status == "pending" && c.exit_code.is_none()
            };
            if !valid {
                return Err(format!(
                    "{}: unexpected status or exit code at {}",
                    self.name, MATRIX[i]
                ));
            }
        }
        Ok(())
    }
}

pub const STAGES: [Stage; 6] = [
    Stage::new("install", Role::Operator, 0, 3),
    Stage::new("launch", Role::Reader, 3, 5),
    Stage::new("upgrade", Role::Operator, 5, 8),
    Stage::new("relaunch", Role::Reader, 8, 9),
    Stage::new("uninstall", Role::Operator, 9, 11),
    Stage::new("residue", Role::Reader, 11, 12),
];

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
