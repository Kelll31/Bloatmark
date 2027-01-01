//! The closed set of applications that a verification guest may install, with
//! their fixed paths, versions and approval rules.
use super::{STUDIO_EXE, bloatmark, check_cedar_project, fail};
use crate::{
    Inspection, Result,
    folder::Trial,
    model::valid_hash,
    native,
    release::{self, Release},
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const PROGRAMS: &str = r"C:\Program Files";
const MENU: &str = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fixture {
    Cedar,
    Bloatmark,
    AlphaInstall,
    AlphaUpgrade,
    /// Published Alpha 1 to the current release.
    ReleaseUpgrade,
    /// Clean install of the current release, then a private later build.
    ReleaseNext,
    /// A package made from an ordinary folder.
    Folder(&'static Trial),
}

/// Installed files that are known beyond the main executable.
pub(super) enum Contents {
    Program,
    Release(Box<Release>),
    Folder(BTreeMap<String, String>),
}

impl Contents {
    pub(super) fn release(&self) -> Option<&Release> {
        match self {
            Self::Release(release) => Some(release),
            Self::Program | Self::Folder(_) => None,
        }
    }
}

/// One Start menu link and the installed program behind it.
pub(super) struct Link {
    pub(super) path: PathBuf,
    pub(super) exe: PathBuf,
    pub(super) arguments: &'static str,
}

fn link(name: &str, exe: &Path, arguments: &'static str) -> Link {
    Link {
        path: Path::new(MENU).join(format!("{name}.lnk")),
        exe: exe.to_owned(),
        arguments,
    }
}

/// What a job must state about its two packages besides the MSI digests.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Enrollment {
    Marker,
    Executables,
    Checksums,
}

impl Fixture {
    /// Every kind with the complete desktop release, including Studio.
    pub(super) fn desktop(self) -> bool {
        !matches!(self, Self::Cedar | Self::Bloatmark | Self::Folder(_))
    }

    /// Every kind whose complete file set and two links are checked.
    pub(super) fn full(self) -> bool {
        !matches!(self, Self::Cedar | Self::Bloatmark)
    }

    fn enrollment(self) -> Enrollment {
        match self {
            Self::Cedar => Enrollment::Marker,
            Self::Bloatmark | Self::AlphaInstall | Self::AlphaUpgrade | Self::Folder(_) => {
                Enrollment::Executables
            }
            Self::ReleaseUpgrade | Self::ReleaseNext => Enrollment::Checksums,
        }
    }

    /// Product id, which is also the folder of every laboratory package.
    fn app(self) -> &'static str {
        match self {
            Self::Cedar => "local.cedar",
            Self::Bloatmark => "local.bloatmark",
            Self::Folder(trial) => trial.directory(),
            _ => release::APP,
        }
    }

    pub(super) fn directory(self) -> PathBuf {
        Path::new(PROGRAMS).join(self.app())
    }

    pub(super) fn exe(self) -> PathBuf {
        self.directory().join(match self {
            Self::Cedar => "Cedar.exe",
            Self::Folder(trial) => trial.program(),
            _ => "bloatmark.exe",
        })
    }

    pub(super) fn links(self) -> Vec<Link> {
        let exe = self.exe();
        match self {
            Self::Cedar => vec![link(self.app(), &exe, "")],
            Self::Bloatmark => vec![link("Bloatmark", &exe, "")],
            Self::Folder(trial) => trial
                .links()
                .into_iter()
                .map(|(name, arguments)| link(name, &exe, arguments))
                .collect(),
            _ => vec![
                link("Bloatmark", &exe, ""),
                link("Bloatmark Studio", Path::new(STUDIO_EXE), ""),
            ],
        }
    }

    /// Windows Installer component of a program in the product folder.
    pub(super) fn component(self, exe: &Path) -> String {
        let name = exe
            .file_name()
            .and_then(|v| v.to_str())
            .expect("fixed UTF-8 name");
        let (_, guid) = crate::project::file_identity(self.app(), name);
        format!("{{{guid}}}")
    }

    pub(super) fn singleton(self, components: usize) -> bool {
        self == Self::Bloatmark && components == 1
    }

    /// Release kinds use the public version, the others the installer number.
    pub(super) fn versions(self) -> Result<[String; 2]> {
        Ok(match self {
            Self::Cedar => ["1.0.0".into(), "1.1.0".into()],
            Self::Bloatmark | Self::AlphaInstall => ["0.1.0".into(), "0.1.1".into()],
            Self::AlphaUpgrade => ["0.0.65535".into(), "0.1.0".into()],
            Self::ReleaseUpgrade => [release::PUBLISHED.into(), release::CURRENT.into()],
            Self::ReleaseNext => [release::CURRENT.into(), release::lab_next()?],
            Self::Folder(trial) => trial.versions().map(str::to_owned),
        })
    }

    /// Digests that are known before the job arrives. A later release cannot
    /// contain its own checksum, so the operator approves it with the job.
    fn approved(self, [first, second]: [&str; 2]) -> bool {
        let alpha = release::PUBLISHED_SUMS_SHA256;
        match self {
            Self::Cedar | Self::Bloatmark | Self::Folder(_) => true,
            Self::AlphaInstall => [first, second] == [release::ALPHA_SHA256, release::NEXT_SHA256],
            Self::AlphaUpgrade => {
                [first, second] == [release::PREVIOUS_SHA256, release::ALPHA_SHA256]
            }
            Self::ReleaseUpgrade => first == alpha,
            Self::ReleaseNext => first != alpha && second != alpha,
        }
    }

    pub(super) fn check_project(self, reports: &Path) -> Result<()> {
        match self {
            Self::Cedar => check_cedar_project(),
            _ => bloatmark::check_project(reports),
        }
    }

    pub(super) fn handle(
        self,
        bytes: Vec<u8>,
        version: &str,
        hash: &str,
    ) -> Result<(Inspection, Contents)> {
        Ok(match self {
            Self::Cedar => (
                native::preflight_cedar(bytes, version, hash)?,
                Contents::Program,
            ),
            Self::Bloatmark => (
                native::preflight_bloatmark(bytes, version, hash)?,
                Contents::Program,
            ),
            Self::AlphaInstall | Self::AlphaUpgrade => (
                release::preflight(bytes, version, hash)?,
                Contents::Release(Box::new(release::enrolled(version)?)),
            ),
            Self::ReleaseUpgrade | Self::ReleaseNext => {
                let (release, info) = release::preflight_release(bytes, version, hash)?;
                (info, Contents::Release(Box::new(release)))
            }
            Self::Folder(trial) => (
                trial.preflight(bytes, version, hash)?,
                Contents::Folder(trial.files(version, hash)?),
            ),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    schema_version: u32,
    pub(super) baseline_sha256: String,
    pub(super) candidate_sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BloatmarkJob {
    schema_version: u32,
    baseline_sha256: String,
    candidate_sha256: String,
    baseline_exe_sha256: String,
    candidate_exe_sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseJob {
    schema_version: u32,
    baseline_sha256: String,
    candidate_sha256: String,
    baseline_sums_sha256: String,
    candidate_sums_sha256: String,
}

/// The second value identifies the contents: an executable digest, or the
/// SHA256SUMS digest of a complete release.
pub(super) fn approved_job(
    fixture: Fixture,
    bytes: &[u8],
    cedar: (String, String),
) -> Result<(Job, [String; 2])> {
    let (job, hashes): (Job, _) = match fixture.enrollment() {
        Enrollment::Marker => (serde_json::from_slice(bytes)?, [cedar.0, cedar.1]),
        Enrollment::Checksums => {
            let input: ReleaseJob = serde_json::from_slice(bytes)?;
            (
                Job {
                    schema_version: input.schema_version,
                    baseline_sha256: input.baseline_sha256,
                    candidate_sha256: input.candidate_sha256,
                },
                [input.baseline_sums_sha256, input.candidate_sums_sha256],
            )
        }
        Enrollment::Executables => {
            let input: BloatmarkJob = serde_json::from_slice(bytes)?;
            (
                Job {
                    schema_version: input.schema_version,
                    baseline_sha256: input.baseline_sha256,
                    candidate_sha256: input.candidate_sha256,
                },
                [input.baseline_exe_sha256, input.candidate_exe_sha256],
            )
        }
    };
    if job.schema_version != 1
        || !valid_hash(&job.baseline_sha256)
        || !valid_hash(&job.candidate_sha256)
        || !hashes.iter().all(|h| valid_hash(h))
        || job.baseline_sha256 == job.candidate_sha256
        || hashes[0] == hashes[1]
        || !fixture.approved(hashes.each_ref().map(String::as_str))
    {
        return Err(fail("invalid verification job"));
    }
    Ok((job, hashes))
}
