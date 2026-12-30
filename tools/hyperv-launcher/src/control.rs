//! Only the reviewed, locally built controller is eligible for elevation.
//! Starting this application runs a non-elevated, read-only preflight.
use bloatmark_packaging::Verification;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Write as _};
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    process::CommandExt,
};
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

const PINNED: &str = include_str!(concat!(env!("OUT_DIR"), "/reviewed.json"));
const BIN: &str = r"target\hyperv-controller\release\bloatmark-hyperv.exe";
const TERMS: &str = r"target\hyperv-lab\media\inspection\license.rtf";
const TERMS_SHA: &str = "6b5d4b32236a921bacdefe19852ec0699ca2eacd72d4e57f50a2de06ede21c8e";

#[derive(Clone, Debug)]
pub struct Run {
    pub repo: PathBuf,
    pub root: PathBuf,
    pub id: Uuid,
    pin: String,
}
#[derive(Clone, Debug)]
pub enum Issue {
    Layout,
    Invalid,
    Terms,
    Cancelled,
    Windows(String),
}
pub type Result<T> = std::result::Result<T, Issue>;
fn win(e: impl ToString) -> Issue {
    Issue::Windows(e.to_string())
}
fn regular(p: &Path) -> bool {
    p.ancestors().all(|q| {
        q.symlink_metadata()
            .is_ok_and(|m| m.file_attributes() & 0x400 == 0)
    })
}
fn local_repo() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(win)?;
    let dir = exe.ancestors().nth(3).ok_or(Issue::Layout)?;
    if exe != dir.join(r"out\hyperv\Bloatmark-Lab.exe") || !regular(&exe) {
        return Err(Issue::Layout);
    }
    Ok(dir.to_owned())
}
fn lock_input(p: &Path, expected: &str) -> Result<File> {
    if !regular(p) {
        return Err(Issue::Invalid);
    }
    let mut file = File::options()
        .read(true)
        .share_mode(1)
        .open(p)
        .map_err(win)?;
    let meta = file.metadata().map_err(win)?;
    if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
        return Err(Issue::Invalid);
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(win)?;
    let mut hash = String::with_capacity(64);
    for b in Sha256::digest(&bytes) {
        write!(hash, "{b:02x}").unwrap()
    }
    if expected != hash {
        return Err(Issue::Invalid);
    }
    Ok(file)
}
fn embedded() -> Result<Value> {
    let p: Value =
        serde_json::from_str(PINNED.trim_start_matches('\u{feff}')).map_err(|_| Issue::Invalid)?;
    if p["inputs"]["pairs"][0]["name"] != "cedar" || p["inputs"]["pairs"][1]["name"] != "bloatmark"
    {
        return Err(Issue::Invalid);
    }
    Ok(p)
}
fn controller(repo: &Path, p: &Value) -> Result<File> {
    lock_input(
        &repo.join(BIN),
        p["inputs"]["controller"].as_str().ok_or(Issue::Invalid)?,
    )
}
fn validate(repo: &Path, orig: &Value, live: &Value) -> Result<Run> {
    let pin = orig["pin"].as_str().ok_or(Issue::Invalid)?;
    let raw = live["owner"].as_str().ok_or(Issue::Invalid)?;
    let id = Uuid::parse_str(raw).map_err(|_| Issue::Invalid)?;
    let checkout = repo
        .to_str()
        .and_then(|s| s.get(..3))
        .ok_or(Issue::Layout)?;
    let drive = orig["destination"]
        .as_str()
        .and_then(|s| s.get(..3))
        .ok_or(Issue::Layout)?;
    let root = PathBuf::from(format!("{drive}Bloatmark-Lab-{id}"));
    if !checkout.as_bytes()[0].is_ascii_alphabetic()
        || !checkout.ends_with(":\\")
        || !(drive == checkout || matches!(drive.as_bytes()[0], b'D'..=b'Z'))
        || !drive.ends_with(":\\")
        || live["inputs"] != orig["inputs"]
        || live["pin"] != pin
        || pin.len() != 64
        || !pin
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || id.is_nil()
        || id.to_string() != raw
        || live["destination"].as_str() != root.to_str()
    {
        return Err(Issue::Invalid);
    }
    Ok(Run {
        repo: repo.to_owned(),
        root,
        id,
        pin: pin.to_owned(),
    })
}
fn plan(repo: &Path) -> Result<Run> {
    let review = embedded()?;
    let _locked = controller(repo, &review)?;
    let _terms = lock_input(&repo.join(TERMS), TERMS_SHA).map_err(|_| Issue::Terms)?;
    let output = Command::new(repo.join(BIN))
        .current_dir(repo)
        .arg("plan")
        .creation_flags(0x0800_0000)
        .output()
        .map_err(win)?;
    if !output.status.success() {
        return Err(Issue::Invalid);
    }
    let json: Value = serde_json::from_slice(&output.stdout).map_err(|_| Issue::Invalid)?;
    let run = validate(repo, &review, &json)?;
    if run.root.try_exists().map_err(win)? {
        return Err(Issue::Invalid);
    }
    Ok(run)
}
pub fn preflight() -> Result<Run> {
    plan(&local_repo()?)
}
// Bookmarks are a convenience only. Reconstruct the run location from
// the signed-off inputs and a UUID, never from an arbitrary path or command.
pub(crate) fn latest_run() -> Option<Run> {
    recent_in(&local_repo().ok()?)
}
// A repeated trial has the original machine UUID and a directory derived
// solely from the embedded, reviewed pin. A bookmark cannot supply a path.
fn bookmarked(repo: &Path, review: &Value, id: Uuid, record: &Value) -> Option<Run> {
    if record["run_id"] != id.to_string() || record["pin"] != review["pin"] {
        return None;
    }
    let mut live = review.clone();
    live["owner"] = id.to_string().into();
    let drive = review["destination"].as_str()?.get(..3)?;
    live["destination"] = format!("{drive}Bloatmark-Lab-{id}").into();
    let mut run = validate(repo, review, &live).ok()?;
    match record.get("trial") {
        None => {}
        Some(Value::Bool(true)) => {
            run.root = run.root.join(format!("trial-{}", &run.pin[..12]));
        }
        _ => return None,
    }
    if record["destination"].as_str() != run.root.to_str() {
        return None;
    }
    Some(run)
}
pub(super) fn recent_in(repo: &Path) -> Option<Run> {
    let review = embedded().ok()?;
    let folder = repo.join(r"out\hyperv");
    if !regular(&folder) {
        return None;
    }
    let mut entries = fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|f| {
            let name = f.file_name().to_str()?.to_owned();
            let raw = name.strip_prefix("run-")?.strip_suffix(".json")?;
            let id = Uuid::parse_str(raw).ok()?;
            if id.to_string() != raw || id.is_nil() || !f.file_type().ok()?.is_file() {
                return None;
            }
            Some((f.metadata().ok()?.modified().ok()?, id, f.path()))
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|r| std::cmp::Reverse(r.0));
    entries.into_iter().find_map(|(_, id, path)| {
        let record = json(&path)?;
        let run = bookmarked(repo, &review, id, &record)?;
        if record["trial"] == true {
            let trial = json(&run.root.join("retry.json"))?;
            if trial["target_pin"] != run.pin
                || trial["run_id"] != id.to_string()
                || trial["current_verifier"] != review["inputs"]["agent"]
            {
                return None;
            }
        }
        if json(&run.root.join("inputs.json"))? != review["inputs"]
            || small(&run.root.join("hardware.pin"))? != run.pin.as_bytes()
        {
            return None;
        }
        Some(run)
    })
}
pub fn open_terms() -> Result<()> {
    let p = local_repo()?.join(TERMS);
    let _lock = lock_input(&p, TERMS_SHA).map_err(|_| Issue::Terms)?;
    super::shell::open(&p)
}
impl Run {
    fn arguments(&self) -> String {
        format!("run --windows-evaluation-accepted {} {}", self.pin, self.id)
    }
    pub fn start(&self, consent: bool) -> Result<u32> {
        if !consent {
            return Err(Issue::Terms);
        }
        if self.repo != local_repo()? || self.root.try_exists().map_err(win)? {
            return Err(Issue::Invalid);
        }
        let review = embedded()?;
        if review["pin"] != self.pin {
            return Err(Issue::Invalid);
        }
        let _controller = controller(&self.repo, &review)?;
        let _terms = lock_input(&self.repo.join(TERMS), TERMS_SHA).map_err(|_| Issue::Terms)?;
        super::shell::elevate(&self.repo.join(BIN), &self.repo, &self.arguments(), || {
            self.record()
        })
    }
    fn record(&self) {
        // A non-authoritative bookmark. No password, license or execution flag is stored.
        let path = self
            .repo
            .join(r"out\hyperv")
            .join(format!("run-{}.json", self.id));
        if let Ok(mut file) = File::create_new(path) {
            let _ = writeln!(
                file,
                "{}",
                serde_json::json!({"run_id":self.id.to_string(),"destination":self.root,"pin":self.pin})
            );
        }
    }
    pub fn folder(&self) -> Result<()> {
        if !regular(&self.root) || !self.root.is_dir() {
            return Err(Issue::Layout);
        }
        super::shell::open(&self.root)
    }
    pub fn latest(&self) -> String {
        let path = self.root.join("events.log");
        small(&path)
            .and_then(|b| String::from_utf8(b).ok())
            .and_then(|text| {
                text.lines()
                    .rev()
                    .find(|line| line.contains(" FAILED:"))
                    .or_else(|| text.lines().rev().find(|line| !line.trim().is_empty()))
                    .map(|s| {
                        s.split_once(' ')
                            .map_or(s, |(_, detail)| detail)
                            .chars()
                            .take(180)
                            .collect()
                    })
            })
            .unwrap_or_default()
    }
    pub fn reports(&self) -> [Option<Verification>; 2] {
        let Ok(review) = embedded() else {
            return [None, None];
        };
        let Some(binding) = json(&self.root.join("inputs.json")) else {
            return [None, None];
        };
        if review["inputs"] != binding {
            return [None, None];
        }
        [0usize, 1].map(|i| {
            let p = &binding["pairs"][i];
            let path = self
                .root
                .join(["cedar", "bloatmark"][i])
                .join(r"evidence\reports\verification.json");
            let report: Verification = serde_json::from_slice(&small(&path)?).ok()?;
            report.validate(p["b"]["sha256"].as_str()?).ok()?;
            (report.baseline_sha256.as_deref() == p["a"]["sha256"].as_str()).then_some(report)
        })
    }
    pub fn passed(&self, exit: u32, reports: &[Option<Verification>; 2]) -> bool {
        exit == 0 && self.complete(reports)
    }
    pub fn complete(&self, reports: &[Option<Verification>; 2]) -> bool {
        reports
            .iter()
            .all(|v| v.as_ref().is_some_and(|s| s.status == "passed"))
            && json(&self.root.join("result.json")).is_some_and(|r| outcome(&r, self.id))
    }
}
fn outcome(v: &Value, id: Uuid) -> bool {
    v["schema_version"] == 1
        && v["run_id"] == id.to_string()
        && v["base_unchanged"] == true
        && v["passed"] == true
        && v["cedar"] == "passed"
        && v["bloatmark"] == "passed"
}
fn small(path: &Path) -> Option<Vec<u8>> {
    if !regular(path) {
        return None;
    }
    let md = fs::metadata(path).ok()?;
    if !md.is_file() || md.len() > 1024 * 1024 {
        return None;
    }
    fs::read(path).ok()
}
fn json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&small(path)?).ok()
}
#[cfg(test)]
pub fn inert_preview_run() -> Run {
    Run {
        repo: PathBuf::new(),
        root: PathBuf::new(),
        id: Uuid::nil(),
        pin: "test-only".into(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Value {
        serde_json::json!({"pin":"a".repeat(64),"inputs":{"controller":"test","pairs":[1,2]},
          "destination":r"E:\Bloatmark-Lab-22d1e235-be47-4699-9769-c4420f1065e4","owner":"22d1e235-be47-4699-9769-c4420f1065e4"})
    }
    #[test]
    fn only_a_validated_uuid_and_pin_may_enter_arguments() {
        let orig = sample();
        let repo = Path::new(r"E:\checkout");
        let run = validate(repo, &orig, &orig).unwrap();
        assert_eq!(run.arguments().split_ascii_whitespace().count(), 4);
        assert!(matches!(run.start(false), Err(Issue::Terms)));
        for key in ["pin", "inputs", "destination", "owner"] {
            let mut other = orig.clone();
            other[key] = "garbage".into();
            assert!(validate(repo, &orig, &other).is_err());
        }
        let mut bad = orig.clone();
        bad["pin"] = "x".repeat(64).into();
        assert!(validate(repo, &bad, &bad).is_err());
        assert!(validate(Path::new(r"\\server\share"), &orig, &orig).is_err());
    }
    #[test]
    fn a_reviewed_secondary_disk_is_fixed_for_the_run() {
        let mut orig = sample();
        orig["destination"] = r"G:\Bloatmark-Lab-22d1e235-be47-4699-9769-c4420f1065e4".into();
        let base = Path::new(r"E:\checkout");
        assert!(validate(base, &orig, &orig).is_ok());
        assert!(validate(base, &orig, &sample()).is_err());
        orig["destination"] = r"C:\Bloatmark-Lab-22d1e235-be47-4699-9769-c4420f1065e4".into();
        assert!(validate(base, &orig, &orig).is_err());
    }
    #[test]
    fn two_product_pass_and_intact_base_are_mandatory() {
        let id = Uuid::parse_str(sample()["owner"].as_str().unwrap()).unwrap();
        let data = serde_json::json!({"schema_version":1,"run_id":id.to_string(),"base_unchanged":true,"passed":true,"cedar":"passed","bloatmark":"passed"});
        assert!(outcome(&data, id));
        assert!(!outcome(&data, Uuid::nil()));
        for key in [
            "schema_version",
            "run_id",
            "base_unchanged",
            "passed",
            "cedar",
            "bloatmark",
        ] {
            let mut broken = data.clone();
            broken[key] = Value::Null;
            assert!(!outcome(&broken, id));
        }
    }
    #[test]
    fn trial_bookmarks_are_bound_to_the_same_owner_and_reviewed_pin() {
        let review = sample();
        let repo = Path::new(r"E:\checkout");
        let id = Uuid::parse_str(review["owner"].as_str().unwrap()).unwrap();
        let mut b = serde_json::json!({"run_id":id.to_string(),"destination":review["destination"],"pin":review["pin"]});
        assert!(bookmarked(repo, &review, id, &b).is_some());
        b["trial"] = true.into();
        assert!(bookmarked(repo, &review, id, &b).is_none());
        b["destination"] = format!(
            r"{}\trial-aaaaaaaaaaaa",
            review["destination"].as_str().unwrap()
        )
        .into();
        assert!(bookmarked(repo, &review, id, &b).is_some());
        for v in [r"..\trial-aaaaaaaaaaaa", r"G:\other", r"trial-bbbbbbbbbbbb"] {
            b["destination"] = format!(r"{}\{}", review["destination"].as_str().unwrap(), v).into();
            assert!(bookmarked(repo, &review, id, &b).is_none());
        }
    }
    #[test]
    fn optional_read_only_reconnect() {
        if std::env::var_os("BLOATMARK_LAUNCHER_RECONNECT").is_none() {
            return;
        }
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap();
        let last = recent_in(repo).expect("current hardware record");
        assert!(last.root.is_dir());
        assert!(!last.latest().is_empty());
        assert!(last.start(false).is_err());
    }
    #[test]
    fn optional_review_validates_real_iso_and_msi_without_elevation() {
        if std::env::var_os("BLOATMARK_LAUNCHER_CHECK").is_none() {
            return;
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap();
        let new = plan(dir).unwrap();
        assert!(!new.root.exists());
        assert_ne!(new.id.to_string(), embedded().unwrap()["owner"]);
    }
}
