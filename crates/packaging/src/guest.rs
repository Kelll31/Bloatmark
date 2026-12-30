//! Fixed, offline verification in a dedicated VM per application. The
//! administrator and non-admin interactive user run distinct stages.
//! Paths, executable names, operations and launch arguments are fixed.
mod bloatmark;
mod system;
use crate::{Error, Inspection, Result, Verification, model::valid_hash, native, portable};
use serde::Deserialize;
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

const ROOT: &str = r"C:\ProgramData\BloatmarkLab\verification";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fixture {
    Cedar,
    Bloatmark,
}

impl Fixture {
    fn exe(self) -> &'static Path {
        Path::new(match self {
            Self::Cedar => r"C:\Program Files\local.cedar\Cedar.exe",
            Self::Bloatmark => r"C:\Program Files\local.bloatmark\bloatmark.exe",
        })
    }

    fn shortcut(self) -> &'static str {
        match self {
            Self::Cedar => r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\local.cedar.lnk",
            Self::Bloatmark => {
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Bloatmark.lnk"
            }
        }
    }

    fn component(self) -> String {
        let app = match self {
            Self::Cedar => "local.cedar",
            Self::Bloatmark => "local.bloatmark",
        };
        let name = self
            .exe()
            .file_name()
            .and_then(|v| v.to_str())
            .expect("fixed ASCII name");
        let (_, guid) = crate::project::file_identity(app, name);
        format!("{{{guid}}}")
    }

    fn versions(self) -> [&'static str; 2] {
        match self {
            Self::Cedar => ["1.0.0", "1.1.0"],
            Self::Bloatmark => ["0.1.0", "0.1.1"],
        }
    }

    fn check_project(self, reports: &Path) -> Result<()> {
        match self {
            Self::Cedar => check_cedar_project(),
            Self::Bloatmark => bloatmark::check_project(reports),
        }
    }

    fn handle(self, bytes: Vec<u8>, version: &str, hash: &str) -> Result<Inspection> {
        match self {
            Self::Cedar => native::preflight_cedar(bytes, version, hash),
            Self::Bloatmark => native::preflight_bloatmark(bytes, version, hash),
        }
    }
}

const STAGES: [(&str, usize, usize, bool); 6] = [
    ("install", 0, 3, true),
    ("launch", 3, 5, false),
    ("upgrade", 5, 8, true),
    ("relaunch", 8, 9, false),
    ("uninstall", 9, 11, true),
    ("residue", 11, 12, false),
];

fn fail(s: &str) -> Error {
    Error::Verification(s.into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    schema_version: u32,
    baseline_sha256: String,
    candidate_sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BloatmarkJob {
    schema_version: u32,
    baseline_sha256: String,
    candidate_sha256: String,
    baseline_exe_sha256: String,
    candidate_exe_sha256: String,
}

fn approved_job(
    fixture: Fixture,
    bytes: &[u8],
    cedar: (String, String),
) -> Result<(Job, [String; 2])> {
    let (job, hashes): (Job, _) = match fixture {
        Fixture::Cedar => (serde_json::from_slice(bytes)?, [cedar.0, cedar.1]),
        Fixture::Bloatmark => {
            let input: BloatmarkJob = serde_json::from_slice(bytes)?;
            (
                Job {
                    schema_version: input.schema_version,
                    baseline_sha256: input.baseline_sha256,
                    candidate_sha256: input.candidate_sha256,
                },
                [input.baseline_exe_sha256, input.candidate_exe_sha256],
            )
        }
    };
    if job.schema_version != 1
        || !valid_hash(&job.baseline_sha256)
        || !valid_hash(&job.candidate_sha256)
        || !hashes.iter().all(|h| valid_hash(h))
        || job.baseline_sha256 == job.candidate_sha256
        || hashes[0] == hashes[1]
    {
        return Err(fail("invalid verification job"));
    }
    Ok((job, hashes))
}

struct Package {
    path: PathBuf,
    info: Inspection,
    fixture: Fixture,
    exe_hash: String,
    _read_lock: File,
}
impl Package {
    fn open(
        fixture: Fixture,
        name: &str,
        hash: &str,
        exe_hash: String,
        version: &str,
    ) -> Result<Self> {
        let path = Path::new(ROOT).join(name);
        portable::check_path(&path)?;
        // Keep a read-only share alive over the hash check and installer call.
        let lock = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)?;
        let bytes = portable::read_local(&path, native::MAX_MSI)?;
        if portable::digest(&bytes) != hash {
            return Err(fail("package differs from administrator-approved SHA-256"));
        }
        let info = fixture.handle(bytes, version, &exe_hash)?;
        Ok(Self {
            path,
            info,
            fixture,
            exe_hash,
            _read_lock: lock,
        })
    }

    fn installed(&self) -> Result<()> {
        let exe = self.fixture.exe();
        if !system::registered(&self.info.product_code, true) {
            return Err(fail("approved ProductCode is not installed locally"));
        }
        if system::msi_version(&self.info.product_code)? != self.info.version {
            return Err(fail(
                "registered MSI version differs from the approved version",
            ));
        }
        if self.fixture == Fixture::Cedar
            && system::product_version()?.as_deref() != Some(self.info.version.as_str())
        {
            return Err(fail(
                "Cedar registry version does not match the installed MSI",
            ));
        }
        if !exe.try_exists()? {
            return Err(fail("registered MSI is missing its approved executable"));
        }
        if portable::digest(&portable::read_local(exe, portable::MAX_TOTAL)?) != self.exe_hash {
            return Err(fail(
                "installed executable SHA-256 differs from the approved payload",
            ));
        }
        if std::fs::read_dir(exe.parent().expect("fixed path"))?.count() != 1 {
            return Err(fail(
                "unexpected files in the installed application directory",
            ));
        }
        Ok(())
    }

    fn shortcut(&self) -> Result<()> {
        system::shortcut(
            self.fixture.shortcut(),
            &self.info.product_code,
            &self.fixture.component(),
            self.fixture.exe(),
            self.fixture == Fixture::Bloatmark && self.info.component_count == 1,
        )?;
        if self.fixture == Fixture::Bloatmark {
            system::product_icon(&self.info.product_code)?;
        }
        Ok(())
    }

    fn launch(&self, first: bool, reports: &Path) -> Result<()> {
        self.installed()?;
        if self.fixture == Fixture::Bloatmark {
            return bloatmark::launch(self.fixture.exe(), first, reports);
        }
        let project = user_project()?;
        if first
            && (project.try_exists()? || project.with_file_name("preferences.ini").try_exists()?)
        {
            return Err(fail("test profile already contains a project"));
        }
        if !first {
            check_cedar_project()?;
        }
        let mut child = Command::new(self.fixture.exe())
            .current_dir(r"C:\Program Files\local.cedar")
            .spawn()?;
        let pid = child.id();
        let start = Instant::now();
        while !bloatmark_lab::cedar_ready(pid, &self.info.version) {
            if let Some(exit) = child.try_wait()? {
                return Err(cedar_launch_error(
                    exit.code(),
                    start.elapsed(),
                    project.with_file_name("preferences.ini").try_exists().ok(),
                ));
            }
            if start.elapsed() > Duration::from_secs(120) {
                return Err(fail(
                    "Cedar did not reach its visible Save control in 120 seconds",
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let saved = bloatmark_lab::cedar_save(pid, &self.info.version);
        bloatmark_lab::cedar_close(pid, &self.info.version)
            .map_err(|_| fail("Cedar did not accept normal close"))?;
        if wait_for(&mut child, Duration::from_secs(30))? != 0 {
            return Err(fail("Cedar close failed"));
        }
        if saved.map_err(|_| fail("Cedar Save failed"))? != project {
            return Err(fail("unexpected project destination"));
        }
        check_cedar_project()
    }
}

// Retain the process result, including NTSTATUS, without logging a user's
// profile path, environment or document contents. An early exit is not a hang.
fn cedar_launch_error(code: Option<i32>, elapsed: Duration, preferences: Option<bool>) -> Error {
    let code = code.map_or_else(|| "unavailable".into(), |n| format!("{n} (0x{n:08X})"));
    let file = match preferences {
        Some(true) => "present",
        Some(false) => "absent",
        None => "unknown",
    };
    fail(&format!(
        "Cedar exited before showing Save after {} ms, code {code}, preferences.ini {file}",
        elapsed.as_millis()
    ))
}

fn wait_for(child: &mut Child, limit: Duration) -> Result<i32> {
    let start = Instant::now();
    loop {
        if let Some(code) = child.try_wait()? {
            return code
                .code()
                .ok_or_else(|| fail("process exited without status"));
        }
        if start.elapsed() >= limit {
            return Err(fail(
                "timeout, discard this guest without retrying the operation",
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn user_project() -> Result<PathBuf> {
    let path = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| fail("test account is required"))?
        .join(r"Bloatmark.Cedar\project.txt");
    portable::check_path(&path)?;
    Ok(path)
}

fn check_cedar_project() -> Result<()> {
    let project = user_project()?;
    if portable::read_local(&project, 4096)? != b"Cedar project\r\n" {
        return Err(fail("user project changed"));
    }
    if portable::read_local(&project.with_file_name("preferences.ini"), 4096)?
        != b"[Editor]\r\nWrap=1\r\n"
    {
        return Err(fail("first-launch settings changed"));
    }
    Ok(())
}

struct Trial {
    base: Package,
    next: Package,
    result: Verification,
    reports: PathBuf,
}
impl Trial {
    fn msiexec(&mut self, step: usize) -> Result<()> {
        let (mode, path, log) = match step {
            0 => ("/i", &self.base.path, "install.log"),
            5 => ("/fa", &self.base.path, "repair.log"),
            6 => ("/i", &self.next.path, "upgrade.log"),
            7 => ("/i", &self.base.path, "downgrade.log"),
            9 => ("/x", &self.next.path, "uninstall.log"),
            _ => return Err(fail("unexpected installer phase")),
        };
        let log = Path::new(ROOT).join("logs").join(log);
        portable::check_path(&log)?;
        if log.try_exists()? {
            return Err(fail("existing installation log; discard this guest"));
        }
        let mut child = Command::new(r"C:\Windows\System32\msiexec.exe")
            .current_dir(r"C:\Windows\System32")
            .arg(mode)
            .arg(path)
            .args(["/qn", "/norestart", "/L*v"])
            .arg(&log)
            .spawn()?;
        let code = wait_for(&mut child, Duration::from_secs(900))?;
        self.result.checks[step].exit_code = Some(code);
        if code == 3010 || code == 1641 {
            self.result.checks[step].status = "reboot_required".into();
            return Err(fail(if code == 3010 {
                "reboot required; do not retry"
            } else {
                "reboot initiated; do not retry"
            }));
        }
        if step == 7 {
            if !matches!(code, 1603 | 1638) {
                return Err(fail("expected a downgrade refusal"));
            }
            let data = portable::read_local(&log, 16 * 1024 * 1024)?;
            let phrase = "A newer or equal version is already installed.";
            let utf16: Vec<_> = phrase.encode_utf16().flat_map(u16::to_le_bytes).collect();
            if code != 1638
                && !data.windows(phrase.len()).any(|s| s == phrase.as_bytes())
                && !data.windows(utf16.len()).any(|s| s == utf16)
            {
                return Err(fail(
                    "downgrade failed without the expected launch condition",
                ));
            }
        } else if code != 0 {
            return Err(fail("Windows Installer operation failed"));
        }
        Ok(())
    }

    fn services_unchanged(&self) -> Result<()> {
        let before = portable::read_local(&self.reports.join("services.sha256"), 64)?;
        if before != system::service_fingerprint()?.as_bytes() {
            return Err(fail("service registrations changed during trial"));
        }
        Ok(())
    }

    fn absent(&self) -> Result<()> {
        let fixture = self.base.fixture;
        if fixture.exe().parent().expect("fixed path").try_exists()?
            || Path::new(fixture.shortcut()).try_exists()?
            || (fixture == Fixture::Cedar && system::product_version()?.is_some())
            || system::has_related(&self.base.info.upgrade_code)?
            || !system::registered(&self.base.info.product_code, false)
            || !system::registered(&self.next.info.product_code, false)
        {
            return Err(fail(
                "expected no files, shortcut, version value or product registration in this family",
            ));
        }
        Ok(())
    }

    fn run(&mut self, index: usize) -> Result<&'static str> {
        match index {
            0 => {
                self.absent()?;
                portable::write_new(
                    &self.reports.join("services.sha256"),
                    system::service_fingerprint()?.as_bytes(),
                )?;
                self.msiexec(index)?;
                Ok("Installed the approved baseline MSI")
            }
            1 => {
                self.base.installed()?;
                self.services_unchanged()?;
                Ok("Original binary digest, version, registration and service inventory match")
            }
            2 => {
                self.base.shortcut()?;
                Ok(match self.base.fixture {
                    Fixture::Cedar => "Start menu link resolves to the installed executable",
                    Fixture::Bloatmark => {
                        "Start menu link and cached product icon match the installed executable and approved artwork"
                    }
                })
            }
            3 => {
                self.base.launch(true, &self.reports)?;
                Ok(match self.base.fixture {
                    Fixture::Cedar => {
                        "Non-admin Cedar window became ready, saved and closed normally"
                    }
                    Fixture::Bloatmark => {
                        "Standard user created a demo and plan copy. The visible Bloatmark Index responded and closed normally"
                    }
                })
            }
            4 => {
                self.base.fixture.check_project(&self.reports)?;
                Ok("Saved project matches the workload")
            }
            5 => {
                self.base.installed()?;
                // This is the single known, digest-matched test file inside
                // the dedicated guest. No paths are derived from job data.
                std::fs::remove_file(self.base.fixture.exe())?;
                self.msiexec(index)?;
                self.base.installed()?;
                self.base.shortcut()?;
                Ok("Repair restored the missing executable and its digest")
            }
            6 => {
                self.msiexec(index)?;
                self.next.installed()?;
                if !system::registered(&self.base.info.product_code, false) {
                    return Err(fail("baseline is still registered"));
                }
                self.next.shortcut()?;
                self.services_unchanged()?;
                Ok(
                    "Upgrade removed the old product and installed the new executable, link and version",
                )
            }
            7 => {
                self.msiexec(index)?;
                self.next.installed()?;
                self.next.shortcut()?;
                if !system::registered(&self.base.info.product_code, false) {
                    return Err(fail("downgrade registered the older product"));
                }
                Ok("Downgrade was refused and the newer version remains installed")
            }
            8 => {
                self.next.launch(false, &self.reports)?;
                Ok("The new version opened and preserved the original user project")
            }
            9 => {
                self.next.installed()?;
                self.msiexec(index)?;
                Ok("Uninstalled the upgraded MSI")
            }
            10 => {
                std::thread::sleep(Duration::from_secs(30));
                self.absent()?;
                self.services_unchanged()?;
                Ok(
                    "Program, menu, version and product registrations are gone. Service inventory unchanged",
                )
            }
            11 => {
                self.next.fixture.check_project(&self.reports)?;
                Ok("The test user project survived uninstall")
            }
            _ => Err(fail("unknown verification step")),
        }
    }
}

/// Run one fixed stage. No operator paths, commands or product IDs are accepted.
pub fn run_verification_stage(stage: &str) -> Result<Verification> {
    run_stage(Fixture::Cedar, stage)
}

/// Verify only the local Bloatmark 0.1.0 and 0.1.1 lab builds in their own VM.
pub fn run_bloatmark_verification_stage(stage: &str) -> Result<Verification> {
    run_stage(Fixture::Bloatmark, stage)
}

fn run_stage(fixture: Fixture, stage: &str) -> Result<Verification> {
    let (ordinal, &(_, start, end, admin)) = STAGES
        .iter()
        .enumerate()
        .find(|(_, s)| s.0 == stage)
        .ok_or_else(|| {
            Error::Invalid(
                "expected install, launch, upgrade, relaunch, uninstall or residue".into(),
            )
        })?;
    // In both profiles this authenticates the verifier against guest.toml
    // and enforces the offline verification VM and interactive console.
    let cedar = bloatmark_lab::verification_cedar_hashes()
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    system::role(admin)?;
    let root = Path::new(ROOT);
    let reports = root.join("reports");
    let (job, [first_hash, second_hash]) = approved_job(
        fixture,
        &portable::read_local(&root.join("job.json"), 4096)?,
        cedar,
    )?;
    let [v1, v2] = fixture.versions();
    let base = Package::open(
        fixture,
        "baseline.msi",
        &job.baseline_sha256,
        first_hash,
        v1,
    )?;
    let next = Package::open(
        fixture,
        "candidate.msi",
        &job.candidate_sha256,
        second_hash,
        v2,
    )?;
    if base.info.product_code == next.info.product_code
        || base.info.upgrade_code != next.info.upgrade_code
    {
        return Err(fail("major upgrade requires a new ProductCode"));
    }
    let mut result = if ordinal == 0 {
        Verification::pending(&job.candidate_sha256)
    } else {
        let previous = reports.join(format!("{}.json", STAGES[ordinal - 1].0));
        let v: Verification =
            serde_json::from_slice(&portable::read_local(&previous, 1024 * 1024)?)?;
        v.validate(&job.candidate_sha256)?;
        if v.baseline_sha256.as_deref() != Some(&job.baseline_sha256)
            || !v.checks[..start].iter().all(|c| c.status == "passed")
            || !v.checks[start..].iter().all(|c| c.status == "pending")
        {
            return Err(fail("verification prerequisite missing or failed"));
        }
        v
    };
    result.baseline_sha256 = Some(job.baseline_sha256);
    // Create-new markers persist across timeouts and crashes. A half-finished
    // phase always requires a fresh VM, never a repeated installer invocation.
    portable::write_new(
        &reports.join(format!("{stage}.started")),
        job.candidate_sha256.as_bytes(),
    )?;
    let mut trial = Trial {
        base,
        next,
        result,
        reports,
    };
    trial.result.status = "incomplete".into();
    for index in start..end {
        match trial.run(index) {
            Ok(msg) => {
                trial.result.checks[index].status = "passed".into();
                trial.result.checks[index].message = msg.into();
            }
            Err(error) => {
                let check = &mut trial.result.checks[index];
                if check.status != "reboot_required" {
                    check.status = "failed".into();
                }
                check.message = error.to_string();
                trial.result.status = check.status.clone();
                break;
            }
        }
    }
    if trial.result.checks.iter().all(|c| c.status == "passed") {
        trial.result.status = "passed".into();
    }
    trial.result.validate(&job.candidate_sha256)?;
    let json = serde_json::to_vec_pretty(&trial.result)?;
    portable::write_new(&trial.reports.join(format!("{stage}.json")), &json)?;
    if trial.result.status != "incomplete" {
        portable::write_new(&trial.reports.join("verification.json"), &json)?;
    }
    Ok(trial.result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approved_jobs_are_disjoint_and_require_distinct_lowercase_hashes() {
        let pins = || ("a".repeat(64), "b".repeat(64));
        let input = serde_json::json!({
            "schema_version":1,
            "baseline_sha256": "1".repeat(64),
            "candidate_sha256": "2".repeat(64)
        });
        let mut bytes = serde_json::to_vec(&input).unwrap();
        assert!(approved_job(Fixture::Cedar, &bytes, pins()).is_ok());
        assert!(approved_job(Fixture::Bloatmark, &bytes, pins()).is_err());
        let mut input = input;
        input["baseline_exe_sha256"] = "c".repeat(64).into();
        input["candidate_exe_sha256"] = "d".repeat(64).into();
        bytes = serde_json::to_vec(&input).unwrap();
        let (_, hashes) = approved_job(Fixture::Bloatmark, &bytes, pins()).unwrap();
        assert_eq!(hashes, ["c".repeat(64), "d".repeat(64)]);
        assert!(approved_job(Fixture::Cedar, &bytes, pins()).is_err());
        for (field, invalid) in [
            ("baseline_exe_sha256", "d".repeat(64)),
            ("candidate_exe_sha256", "A".repeat(64)),
            ("baseline_sha256", "2".repeat(64)),
            ("candidate_sha256", "x".repeat(64)),
            ("path", "other.msi".into()),
        ] {
            let mut bad = input.clone();
            bad[field] = invalid.into();
            assert!(
                approved_job(
                    Fixture::Bloatmark,
                    &serde_json::to_vec(&bad).unwrap(),
                    pins()
                )
                .is_err()
            );
        }
    }

    #[test]
    fn early_exit_keeps_the_windows_status_and_progress_marker() {
        let detail = cedar_launch_error(Some(-1073741515), Duration::from_millis(482), Some(false))
            .to_string();
        assert!(detail.contains("482 ms"));
        assert!(detail.contains("0xC0000135"));
        assert!(detail.contains("preferences.ini absent"));
        assert!(!detail.contains("timeout"));
        let missing = cedar_launch_error(None, Duration::ZERO, None).to_string();
        assert!(missing.contains("code unavailable"));
        assert!(missing.contains("preferences.ini unknown"));
    }

    #[test]
    fn both_verifiers_use_identical_matrix_boundaries() {
        let mut previous = 0;
        for (name, start, end, admin) in STAGES {
            assert_eq!(previous, start);
            assert!(end > start);
            assert_eq!(admin, matches!(name, "install" | "upgrade" | "uninstall"));
            previous = end;
        }
        assert_eq!(previous, crate::MATRIX.len());
        assert_ne!(Fixture::Cedar.exe(), Fixture::Bloatmark.exe());
        assert_ne!(Fixture::Cedar.shortcut(), Fixture::Bloatmark.shortcut());
        assert_eq!(
            Fixture::Cedar.component(),
            "{50298006-5CAF-856F-A85E-25FF83A7F773}"
        );
        assert_eq!(
            Fixture::Bloatmark.component(),
            "{FA06F1CC-752A-87F3-AA51-F78871010539}"
        );
    }
}
