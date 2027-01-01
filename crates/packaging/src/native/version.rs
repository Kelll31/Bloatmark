//! File.Version and File.Language are properties of the actual payload.
//! The package version is unrelated and must never be substituted.
use super::{Project, Value, mismatch, portable};
use crate::Result;
use std::collections::BTreeMap;

/// Width of the File.Language column.
const MAX_LANGUAGES: usize = 20;

pub(super) struct Columns {
    pub(super) by_id: BTreeMap<String, (Value, Value)>,
    pub(super) attributes: i32,
}

type Pin = (&'static str, &'static str, &'static str); // version, MSI SHA-256, EXE SHA-256

// These are the only two historical MSIs whose approved EXE had version
// resources but whose File rows were authored with two NULLs. A rebuilt MSI
// with identical ProductCode and payload is not one of these archives.
const ARCHIVES: [Pin; 2] = [
    (
        "0.1.0",
        "06120b94aff96a547438e2cf3550015f7704af9167ae6d27fc3a194b60b2b418",
        "572fe7356e52529440d03774602d700cd7973192526793c7beea16317bab1f72",
    ),
    (
        "0.1.1",
        "aff51dc8076b590d46122b06e95c79e1473823f7d26b9f2bf47bfce94596f7cd",
        "7e5f600fcd484c6dcb81331c6418a968c83550121491144ac2b07827994aea2a",
    ),
];

// The remaining archived fixtures used compressed package and file flags,
// but their version data must still be derived from the verified bytes.
const CEDAR: [Pin; 4] = [
    (
        "1.0.0",
        "8c8118141889d928a0d020d3dcbd436bb3c57d75e528e15da28cd01adec9cc3c",
        "073772b3fb7d39752966b63dd87b68fbffd249b2a3af965ba791e9475366102e",
    ),
    (
        "1.1.0",
        "90507d6cdef9ad64c03a239d0676f0c3fc9aee447ae2237a6fe6b0385b9c2501",
        "19f8cfff1f5a7367808acef46cccdc8c0e7c0e905ae294cf6d3550207e49ef96",
    ),
    (
        "1.0.0",
        "8e094fff582247cf5188fc290076ad39fb8d13be1349c3dc1a8b2415a0f43ed1",
        "447bcaf3ba315e89907c659d80c1ac8d52ec8059e6adc692be5cf866f4188484",
    ),
    (
        "1.1.0",
        "9d9851697a79136d8ae58369221f186b62a5955b73774458807c5b309ffcecd4",
        "c4a9d91060a8d980f347bdf914df90d78918510cb38186e04bd455e4311f929a",
    ),
];
const VERSIONED_CANDIDATE: Pin = (
    "0.1.1",
    "1b5eabf87688c56875a1c2149c48c4fae72cb6b4b46ebb744445684f198c51f5",
    ARCHIVES[1].2,
);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Template {
    Current,
    ArchivedCompression,
    ArchivedWithoutVersion,
}

impl Template {
    fn attributes(self) -> i32 {
        match self {
            // Summary WordCount=2 already declares compressed media (ICE39).
            Self::Current => 0,
            Self::ArchivedCompression | Self::ArchivedWithoutVersion => 0x4000,
        }
    }
}

fn template(p: &Project, package: Option<&str>) -> Template {
    let (Some(msi), [file]) = (package, p.files.as_slice()) else {
        return Template::Current;
    };
    let pin = (p.version.as_str(), msi, file.digest.as_str());
    match (p.app_id.as_str(), file.target.as_str()) {
        ("local.bloatmark", "app/bloatmark.exe") if ARCHIVES.contains(&pin) => {
            Template::ArchivedWithoutVersion
        }
        ("local.bloatmark", "app/bloatmark.exe") if pin == VERSIONED_CANDIDATE => {
            Template::ArchivedCompression
        }
        ("local.cedar", "app/Cedar.exe") if CEDAR.contains(&pin) => Template::ArchivedCompression,
        _ => Template::Current,
    }
}

pub(super) fn columns(p: &Project, package: Option<&str>) -> Result<Columns> {
    let policy = template(p, package);
    let mut by_id = BTreeMap::new();
    for file in &p.files {
        let named = |e: crate::Error| mismatch(&format!("{}: {e}", file.target));
        if portable::digest(&file.bytes) != file.digest {
            return Err(mismatch("payload changed before reading its version"));
        }
        let pair = if policy == Template::ArchivedWithoutVersion || !file.bytes.starts_with(b"MZ") {
            (Value::Null, Value::Null)
        } else {
            #[cfg(windows)]
            let info = super::file_version::read(&file.bytes).map_err(named)?;
            #[cfg(not(windows))]
            let info = super::pe::read(&file.bytes).map_err(named)?;
            values(info).map_err(named)?
        };
        by_id.insert(file.id.clone(), pair);
    }
    Ok(Columns {
        by_id,
        attributes: policy.attributes(),
    })
}

/// File.Language holds 20 characters. A longer list keeps its first whole
/// identifiers, and the version still decides which file is newer.
pub(super) fn fitting(languages: &str) -> &str {
    if languages.len() <= MAX_LANGUAGES {
        return languages;
    }
    let end = languages[..=MAX_LANGUAGES].rfind(',').unwrap_or_default();
    &languages[..end]
}

fn values(info: Option<(String, String)>) -> Result<(Value, Value)> {
    let Some((version, language)) = info else {
        return Ok((Value::Null, Value::Null));
    };
    let number = |s: &str| s.parse::<u16>().is_ok_and(|v| v.to_string() == s);
    if version.split('.').count() != 4
        || !version.split('.').all(number)
        || (!language.is_empty() && !language.split(',').all(number))
    {
        return Err(mismatch("invalid MSI file version or language list"));
    }
    let language = match fitting(&language) {
        "" => Value::Null,
        languages => Value::Str(languages.into()),
    };
    Ok((Value::Str(version), language))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_pinned_original_can_request_the_old_template() {
        for pin in ARCHIVES
            .into_iter()
            .chain(CEDAR)
            .chain([VERSIONED_CANDIDATE])
        {
            let (version, msi, exe) = pin;
            let bytes = b"fixture".to_vec();
            let hash = portable::digest(&bytes);
            let mut p = if CEDAR.contains(&pin) {
                Project::expected_cedar(version, &hash, bytes)
            } else {
                Project::expected_bloatmark(version, &hash, bytes)
            }
            .unwrap();
            assert_eq!(template(&p, Some(msi)), Template::Current);
            p.files[0].digest = exe.into();
            let historical = template(&p, Some(msi));
            assert_eq!(historical.attributes(), 0x4000);
            assert_eq!(
                historical == Template::ArchivedWithoutVersion,
                ARCHIVES.contains(&pin)
            );
            assert_eq!(template(&p, None), Template::Current);
            assert_eq!(template(&p, Some(&"f".repeat(64))), Template::Current);
            // Even both matching identifiers cannot waive the payload digest check.
            assert!(columns(&p, Some(msi)).is_err());
            p.version = "0.1.2".into();
            assert_eq!(template(&p, Some(msi)), Template::Current);
        }
    }

    #[test]
    fn a_long_language_list_keeps_whole_identifiers() {
        let read = |text: &str| values(Some(("1.2.3.4".into(), text.into()))).unwrap().1;
        assert_eq!(
            read("1040,1036,1031,1033"),
            Value::Str("1040,1036,1031,1033".into())
        );
        assert_eq!(
            read("1041,1040,1036,1031,1033"),
            Value::Str("1041,1040,1036,1031".into())
        );
        assert_eq!(
            read("9,1040,1036,1031,1033"),
            Value::Str("9,1040,1036,1031".into())
        );
    }

    #[test]
    fn version_and_language_fields_are_numeric() {
        assert_eq!(values(None).unwrap(), (Value::Null, Value::Null));
        assert_eq!(
            values(Some(("1.2.3.4".into(), String::new()))).unwrap(),
            (Value::Str("1.2.3.4".into()), Value::Null)
        );
        for (ver, lang) in [
            ("1.2.3", "1033"),
            ("1.2.3.65536", "1033"),
            ("1.2.3.4", "1033,"),
            ("1.2.3.4", "1033,1034,1035,1036,1037,x"),
        ] {
            assert!(values(Some((ver.into(), lang.into()))).is_err());
        }
    }
}
