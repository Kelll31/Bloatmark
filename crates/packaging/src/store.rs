//! Where imported objects live when nobody names a folder. The command line
//! and Studio share one answer, so a plan opens the same way in both.
use crate::Plan;
use std::path::{Path, PathBuf};

const PROJECT_STORE: &str = ".bloatmark/objects";

/// Object store below a profile data folder, or beside the current project
/// on systems without one.
pub fn store_in(profile: Option<&Path>) -> PathBuf {
    match profile {
        Some(profile) => profile.join("Bloatmark").join("objects"),
        None => legacy_store(Path::new("")),
    }
}

fn default_store() -> PathBuf {
    let profile = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    store_in(profile.as_deref())
}

/// Store used before version 2 plans, inside the project folder.
fn legacy_store(project: &Path) -> PathBuf {
    project.join(PROJECT_STORE)
}

/// Where new objects go and where the objects of an older plan may sit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stores {
    main: PathBuf,
    /// Absent when the operator named a store. It is then used as is.
    legacy: Option<PathBuf>,
}

impl Stores {
    pub fn chosen(store: PathBuf) -> Self {
        Self {
            main: store,
            legacy: None,
        }
    }

    pub fn shared(main: PathBuf, project: &Path) -> Self {
        Self {
            main,
            legacy: Some(legacy_store(project)),
        }
    }

    /// Command line choice, otherwise the store of the user profile.
    pub fn resolve(chosen: Option<PathBuf>, project: &Path) -> Self {
        match chosen {
            Some(store) => Self::chosen(store),
            None => Self::shared(default_store(), project),
        }
    }

    pub fn main(&self) -> &Path {
        &self.main
    }

    /// Older plans keep working: use the previous store when only it holds
    /// the source of this plan.
    pub fn locate(&self, plan: &Plan) -> &Path {
        let holds = |store: &Path| store.join(&plan.source_sha256).is_file();
        match &self.legacy {
            Some(legacy) if !holds(&self.main) && holds(legacy) => legacy,
            _ => &self.main,
        }
    }
}
