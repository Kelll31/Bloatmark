//! Start a release run from the Windows image of a finished, passed run.
//! The earlier run is only read. Its parent disk is copied, and the copy must
//! match the digest that the operator reviewed before any guest disk is made.
//! The empty guests already exist by then and stay after a failed copy.
use crate::{
    Audit, Result,
    disks::{Base, inspect_base},
    ensure,
    inputs::{self, checked_copy, regular},
    recovery::{data, small},
    write_new,
};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(crate) struct Donor {
    root: PathBuf,
    digest: String,
}

impl Donor {
    pub(crate) fn approved(root: &Path, owner: Uuid, digest: &str, media: &str) -> Result<Self> {
        ensure(
            inputs::hex_digest(digest),
            "expected a reviewed base digest",
        )?;
        regular(root)?;
        let result = data(&root.join("result.json"))?;
        ensure(
            result["schema_version"] == 1
                && result["run_id"] == owner.to_string()
                && result["passed"] == true
                && result["base_unchanged"] == true,
            "a base may come only from a finished, passed run",
        )?;
        ensure(
            data(&root.join("inputs.json"))?["media"] == media,
            "the earlier run used another Windows image",
        )?;
        ensure(
            small(&root.join("base.sha256"))? == format!("{digest}  Base.vhdx\n"),
            "reviewed digest differs from the earlier run",
        )?;
        let source = root.join("Base.vhdx");
        regular(&source)?;
        ensure(source.is_file(), "earlier base disk is missing")?;
        Ok(Self {
            root: root.to_owned(),
            digest: digest.to_owned(),
        })
    }

    pub(crate) fn copy(&self, a: &Audit) -> Result<Base> {
        let source = self.root.join("Base.vhdx");
        let path = a.root.join("Base.vhdx");
        write_new(
            &a.root.join("base-origin.json"),
            &serde_json::to_vec_pretty(&serde_json::json!({
                "schema_version":1,"source":source,"sha256":self.digest
            }))?,
        )?;
        inspect_base(&source)?;
        a.note("Copying the verified Windows base of an earlier passed run")?;
        checked_copy(&source, &path, &self.digest)?;
        inspect_base(&path)?;
        a.note("Copied base matches the reviewed SHA-256")?;
        Ok(Base {
            path,
            digest: self.digest.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    const MEDIA: &str = "media-digest";

    fn finished(owner: Uuid, digest: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, bytes: String| fs::write(dir.path().join(name), bytes).unwrap();
        put(
            "result.json",
            json!({"schema_version":1,"run_id":owner.to_string(),"passed":true,"base_unchanged":true})
                .to_string(),
        );
        put("inputs.json", json!({ "media": MEDIA }).to_string());
        put("base.sha256", format!("{digest}  Base.vhdx\n"));
        put("Base.vhdx", "test-only disk".into());
        dir
    }

    #[test]
    fn a_passed_run_with_the_reviewed_digest_is_accepted() {
        let (owner, digest) = (Uuid::new_v4(), "a".repeat(64));
        let run = finished(owner, &digest);
        let donor = Donor::approved(run.path(), owner, &digest, MEDIA).unwrap();
        assert_eq!(donor.root, run.path());
        assert_eq!(donor.digest, digest);
    }

    #[test]
    fn another_owner_digest_or_windows_image_is_refused() {
        let (owner, digest) = (Uuid::new_v4(), "a".repeat(64));
        let run = finished(owner, &digest);
        let root = run.path();
        assert!(Donor::approved(root, Uuid::new_v4(), &digest, MEDIA).is_err());
        assert!(Donor::approved(root, owner, &"b".repeat(64), MEDIA).is_err());
        assert!(Donor::approved(root, owner, "short", MEDIA).is_err());
        assert!(Donor::approved(root, owner, &digest, "other").is_err());
    }

    #[test]
    fn failed_changed_or_incomplete_runs_are_refused() {
        let (owner, digest) = (Uuid::new_v4(), "a".repeat(64));
        for (field, value) in [
            ("passed", json!(false)),
            ("base_unchanged", json!(false)),
            ("schema_version", json!(2)),
        ] {
            let run = finished(owner, &digest);
            let path = run.path().join("result.json");
            let mut result: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            result[field] = value;
            fs::write(&path, result.to_string()).unwrap();
            assert!(Donor::approved(run.path(), owner, &digest, MEDIA).is_err());
        }
        for missing in ["result.json", "inputs.json", "base.sha256", "Base.vhdx"] {
            let run = finished(owner, &digest);
            fs::remove_file(run.path().join(missing)).unwrap();
            assert!(Donor::approved(run.path(), owner, &digest, MEDIA).is_err());
        }
    }
}
