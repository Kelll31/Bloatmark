//! Independent, read-only corroboration after Windows has shut down.
//! Only known fixture paths are inspected, and only digests leave the guest.
use crate::{Result, ensure, inputs, write_new};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub(crate) fn present(root: &Path, relative: &str, file: bool) -> Result<bool> {
    let mut current = root.to_path_buf();
    inputs::regular(&current)?;
    for part in Path::new(relative).components() {
        ensure(
            matches!(part, std::path::Component::Normal(_)),
            "unexpected guest path component",
        )?;
        current.push(part.as_os_str());
        match current.symlink_metadata() {
            Ok(_) => inputs::regular(&current)?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err.into()),
        }
    }
    let m = current.metadata()?;
    ensure(
        if file { m.is_file() } else { m.is_dir() },
        "wrong guest object type",
    )?;
    Ok(true)
}

const CEDAR: &str = r"Users\BmReader\AppData\Local\Bloatmark.Cedar\project.txt";
const PREFERENCES: &str = r"Users\BmReader\AppData\Local\Bloatmark.Cedar\preferences.ini";
const BLOATMARK: &str = r"Users\BmReader\AppData\Local\Bloatmark.Verification\reviewed.json";

fn document(root: &Path, path: &str, expected: Option<&[u8]>) -> Result<String> {
    ensure(
        present(root, path, true)?,
        "saved guest data is missing after shutdown",
    )?;
    let abs = root.join(path);
    let len = abs.metadata()?.len();
    ensure(
        (1..=128 * 1024).contains(&len),
        "unexpected saved document size",
    )?;
    if let Some(bytes) = expected {
        ensure(
            fs::read(&abs)? == bytes,
            "Cedar document or preferences changed after shutdown",
        )?;
    }
    inputs::sha(&abs)
}

fn inspect(root: &Path, reports: &Path, kind: &str) -> Result<Value> {
    let (app, link) = match kind {
        "bloatmark" => (
            r"Program Files\local.bloatmark",
            r"ProgramData\Microsoft\Windows\Start Menu\Programs\Bloatmark.lnk",
        ),
        "cedar" => (
            r"Program Files\local.cedar",
            r"ProgramData\Microsoft\Windows\Start Menu\Programs\local.cedar.lnk",
        ),
        _ => return Err("unrecognized fixture".into()),
    };
    ensure(
        !present(root, app, false)?,
        "application directory remained after shutdown",
    )?;
    ensure(
        !present(root, link, true)?,
        "installed shortcut remained after shutdown",
    )?;
    let mut data =
        json!({"schema_version":1,"kind":kind,"directory_absent":true,"shortcut_absent":true});
    if kind == "cedar" {
        data["project_sha256"] = document(root, CEDAR, Some(b"Cedar project\r\n"))?.into();
        data["preferences_sha256"] =
            document(root, PREFERENCES, Some(b"[Editor]\r\nWrap=1\r\n"))?.into();
    } else {
        let hash = document(root, BLOATMARK, None)?;
        let approved = fs::read_to_string(reports.join("reviewed.sha256"))?;
        ensure(
            inputs::hex_digest(&approved) && hash == approved,
            "saved Bloatmark plan no longer matches the original hash",
        )?;
        data["project_sha256"] = hash.into();
    }
    Ok(data)
}

pub(super) fn confirm(root: &Path, out: &Path, kind: &str) -> Result<()> {
    let verified = inspect(root, &out.join("reports"), kind)?;
    write_new(
        &out.join("disk-check.json"),
        &serde_json::to_vec_pretty(&verified)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put(root: &Path, relative: &str, data: &[u8]) -> Result<()> {
        let file = root.join(relative);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, data)?;
        Ok(())
    }
    #[test]
    fn cedar_requires_unchanged_files_and_no_machine_shortcut() -> Result<()> {
        let disk = tempfile::tempdir()?;
        let root = disk.path();
        put(root, CEDAR, b"Cedar project\r\n")?;
        assert!(inspect(root, root, "cedar").is_err());
        put(root, PREFERENCES, b"[Editor]\r\nWrap=1\r\n")?;
        assert!(inspect(root, root, "cedar").is_ok());
        put(root, CEDAR, b"changed")?;
        assert!(inspect(root, root, "cedar").is_err());
        put(root, CEDAR, b"Cedar project\r\n")?;
        put(
            root,
            r"ProgramData\Microsoft\Windows\Start Menu\Programs\local.cedar.lnk",
            b"leftover",
        )?;
        assert!(inspect(root, root, "cedar").is_err());
        Ok(())
    }
    #[test]
    fn plan_hash_and_directory_removal_are_independent_requirements() -> Result<()> {
        let disk = tempfile::tempdir()?;
        let reports = tempfile::tempdir()?;
        let root = disk.path();
        put(root, BLOATMARK, b"test plan")?;
        let inspect_disk = || inspect(root, reports.path(), "bloatmark");
        put(reports.path(), "reviewed.sha256", "0".repeat(64).as_bytes())?;
        assert!(inspect_disk().is_err());
        let hash = inputs::sha(&root.join(BLOATMARK))?;
        put(reports.path(), "reviewed.sha256", hash.as_bytes())?;
        let receipt = inspect_disk()?;
        assert_eq!(receipt["project_sha256"], hash);
        assert!(!receipt.to_string().contains("test plan"));
        fs::create_dir_all(root.join(r"Program Files\local.bloatmark"))?;
        assert!(inspect_disk().is_err());
        assert!(present(root, r"..\other", false).is_err());
        assert!(inspect(root, reports.path(), "unknown").is_err());
        Ok(())
    }
}
