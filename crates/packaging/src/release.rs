//! Release packages with the full portable file set. A release is identified by
//! the SHA-256 of its SHA256SUMS file, which pins every other file. Alpha 1 is
//! compiled in together with two private executables that test its upgrades.
//! Later releases take the approved digest from the operator or a guest job.
//! This is separate from the user-controlled portable importer. No path read
//! from an MSI, a local checksum file or a job becomes a host path.

use crate::{Build, Error, Inspection, Result, artifact, model, native, portable, project};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::path::Path;

include!("../../../tools/version.rs");

pub(crate) const APP: &str = "Bloatmark";
/// The first public release. Its installer number predates the version ladder.
pub const PUBLISHED: &str = "0.1.0-alpha.1";
pub const PUBLISHED_SUMS_SHA256: &str =
    "9fd6ad85bb6c5ca770cdcb3ff9ec23100ff3ee899bae293d994044b2c037e366";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

pub const PREVIOUS_SHA256: &str =
    "572fe7356e52529440d03774602d700cd7973192526793c7beea16317bab1f72";
pub const ALPHA_SHA256: &str = "239cf4cf30355559ebfb9c7af4db48ba87af63e0920f89ead74ab1ead910b5b4";
pub const NEXT_SHA256: &str = "7e5f600fcd484c6dcb81331c6418a968c83550121491144ac2b07827994aea2a";
pub const STUDIO_SHA256: &str = "b903ed877380465b6bf0b4cc7e1da91f45246c979be208d845ebe167144fd925";

const MANIFEST: &str = include_str!("release/alpha1-sha256.txt");
const MAIN: &str = "bloatmark.exe";
const STUDIO: &str = "bloatmark-studio.exe";
const PROGRAMS: [&str; 3] = [MAIN, STUDIO, "bloatmark-community.exe"];
const NOTICES: [&str; 2] = ["LICENSE", "THIRD-PARTY-NOTICES.txt"];
const SUMS: &str = "SHA256SUMS";
/// Installed empty. The Index uses it to tell a bundled catalog from no site.
const CATALOG: &str = "site/v1/series";
const MAX_SUMS: u64 = 1 << 20;
const MAX_FILES: usize = 1000;
const SINGLE: u64 = 16 << 20;
const TOTAL: u64 = 40 << 20;
const ICON: &str = "e51a1f5cf0c98d9d7803bb391c3eb8d49f060c9bd3afb87f469f1b44adeb13c2";
type Files = BTreeMap<String, String>;
type Objects = BTreeMap<String, Vec<u8>>;

fn fail(what: impl Into<String>) -> Error {
    Error::Verification(what.into())
}

fn parts(semver: &str) -> Result<([u16; 3], &str, u16)> {
    let (core, label) = semver.split_once('-').unwrap_or((semver, ""));
    let invalid = || Error::Invalid(format!("unsupported release version {semver}"));
    let ordinal = release_ordinal(label).ok_or_else(invalid)?;
    if !model::msi_version(core) || semver.ends_with('-') {
        return Err(invalid());
    }
    let mut numbers = [0; 3];
    for (slot, text) in numbers.iter_mut().zip(core.split('.')) {
        *slot = text.parse().map_err(|_| invalid())?;
    }
    Ok((numbers, label, ordinal))
}

/// Windows Installer compares three numbers and ignores prerelease labels. A
/// thousand build numbers per patch keep alpha, beta, rc and final in order.
pub fn msi_version(semver: &str) -> Result<String> {
    let ([major, minor, patch], _, ordinal) = parts(semver)?;
    if semver == PUBLISHED {
        return Ok("0.1.0".into());
    }
    let version = format!(
        "{major}.{minor}.{}",
        u32::from(patch) * 1000 + u32::from(ordinal)
    );
    if !model::msi_version(&version) {
        return Err(Error::Invalid(format!(
            "no installer number left for {semver}"
        )));
    }
    Ok(version)
}

/// Name in Installed apps. Two prereleases in a row must be distinguishable.
pub fn product_name(semver: &str) -> Result<String> {
    let (_, label, _) = parts(semver)?;
    let core = semver.split('-').next().unwrap_or_default();
    let channel = match label.split_once('.') {
        None => return Ok(format!("{APP} {core}")),
        Some(("alpha", n)) => format!("Alpha {n}"),
        Some(("beta", n)) => format!("Beta {n}"),
        Some((_, n)) => format!("RC {n}"),
    };
    Ok(if core == "0.1.0" {
        format!("{APP} {channel}")
    } else {
        format!("{APP} {core} {channel}")
    })
}

/// The version of the private package that tests upgrades from this release.
pub fn lab_next() -> Result<String> {
    let (_, label, _) = parts(CURRENT)?;
    let (channel, number) = label
        .split_once('.')
        .ok_or_else(|| Error::Invalid("a final release has no next prerelease".into()))?;
    let core = CURRENT.split('-').next().unwrap_or_default();
    let number: u16 = number.parse().unwrap_or_default();
    let next = format!("{core}-{channel}.{}", number + 1);
    parts(&next)?;
    Ok(next)
}

/// One approved file list with its Windows Installer identity.
#[derive(Clone, Debug)]
pub struct Release {
    version: String,
    display: String,
    sums: String,
    manifest: String,
    files: Files,
    /// Version expected inside the three programs. Alpha 1 has none: its
    /// digests are compiled in and its resources all say 0.1.0.0.
    resources: Option<String>,
}

impl Release {
    fn parse(version: String, display: String, manifest: &str, approved: &str) -> Result<Self> {
        if !model::valid_hash(approved) {
            let message = "the approved digest must be a lowercase SHA-256 value";
            return Err(Error::Invalid(message.into()));
        }
        if portable::digest(manifest.as_bytes()) != approved {
            return Err(fail("SHA256SUMS differs from the approved release"));
        }
        let mut files = Files::new();
        let mut folded = BTreeSet::from([SUMS.to_ascii_lowercase()]);
        let mut folders = BTreeSet::from([CATALOG.to_owned()]);
        for line in manifest.lines() {
            let (hash, path) = line
                .split_once("  ")
                .ok_or_else(|| fail("invalid release manifest"))?;
            let lower = path.to_ascii_lowercase();
            if !model::safe_target(path)
                || !model::valid_hash(hash)
                || lower.starts_with(&format!("{CATALOG}/"))
            {
                return Err(fail("ambiguous release manifest"));
            }
            folders.extend(
                lower
                    .match_indices('/')
                    .map(|(at, _)| lower[..at].to_owned()),
            );
            if !folded.insert(lower) {
                return Err(fail("ambiguous release manifest"));
            }
            files.insert(path.into(), hash.into());
        }
        // Windows ignores case, so no file may share its name with a folder.
        if !folders.is_disjoint(&folded) {
            return Err(fail("ambiguous release manifest"));
        }
        if files.len() >= MAX_FILES
            || !PROGRAMS
                .iter()
                .chain(&NOTICES)
                .all(|f| files.contains_key(*f))
            || !files.keys().any(|f| f.starts_with("site/v1/"))
        {
            return Err(fail("incomplete release manifest"));
        }
        files.insert(SUMS.into(), approved.into());
        Ok(Self {
            version,
            display,
            sums: approved.into(),
            manifest: manifest.into(),
            files,
            resources: None,
        })
    }

    fn approved(semver: &str, manifest: &[u8], sums: &str) -> Result<Self> {
        if semver == PUBLISHED && sums != PUBLISHED_SUMS_SHA256 {
            return Err(fail("the published release has other contents"));
        }
        let text = std::str::from_utf8(manifest).map_err(|_| fail("invalid release manifest"))?;
        let mut release = Self::parse(msi_version(semver)?, product_name(semver)?, text, sums)?;
        if semver != PUBLISHED {
            let ([major, minor, patch], _, ordinal) = parts(semver)?;
            release.resources = Some(format!("{major}.{minor}.{patch}.{ordinal}"));
        }
        Ok(release)
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn product_name(&self) -> &str {
        &self.display
    }

    pub fn exe_sha256(&self) -> &str {
        &self.files[MAIN]
    }

    pub fn studio_sha256(&self) -> &str {
        &self.files[STUDIO]
    }

    pub fn sums_sha256(&self) -> &str {
        &self.sums
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    /// Alpha 1 and its two lab neighbours predate the measured comparison.
    /// Their default demo is the training example with a packaging plan.
    pub(crate) fn original_demo(&self) -> bool {
        self.resources.is_none()
    }

    pub(crate) fn files(&self) -> &Files {
        &self.files
    }

    /// Read-only comparison of all files, their exact relative names, and all
    /// directories including the empty catalog. Reject any additional entry.
    pub fn check_installed(&self, root: &Path) -> Result<()> {
        read_tree(root, &self.files, &[CATALOG]).map(drop)
    }
}

/// Alpha 1, or one of the two private neighbours that differ from it only in
/// the main executable. Callers use the installer version as the key.
pub(crate) fn enrolled(version: &str) -> Result<Release> {
    let (display, exe, sums) = match version {
        "0.1.0" => ("Bloatmark Alpha 1", ALPHA_SHA256, PUBLISHED_SUMS_SHA256),
        "0.0.65535" => (
            "Bloatmark Lab Previous",
            PREVIOUS_SHA256,
            "5fd49710e931dfb082a3469dcae26f8b0f2eebfcd29adf0cd60669f535e2f376",
        ),
        "0.1.1" => (
            "Bloatmark Lab Next",
            NEXT_SHA256,
            "27b18fbfca925b2b26793a9f8e685a51246fbeb91fe3c40b2596739f8bc472ca",
        ),
        _ => return Err(fail("unknown Bloatmark release profile")),
    };
    let release = Release::parse(
        version.into(),
        display.into(),
        &MANIFEST.replace(ALPHA_SHA256, exe),
        sums,
    )?;
    if release.exe_sha256() != exe || release.studio_sha256() != STUDIO_SHA256 {
        return Err(fail("release profile checksum mismatch"));
    }
    Ok(release)
}

fn ingest(objects: &mut Objects, hash: &str, data: Vec<u8>, label: &str) -> Result<()> {
    if portable::digest(&data) != hash {
        return Err(fail(format!("release checksum mismatch for {label}")));
    }
    objects.entry(hash.to_owned()).or_insert(data);
    Ok(())
}

/// Read-only comparison of an installed folder with its complete file list.
pub(crate) fn check_tree(root: &Path, files: &Files) -> Result<()> {
    let limits = (portable::MAX_SINGLE, portable::MAX_TOTAL);
    read_within(root, files, &[], limits).map(drop)
}

fn read_tree(root: &Path, files: &Files, empty: &[&str]) -> Result<Objects> {
    read_within(root, files, empty, (SINGLE, TOTAL))
}

fn read_within(
    root: &Path,
    files: &Files,
    empty: &[&str],
    (single, total): (u64, u64),
) -> Result<Objects> {
    portable::check_path(root)?;
    let mut dirs = empty.iter().copied().collect::<BTreeSet<_>>();
    for path in files.keys() {
        dirs.extend(path.match_indices('/').map(|(i, _)| &path[..i]));
    }
    let mut missing = files.clone();
    let mut pending = vec![root.to_owned()];
    let mut objects = Objects::new();
    let mut remaining = total;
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
                let bytes = portable::read_local(&path, remaining.min(single))?;
                remaining -= bytes.len() as u64;
                ingest(&mut objects, &hash, bytes, &relative)?;
            } else {
                return Err(fail("unexpected entry in the application directory"));
            }
        }
    }
    if !missing.is_empty() || !dirs.is_empty() {
        return Err(fail("incomplete application directory"));
    }
    Ok(objects)
}

/// The three programs must carry the version that the package announces. This
/// refuses programs of another version and a build without the resource
/// compiler. It cannot tell two builds of the same version apart.
fn check_programs(release: &Release, objects: &Objects) -> Result<()> {
    let Some(expected) = &release.resources else {
        return Ok(());
    };
    for program in PROGRAMS {
        let bytes = objects
            .get(&release.files[program])
            .ok_or_else(|| fail("missing release object"))?;
        let actual = native::file_version(bytes)?;
        if actual.as_ref() != Some(expected) {
            let actual = actual.as_deref().unwrap_or("no version");
            return Err(fail(format!("{program} has {actual}, expected {expected}")));
        }
    }
    Ok(())
}

fn desktop(release: &Release, objects: Objects) -> Result<project::Project> {
    check_programs(release, &objects)?;
    let project = project::Project::desktop(release, objects)?;
    if project.files.iter().filter(|f| f.shortcut).count() != 2
        || project.product_icon().map(portable::digest).as_deref() != Some(ICON)
    {
        return Err(fail("unexpected Bloatmark icon or launcher selection"));
    }
    Ok(project)
}

fn package(release: &Release, objects: Objects, out: &Path) -> Result<Build> {
    let project = desktop(release, objects)?;
    let built = artifact::build_native(&project, &release.sums, out)?;
    drop(project);
    let bytes = portable::read_local(&out.join("package.msi"), TOTAL)?;
    if verify(bytes, release)? != built.inspection {
        return Err(fail("release MSI changed after build"));
    }
    Ok(built)
}

/// Rebuild Alpha 1 from its published ZIP, optionally substituting exactly one
/// enrolled lab executable for an adjacent test version. No package is run.
pub fn build(root: &Path, version: &str, lab_exe: Option<&Path>, out: &Path) -> Result<Build> {
    let release = enrolled(version)?;
    let mut objects = read_tree(root, &enrolled("0.1.0")?.files, &[CATALOG])?;
    match (release.sums == PUBLISHED_SUMS_SHA256, lab_exe) {
        (true, None) => (),
        (false, Some(path)) => {
            objects.remove(ALPHA_SHA256);
            objects.remove(PUBLISHED_SUMS_SHA256);
            let exe = portable::read_local(path, SINGLE)?;
            ingest(&mut objects, release.exe_sha256(), exe, MAIN)?;
            let sums = release.manifest.clone().into_bytes();
            ingest(&mut objects, &release.sums, sums, SUMS)?;
        }
        _ => return Err(fail("unexpected release executable substitution")),
    }
    package(&release, objects, out)
}

/// Package a verified portable directory. `sums` is the digest of the reviewed
/// SHA256SUMS file, so a directory that changed after its review is refused.
pub fn build_release(root: &Path, semver: &str, sums: &str, out: &Path) -> Result<Build> {
    let manifest = portable::read_local(&root.join(SUMS), MAX_SUMS)?;
    let release = Release::approved(semver, &manifest, sums)?;
    let objects = read_tree(root, &release.files, &[CATALOG])?;
    package(&release, objects, out)
}

/// Host and guest preflight for Alpha 1 and its two lab neighbours.
pub fn preflight(bytes: Vec<u8>, version: &str, exe_hash: &str) -> Result<Inspection> {
    let release = enrolled(version)?;
    if release.exe_sha256() != exe_hash {
        return Err(fail("wrong release enrollment"));
    }
    verify(bytes, &release)
}

/// The same preflight for any release whose SHA256SUMS digest was approved.
/// The file list comes from the package, but only after its digest matches.
pub fn preflight_release(
    bytes: Vec<u8>,
    semver: &str,
    sums: &str,
) -> Result<(Release, Inspection)> {
    let release = if semver == PUBLISHED {
        Release::approved(semver, MANIFEST.as_bytes(), sums)?
    } else {
        let mut cabinet = open_cabinet(&bytes)?;
        let manifest = member(&mut cabinet, SUMS, MAX_SUMS)?;
        Release::approved(semver, &manifest, sums)?
    };
    let inspection = verify(bytes, &release)?;
    Ok((release, inspection))
}

type Cabinet = cab::Cabinet<Cursor<Vec<u8>>>;

fn open_cabinet(bytes: &[u8]) -> Result<Cabinet> {
    if bytes.len() as u64 > TOTAL {
        return Err(fail("oversized MSI"));
    }
    let mut db = msi::Package::open(Cursor::new(bytes))?;
    let mut compressed = Vec::new();
    db.read_stream("payload.cab")?
        .take(TOTAL + 1)
        .read_to_end(&mut compressed)?;
    if compressed.len() as u64 > TOTAL {
        return Err(fail("oversized release cabinet"));
    }
    parse_cabinet(compressed)
}

/// Accept only the shape that the builder writes: one member at the start of
/// each compression folder. This runs before any decompression.
fn parse_cabinet(bytes: Vec<u8>) -> Result<Cabinet> {
    check_offsets(&bytes)?;
    let cabinet = cab::Cabinet::new(Cursor::new(bytes))?;
    if cabinet.folder_entries().len() > MAX_FILES {
        return Err(fail("unexpected release cabinet layout"));
    }
    for folder in cabinet.folder_entries() {
        let mut members = folder.file_entries();
        if folder.compression_type() != cab::CompressionType::MsZip
            || folder.num_data_blocks() == 0
            || !folder.reserve_data().is_empty()
            || members.len() != 1
            || members.any(|m| u64::from(m.uncompressed_size()) > SINGLE)
        {
            return Err(fail("unexpected release cabinet member"));
        }
    }
    Ok(cabinet)
}

/// The `cab` crate panics when a member starts beyond the data of its folder
/// and does not expose that offset, so read it from the CFFILE records.
fn check_offsets(cab: &[u8]) -> Result<()> {
    let invalid = || fail("unexpected release cabinet header");
    let short = |at: usize| {
        let bytes = cab.get(at..at + 2).ok_or_else(invalid)?;
        Ok::<_, Error>(u16::from_le_bytes([bytes[0], bytes[1]]))
    };
    let long = |at: usize| Ok::<_, Error>(u32::from(short(at)?) | u32::from(short(at + 2)?) << 16);
    let (first_file, file_count, flags) = (long(16)?, short(28)?, short(30)?);
    if flags != 0 {
        return Err(invalid());
    }
    let mut at = first_file as usize;
    for _ in 0..file_count {
        let folder_offset = long(at + 4)?;
        let name = cab.get(at + 16..).ok_or_else(invalid)?;
        let length = name.iter().position(|b| *b == 0).ok_or_else(invalid)?;
        if folder_offset != 0 {
            return Err(invalid());
        }
        at += 16 + length + 1;
    }
    Ok(())
}

fn member(cabinet: &mut Cabinet, path: &str, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    cabinet
        .read_file(&project::file_id(APP, path))?
        .take(limit + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(fail("oversized release payload"));
    }
    Ok(data)
}

/// Require exactly the File identifiers derived from the approved paths, in
/// order, never CAB-provided paths.
fn check_layout(cabinet: &Cabinet, files: &Files) -> Result<()> {
    if cabinet.folder_entries().len() != files.len() {
        return Err(fail("unexpected release cabinet layout"));
    }
    for (folder, path) in cabinet.folder_entries().zip(files.keys()) {
        let expected = project::file_id(APP, path);
        if folder.file_entries().any(|m| m.name() != expected) {
            return Err(fail("unexpected release cabinet member"));
        }
    }
    Ok(())
}

/// Recreate the approved project from its manifest and the digest-checked
/// cabinet, then compare the complete package without trusting MSI tables.
fn verify(bytes: Vec<u8>, release: &Release) -> Result<Inspection> {
    let mut cabinet = open_cabinet(&bytes)?;
    check_layout(&cabinet, &release.files)?;
    let mut remaining = TOTAL;
    let mut objects = Objects::new();
    for (path, hash) in &release.files {
        let data = member(&mut cabinet, path, SINGLE.min(remaining))?;
        remaining -= data.len() as u64;
        ingest(&mut objects, hash, data, path)?;
    }
    drop(cabinet);
    native::verify_bytes(bytes, &desktop(release, objects)?)
}

#[cfg(test)]
mod tests;
