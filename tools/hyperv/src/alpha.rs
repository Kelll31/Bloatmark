//! The two alpha trials share one exact package and use opposite edges of
//! its upgrade history. No path, product ID or payload digest comes from a
//! command-line argument, build metadata or a guest report.
use crate::{
    Result, ensure,
    inputs::{self, Built, Package, Pair},
};
use bloatmark_packaging::release;
use std::path::Path;

pub(crate) const INSTALL: &str = "alpha-install";
pub(crate) const UPGRADE: &str = "alpha-upgrade";

// guest.toml retains the two real Cedar identity fields. They never authorize
// a Bloatmark package: job.json binds each of the two MSI and EXE digests.
pub(crate) const CEDAR: [&str; 2] = [
    "447bcaf3ba315e89907c659d80c1ac8d52ec8059e6adc692be5cf866f4188484",
    "c4a9d91060a8d980f347bdf914df90d78918510cb38186e04bd455e4311f929a",
];

/// Guests that run the real Bloatmark program and need the longer session.
pub(crate) fn application(kind: &str) -> bool {
    profile(kind) || crate::folder::profile(kind)
}

/// Guests that install the complete Bloatmark application. The release suite
/// uses the same install paths, shortcuts and session budget.
pub(crate) fn profile(kind: &str) -> bool {
    matches!(kind, INSTALL | UPGRADE) || crate::release::profile(kind)
}

pub(crate) fn check_drive(letter: Option<&str>) -> Result<()> {
    ensure(
        letter == Some("G"),
        "alpha, release and folder verification require a controller built with BLOATMARK_LAB_DISK=G",
    )
}

#[derive(Clone, Copy)]
struct Input {
    folder: &'static str,
    version: &'static str,
    product: &'static str,
    exe: &'static str,
}

const PREVIOUS: Input = Input {
    folder: "previous",
    version: "0.0.65535",
    product: "Bloatmark Lab Previous",
    exe: release::PREVIOUS_SHA256,
};
const ALPHA: Input = Input {
    folder: "alpha",
    version: "0.1.0",
    product: "Bloatmark Alpha 1",
    exe: release::ALPHA_SHA256,
};
const NEXT: Input = Input {
    folder: "next",
    version: "0.1.1",
    product: "Bloatmark Lab Next",
    exe: release::NEXT_SHA256,
};

pub(crate) fn product_name(version: &str) -> Result<&'static str> {
    [PREVIOUS, ALPHA, NEXT]
        .iter()
        .find(|i| i.version == version)
        .map(|i| i.product)
        .ok_or_else(|| "unexpected alpha fixture version".into())
}

fn package(input: Input) -> Result<Package> {
    let dir = Path::new("out/alpha1-msi/builds").join(input.folder);
    let built = Built::open(&dir)?;
    let info = release::preflight(built.bytes, input.version, input.exe)?;
    ensure(
        built.receipt["inspection"] == serde_json::to_value(&info)?
            && info.sha256 == built.sha256
            && info.product_name == input.product
            && info.version == input.version
            && info.file_count == 295
            && info.component_count == 296
            && inputs::desktop_layout(&info),
        "expected the reviewed Windows x64 alpha package layout",
    )?;
    Ok(Package {
        msi: built.msi,
        sha256: built.sha256,
        exe_sha256: input.exe.to_owned(),
        sums_sha256: None,
        version: input.version.to_owned(),
        product: info.product_code,
        family: info.upgrade_code,
    })
}

fn matrix(previous: Package, alpha: Package, next: Package) -> Result<[Pair; 2]> {
    for (p, spec) in [(&previous, PREVIOUS), (&alpha, ALPHA), (&next, NEXT)] {
        ensure(
            p.version == spec.version
                && p.exe_sha256 == spec.exe
                && inputs::hex_digest(&p.sha256)
                && p.family == alpha.family
                && !p.family.is_empty()
                && !p.product.is_empty(),
            "unexpected alpha version, executable or upgrade family",
        )?;
    }
    for (a, b) in [(&previous, &alpha), (&alpha, &next), (&previous, &next)] {
        ensure(
            a.sha256 != b.sha256 && a.product != b.product && a.exe_sha256 != b.exe_sha256,
            "alpha verification requires three distinct applications in one upgrade family",
        )?;
    }
    // One file and one digest in both jobs. Stage verifies each copy and
    // refuses a changed package even between the two independent guests.
    Ok([
        Pair {
            name: INSTALL,
            a: alpha.clone(),
            b: next,
        },
        Pair {
            name: UPGRADE,
            a: previous,
            b: alpha,
        },
    ])
}

pub(crate) fn pairs() -> Result<[Pair; 2]> {
    check_drive(option_env!("BLOATMARK_LAB_DISK"))?;
    matrix(package(PREVIOUS)?, package(ALPHA)?, package(NEXT)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trial::Inputs;
    fn fixture(input: Input, digest: &str) -> Package {
        Package {
            msi: Path::new(input.folder).join("package.msi"),
            sha256: digest.repeat(64),
            exe_sha256: input.exe.to_owned(),
            sums_sha256: None,
            version: input.version.to_owned(),
            product: input.product.to_owned(),
            family: "same".to_owned(),
        }
    }

    #[test]
    fn both_matrix_edges_exercise_the_same_published_bytes() -> Result<()> {
        let [first, second] = matrix(
            fixture(PREVIOUS, "a"),
            fixture(ALPHA, "b"),
            fixture(NEXT, "c"),
        )?;
        assert_eq!((first.name, second.name), (INSTALL, UPGRADE));
        assert_eq!(first.a.msi, second.b.msi);
        assert_eq!(first.a.sha256, second.b.sha256);
        assert_eq!(first.a.product, second.b.product);
        assert_eq!(first.a.exe_sha256, release::ALPHA_SHA256);
        assert_eq!(
            first.job()["baseline_sha256"],
            second.job()["candidate_sha256"]
        );
        for p in [first, second] {
            assert_eq!(p.job().as_object().unwrap().len(), 5);
            assert_eq!(p.job()["baseline_exe_sha256"], p.a.exe_sha256);
            assert_eq!(p.job()["candidate_exe_sha256"], p.b.exe_sha256);
        }
        Ok(())
    }

    // The reviewed plan of the published Alpha 1 run. Its pin is the digest of
    // these serialized bytes, so any change to the field set breaks the audit.
    #[cfg(windows)]
    #[test]
    fn the_published_alpha_plan_keeps_its_pin() -> Result<()> {
        let reviewed = |input: Input, sha256: &str, product: &str| Package {
            msi: Path::new("out/alpha1-msi/builds")
                .join(input.folder)
                .join("package.msi"),
            sha256: sha256.into(),
            exe_sha256: input.exe.into(),
            sums_sha256: None,
            version: input.version.into(),
            product: product.into(),
            family: "{D61D7F19-661E-80D0-BE93-24B33B32D136}".into(),
        };
        let pairs = matrix(
            reviewed(
                PREVIOUS,
                "763dbc5eee237460d0fe7d245b36ba7f275e486a249270531848356171fc2da4",
                "{AF54B8F4-F890-8943-8F78-4E18482491FD}",
            ),
            reviewed(
                ALPHA,
                "b9b405b19c9b92a547931a4e266663b20171a23c3730e6de011f89177c32c2b9",
                "{14D592BE-58EB-8C49-B903-7D041B6AFFC8}",
            ),
            reviewed(
                NEXT,
                "90eef6b5ce6916957d57392cb06e674236b664f6ebe6402fe31cb947b7955585",
                "{8252E332-F886-839C-A96B-C7744D51BF7A}",
            ),
        )?;
        let plan = inputs::Plan {
            media: inputs::ISO_DIGEST,
            agent: "c06a3c825249e5b868a3a3eaf75ca56537c9ea33c4f1271093077fcb1f3c12e8".into(),
            session: "a3ad08924cdf5290f7bdcffb2b2eb65112ac5f1a0b7ccfc7996fff244fac356f".into(),
            controller: "7d446e5d54cbe4e7c97ab1061915bdf2df9068ac42fe2f9725376842e4d6e40e".into(),
            pairs,
        };
        assert_eq!(
            plan.pin()?,
            "4a63879b890409e25e679dbafbec63a0ad3cec26a40c997e264489dcbac2dd65"
        );
        Ok(())
    }

    #[test]
    fn no_implicit_drive_or_substituted_lab_build() {
        for drive in [None, Some("C"), Some("E"), Some("g"), Some("G:")] {
            assert!(check_drive(drive).is_err());
        }
        assert!(check_drive(Some("G")).is_ok());
        assert!(!profile("bloatmark") && !profile("alpha"));
        assert!(product_name("0.1.0-alpha.1").is_err());
        let check = |a| matrix(fixture(PREVIOUS, "a"), a, fixture(NEXT, "c"));
        let mut a = fixture(ALPHA, "b");
        a.exe_sha256 = PREVIOUS.exe.into();
        assert!(check(a).is_err());
        let mut a = fixture(ALPHA, "b");
        a.product = NEXT.product.into();
        assert!(check(a).is_err());
        let mut a = fixture(ALPHA, "b");
        a.family = "different".into();
        assert!(check(a).is_err());
        assert!(check(fixture(ALPHA, "a")).is_err());
    }
}
