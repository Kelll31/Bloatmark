//! Exact Windows x64 release profile for the published 0.1.0-alpha.1 ZIP.
//! This is separate from the user-controlled portable importer. The only two
//! alternative executables are enrolled, private Windows Installer test inputs.
//! No path read from an MSI, a local checksum file or a job becomes a host path.

use crate::{Build, Error, Inspection, Result, artifact, model, native, portable, project};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::path::Path;

pub(crate) const APP: &str = "Bloatmark";
pub const PREVIOUS_SHA256: &str =
    "572fe7356e52529440d03774602d700cd7973192526793c7beea16317bab1f72";
pub const ALPHA_SHA256: &str = "239cf4cf30355559ebfb9c7af4db48ba87af63e0920f89ead74ab1ead910b5b4";
pub const NEXT_SHA256: &str = "7e5f600fcd484c6dcb81331c6418a968c83550121491144ac2b07827994aea2a";
pub const STUDIO_SHA256: &str = "b903ed877380465b6bf0b4cc7e1da91f45246c979be208d845ebe167144fd925";

const MANIFEST: &str = include_str!("release/alpha1-sha256.txt");
const MAIN: &str = "bloatmark.exe";
const SUMS: &str = "SHA256SUMS";
const COUNT: usize = 295;
const SINGLE: u64 = 16 << 20;
const TOTAL: u64 = 40 << 20;
const ICON: &str = "e51a1f5cf0c98d9d7803bb391c3eb8d49f060c9bd3afb87f469f1b44adeb13c2";
type Files = BTreeMap<&'static str, String>;
type Objects = BTreeMap<String, Vec<u8>>;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Profile {
    pub version: &'static str,
    pub display: &'static str,
    pub exe: &'static str,
    sums: &'static str,
}

const ALPHA: Profile = Profile {
    version: "0.1.0",
    display: "Bloatmark Alpha 1",
    exe: ALPHA_SHA256,
    sums: "9fd6ad85bb6c5ca770cdcb3ff9ec23100ff3ee899bae293d994044b2c037e366",
};

fn fail(what: impl Into<String>) -> Error {
    Error::Verification(what.into())
}

fn profile(version: &str) -> Result<Profile> {
    match version {
        "0.1.0" => Ok(ALPHA),
        "0.0.65535" => Ok(Profile {
            version: "0.0.65535",
            display: "Bloatmark Lab Previous",
            exe: PREVIOUS_SHA256,
            sums: "5fd49710e931dfb082a3469dcae26f8b0f2eebfcd29adf0cd60669f535e2f376",
        }),
        "0.1.1" => Ok(Profile {
            version: "0.1.1",
            display: "Bloatmark Lab Next",
            exe: NEXT_SHA256,
            sums: "27b18fbfca925b2b26793a9f8e685a51246fbeb91fe3c40b2596739f8bc472ca",
        }),
        _ => Err(fail("unknown Bloatmark release profile")),
    }
}

fn manifest(p: Profile) -> Result<(Files, Vec<u8>)> {
    if portable::digest(MANIFEST.as_bytes()) != ALPHA.sums {
        return Err(fail("unexpected published SHA256SUMS"));
    }
    let mut files = Files::new();
    let mut folded = BTreeSet::new();
    let mut normalized = String::new();
    for line in MANIFEST.lines() {
        let (hash, path) = line
            .split_once("  ")
            .ok_or_else(|| fail("invalid release manifest"))?;
        if !model::safe_target(path)
            || !model::valid_hash(hash)
            || !folded.insert(path.to_ascii_lowercase())
            || path.eq_ignore_ascii_case(SUMS)
        {
            return Err(fail("ambiguous release manifest"));
        }
        let hash = match path {
            MAIN if hash == ALPHA_SHA256 => p.exe,
            MAIN => return Err(fail("unexpected published launcher")),
            _ => hash,
        };
        files.insert(path, hash.into());
        normalized.push_str(hash);
        normalized.push_str("  ");
        normalized.push_str(path);
        normalized.push('\n');
    }
    files.insert(SUMS, p.sums.into());
    if files.len() != COUNT
        || portable::digest(normalized.as_bytes()) != p.sums
        || files.get(MAIN).map(String::as_str) != Some(p.exe)
        || files.get("bloatmark-studio.exe").map(String::as_str) != Some(STUDIO_SHA256)
    {
        return Err(fail("release profile checksum mismatch"));
    }
    Ok((files, normalized.into_bytes()))
}

fn ingest(objects: &mut Objects, hash: &str, data: Vec<u8>, label: &str) -> Result<()> {
    if portable::digest(&data) != hash {
        return Err(fail(format!("release checksum mismatch for {label}")));
    }
    objects.entry(hash.to_owned()).or_insert(data);
    Ok(())
}

fn read_tree(root: &Path, files: &Files) -> Result<Objects> {
    portable::check_path(root)?;
    let mut dirs = BTreeSet::from(["site/v1/series"]);
    for path in files.keys() {
        dirs.extend(path.match_indices('/').map(|(i, _)| &path[..i]));
    }
    let mut missing = files.clone();
    let mut pending = vec![root.to_owned()];
    let mut objects = Objects::new();
    let mut remaining = TOTAL;
    while let Some(dir) = pending.pop() {
        portable::check_path(&dir)?;
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            portable::check_path(&path)?;
            let relative = path
                .strip_prefix(root)
                .ok()
                .and_then(Path::to_str)
                .ok_or_else(|| fail("invalid release path"))?
                .replace(std::path::MAIN_SEPARATOR, "/");
            let meta = std::fs::symlink_metadata(&path)?;
            if meta.is_dir() && dirs.remove(relative.as_str()) {
                pending.push(path);
            } else if meta.is_file()
                && let Some(hash) = missing.remove(relative.as_str())
            {
                let bytes = portable::read_local(&path, remaining.min(SINGLE))?;
                remaining -= bytes.len() as u64;
                ingest(&mut objects, &hash, bytes, &relative)?;
            } else {
                return Err(fail("unexpected entry in Bloatmark release directory"));
            }
        }
    }
    if !missing.is_empty() || !dirs.is_empty() {
        return Err(fail("incomplete Bloatmark release directory"));
    }
    Ok(objects)
}

/// Read-only comparison of all files, their exact relative names, and all
/// directories including the empty catalog. Reject any additional entry.
pub fn check_installed(root: &Path, version: &str) -> Result<()> {
    let (files, _) = manifest(profile(version)?)?;
    read_tree(root, &files)?;
    Ok(())
}

fn desktop(p: Profile, files: &Files, objects: Objects) -> Result<project::Project> {
    let project = project::Project::desktop(p, files, objects)?;
    if project.files.iter().filter(|f| f.shortcut).count() != 2
        || project.product_icon().map(portable::digest).as_deref() != Some(ICON)
    {
        return Err(fail("unexpected Bloatmark icon or launcher selection"));
    }
    Ok(project)
}

/// Build the signed-off ZIP payload, optionally substituting exactly one
/// enrolled lab executable for an adjacent test version. No package is run.
pub fn build(root: &Path, version: &str, lab_exe: Option<&Path>, out: &Path) -> Result<Build> {
    let p = profile(version)?;
    let mut objects = read_tree(root, &manifest(ALPHA)?.0)?;
    let (files, sums) = manifest(p)?;
    match (p.exe == ALPHA_SHA256, lab_exe) {
        (true, None) => (),
        (false, Some(path)) => {
            objects.remove(ALPHA_SHA256);
            objects.remove(ALPHA.sums);
            ingest(
                &mut objects,
                p.exe,
                portable::read_local(path, SINGLE)?,
                MAIN,
            )?;
            ingest(&mut objects, p.sums, sums, SUMS)?;
        }
        _ => return Err(fail("unexpected release executable substitution")),
    }
    let project = desktop(p, &files, objects)?;
    let built = artifact::build_native(&project, p.sums, out)?;
    drop(project);
    let readback = preflight(
        portable::read_local(&out.join("package.msi"), TOTAL)?,
        version,
        p.exe,
    )?;
    if readback != built.inspection {
        return Err(fail("release MSI changed after build"));
    }
    Ok(built)
}

/// Host and guest preflight. Recreate the approved project from the embedded
/// manifest and digest-checked cabinet without trusting paths in MSI tables.
pub fn preflight(bytes: Vec<u8>, version: &str, exe_hash: &str) -> Result<Inspection> {
    let p = profile(version)?;
    if p.exe != exe_hash || bytes.len() as u64 > TOTAL {
        return Err(fail("wrong release enrollment or oversized MSI"));
    }
    let (files, _) = manifest(p)?;
    let mut db = msi::Package::open(Cursor::new(bytes.as_slice()))?;
    let mut compressed = Vec::new();
    db.read_stream("payload.cab")?
        .take(TOTAL + 1)
        .read_to_end(&mut compressed)?;
    drop(db);
    if compressed.len() as u64 > TOTAL {
        return Err(fail("oversized release cabinet"));
    }
    let mut cabinet = cab::Cabinet::new(Cursor::new(compressed))?;
    if cabinet.folder_entries().len() != COUNT {
        return Err(fail("unexpected release cabinet layout"));
    }
    // Require one ordered member per compression folder and exactly the
    // File identifiers derived from the fixed paths, never CAB-provided paths.
    for (folder, path) in cabinet.folder_entries().zip(files.keys()) {
        let mut members = folder.file_entries();
        if folder.compression_type() != cab::CompressionType::MsZip
            || folder.num_data_blocks() == 0
            || !folder.reserve_data().is_empty()
            || members.len() != 1
            || members.next().is_none_or(|m| {
                m.name() != project::file_id(APP, path) || u64::from(m.uncompressed_size()) > SINGLE
            })
        {
            return Err(fail("unexpected release cabinet member"));
        }
    }
    let mut remaining = TOTAL;
    let mut objects = Objects::new();
    for (&path, hash) in &files {
        let limit = SINGLE.min(remaining);
        let mut data = Vec::new();
        cabinet
            .read_file(&project::file_id(APP, path))?
            .take(limit + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 > limit {
            return Err(fail("oversized release payload"));
        }
        remaining -= data.len() as u64;
        ingest(&mut objects, hash, data, path)?;
    }
    drop(cabinet);
    native::verify_bytes(bytes, &desktop(p, &files, objects)?)
}

#[cfg(test)]
mod tests;
