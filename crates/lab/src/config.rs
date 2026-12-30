#[cfg(windows)]
use crate::unavailable;
use crate::{LabError, Result, bytes, digest, invalid};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) fn toml_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    // Check before opening so a named pipe cannot block a contribution check.
    let metadata = path
        .symlink_metadata()
        .map_err(|_| invalid("cannot find requested TOML configuration"))?;
    if !metadata.file_type().is_file() {
        return Err(invalid("expected a regular TOML file without redirection"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(invalid("expected a regular TOML file without redirection"));
        }
    }
    let raw = bytes(path, 64 * 1024).map_err(|error| {
        if matches!(error, LabError::Io(_)) {
            invalid("cannot read the requested TOML configuration")
        } else {
            error
        }
    })?;
    let input = std::str::from_utf8(&raw).map_err(|_| invalid("expected UTF-8 TOML"))?;
    // Avoid echoing raw lines from a potentially private lab configuration.
    toml::from_str(input).map_err(|err: toml::de::Error| {
        invalid(format!(
            "unexpected TOML field or type near byte {}",
            err.span().map_or(0, |span| span.start)
        ))
    })
}

/// TOML also accepts tagged tables for unit enums. Require a scalar string
/// first so `scenario = { normal = {} }` cannot bypass the declared shape.
pub(crate) fn scalar_enum<'de, D, T>(input: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    let value = String::deserialize(input)?;
    T::deserialize(serde::de::value::StringDeserializer::<D::Error>::new(value))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Purpose {
    Measurement,
    Verification,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    pub schema_version: u32,
    pub lab_profile: String,
    #[serde(deserialize_with = "scalar_enum")]
    pub purpose: Purpose,
    pub method_id: String,
    pub arch: String,
    pub vcpus: u16,
    pub memory_mib: u32,
    pub disk_gib: u32,
    pub screen: [u32; 2],
    pub scale_percent: u16,
    pub locale: String,
    pub network: String,
    pub login: String,
    pub baseline_seconds: u16,
    pub settle_seconds: u16,
    pub sample_seconds: u16,
    pub timeout_seconds: u32,
    pub reboot_seconds: u16,
}

pub(crate) fn read_profile(path: &Path) -> Result<Profile> {
    let profile: Profile = toml_file(path)?;
    if profile.schema_version != 1 {
        return Err(invalid("unsupported lab schema_version"));
    }
    let id = match profile.purpose {
        Purpose::Measurement => "win11-x64-v1",
        Purpose::Verification => "win11-verify-v1",
    };
    if profile.method_id != "lab-v1"
        || profile.lab_profile != id
        || profile.arch != "x64"
        || profile.vcpus != 4
        || profile.memory_mib != 8192
        || profile.disk_gib != 100
        || profile.screen != [1920, 1080]
        || profile.scale_percent != 100
        || profile.locale != "en-US"
        || profile.network != "offline"
        || profile.login != "interactive"
        || profile.baseline_seconds != 60
        || profile.settle_seconds != 30
        || profile.sample_seconds != 120
        || profile.timeout_seconds != 2700
        || profile.reboot_seconds != 300
    {
        return Err(invalid(
            "profile does not match the fixed lab-v1 specification",
        ));
    }
    Ok(profile)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Scenario {
    Normal,
    Reject,
    Reboot,
    Unattributed,
}
impl Scenario {
    pub fn id(self) -> &'static str {
        match self {
            Self::Normal => "cedar-normal-v1",
            Self::Reject => "cedar-reject-v1",
            Self::Reboot => "cedar-reboot-v1",
            Self::Unattributed => "cedar-unattributed-v1",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recipe {
    pub schema_version: u32,
    pub app_id: String,
    pub version: String,
    pub publisher: String,
    pub artifact_id: String,
    #[serde(deserialize_with = "scalar_enum")]
    pub scenario: Scenario,
    pub readiness: String,
    pub install_scope: String,
    pub channel: String,
    pub max_retries: u8,
}

impl Recipe {
    pub fn check(&self) -> Result<()> {
        if self.schema_version != 1
            || self.app_id != "lab.cedar"
            || self.publisher != "Bloatmark Lab"
            || !matches!(
                (self.artifact_id.as_str(), self.version.as_str()),
                ("cedar-v1", "1.0.0") | ("cedar-v2", "1.1.0")
            )
            || self.install_scope != "user"
            || self.channel != "offline-exe"
            || self.readiness != "cedar-save-enabled-v1"
            || self.max_retries != 0
        {
            return Err(invalid(
                "expected a built-in Cedar recipe with no arbitrary commands",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub run_id: String,
    pub pair_id: String,
    pub role: String,
}

#[derive(Debug, Serialize)]
pub struct Validation {
    pub schema_version: u32,
    pub valid: bool,
    pub lab_profile: String,
    pub profile_sha256: String,
    pub backend: crate::Doctor,
}

pub fn validate(path: &Path) -> Result<Validation> {
    let profile = read_profile(path)?;
    Ok(Validation {
        schema_version: 1,
        valid: true,
        profile_sha256: digest(&serde_json::to_vec(&profile)?),
        lab_profile: profile.lab_profile,
        backend: crate::doctor(),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct Schedule {
    pub schema_version: u32,
    pub lab_profile: String,
    pub app_id: String,
    pub version: String,
    pub scenario_id: String,
    pub artifact_id: String,
    pub repeat: u16,
    pub jobs: Vec<Job>,
    pub max_retries: u8,
    pub phases: Vec<&'static str>,
    pub dry_run: bool,
    #[serde(skip)]
    #[cfg(any(windows, test))]
    pub(crate) recipe: Recipe,
}

pub(crate) const PHASES: [&str; 11] = [
    "prepare",
    "baseline",
    "install",
    "first_launch",
    "idle_open",
    "workload",
    "closed",
    "logon",
    "uninstall",
    "residue",
    "finalize",
];

pub fn plan(recipe: &Path, lab: &Path, repeat: u16) -> Result<Schedule> {
    let profile = read_profile(lab)?;
    if profile.purpose != Purpose::Measurement {
        return Err(invalid("verification profile cannot run a measurement"));
    }
    let recipe: Recipe = toml_file(recipe)?;
    recipe.check()?;
    if !(1..=32).contains(&repeat) {
        return Err(invalid("repeat must be between 1 and 32"));
    }
    let mut jobs = Vec::new();
    for pair in 1..=repeat {
        let pair_id = format!("{}-{}-{pair:02}", recipe.artifact_id, recipe.scenario.id());
        let roles = if pair % 2 == 1 {
            ["control", "experiment"]
        } else {
            ["experiment", "control"]
        };
        for role in roles {
            jobs.push(Job {
                run_id: format!("{pair_id}-{role}"),
                pair_id: pair_id.clone(),
                role: role.to_owned(),
            });
        }
    }
    Ok(Schedule {
        schema_version: 1,
        lab_profile: profile.lab_profile,
        app_id: recipe.app_id.clone(),
        version: recipe.version.clone(),
        scenario_id: recipe.scenario.id().into(),
        artifact_id: recipe.artifact_id.clone(),
        repeat,
        jobs,
        max_retries: recipe.max_retries,
        phases: PHASES.to_vec(),
        dry_run: true,
        #[cfg(any(windows, test))]
        recipe,
    })
}

#[cfg(windows)]
pub(crate) fn lab_home() -> Result<std::path::PathBuf> {
    use std::path::PathBuf;
    let home = std::env::var_os("BLOATMARK_LAB_HOME").map(PathBuf::from)
        .ok_or_else(|| unavailable("no dedicated Hyper-V pool enrolled. Set BLOATMARK_LAB_HOME on an isolated lab host"))?;
    if !home.is_absolute() || !home.is_dir() {
        return Err(unavailable(
            "lab enrollment must be an existing absolute directory",
        ));
    }
    Ok(home)
}

pub(crate) fn is_sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(crate) fn is_id(value: &str) -> bool {
    (2..=96).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_lowercase())
        && value.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: &str = include_str!("../../../recipes/cedar-v1.toml");
    const P: &str = include_str!("../../../labs/win11.toml");

    // Check every submitted data file, including those absent from an explicit
    // scenario matrix. No guest backend, executable or external URL is opened.
    fn check_collection(root: &Path, profile: &Path) -> Result<Vec<String>> {
        use std::collections::BTreeSet;
        if !root.symlink_metadata()?.file_type().is_dir() {
            return Err(invalid("expected a regular recipes directory"));
        }
        let mut files = std::fs::read_dir(root)?.collect::<std::io::Result<Vec<_>>>()?;
        files.sort_by_key(|file| file.file_name());
        if files.is_empty() {
            return Err(invalid("no contributed recipes"));
        }
        let mut pairs = BTreeSet::new();
        for file in files {
            let path = file.path();
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if !file.file_type()?.is_file()
                || path.extension().is_none_or(|ext| ext != "toml")
                || !is_id(stem)
                || stem.contains('.')
            {
                return Err(invalid("expected only regular recipe-name.toml files"));
            }
            let schedule = plan(&path, profile, 1)
                .map_err(|error| invalid(format!("{stem}.toml failed validation ({error})")))?;
            if !schedule.dry_run
                || schedule.jobs.len() != 2
                || schedule.jobs[0].role != "control"
                || schedule.jobs[1].role != "experiment"
                || schedule.jobs[0].pair_id != schedule.jobs[1].pair_id
                || !pairs.insert(schedule.jobs[0].pair_id.clone())
            {
                return Err(invalid(format!(
                    "{stem}.toml duplicates or changes a scheduled pair"
                )));
            }
        }
        Ok(pairs.into_iter().collect())
    }

    #[test]
    fn contributed_recipes_have_unique_dry_runs() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let jobs =
            check_collection(&project.join("recipes"), &project.join("labs/win11.toml")).unwrap();
        for pair in jobs {
            println!("dry run OK  {pair}");
        }
    }

    #[test]
    fn contributed_recipes_reject_non_declarative_content() {
        let dir = tempfile::tempdir_in(crate::test_target()).unwrap();
        let profile = dir.path().join("profile.toml");
        std::fs::write(&profile, P).unwrap();
        let recipes = dir.path().join("recipes");
        std::fs::create_dir(&recipes).unwrap();
        let path = recipes.join("test-recipe.toml");
        assert!(check_collection(&recipes, &profile).is_err());
        for bad in [
            format!("{R}\ncommand = 'hidden-example'\n"),
            format!("{R}\n[hooks]\npre_install = 'hidden-example'"),
            format!("{R}\narguments = ['hidden-example']"),
            format!("{R}\nurl = 'https://invalid.test'"),
            format!("{R}\npath = '../other.exe'"),
            format!("{R}\nscenario = 'reboot'"),
            R.replace("Bloatmark Lab", "hidden-example"),
            R.replace("lab.cedar", "other.app"),
            R.replace("cedar-save-enabled-v1", "unknown"),
            R.replace("offline-exe", "online"),
            R.replace("user", "machine"),
            R.replace("cedar-v1", "cedar-v2"),
            R.replace("1.0.0", "9.9.9"),
            R.replace("max_retries = 0", "max_retries = 1"),
            R.replace("schema_version = 1", "schema_version = 2"),
            R.replace("\"normal\"", "\"hidden-example\""),
            R.replace("\"normal\"", "{ normal = {} }"),
            R.replace("scenario = \"normal\"", ""),
            " ".repeat(65537),
        ] {
            std::fs::write(&path, &bad).unwrap();
            let failure = check_collection(&recipes, &profile).expect_err("unapproved recipe");
            assert_eq!(failure.code(), 2);
            assert!(!failure.to_string().contains("hidden-example"));
        }
        std::fs::write(&path, [0xff, 0x80]).unwrap();
        assert!(check_collection(&recipes, &profile).is_err());
        let example = R.replace("\"normal\"", "\"reboot\"");
        std::fs::write(&path, &example).unwrap();
        assert_eq!(
            check_collection(&recipes, &profile).unwrap(),
            ["cedar-v1-cedar-reboot-v1-01"]
        );
        std::fs::write(recipes.join("duplicate.toml"), &example).unwrap();
        assert!(check_collection(&recipes, &profile).is_err());
        std::fs::remove_file(recipes.join("duplicate.toml")).unwrap();
        std::fs::write(recipes.join("payload.exe"), b"plain test string").unwrap();
        assert!(check_collection(&recipes, &profile).is_err());
    }

    #[test]
    fn rejects_changed_profiles_and_invalid_repeat_counts() {
        let dir = tempfile::tempdir_in(crate::test_target()).unwrap();
        let recipe = dir.path().join("recipe.toml");
        let profile = dir.path().join("profile.toml");
        std::fs::write(&profile, P).unwrap();
        std::fs::write(&recipe, R).unwrap();
        for repeat in [0, 33] {
            assert!(plan(&recipe, &profile, repeat).is_err());
        }
        for bad in [
            P.replace("offline", "online"),
            P.replace("\"measurement\"", "{ measurement = {} }"),
            P.replace("lab-v1", "lab-v2"),
            P.replace("8192", "9999"),
            P.replace("schema_version = 1", "schema_version = 2"),
        ] {
            std::fs::write(&profile, bad).unwrap();
            assert_eq!(plan(&recipe, &profile, 1).unwrap_err().code(), 2);
        }
        std::fs::write(&profile, include_str!("../../../labs/verify.toml")).unwrap();
        assert!(read_profile(&profile).is_ok());
        assert!(plan(&recipe, &profile, 3).is_err());
    }
}
