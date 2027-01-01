//! Two packages made from ordinary folders, one per guest. Their names, links
//! and documents are fixed in `bloatmark_packaging::folder`. The program
//! digests come from the local build folders, so only the operator's review
//! of the printed plan and its pin approves them.
use crate::{
    Result, ensure,
    inputs::{self, Built, Package, Pair, regular},
};
use bloatmark_packaging::folder::{TRIALS, Trial};
use std::path::Path;

const BUILDS: &str = "out/folder-msi";

/// Three documents and the program, each in its own component.
const FILES: usize = 4;

pub(crate) fn find(kind: &str) -> Option<&'static Trial> {
    Trial::find(kind)
}

pub(crate) fn profile(kind: &str) -> bool {
    find(kind).is_some()
}

fn package(root: &Path, trial: &Trial, version: &str) -> Result<Package> {
    let dir = root.join(trial.name()).join(version);
    let program = dir.join("input").join(trial.program());
    regular(&program)?;
    let exe = inputs::sha(&program)?;
    let built = Built::open(&dir.join("build"))?;
    let info = trial.check(&built.msi, version, &exe)?;
    ensure(
        built.receipt["inspection"] == serde_json::to_value(&info)?
            && info.sha256 == built.sha256
            && info.arch == "x64"
            && info.custom_actions == 0
            && info.product_name == trial.product_name()
            && info.version == version
            && info.file_count == FILES
            && info.component_count == FILES,
        "expected the workspace-built package of this folder",
    )?;
    Ok(Package {
        msi: built.msi,
        sha256: built.sha256,
        exe_sha256: exe,
        sums_sha256: None,
        version: info.version,
        product: info.product_code,
        family: info.upgrade_code,
    })
}

fn pair(trial: &'static Trial, a: Package, b: Package) -> Result<Pair> {
    ensure(
        [&a.version, &b.version] == trial.versions()
            && [&a, &b]
                .iter()
                .all(|p| inputs::hex_digest(&p.sha256) && inputs::hex_digest(&p.exe_sha256))
            && a.sha256 != b.sha256
            && a.exe_sha256 != b.exe_sha256
            && !a.product.is_empty()
            && !b.product.is_empty()
            && a.product != b.product
            && !a.family.is_empty()
            && a.family == b.family,
        "folder verification requires two versions of one application",
    )?;
    Ok(Pair {
        name: trial.name(),
        a,
        b,
    })
}

fn matrix(open: impl Fn(&Trial, &str) -> Result<Package>) -> Result<[Pair; 2]> {
    let [first, second] = TRIALS.each_ref().map(|trial| {
        let [a, b] = trial.versions().map(|version| {
            open(trial, version).map_err(|e| format!("{BUILDS}/{}/{version}: {e}", trial.name()))
        });
        pair(trial, a?, b?)
    });
    let pairs = [first?, second?];
    ensure(
        pairs[0].a.family != pairs[1].a.family,
        "folder trials share an upgrade family",
    )?;
    Ok(pairs)
}

pub(crate) fn pairs() -> Result<[Pair; 2]> {
    crate::alpha::check_drive(option_env!("BLOATMARK_LAB_DISK"))?;
    matrix(|trial, version| package(Path::new(BUILDS), trial, version))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn fixture(trial: &Trial, version: &str) -> Package {
        let tag = format!("{}/{version}", trial.name());
        Package {
            msi: Path::new(&tag).join("package.msi"),
            sha256: inputs::digest(tag.as_bytes()),
            exe_sha256: inputs::digest(version.as_bytes()),
            sums_sha256: None,
            version: version.into(),
            product: tag,
            family: trial.name().into(),
        }
    }

    pub(crate) fn sample() -> [Pair; 2] {
        matrix(|trial, version| Ok(fixture(trial, version))).unwrap()
    }

    #[test]
    fn each_guest_upgrades_its_own_folder_application() {
        let pairs = sample();
        assert_eq!(
            pairs.each_ref().map(|p| p.name),
            ["folder-cyrillic", "folder-mixed"]
        );
        for pair in &pairs {
            assert!(profile(pair.name) && !crate::alpha::profile(pair.name));
            assert_eq!(
                pair.job(),
                serde_json::json!({
                    "schema_version": 1,
                    "baseline_sha256": pair.a.sha256,
                    "candidate_sha256": pair.b.sha256,
                    "baseline_exe_sha256": pair.a.exe_sha256,
                    "candidate_exe_sha256": pair.b.exe_sha256,
                })
            );
        }
        assert!(!profile("folder") && !profile("cedar") && !profile("release-next"));
    }

    #[test]
    fn swapped_or_unrelated_packages_are_refused() {
        type Change = fn(&mut Package);
        let trial = &TRIALS[0];
        let [first, second] = trial.versions();
        let (a, b) = (fixture(trial, first), fixture(trial, second));
        assert!(pair(trial, a.clone(), b.clone()).is_ok());
        assert!(pair(trial, b.clone(), a.clone()).is_err());
        assert!(pair(trial, a.clone(), a.clone()).is_err());
        let changes: [Change; 5] = [
            |p| p.family = "another".into(),
            |p| p.product = String::new(),
            |p| p.version = "1.2.0".into(),
            |p| p.sha256 = "B".repeat(64),
            |p| p.exe_sha256 = "unknown".into(),
        ];
        for change in changes {
            let mut changed = b.clone();
            change(&mut changed);
            assert!(pair(trial, a.clone(), changed).is_err());
        }
        let mut same = b;
        same.exe_sha256 = a.exe_sha256.clone();
        assert!(pair(trial, a, same).is_err());
    }

    #[test]
    fn a_built_folder_opens_only_with_its_own_program_and_receipt() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let trial = &TRIALS[0];
        let version = trial.versions()[0];
        let exe = temp.path().join("program.bin");
        std::fs::write(&exe, b"harmless program")?;
        std::fs::create_dir(temp.path().join(trial.name()))?;
        let dir = temp.path().join(trial.name()).join(version);
        trial.build(version, &exe, &dir)?;
        let opened = package(temp.path(), trial, version)?;
        assert_eq!(opened.exe_sha256, inputs::digest(b"harmless program"));
        assert!(package(temp.path(), trial, trial.versions()[1]).is_err());
        std::fs::write(dir.join("input").join(trial.program()), b"replaced")?;
        assert!(package(temp.path(), trial, version).is_err());
        Ok(())
    }

    #[test]
    fn a_refused_build_is_named() {
        let error = matrix(|_, _| Err("missing".into())).unwrap_err();
        assert_eq!(
            error.to_string(),
            "out/folder-msi/folder-cyrillic/1.0.0: missing"
        );
    }
}
