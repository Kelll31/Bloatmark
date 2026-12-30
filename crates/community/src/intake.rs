//! Read committed objects from a trusted local Git database. Neither tree
//! needs to be checked out. Diagnostics never contain PR paths or content.
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

type Result<T> = std::result::Result<T, String>;
const MAX_FILE: usize = 2 * 1024 * 1024;
const MAX_ALL: usize = 32 * 1024 * 1024;
const MAX_PATHS: usize = 2048;
const MAX_DIFF: usize = 4 * 1024 * 1024;
const READ_ERROR: &str = "cannot read both complete local commits with the required Git options";

fn is_oid(value: &str, width: usize) -> bool {
    value.len() == width && value.bytes().all(|b| b.is_ascii_hexdigit())
}

struct Git(PathBuf);

impl Git {
    fn new(root: &Path) -> Result<Self> {
        let conventional = root.join(".git");
        let dir = if conventional.is_dir() {
            conventional
        } else if root.join("objects").is_dir() && root.join("HEAD").is_file() {
            root.to_owned()
        } else {
            return Err("expected the root of a trusted ordinary or bare repository".into());
        };
        if !dir.symlink_metadata().is_ok_and(|m| m.file_type().is_dir()) {
            return Err("refusing a redirected Git directory".into());
        }
        Ok(Self(dir))
    }

    fn command(&self, args: &[&str]) -> Command {
        // Use the runner's trusted executable lookup from its own working
        // directory. Do not select a working tree or run a command inside it.
        let mut git = Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                git.env_remove(key);
            }
        }
        git.env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .args([
                "--no-pager",
                "--no-lazy-fetch",
                "--no-replace-objects",
                "--git-dir",
            ])
            .arg(&self.0)
            .args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath="])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        git
    }

    fn read(&self, args: &[&str], max: usize) -> Result<Vec<u8>> {
        let mut child = self
            .command(args)
            .spawn()
            .map_err(|_| "cannot start trusted Git")?;
        let mut data = Vec::new();
        let read = child
            .stdout
            .take()
            .unwrap()
            .take(max as u64 + 1)
            .read_to_end(&mut data);
        if read.is_err() || data.len() > max {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Git output unreadable or diff size limit exceeded".into());
        }
        if !child.wait().is_ok_and(|s| s.success()) {
            return Err(READ_ERROR.into());
        }
        Ok(data)
    }

    fn commit(&self, revision: &str) -> Result<()> {
        let exact = self.read(
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{revision}^{{commit}}"),
            ],
            80,
        )?;
        if !exact.trim_ascii().eq_ignore_ascii_case(revision.as_bytes()) {
            return Err("expected a full commit ID, not a tag or abbreviated object".into());
        }
        Ok(())
    }
}

/// Keep a single batch reader for all changed blobs. Read and verify the
/// declared size before allocating a buffer. No text conversion or filters.
struct Blobs {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    remaining: usize,
}

impl Drop for Blobs {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Blobs {
    fn open(git: &Git) -> Result<Self> {
        let mut child = git
            .command(&["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|_| READ_ERROR)?;
        Ok(Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            remaining: MAX_ALL,
        })
    }

    fn read(&mut self, oid: &str) -> Result<Vec<u8>> {
        writeln!(self.input, "{oid}").map_err(|_| READ_ERROR)?;
        self.input.flush().map_err(|_| READ_ERROR)?;
        let mut header = String::new();
        self.output
            .by_ref()
            .take(128)
            .read_line(&mut header)
            .map_err(|_| READ_ERROR)?;
        let mut fields = header.split_ascii_whitespace();
        if !header.ends_with('\n') || fields.next() != Some(oid) || fields.next() != Some("blob") {
            return Err(READ_ERROR.into());
        }
        let size = fields
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or(READ_ERROR)?;
        if fields.next().is_some() || size > MAX_FILE {
            return Err("a changed file exceeds 2 MiB".into());
        }
        self.remaining = self
            .remaining
            .checked_sub(size)
            .ok_or("changed content exceeds 32 MiB")?;
        let mut data = vec![0; size + 1];
        self.output.read_exact(&mut data).map_err(|_| READ_ERROR)?;
        if data.pop() != Some(b'\n') {
            return Err(READ_ERROR.into());
        }
        Ok(data)
    }
}

fn checked_pair(root: &Path, base: &str, head: &str) -> Result<Git> {
    let width = base.len();
    if !matches!(width, 40 | 64) || !is_oid(base, width) || !is_oid(head, width) {
        return Err("expected two full hexadecimal commit IDs of the same length".into());
    }
    let git = Git::new(root)?;
    git.commit(base)?;
    git.commit(head)?;
    Ok(git)
}

/// Resolve a PR against its unique best common ancestor. Shallow boundaries
/// can hide a better ancestor, so CI must provide a complete local graph.
pub fn merge_base(root: &Path, base: &str, head: &str) -> Result<String> {
    let git = checked_pair(root, base, head)?;
    if git
        .read(&["rev-parse", "--is-shallow-repository"], 16)?
        .trim_ascii()
        != b"false"
    {
        return Err("cannot select a reliable merge base from a shallow repository".into());
    }
    let raw = git
        .read(&["merge-base", "--all", base, head], 4096)
        .map_err(|_| "no common ancestor or incomplete local history")?;
    let result = std::str::from_utf8(&raw)
        .map_err(|_| READ_ERROR)?
        .trim_ascii();
    if !is_oid(result, base.len()) {
        return Err("ambiguous or invalid merge base, review the history manually".into());
    }
    Ok(result.to_owned())
}

/// Compare the two exact local commit trees. Deleted paths have no candidate
/// object to inspect. A rename is always screened as an addition.
pub fn screen(root: &Path, base: &str, head: &str) -> Result<Vec<String>> {
    let git = checked_pair(root, base, head)?;
    let width = base.len();
    let raw = git.read(
        &[
            "diff-tree",
            "-r",
            "--raw",
            "--no-commit-id",
            "--no-abbrev",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=none",
            base,
            head,
            "--",
        ],
        MAX_DIFF,
    )?;
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let mut fields = raw
        .strip_suffix(&[0])
        .ok_or(READ_ERROR)?
        .split(|&byte| byte == 0);
    let mut paths = BTreeSet::new();
    let mut entries = BTreeMap::new();
    let mut count = 0;
    while let Some(header) = fields.next() {
        count += 1;
        if count > MAX_PATHS {
            return Err("diff exceeds the 2,048 path limit".into());
        }
        let path = fields.next().ok_or(READ_ERROR)?;
        let header = std::str::from_utf8(header).map_err(|_| READ_ERROR)?;
        let parts = header.split_ascii_whitespace().collect::<Vec<_>>();
        let [old, mode, old_id, oid, status] = parts.as_slice() else {
            return Err(READ_ERROR.into());
        };
        if !old.starts_with(':') || !is_oid(old_id, width) || !is_oid(oid, width) {
            return Err(READ_ERROR.into());
        }
        if *status == "D" && *mode == "000000" {
            continue;
        }
        match *mode {
            "120000" => return Err(format!("change {count}: symbolic links are not allowed")),
            "160000" => return Err(format!("change {count}: submodules are not allowed")),
            "100644" | "100755" if matches!(*status, "A" | "M" | "T") => (),
            _ => return Err(format!("change {count}: unsupported Git entry")),
        }
        let path = std::str::from_utf8(path).map_err(|_| "expected UTF-8 repository paths")?;
        check_path(path).map_err(|e| format!("change {count}: {e}"))?;
        if !paths.insert(path.to_lowercase()) {
            return Err("changed paths collide on a case-insensitive filesystem".into());
        }
        entries.insert(path, (*oid, count));
    }
    if !entries.is_empty() {
        let mut blobs = Blobs::open(&git)?;
        for (&path, &(oid, number)) in &entries {
            let data = blobs
                .read(oid)
                .map_err(|e| format!("change {number}: {e}"))?;
            check_blob(path, &data).map_err(|e| format!("change {number}: {e}"))?;
        }
    }
    Ok(entries.into_keys().map(String::from).collect())
}

fn check_path(path: &str) -> Result<()> {
    if path.len() > 1024
        || path.contains(['\\', ':'])
        || path.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        || path
            .split('/')
            .any(|p| p.is_empty() || p.ends_with(['.', ' ']))
    {
        return Err("unsafe or malformed repository path".into());
    }
    let lower = path.to_ascii_lowercase();
    let mut parts = lower.rsplit('/');
    let name = parts.next().unwrap();
    let ext = Path::new(name)
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default();
    const BINARY_EXTENSIONS: &[&str] = &[
        "exe",
        "dll",
        "sys",
        "msi",
        "mst",
        "msm",
        "msp",
        "msix",
        "appx",
        "msixbundle",
        "appxbundle",
        "cab",
        "bin",
        "pdb",
        "obj",
        "lib",
        "jar",
        "wasm",
        "class",
        "so",
        "dylib",
        "o",
        "a",
        "iso",
        "vhd",
        "vhdx",
        "avhdx",
        "wim",
        "esd",
        "dmg",
        "zip",
        "7z",
        "rar",
        "tar",
        "gz",
        "tgz",
        "bz2",
        "xz",
        "zst",
        "pdf",
        "doc",
        "docx",
        "xlsx",
        "pptx",
        "ico",
        "jpg",
        "jpeg",
        "png",
        "bmp",
        "webp",
        "gif",
        "avif",
        "tiff",
        "mp3",
        "mp4",
        "wav",
        "ogg",
        "webm",
        "woff",
        "woff2",
        "ttf",
        "otf",
        "lnk",
        "sqlite",
        "sqlite3",
        "db",
        "evtx",
        "etl",
        "dmp",
        "pcap",
        "pcapng",
        "pfx",
        "p12",
        "pem",
        "key",
        "ppk",
        "jks",
        "kdbx",
    ];
    if BINARY_EXTENSIONS.contains(&ext)
        || name.ends_with(".db-wal")
        || name.ends_with(".db-shm")
        || name.ends_with(".sqlite-wal")
    {
        return Err("binary attachments, credentials and database files are not accepted".into());
    }
    if matches!(
        name,
        ".gitmodules"
            | ".netrc"
            | ".npmrc"
            | ".env"
            | "id_rsa"
            | "id_dsa"
            | "id_ecdsa"
            | "id_ed25519"
            | "guest.toml"
            | "enrollment.toml"
            | "pool.lease.json"
            | "journal.jsonl"
            | "credentials.json"
            | "secrets.toml"
            | "secrets.json"
            | "ntuser.dat"
    ) || (name.starts_with(".env.") && !matches!(name, ".env.example" | ".env.sample"))
        || parts.clone().any(|part| {
            matches!(
                part,
                ".git"
                    | ".ssh"
                    | ".aws"
                    | ".gnupg"
                    | ".bloatmark"
                    | "private"
                    | "private-profiles"
                    | "private-profile"
                    | "secrets"
                    | "payload"
                    | "payloads"
                    | "raw-captures"
                    | "raw"
                    | "raw-evidence"
                    | "lab-data"
            )
        })
        || (matches!(
            ext,
            "json" | "jsonl" | "toml" | "yaml" | "yml" | "csv" | "reg" | "log"
        ) && (parts
            .clone()
            .any(|part| matches!(part, "captures" | "private_profiles" | "user-profiles"))
            || matches!(
                name,
                "private-profile.toml"
                    | "private-profile.json"
                    | "raw-capture.json"
                    | "raw.json"
                    | "capture.json"
                    | "raw-evidence.json"
            )))
    {
        return Err("private lab material, credentials or submodule configuration".into());
    }
    if lower.starts_with("users/") || lower.starts_with("home/") {
        return Err("user profile directory is not accepted".into());
    }
    Ok(())
}

fn placeholder(value: &str) -> bool {
    let v = value.trim().trim_matches(['"', '\'']);
    v.is_empty()
        || v.starts_with(['<', '$', '{', '%', '*', '['])
        || matches!(
            v,
            "redacted" | "anonymous" | "placeholder" | "example" | "null" | "none" | "changeme"
        )
}

fn machine_path(value: &str) -> bool {
    if !value.contains(['\\', '/']) {
        return false;
    }
    let normalized = value.replace('\\', "/");
    for marker in ["/users/", "/home/"] {
        for (start, _) in normalized.match_indices(marker) {
            let prefix = normalized[..start].trim_end_matches('/');
            let local = matches!(prefix.as_bytes(), [.., c, b':'] if c.is_ascii_alphabetic());
            if !local
                && prefix.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
            {
                continue;
            }
            let user = normalized[start + marker.len()..]
                .trim_start_matches('/')
                .split(['/', '"', '\'', '\n', '\r', '`', ')', ','])
                .next()
                .unwrap_or_default()
                .trim();
            if !placeholder(user)
                && !matches!(user, "public" | "default" | "default user" | "all users")
            {
                return true;
            }
        }
    }
    false
}

fn has_key_or_token(text: &str) -> bool {
    for line in text.lines() {
        let line = line.trim();
        if line.split_once("-----begin ").is_some_and(|(_, tail)| {
            [
                "private key-----",
                "rsa private key-----",
                "ec private key-----",
                "encrypted private key-----",
                "dsa private key-----",
                "openssh private key-----",
            ]
            .iter()
            .any(|tag| tail.starts_with(*tag))
        }) || line.starts_with("putty-user-key-file-")
            || line.starts_with("version https://git-lfs.github.com/spec/")
            || line.starts_with("git binary patch")
        {
            return true;
        }
    }
    for prefix in [
        "github_pat_",
        "ghp_",
        "gho_",
        "ghs_",
        "ghr_",
        "ghu_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "sk_live_",
        "akia",
        "asia",
    ] {
        for (index, _) in text.match_indices(prefix) {
            if index != 0 && text.as_bytes()[index - 1].is_ascii_alphanumeric() {
                continue;
            }
            let n = text[index + prefix.len()..]
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                .count();
            if (matches!(prefix, "akia" | "asia") && n == 16)
                || (!matches!(prefix, "akia" | "asia") && n >= 20)
            {
                return true;
            }
        }
    }
    false
}

fn secret_field(name: &str) -> bool {
    matches!(
        name,
        "password"
            | "passwd"
            | "api_key"
            | "apikey"
            | "access_token"
            | "api_token"
            | "auth_token"
            | "client_secret"
            | "private_key"
            | "refresh_token"
            | "aws_secret_access_key"
            | "license_key"
            | "product_key"
            | "signing_key"
            | "github_token"
            | "secret_access_key"
    )
}

fn secret_value(name: &str, value: &str) -> bool {
    !placeholder(value)
        && (secret_field(name)
            || (matches!(name, "secret" | "token" | "authorization") && value.len() >= 16))
}

fn private_json(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::Array(values) => values.iter().any(private_json),
        Value::String(v) => {
            let lower = v.to_ascii_lowercase();
            machine_path(&lower) || has_key_or_token(&lower)
        }
        Value::Object(map) => {
            let has = |key| map.contains_key(key);
            (has("snapshots") && (has("binding") || has("phases") || has("baseline_cpu_bp")))
                || (has("owner_id") && (has("vm_id") || has("slots")) && has("image_sha256"))
                || (has("kind")
                    && matches!(map["kind"].as_str(), Some("local" | "capture" | "private"))
                    && (has("runs")
                        || has("run_id")
                        || has("evidence")
                        || has("binding")
                        || has("entries")
                        || has("snapshots")))
                || map.iter().any(|(key, val)| {
                    val.as_str().is_some_and(|s| {
                        secret_value(&key.to_ascii_lowercase(), &s.to_ascii_lowercase())
                    }) || private_json(val)
                })
        }
        _ => false,
    }
}

fn private_config(text: &str, translation: bool) -> bool {
    let mut owner = false;
    let mut guest = false;
    let mut image = false;
    for line in text.lines() {
        let Some((name, value)) = line.split_once(['=', ':']) else {
            continue;
        };
        let name = name.trim().trim_matches(['"', '\'']);
        let value = value.trim().trim_end_matches(',');
        if secret_value(name, value)
            && !(translation && matches!(name, "password" | "product_key" | "license_key"))
        {
            return true;
        }
        owner |= name == "owner_id";
        guest |= matches!(name, "vm_id" | "checkpoint_id");
        image |= name == "image_sha256";
    }
    owner && guest && image
}

fn check_blob(path: &str, data: &[u8]) -> Result<()> {
    let text = std::str::from_utf8(data).map_err(|_| "expected a UTF-8 text file")?;
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("binary or non-text content is not accepted".into());
    }
    let text = text.trim_start_matches('\u{feff}');
    let lower = text.to_ascii_lowercase();
    if machine_path(&lower) {
        return Err("machine-specific user profile path found".into());
    }
    if lower.starts_with("%pdf-")
        || lower.split_once(";base64,").is_some_and(|(header, data)| {
            header.contains("data:")
                && data
                    .as_bytes()
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(**c, b'+' | b'/' | b'='))
                    .take(128)
                    .count()
                    == 128
        })
    {
        return Err("embedded binary attachment found".into());
    }
    if has_key_or_token(&lower) {
        return Err("credential, private key or binary attachment reference found".into());
    }
    let path = path.to_ascii_lowercase();
    let name = Path::new(&path);
    let ext = name.extension().and_then(OsStr::to_str).unwrap_or_default();
    let data_file = matches!(
        ext,
        "json"
            | "jsonl"
            | "ndjson"
            | "yml"
            | "yaml"
            | "toml"
            | "ini"
            | "env"
            | "cfg"
            | "config"
            | "txt"
            | "properties"
    );
    let translation = path.starts_with("locales/") && ext == "toml";
    if data_file && private_config(&lower, translation) {
        return Err("private configuration or credential assignment found".into());
    }
    {
        let check_json = |candidate: &str| {
            let candidate = candidate.trim_start();
            candidate.starts_with(['{', '['])
                && serde_json::from_str::<serde_json::Value>(candidate)
                    .is_ok_and(|v| private_json(&v))
        };
        if check_json(text) || (matches!(ext, "jsonl" | "ndjson") && text.lines().any(check_json)) {
            return Err("raw evidence or private configuration found".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    struct Repo {
        root: TempDir,
        git: Git,
        base: String,
    }

    // Loose Git objects are read-only on Windows. Only adjust the objects
    // created in this fixture, so TempDir can remove its own directory.
    #[cfg(windows)]
    impl Drop for Repo {
        fn drop(&mut self) {
            let objects = self.git.0.join("objects");
            for dir in std::fs::read_dir(objects).into_iter().flatten().flatten() {
                if !dir.file_type().is_ok_and(|f| f.is_dir())
                    || !is_oid(&dir.file_name().to_string_lossy(), 2)
                {
                    continue;
                }
                for file in std::fs::read_dir(dir.path())
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    if !file.file_type().is_ok_and(|f| f.is_file()) {
                        continue;
                    }
                    if let Ok(metadata) = file.metadata() {
                        let mut permissions = metadata.permissions();
                        #[expect(
                            clippy::permissions_set_readonly_false,
                            reason = "only clear the Windows read-only attribute on disposable Git objects"
                        )]
                        permissions.set_readonly(false);
                        let _ = std::fs::set_permissions(file.path(), permissions);
                    }
                }
            }
        }
    }

    fn run(git: &Git, args: &[&str], input: &[u8]) -> String {
        let mut child = git
            .command(args)
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let reply = child.wait_with_output().unwrap();
        assert!(
            reply.status.success(),
            "temporary Git command failed: {args:?} {}",
            String::from_utf8_lossy(&reply.stderr)
        );
        String::from_utf8(reply.stdout).unwrap().trim().to_owned()
    }

    impl Repo {
        fn new() -> Self {
            let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/intake-tests");
            std::fs::create_dir_all(&folder).unwrap();
            let root = tempfile::tempdir_in(folder).unwrap();
            let git = Git(root.path().join(".git"));
            run(&git, &["init", "--bare", "--quiet", "--template="], &[]);
            let empty = run(&git, &["mktree"], &[]);
            let base = run(&git, &["commit-tree", &empty], b"empty\n");
            Self { root, git, base }
        }
        fn blob(&self, bytes: &[u8]) -> String {
            run(
                &self.git,
                &["hash-object", "--no-filters", "-w", "--stdin"],
                bytes,
            )
        }
        fn tree(&self, entries: &[(&str, &str, &str)]) -> String {
            run(&self.git, &["read-tree", "--empty"], &[]);
            let mut rows = Vec::new();
            for (mode, id, path) in entries {
                write!(&mut rows, "{mode} {id}\t{path}\0").unwrap();
            }
            run(&self.git, &["update-index", "-z", "--index-info"], &rows);
            let tree = run(&self.git, &["write-tree"], &[]);
            run(
                &self.git,
                &["commit-tree", &tree, "-p", &self.base],
                b"candidate\n",
            )
        }
        fn screen(&self, head: &str) -> Result<Vec<String>> {
            screen(self.root.path(), &self.base, head)
        }
    }

    #[test]
    fn only_committed_changes_are_read_and_deletions_are_allowed() {
        let repo = Repo::new();
        let git = &repo.git;
        let old = repo.blob(b"old\0binary");
        let text = repo.blob("Русский текст, редактор плана.\n".as_bytes());
        let synthetic = repo.blob(br#"{"kind":"synthetic","host_profile":"test","runs":[]}"#);
        let source = repo.blob(include_bytes!("intake.rs"));
        let docs = repo.blob(include_bytes!("../../../docs/LAB.md"));
        let report = repo.blob(include_bytes!("../../../tests/vectors/v1/examples/v1.json"));
        let base = repo.tree(&[("100644", &old, "assets/existing.png")]);
        let head = repo.tree(&[
            ("100644", &old, "assets/existing.png"),
            ("100644", &source, "src/contribution.rs"),
            ("100644", &docs, "docs/LAB.md"),
            ("100644", &report, "tests/v1.json"),
            ("100644", &synthetic, "tests/example.json"),
            ("100644", &text, "locales/Русский язык.toml"),
        ]);
        // A working file with different, binary bytes is never consulted.
        std::fs::create_dir(repo.root.path().join("src")).unwrap();
        std::fs::write(repo.root.path().join("src/contribution.rs"), [0]).unwrap();
        assert_eq!(
            screen(repo.root.path(), &base, &head).unwrap(),
            [
                "docs/LAB.md",
                "locales/Русский язык.toml",
                "src/contribution.rs",
                "tests/example.json",
                "tests/v1.json"
            ]
        );
        assert!(
            screen(repo.root.path(), &base, &repo.base)
                .unwrap()
                .is_empty()
        );
        assert!(screen(repo.root.path(), &head, &head).unwrap().is_empty());
        assert!(screen(&git.0, &base, &head).is_ok());
        assert!(repo.screen(&head).is_err());
    }

    #[test]
    fn pr_merge_base_rejects_revisions_ambiguous_and_incomplete_history() {
        let repo = Repo::new();
        let root = repo.root.path();
        let data = repo.blob(b"content");
        let target = repo.tree(&[("100644", &data, "target.md")]);
        let head = repo.tree(&[("100644", &data, "contribution.md")]);
        let ancestor = merge_base(root, &target, &head).unwrap();
        assert_eq!(ancestor, repo.base);
        assert_eq!(screen(root, &ancestor, &head).unwrap(), ["contribution.md"]);
        assert!(merge_base(root, "HEAD", &head).is_err());
        assert!(merge_base(root, &target, &data).is_err());
        let empty = run(&repo.git, &["mktree"], &[]);
        let other = run(&repo.git, &["commit-tree", &empty], b"unrelated\n");
        assert!(merge_base(root, &other, &head).is_err());
        let left = run(
            &repo.git,
            &["commit-tree", &empty, "-p", &target, "-p", &head],
            b"merge A\n",
        );
        let right = run(
            &repo.git,
            &["commit-tree", &empty, "-p", &head, "-p", &target],
            b"merge B\n",
        );
        assert!(
            merge_base(root, &left, &right)
                .unwrap_err()
                .contains("ambiguous")
        );
        std::fs::write(repo.git.0.join("shallow"), format!("{}\n", repo.base)).unwrap();
        assert!(
            merge_base(root, &target, &head)
                .unwrap_err()
                .contains("shallow")
        );
    }

    #[test]
    fn exact_revisions_and_git_modes_are_enforced() {
        let repo = Repo::new();
        let blob = repo.blob(b"plain");
        for bad in ["HEAD", "--help", &repo.base[..12], &"0".repeat(40), &blob] {
            assert!(repo.screen(bad).is_err());
        }
        for (mode, id, kind) in [
            ("120000", &blob, "symbolic"),
            ("160000", &repo.base, "submodule"),
        ] {
            let head = repo.tree(&[(mode, id, "entry")]);
            assert!(repo.screen(&head).unwrap_err().contains(kind));
        }
        let large = repo.blob(&vec![b'a'; MAX_FILE + 1]);
        let head = repo.tree(&[("100644", &large, "oversize.txt")]);
        assert!(repo.screen(&head).unwrap_err().contains("2 MiB"));
    }

    #[test]
    fn rejects_disguised_blobs_and_does_not_log_private_paths() {
        let repo = Repo::new();
        let private = ["C:", "Users", "sensitive-test-name", "AppData"].join("\\");
        let escaped = serde_json::to_string(&private).unwrap();
        let pem = ["-----BEGIN ", "PRIVATE KEY-----"].concat();
        let token = ["ghp_", &"a".repeat(38)].concat();
        let mut reader = Blobs::open(&repo.git).unwrap();
        for (path, content) in [
            ("docs/notes.md", private.as_bytes()),
            ("results/data.json", escaped.as_bytes()),
            ("src/test.rs", token.as_bytes()),
            ("configuration.txt", pem.as_bytes()),
            ("notes.txt", b"raw\0content".as_slice()),
            ("locales/bad.toml", &[0xff]),
            ("file.toml", b"owner_id='x'\nvm_id='y'\nimage_sha256='z'"),
            ("report.json", br#"{"binding":{},"snapshots":[]}"#),
            ("locales/ru.json", br#"{"kind":"local","runs":[]}"#),
            ("user.json", br#"{"password":"sensitive-test-name"}"#),
            ("payloads/sensitive-test-name.txt", b"test"),
            ("account/guest.toml", b"test"),
            ("archive.EXE", b"text"),
            ("binary.txt", b"version https://git-lfs.github.com/spec/v1"),
        ] {
            let id = repo.blob(content);
            let committed = reader.read(&id).unwrap();
            let cause = check_path(path)
                .and_then(|_| check_blob(path, &committed))
                .expect_err(path);
            assert!(!cause.contains("sensitive-test-name"));
            assert!(!cause.contains(path));
        }
        let id = repo.blob(private.as_bytes());
        let head = repo.tree(&[("100644", &id, "docs/sensitive-test-name.txt")]);
        let error = repo.screen(&head).unwrap_err();
        assert!(error.contains("user profile"));
        assert!(!error.contains("sensitive-test-name"));
    }
}
