use crate::{Decision, Entry, Error, Plan, Result, model, project};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File, Metadata};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

const MAX_SINGLE: u64 = 128 * 1024 * 1024;
pub(crate) const MAX_TOTAL: u64 = 256 * 1024 * 1024;
pub(crate) fn digest(data: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut result = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(&mut result, "{byte:02x}").expect("writing to a String");
    }
    result
}

#[cfg(windows)]
fn redirected(m: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn redirected(m: &Metadata) -> bool {
    m.is_symlink()
}

pub(crate) fn check_path(path: &Path) -> Result<()> {
    for component in path.components() {
        if let Component::Normal(name) = component
            && name.to_string_lossy().contains(':')
        {
            return Err(Error::Blocked(
                "alternate data streams are not package inputs or outputs".into(),
            ));
        }
        if matches!(component, Component::ParentDir) {
            return Err(Error::Blocked(
                "parent traversal is not a package path".into(),
            ));
        }
        #[cfg(windows)]
        if let Component::Prefix(prefix) = component
            && !matches!(
                prefix.kind(),
                std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
            )
        {
            return Err(Error::Blocked(
                "network or device roots are not supported".into(),
            ));
        }
    }
    for p in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(p) {
            Ok(m) if redirected(&m) => {
                return Err(Error::Blocked(
                    "reparse point or symbolic link in package path".into(),
                ));
            }
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

pub(crate) fn ensure_dir(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty() {
        return Ok(());
    }
    check_path(path)?;
    fs::create_dir_all(path)?;
    check_path(path)
}

pub(crate) fn new_dir(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty() || path.file_name().is_none() {
        return Err(Error::Invalid("choose an unused output directory".into()));
    }
    check_path(path)?;
    if let Some(parent) = path.parent() {
        ensure_dir(parent)?;
    }
    fs::create_dir(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Error::Invalid("output directory already exists".into())
        } else {
            Error::Io(e)
        }
    })?;
    Ok(())
}

pub(crate) fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    check_path(path)?;
    let mut f = File::create_new(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

pub(crate) fn read_local(path: &Path, limit: u64) -> Result<Vec<u8>> {
    check_path(path)?;
    let mut opts = File::options();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ);
    }
    let file = opts.open(path)?;
    let metadata = file.metadata()?;
    if redirected(&metadata) || !metadata.is_file() || metadata.len() > limit {
        return Err(Error::Blocked("expected a bounded ordinary file".into()));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit || bytes.len() as u64 != metadata.len() {
        return Err(Error::Blocked("source changed while reading".into()));
    }
    Ok(bytes)
}

pub(crate) fn sensitive(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.split('/').any(|s| {
        s.starts_with(".env.")
            || matches!(
                s,
                ".git"
                    | ".env"
                    | ".ssh"
                    | ".aws"
                    | "profile"
                    | "profiles"
                    | "userdata"
                    | "appdata"
                    | "temp"
                    | "tmp"
                    | "cache"
                    | "history"
                    | "cookies"
                    | "token"
                    | "credentials"
                    | "license.dat"
                    | "license.key"
                    | "private"
                    | "localstate"
                    | "windows"
                    | "system32"
                    | "syswow64"
                    | "programdata"
                    | "users"
                    | "installer"
            )
    }) || path.ends_with(".db")
        || path.ends_with(".sqlite")
        || path.ends_with(".pfx")
        || path.ends_with(".key")
        || path.ends_with(".cer")
        || path.ends_with(".pem")
        || path.ends_with(".p12")
        || path.ends_with(".lnk")
        || path.ends_with(".url")
        || path.ends_with(".reg")
        || path.ends_with(".sys")
        || path.ends_with(".log")
}

fn gather(
    root: &Path,
    dir: &Path,
    set: &mut BTreeSet<String>,
    files: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    check_path(dir)?;
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        let m = fs::symlink_metadata(&path)?;
        if redirected(&m) || !(m.is_dir() || m.is_file()) {
            return Err(Error::Blocked(
                "portable input contains a link, junction or special file".into(),
            ));
        }
        let rel = path
            .strip_prefix(root)
            .map_err(|_| Error::Blocked("file escaped input directory".into()))?;
        let rel = rel
            .to_str()
            .ok_or_else(|| Error::Blocked("non-UTF8 portable path".into()))?
            .replace(std::path::MAIN_SEPARATOR, "/");
        let target = format!("app/{rel}");
        if !model::safe_target(&target) || !set.insert(target.to_ascii_lowercase()) {
            return Err(Error::Blocked(
                "invalid, reserved or ambiguous portable destination".into(),
            ));
        }
        if set.len() > model::MAX_FILES * 2 || files.len() >= model::MAX_FILES {
            return Err(Error::Blocked(
                "portable import is limited to 4096 files and 8192 objects".into(),
            ));
        }
        if m.is_dir() && !sensitive(&target) {
            gather(root, &path, set, files)?;
        } else {
            files.push((target, path));
        }
    }
    Ok(())
}

fn put(store: &Path, data: &[u8]) -> Result<String> {
    let hash = digest(data);
    let path = store.join(&hash);
    check_path(&path)?;
    if !path.try_exists()? {
        let mut tmp = tempfile::NamedTempFile::new_in(store)?;
        tmp.write_all(data)?;
        tmp.as_file().sync_all()?;
        if let Err(e) = tmp.persist_noclobber(&path)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.error.into());
        }
    }
    if data != read_local(&path, MAX_SINGLE)? {
        return Err(Error::Blocked(
            "store has a conflicting digest object".into(),
        ));
    }
    Ok(hash)
}

pub(crate) fn get(store: &Path, hash: &str) -> Result<Vec<u8>> {
    if !model::valid_hash(hash) {
        return Err(Error::Blocked("invalid digest reference".into()));
    }
    let bytes = read_local(&store.join(hash), MAX_SINGLE)
        .map_err(|_| Error::Blocked(format!("missing or unsafe local object {hash}")))?;
    if digest(&bytes) != hash {
        return Err(Error::Blocked(format!("digest mismatch for {hash}")));
    }
    Ok(bytes)
}

#[derive(Serialize)]
struct Object<'a> {
    evidence_id: &'a str,
    kind: &'a str,
    reason: &'a str,
    target: &'a str,
    source_ref: Option<&'a str>,
}

pub(crate) fn manifest(plan: &Plan) -> Result<(String, Vec<u8>)> {
    let mut objects: Vec<_> = plan
        .entries
        .iter()
        .map(|e| Object {
            evidence_id: &e.evidence_id,
            kind: &e.kind,
            reason: &e.reason,
            target: &e.target,
            source_ref: e.source_ref.as_deref(),
        })
        .collect();
    objects.sort_by_key(|e| e.evidence_id);
    let bytes = serde_json::to_vec(&(
        "authorized-portable-v1",
        &plan.app_id,
        &plan.version,
        &plan.arch,
        &plan.scope,
        &plan.upgrade_code,
        objects,
    ))?;
    Ok((digest(&bytes), bytes))
}

/// Import expressly authorized files into a local content-addressed store.
/// Material starts in review. Sensitive entries remain visible but have no blob.
pub fn portable(
    root: &Path,
    store: &Path,
    app_id: &str,
    version: &str,
    authorized: bool,
) -> Result<Plan> {
    if !authorized {
        return Err(Error::Blocked(
            "portable import requires explicit rights confirmation (--authorized)".into(),
        ));
    }
    if !model::valid_id(app_id) || !model::safe_part(app_id) || !model::msi_version(version) {
        return Err(Error::Invalid(
            "use a lowercase product id and canonical MSI major.minor.build".into(),
        ));
    }
    check_path(root)?;
    check_path(store)?;
    let input = fs::canonicalize(root)?;
    if !input.is_dir() {
        return Err(Error::Invalid("expected a portable directory".into()));
    }
    let absolute_store = std::path::absolute(store)?;
    // Normalize different Win32 DOS and verbatim spellings by resolving the
    // deepest existing ancestor of the store before creating anything there.
    let nearest = absolute_store
        .ancestors()
        .find(|p| p.exists())
        .ok_or_else(|| Error::Invalid("no store ancestor".into()))?;
    if fs::canonicalize(nearest)?.starts_with(&input)
        || (store.exists() && input.starts_with(fs::canonicalize(store)?))
    {
        return Err(Error::Blocked(
            "separate the input directory and object store".into(),
        ));
    }
    let mut paths = Vec::new();
    gather(&input, &input, &mut BTreeSet::new(), &mut paths)?;
    if paths.is_empty() {
        return Err(Error::Blocked("empty portable directory".into()));
    }
    paths.sort_by(|a, b| a.0.cmp(&b.0));
    ensure_dir(store)?;
    let mut plan = Plan {
        schema_version: 1,
        kind: "portable".into(),
        app_id: app_id.into(),
        version: version.into(),
        source_sha256: String::new(),
        arch: "x64".into(),
        scope: "machine".into(),
        upgrade_code: project::upgrade_code(app_id),
        entries: Vec::new(),
        history: Vec::new(),
    };
    let mut used = 0;
    let mut executables = Vec::new();
    for (i, (target, path)) in paths.into_iter().enumerate() {
        let (kind, decision, reason, source_ref) = if target.to_ascii_lowercase().ends_with(".sys")
        {
            ("driver", Decision::Exclude, "not_supported", None)
        } else if sensitive(&target) {
            ("user_data", Decision::Exclude, "sensitive", None)
        } else {
            let bytes = read_local(&path, MAX_SINGLE.min(MAX_TOTAL - used))?;
            used += bytes.len() as u64;
            let hash = put(store, &bytes)?;
            if target.to_ascii_lowercase().ends_with(".exe") {
                executables.push(hash.clone());
            }
            ("file", Decision::Review, "pending", Some(hash))
        };
        plan.entries.push(Entry {
            evidence_id: format!("f{:05}", i + 1),
            kind: kind.into(),
            decision,
            reason: reason.into(),
            source_ref,
            target,
        });
    }
    if executables.len() == 1 {
        plan.entries.push(Entry {
            evidence_id: "menu".into(),
            kind: "shortcut".into(),
            decision: Decision::Exclude,
            reason: "optional".into(),
            source_ref: executables.pop(),
            target: "menu/Start.lnk".into(),
        });
    }
    plan.entries.push(Entry {
        evidence_id: "version".into(),
        kind: "registry".into(),
        decision: Decision::Exclude,
        reason: "optional".into(),
        source_ref: None,
        target: "registry/ProductVersion".into(),
    });
    let (_, bytes) = manifest(&plan)?;
    plan.source_sha256 = put(store, &bytes)?;
    Ok(plan)
}
