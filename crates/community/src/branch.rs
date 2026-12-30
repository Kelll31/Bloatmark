//! Prepare a tree in a disposable CI checkout. No network calls, checkout,
//! user-index changes or branch updates. Only the optional owner-enabled
//! workflow can advance the dedicated remote ref with a fast-forward push.
use bloatmark_community::site::BRANCH;
use serde_json::Value;
use std::{
    ffi::OsStr,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, String>;
fn oid(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|c| c.is_ascii_hexdigit())
}

fn prepare(root: &Path, content: &Path, repo: &str) -> Result<String> {
    let io = |e: std::io::Error| e.to_string();
    let dir = std::path::absolute(root).map_err(io)?.join(".git");
    let site = std::path::absolute(content).map_err(io)?;
    if !dir.is_dir() || !site.is_dir() || site.join(".git").exists() {
        return Err("expected a fresh site and a trusted checkout".into());
    }
    let marker = "bloatmark-recognition.json";
    let valid = |data: &[u8]| {
        serde_json::from_slice::<Value>(data)
            .is_ok_and(|v| v["repo"] == repo && v["schema_version"] == 1 && v["source"] == "github")
    };
    if !valid(&fs::read(site.join(marker)).map_err(io)?) {
        return Err("cannot stage a preview or foreign site".into());
    }
    let scratch = tempfile::tempdir().map_err(io)?;
    let base = || {
        let mut git = Command::new("git");
        git.current_dir(&site)
            .args(["--no-replace-objects", "--no-lazy-fetch", "--git-dir"])
            .arg(&dir)
            .arg("--work-tree")
            .arg(&site)
            .args([
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.hooksPath=",
                "-c",
                "core.fsmonitor=false",
            ])
            .env("GIT_INDEX_FILE", scratch.path().join("stage.index"))
            .env("GIT_AUTHOR_NAME", "Bloatmark contributors")
            .env("GIT_AUTHOR_EMAIL", "noreply@github.com")
            .env("GIT_COMMITTER_NAME", "Bloatmark contributors")
            .env("GIT_COMMITTER_EMAIL", "noreply@github.com")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        git
    };
    let run = |args: &[&str]| -> Result<String> {
        let out = base().args(args).output().map_err(io)?;
        if !out.status.success() {
            return Err(format!("could not prepare recognition tree ({})", args[0]));
        }
        Ok(String::from_utf8(out.stdout)
            .map_err(|_| "invalid output from Git")?
            .trim()
            .to_owned())
    };
    let remote = format!("refs/remotes/origin/{BRANCH}");
    let parent = run(&["for-each-ref", "--format=%(objectname)", &remote])?;
    if !parent.is_empty()
        && (!oid(&parent) || !valid(run(&["show", &format!("{parent}:{marker}")])?.as_bytes()))
    {
        return Err("reserved branch contains unrelated data".into());
    }
    run(&["read-tree", "--empty"])?;
    run(&["add", "--force", "--all", "--", "."])?;
    let tree = run(&["write-tree"])?;
    if !oid(&tree) {
        return Err("invalid generated tree".into());
    }
    let mut args = vec![
        "commit-tree",
        &tree,
        "-m",
        "Refresh Bloatmark contributor profiles",
    ];
    if !parent.is_empty() {
        if tree == run(&["rev-parse", &format!("{parent}^{{tree}}")])? {
            return Ok(parent);
        }
        args.extend(["-p", &parent]);
    }
    let commit = run(&args)?;
    if !oid(&commit) {
        return Err("invalid generated commit".into());
    }
    Ok(commit)
}

pub(crate) fn for_actions(site: &Path, repo: &str) -> Result<()> {
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || std::env::var("GITHUB_REPOSITORY").as_deref() != Ok(repo)
    {
        return Err("branch staging requires the matching hosted Actions checkout".into());
    }
    let output = std::env::var_os("GITHUB_OUTPUT")
        .filter(|p| p != OsStr::new(""))
        .ok_or("no Actions output")?;
    let commit = prepare(Path::new("."), site, repo)?;
    let mut f = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(output)
        .map_err(|_| "cannot write job output")?;
    writeln!(f, "commit={commit}").map_err(|_| "cannot record generated commit".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bloatmark_community::{awards, site};
    #[test]
    fn new_unchanged_and_updated_snapshots_use_only_their_own_tree() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let git = |args: &[&str]| {
            let result = Command::new("git")
                .current_dir(root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            String::from_utf8(result.stdout).unwrap().trim().to_owned()
        };
        git(&["init", "--quiet"]);
        fs::write(root.join("private.txt"), "must stay outside").unwrap();
        git(&["add", "private.txt"]);
        let tree = git(&["write-tree"]);
        let mut h = awards::sample();
        h.merges.truncate(1);
        let book = awards::roster(&h, &Default::default()).unwrap();
        let folder = root.join("site");
        site::export(&folder, &book, true).unwrap();
        assert!(prepare(root, &folder, &h.repo).is_err());
        site::export(&folder, &book, false).unwrap();
        let id = prepare(root, &folder, &h.repo).unwrap();
        assert!(oid(&id));
        let paths = git(&["ls-tree", "--name-only", &id]);
        assert!(
            paths.contains("README.md")
                && paths.contains("people")
                && !paths.contains("private.txt")
        );
        git(&["update-ref", "refs/remotes/origin/recognition", &id]);
        assert_eq!(prepare(root, &folder, &h.repo).unwrap(), id);
        fs::write(folder.join("README.md"), "second version").unwrap();
        let next = prepare(root, &folder, &h.repo).unwrap();
        assert_ne!(next, id);
        assert_eq!(git(&["rev-parse", &format!("{next}^")]), id);
        assert_eq!(git(&["write-tree"]), tree);
        assert!(prepare(root, &folder, "different/project").is_err());
    }
}
