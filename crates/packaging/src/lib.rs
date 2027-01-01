//! Offline packaging of operator-approved, owned portable applications.
//! Untrusted observations and public exports never supply file system paths.

mod artifact;
mod capture;
mod deployment;
pub mod exam;
pub mod folder;
#[cfg(windows)]
mod guest;
mod model;
mod names;
mod native;
mod portable;
mod product;
mod project;
pub mod release;
mod store;
mod verify;
pub mod view;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use guest::{
    run_alpha_install_stage, run_alpha_upgrade_stage, run_bloatmark_verification_stage,
    run_folder_stage, run_release_next_stage, run_release_upgrade_stage, run_verification_stage,
};

pub use artifact::{Build, Export, Native, PackageBackend, Wix, build, export_wix};
pub use capture::capture;
pub use deployment::{Intune, Msix, Transform, export_intune, export_msix, transform};
pub use model::{
    Blocker, Decision, DecisionRecord, Entry, Lint, Plan, can_include, left_out, msi_version,
    valid_product_id,
};
pub use names::{Reason, Rejected, visible, visible_json, write_visible_json};
pub use native::{Inspection, check_bloatmark_artifact, check_cedar_artifact, inspect};
pub use portable::{Import, import, portable};
pub use product::{MAX_FIELD, MAX_SHORTCUTS, Product, Shortcut, store_icon};
pub use store::{Stores, store_in};
pub use verify::{Check, MATRIX, Verification, verification};

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid package input: {0}")]
    Invalid(String),
    #[error("package backend unavailable: {0}")]
    Unavailable(String),
    #[error("package blocked: {0}")]
    Blocked(String),
    #[error("package blocked: {}", names::describe(.0))]
    Files(Vec<Rejected>),
    #[error("package verification failed: {0}")]
    Verification(String),
    #[error("package I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("package JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl Error {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Invalid(_) | Self::Json(_) => 2,
            Self::Unavailable(_) => 3,
            Self::Blocked(_) | Self::Files(_) => 6,
            Self::Verification(_) => 7,
            Self::Io(e) => match e.kind() {
                std::io::ErrorKind::NotFound
                | std::io::ErrorKind::AlreadyExists
                | std::io::ErrorKind::InvalidInput
                | std::io::ErrorKind::InvalidData
                | std::io::ErrorKind::IsADirectory
                | std::io::ErrorKind::NotADirectory => 2,
                _ => 1,
            },
        }
    }
}
