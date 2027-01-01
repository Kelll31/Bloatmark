//! Two trials of the current workspace version, on both sides of its upgrade
//! history. The candidate of the first guest and the baseline of the second
//! are the same MSI. Alpha 1 is fixed here. The digests of the other two
//! packages come from local build receipts, so only the operator's review of
//! the printed plan and its pin approves them.
use crate::{
    Result, ensure,
    inputs::{self, Built, Package, Pair},
};
use bloatmark_packaging::{
    Inspection,
    release::{self as catalog, CURRENT, PUBLISHED, PUBLISHED_SUMS_SHA256},
};
use std::path::{Path, PathBuf};

pub(crate) const UPGRADE: &str = "release-upgrade";
pub(crate) const NEXT: &str = "release-next";

const PUBLISHED_MSI: &str = "out/alpha1-msi/public/Bloatmark-0.1.0-alpha.1-windows-x64.msi";
const PUBLISHED_MSI_SHA256: &str =
    "b9b405b19c9b92a547931a4e266663b20171a23c3730e6de011f89177c32c2b9";
const CURRENT_BUILD: &str = "out/release-msi/current/build";
const NEXT_BUILD: &str = "out/release-msi/next/build";

pub(crate) fn profile(kind: &str) -> bool {
    matches!(kind, UPGRADE | NEXT)
}

/// Baseline and candidate release of one trial, in that order.
fn releases(kind: &str) -> Result<[String; 2]> {
    match kind {
        UPGRADE => Ok([PUBLISHED.into(), CURRENT.into()]),
        NEXT => Ok([CURRENT.into(), catalog::lab_next()?]),
        _ => Err("unknown release trial".into()),
    }
}

/// Name that Windows Installer must log for a version used in this trial.
pub(crate) fn product_name(kind: &str, version: &str) -> Result<String> {
    for semver in releases(kind)? {
        if catalog::msi_version(&semver)? == version {
            return Ok(catalog::product_name(&semver)?);
        }
    }
    Err("version does not belong to this release trial".into())
}

fn inspect(bytes: Vec<u8>, semver: &str, sums: &str) -> Result<(catalog::Release, Inspection)> {
    let hash = inputs::digest(&bytes);
    let (release, info) = catalog::preflight_release(bytes, semver, sums)?;
    ensure(
        info.sha256 == hash
            && release.sums_sha256() == sums
            && release.product_name() == info.product_name
            && info.product_name == catalog::product_name(semver)?
            && info.version == catalog::msi_version(semver)?
            && info.file_count == release.file_count()
            && info.component_count == info.file_count + 1
            && inputs::desktop_layout(&info),
        "expected the complete Windows x64 release package",
    )?;
    Ok((release, info))
}

fn package(msi: PathBuf, release: &catalog::Release, info: Inspection) -> Package {
    Package {
        msi,
        sha256: info.sha256,
        exe_sha256: release.exe_sha256().to_owned(),
        sums_sha256: Some(release.sums_sha256().to_owned()),
        version: info.version,
        product: info.product_code,
        family: info.upgrade_code,
    }
}

fn published(msi: &Path) -> Result<Package> {
    let bytes = inputs::read_installer(msi)?;
    ensure(
        inputs::digest(&bytes) == PUBLISHED_MSI_SHA256,
        "baseline is not the published Alpha 1 MSI",
    )?;
    let (release, info) = inspect(bytes, PUBLISHED, PUBLISHED_SUMS_SHA256)?;
    Ok(package(msi.to_owned(), &release, info))
}

fn built(dir: &Path, semver: &str) -> Result<Package> {
    let built = Built::open(dir)?;
    let sums = built.receipt["source_sha256"]
        .as_str()
        .filter(|s| inputs::hex_digest(s))
        .ok_or("build receipt has no SHA256SUMS digest")?;
    let (release, info) = inspect(built.bytes, semver, sums)?;
    ensure(
        built.receipt["inspection"] == serde_json::to_value(&info)?,
        "build receipt describes another release package",
    )?;
    Ok(package(built.msi, &release, info))
}

fn matrix(published: Package, current: Package, next: Package) -> Result<[Pair; 2]> {
    let ladder = [
        PUBLISHED.to_owned(),
        CURRENT.to_owned(),
        catalog::lab_next()?,
    ];
    let packages = [&published, &current, &next];
    ensure(
        published.sha256 == PUBLISHED_MSI_SHA256
            && published.sums_sha256.as_deref() == Some(PUBLISHED_SUMS_SHA256),
        "baseline is not the published Alpha 1 MSI",
    )?;
    for (p, semver) in packages.iter().zip(&ladder) {
        ensure(
            p.version == catalog::msi_version(semver)?
                && [&p.sha256, &p.exe_sha256]
                    .into_iter()
                    .chain(&p.sums_sha256)
                    .all(|s| inputs::hex_digest(s))
                && p.sums_sha256.is_some()
                && p.family == published.family
                && !p.family.is_empty()
                && !p.product.is_empty(),
            "unexpected release version, digest or upgrade family",
        )?;
    }
    for (i, a) in packages.iter().enumerate() {
        for b in &packages[i + 1..] {
            ensure(
                a.sha256 != b.sha256
                    && a.product != b.product
                    && a.exe_sha256 != b.exe_sha256
                    && a.sums_sha256 != b.sums_sha256,
                "release verification requires three distinct packages",
            )?;
        }
    }
    Ok([
        Pair {
            name: UPGRADE,
            a: published,
            b: current.clone(),
        },
        Pair {
            name: NEXT,
            a: current,
            b: next,
        },
    ])
}

pub(crate) fn pairs() -> Result<[Pair; 2]> {
    crate::alpha::check_drive(option_env!("BLOATMARK_LAB_DISK"))?;
    let next = catalog::lab_next()?;
    matrix(
        located(PUBLISHED_MSI, published)?,
        located(CURRENT_BUILD, |dir| built(dir, CURRENT))?,
        located(NEXT_BUILD, |dir| built(dir, &next))?,
    )
}

// Three similar inputs: say which one is missing or refused.
fn located(path: &str, open: impl FnOnce(&Path) -> Result<Package>) -> Result<Package> {
    open(Path::new(path)).map_err(|e| format!("{path}: {e}").into())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::trial::Inputs;

    fn fixture(semver: &str, digit: &str) -> Package {
        Package {
            msi: Path::new(semver).join("package.msi"),
            sha256: digit.repeat(64),
            exe_sha256: format!("{digit}1").repeat(32),
            sums_sha256: Some(format!("{digit}2").repeat(32)),
            version: catalog::msi_version(semver).unwrap(),
            product: format!("{{{semver}}}"),
            family: "same".into(),
        }
    }

    fn ladder() -> [Package; 3] {
        let mut alpha = fixture(PUBLISHED, "a");
        alpha.sha256 = PUBLISHED_MSI_SHA256.into();
        alpha.sums_sha256 = Some(PUBLISHED_SUMS_SHA256.into());
        [
            alpha,
            fixture(CURRENT, "b"),
            fixture(&catalog::lab_next().unwrap(), "c"),
        ]
    }

    pub(crate) fn sample() -> [Pair; 2] {
        let [published, current, next] = ladder();
        matrix(published, current, next).unwrap()
    }

    #[test]
    fn both_guests_exercise_the_same_current_bytes() {
        let [upgrade, next] = sample();
        assert_eq!((upgrade.name, next.name), (UPGRADE, NEXT));
        assert_eq!(upgrade.a.sha256, PUBLISHED_MSI_SHA256);
        assert_eq!(
            serde_json::to_value(&upgrade.b).unwrap(),
            serde_json::to_value(&next.a).unwrap()
        );
        assert_eq!(
            upgrade.job()["candidate_sums_sha256"],
            next.job()["baseline_sums_sha256"]
        );
    }

    #[test]
    fn jobs_bind_file_lists_and_never_executables() {
        for pair in sample() {
            let (a, b) = (&pair.a, &pair.b);
            assert_eq!(
                pair.job(),
                serde_json::json!({
                    "schema_version": 1,
                    "baseline_sha256": a.sha256,
                    "candidate_sha256": b.sha256,
                    "baseline_sums_sha256": a.sums_sha256.as_ref().unwrap(),
                    "candidate_sums_sha256": b.sums_sha256.as_ref().unwrap(),
                })
            );
        }
    }

    #[test]
    fn swapped_or_repeated_packages_are_refused() {
        let [a, b, c] = ladder();
        for [x, y, z] in [
            [&b, &a, &c],
            [&a, &c, &b],
            [&c, &b, &a],
            [&a, &b, &b],
            [&a, &a, &c],
        ] {
            assert!(matrix(x.clone(), y.clone(), z.clone()).is_err());
        }
    }

    #[test]
    fn every_identity_field_is_checked() {
        type Change = fn(&mut Package);
        let anywhere: [Change; 6] = [
            |p| p.family = "another".into(),
            |p| p.product = String::new(),
            |p| p.version = "0.1.1".into(),
            |p| p.sha256 = "B".repeat(64),
            |p| p.sums_sha256 = None,
            |p| p.sums_sha256 = Some("unknown".into()),
        ];
        for change in anywhere {
            for i in 0..3 {
                let mut set = ladder();
                change(&mut set[i]);
                let [a, b, c] = set;
                assert!(matrix(a, b, c).is_err());
            }
        }
        // Alpha 1 is known in full, so no other well-formed digest may pass.
        let baseline: [Change; 2] = [
            |p| p.sha256 = "d".repeat(64),
            |p| p.sums_sha256 = Some("d".repeat(64)),
        ];
        for change in baseline {
            let [mut a, b, c] = ladder();
            change(&mut a);
            assert!(matrix(a, b, c).is_err());
        }
        let [a, mut b, c] = ladder();
        b.sums_sha256 = Some(PUBLISHED_SUMS_SHA256.into());
        assert!(matrix(a, b, c).is_err());
        let [a, b, mut c] = ladder();
        c.exe_sha256 = b.exe_sha256.clone();
        assert!(matrix(a, b, c).is_err());
    }

    #[test]
    fn only_the_published_alpha_bytes_open_as_the_baseline() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let msi = temp.path().join("package.msi");
        std::fs::write(&msi, b"another installer")?;
        let error = published(&msi).unwrap_err().to_string();
        assert_eq!(error, "baseline is not the published Alpha 1 MSI");
        Ok(())
    }

    #[test]
    fn a_refused_input_is_named() {
        let error = located("out/missing", |dir| built(dir, CURRENT)).unwrap_err();
        assert!(error.to_string().starts_with("out/missing: "));
    }

    #[test]
    fn a_receipt_must_match_its_msi_and_name_a_file_list() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        std::fs::write(dir.join("package.msi"), b"installer")?;
        let mut receipt = serde_json::json!({
            "schema_version": 1, "file": "package.msi", "backend": "native",
            "database_api": "passed", "sha256": inputs::digest(b"changed"),
        });
        let open = |receipt: &serde_json::Value| -> Result<String> {
            std::fs::write(dir.join("build.json"), receipt.to_string())?;
            Ok(built(dir, CURRENT).unwrap_err().to_string())
        };
        assert_eq!(open(&receipt)?, "build receipt and MSI disagree");
        receipt["sha256"] = inputs::digest(b"installer").into();
        for sums in [serde_json::Value::Null, "A".repeat(64).into()] {
            receipt["source_sha256"] = sums;
            assert_eq!(open(&receipt)?, "build receipt has no SHA256SUMS digest");
        }
        Ok(())
    }

    #[test]
    fn the_plan_shows_each_file_list_and_its_pin_binds_it() -> Result<()> {
        let plan = |pairs| inputs::Plan {
            media: inputs::ISO_DIGEST,
            agent: "a".repeat(64),
            session: "b".repeat(64),
            controller: "c".repeat(64),
            pairs,
        };
        let reviewed = plan(sample());
        let shown = serde_json::to_string_pretty(&reviewed)?;
        for package in ladder() {
            assert!(shown.contains(&package.sums_sha256.unwrap()));
        }
        let mut changed = sample();
        changed[1].b.sums_sha256 = Some("d".repeat(64));
        assert_ne!(plan(changed).pin()?, reviewed.pin()?);
        Ok(())
    }
}
