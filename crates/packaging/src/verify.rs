//! Only a result for the exact built MSI can complete the matrix. This is a
//! local report. It is not a trusted lab attestation or a publication grant.
use crate::{Build, Error, Result, native, portable};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MATRIX: [&str; 12] = [
    "clean_install",
    "payload_parity",
    "shortcuts",
    "standard_user_launch",
    "save_project",
    "repair",
    "upgrade",
    "reject_downgrade",
    "upgraded_launch",
    "uninstall",
    "residue",
    "project_preserved",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub id: String,
    pub status: String,
    pub message: String,
    pub exit_code: Option<i32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Verification {
    pub schema_version: u32,
    pub status: String,
    pub checks: Vec<Check>,
    pub sha256: String,
    pub baseline_sha256: Option<String>,
}

impl Verification {
    pub fn pending(sha256: &str) -> Self {
        Self {
            schema_version: 1,
            status: "not_run".into(),
            sha256: sha256.into(),
            baseline_sha256: None,
            checks: MATRIX
                .iter()
                .map(|&id| Check {
                    id: id.into(),
                    status: "pending".into(),
                    message: "Requires a separate clean verification guest".into(),
                    exit_code: None,
                })
                .collect(),
        }
    }

    pub fn validate(&self, sha256: &str) -> Result<()> {
        if self.schema_version != 1
            || !crate::model::valid_hash(sha256)
            || self.sha256 != sha256
            || self.checks.len() != MATRIX.len()
            || !self.checks.iter().zip(MATRIX).all(|(c, id)| {
                c.id == id
                    && c.message.len() <= 1024
                    && matches!(
                        c.status.as_str(),
                        "passed" | "pending" | "skipped" | "failed" | "reboot_required"
                    )
            })
        {
            return Err(Error::Verification(
                "invalid matrix, schema or package digest".into(),
            ));
        }
        let status = if self.checks.iter().any(|c| c.status == "failed") {
            "failed"
        } else if self.checks.iter().any(|c| c.status == "reboot_required") {
            "reboot_required"
        } else if self.checks.iter().all(|c| c.status == "passed") {
            "passed"
        } else if self.checks.iter().all(|c| c.status == "pending") {
            "not_run"
        } else {
            "incomplete"
        };
        if self.status != status {
            return Err(Error::Verification("matrix and status disagree".into()));
        }
        if status == "passed" {
            if !self
                .baseline_sha256
                .as_ref()
                .is_some_and(|s| crate::model::valid_hash(s) && s != sha256)
            {
                return Err(Error::Verification(
                    "upgrade needs a different baseline artifact".into(),
                ));
            }
            for c in &self.checks {
                let ok = match c.id.as_str() {
                    "clean_install" | "repair" | "upgrade" | "uninstall" => c.exit_code == Some(0),
                    "reject_downgrade" => matches!(c.exit_code, Some(1603 | 1638)),
                    _ => c.exit_code.is_none_or(|v| v == 0),
                };
                if !ok {
                    return Err(Error::Verification(format!(
                        "unexpected exit code for {}",
                        c.id
                    )));
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn load_build(dir: &Path) -> Result<Build> {
    let manifest: Build = serde_json::from_slice(&portable::read_local(
        &dir.join("build.json"),
        2 * 1024 * 1024,
    )?)?;
    let msi = portable::read_local(&dir.join("package.msi"), native::MAX_MSI)?;
    if portable::digest(&msi) != manifest.sha256 {
        return Err(Error::Verification("build artifact digest changed".into()));
    }
    let actual = native::inspect_bytes(msi)?;
    if manifest.schema_version != 1
        || manifest.file != "package.msi"
        || manifest.sha256 != actual.sha256
        || manifest.inspection != actual
        || manifest.status != "built_unverified"
    {
        return Err(Error::Verification("build manifest and MSI differ".into()));
    }
    Ok(manifest)
}

pub fn verification(build_dir: &Path) -> Result<Verification> {
    let build = load_build(build_dir)?;
    let path = build_dir.join("verification.json");
    if !path.try_exists()? {
        return Ok(Verification::pending(&build.sha256));
    }
    let result: Verification = serde_json::from_slice(&portable::read_local(&path, 1024 * 1024)?)?;
    result.validate(&build.sha256)?;
    Ok(result)
}
