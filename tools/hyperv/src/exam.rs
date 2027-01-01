//! One package that somebody else made, with the version before it when the
//! check has one. A clean guest installs, repairs and removes the package. A
//! second guest upgrades the earlier version. `bloatmark package exam`
//! prepares the folder, and the operator pins exactly these bytes.
//!
//! A run is finished when every guest brought back its whole report. What
//! the report says about the package is a separate matter.
use crate::{
    Audit, Result, alpha, confirm_location, ensure, enter_home,
    evidence::{self, audit, offline},
    inputs::{self, ISO, checked_copy, regular, sha},
    owner_id, provision,
    recovery::{data, small},
    reuse::Donor,
    stage::{answer_file, marker, new_lab},
    trial::{Identity, Inputs, Patience, Trial},
    write_new,
};
use bloatmark_packaging::exam::{
    self, CheckId, Disk, Exam, GuestResult, JOB_FILE, Job, PREVIOUS_LOG, Report, Role, Scenario,
    valid_name,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

/// Prepared checks, one folder each.
const CHECKS: &str = r"out\exam";
pub(crate) const AGENT: &str = r"target\release\bloatmark-exam-guest.exe";
const RESULTS: &str = "results";

pub(crate) const PROGRESS: &str = r#"
    $lab='C:\ProgramData\BloatmarkLab'
    $dir="$lab\verification"
    if(Test-Path -LiteralPath "$dir\logs\session.json" -PathType Leaf){return 'complete'}
    if(Test-Path -LiteralPath "$dir\state\state.json" -PathType Leaf){
        try {$phase=Get-Content -LiteralPath "$dir\reports\phase.json" -Raw -ErrorAction Stop | ConvertFrom-Json}
        catch {$phase=$null}
        # A restart leaves a short gap without the program. A long one means
        # that it is not coming back.
        $quiet=(Get-Date).AddMinutes(-10)
        if (!(Get-Process -Name bloatmark-lab-session -ErrorAction SilentlyContinue) -and
           (Get-Item -LiteralPath "$dir\state\state.json").LastWriteTime -lt $quiet -and
           (Get-CimInstance -ClassName Win32_OperatingSystem).LastBootUpTime -lt $quiet){return 'bootstrap failed'}
        if($phase){return [string]$phase}
        return 'preparing'
    }
    if ((Test-Path -LiteralPath "$dir\logs\bootstrap.log" -PathType Leaf) -and
       !(Get-Process -Name bloatmark-lab-session -ErrorAction SilentlyContinue) -and
       (Get-Item -LiteralPath "$dir\logs\bootstrap.log").Length -gt 0){return 'bootstrap failed'}
    return 'preparing'
"#;

const STAGES: [&str; 13] = [
    "look",
    "baseline",
    "install_previous",
    "open_previous",
    "upgrade",
    "install",
    "files",
    "launch",
    "repair",
    "uninstall",
    "leftovers",
    "registered",
    "replaced",
];

#[derive(Serialize)]
struct Plan {
    media: &'static str,
    agent: String,
    controller: String,
    job: Job,
}

fn folder(name: &str) -> Result<PathBuf> {
    ensure(valid_name(name), "expected the name of a prepared check")?;
    Ok(Path::new(CHECKS).join(name))
}

impl Plan {
    fn new(name: &str) -> Result<Self> {
        for path in [AGENT, ISO] {
            regular(Path::new(path))?;
        }
        ensure(
            fs::metadata(ISO)?.len() == inputs::ISO_SIZE,
            "expected Microsoft en-US evaluation media",
        )?;
        Ok(Self {
            media: inputs::ISO_DIGEST,
            agent: sha(Path::new(AGENT))?,
            controller: sha(&std::env::current_exe()?)?,
            job: Self::job(name)?,
        })
    }

    fn job(name: &str) -> Result<Job> {
        let dir = folder(name)?;
        regular(&dir)?;
        let job = exam::load(&dir)?;
        ensure(job.name == name, "the check was renamed")?;
        Ok(job)
    }
}

struct Guest<'a> {
    plan: &'a Plan,
    scenario: Scenario,
}

impl Inputs for Plan {
    fn trials(&self) -> Vec<Box<dyn Trial + '_>> {
        Scenario::needed(&self.job)
            .into_iter()
            .map(|scenario| {
                Box::new(Guest {
                    plan: self,
                    scenario,
                }) as Box<dyn Trial>
            })
            .collect()
    }
    fn goal(&self) -> &'static str {
        "finished"
    }
}

impl Trial for Guest<'_> {
    fn name(&self) -> &'static str {
        self.scenario.guest()
    }
    fn patience(&self) -> Patience {
        Patience {
            limit: Duration::from_secs(150 * 60),
            restarts: true,
            // Each look signs in, which Windows records on the disk.
            poll: 60,
        }
    }
    fn query(&self) -> &'static str {
        PROGRESS
    }
    fn stages(&self) -> &'static [&'static str] {
        &STAGES
    }

    fn stage(&self, volume: &Path, guest: &Identity) -> Result<()> {
        let (lab, dir) = new_lab(volume, guest)?;
        let agent = &self.plan.agent;
        write_new(
            &lab.join("guest.toml"),
            marker(agent, guest, alpha::CEDAR).as_bytes(),
        )?;
        write_new(&lab.join("kind.txt"), self.name().as_bytes())?;
        checked_copy(Path::new(AGENT), &lab.join(inputs::SESSION), agent)?;
        let job = &self.plan.job;
        let source = folder(&job.name)?;
        for role in [Role::Current, Role::Previous] {
            if let (Some(input), Some(file)) = (job.input(role), job.package(role)) {
                fs::create_dir(dir.join(role.folder()))?;
                checked_copy(&source.join(&file), &dir.join(&file), &input.sha256)?;
            }
        }
        write_new(&dir.join(JOB_FILE), &serde_json::to_vec_pretty(job)?)?;
        answer_file(volume, &guest.accounts.lasting_answer())
    }

    fn collect(&self, volume: &Path, out: &Path, _owner: &str, _vm: &str) -> Result<String> {
        let dir = volume.join(r"ProgramData\BloatmarkLab\verification");
        regular(&dir)?;
        regular(out)?;
        let mut too_large = vec![];
        for (place, files) in [("logs", logs()), ("reports", reports())] {
            fs::create_dir(out.join(place))?;
            for file in files {
                if !evidence::fits(&dir.join(place).join(&file))? {
                    too_large.push(format!("{place}/{file}"));
                    continue;
                }
                evidence::retrieve(&dir.join(place), &out.join(place), &file)?;
            }
        }
        evidence::ledger(out)?;
        write_new(
            &out.join("too-large.json"),
            &serde_json::to_vec_pretty(&too_large)?,
        )?;
        if let Some(report) = self.report(out)? {
            let disk = second_look(volume, &report.gone)?;
            write_new(
                &out.join("disk-check.json"),
                &serde_json::to_vec_pretty(&disk)?,
            )?;
        }
        let problem = self.result(out)?.problem;
        Ok(if problem.is_none() {
            "finished"
        } else {
            "incomplete"
        }
        .into())
    }
}

/// Names in the evidence have no underscores.
fn logs() -> Vec<String> {
    let steps = CheckId::ALL.iter().map(|check| check.log());
    let own = ["session.json", "bootstrap.log", PREVIOUS_LOG].map(String::from);
    own.into_iter().chain(steps).collect()
}

fn reports() -> Vec<String> {
    ["exam.json", "changes.json", "phase.json"]
        .map(String::from)
        .into()
}

/// Files that were gone in the guest have to be gone on its disk as well.
fn second_look(volume: &Path, gone: &[String]) -> Result<Disk> {
    let mut disk = Disk::default();
    for path in gone {
        let inside = path.get(3..).filter(|_| on_system_disk(path));
        // A link would lead to the disk of this computer, so it is not
        // followed, and nothing is known about the file behind it.
        match inside.map(|inside| offline::present(volume, inside, true)) {
            Some(Ok(present)) => {
                disk.looked_for += 1;
                if present {
                    disk.still_there.push(path.clone());
                }
            }
            Some(Err(_)) | None => disk.not_checked += 1,
        }
    }
    Ok(disk)
}

fn on_system_disk(path: &str) -> bool {
    path.get(..3)
        .is_some_and(|drive| drive.eq_ignore_ascii_case(r"C:\"))
}

impl Guest<'_> {
    fn report(&self, out: &Path) -> Result<Option<Report>> {
        let path = out.join("reports/exam.json");
        if !path.try_exists()? {
            return Ok(None);
        }
        regular(&path)?;
        let report: Report = serde_json::from_slice(&fs::read(&path)?)?;
        report.validate()?;
        ensure(
            report.scenario == self.scenario && report.job == self.plan.job,
            "the report belongs to another check",
        )?;
        Ok(Some(report))
    }

    /// Reads the evidence that is already on this computer.
    fn result(&self, out: &Path) -> Result<GuestResult> {
        let report = self.report(out)?;
        let disk = out.join("disk-check.json");
        let disk: Option<Disk> = match disk.try_exists()? {
            true => Some(serde_json::from_value(data(&disk)?)?),
            false => None,
        };
        let session = out.join("logs/session.json");
        let problem = match session.try_exists()? {
            false => Some("the guest left no summary".to_owned()),
            true => self.problem(&data(&session)?),
        };
        let missing = (report.is_none() || disk.is_none())
            .then(|| "the guest brought back no report".to_owned());
        Ok(GuestResult {
            scenario: self.scenario,
            report,
            disk,
            problem: problem.or(missing),
        })
    }

    fn problem(&self, session: &Value) -> Option<String> {
        let own = session["schema_version"] == 1 && session["kind"] == self.name();
        if own && session["status"] == "finished" && session["reason"].is_null() {
            return None;
        }
        let reason = session["reason"].as_str().filter(|_| own);
        Some(
            reason
                .unwrap_or("the guest left an unknown summary")
                .to_owned(),
        )
    }

    /// A guest that was never reached is part of the result too.
    fn outcome(&self, root: &Path) -> GuestResult {
        let out = root.join(self.name()).join("evidence");
        let result = self.result(&out).unwrap_or_else(|error| GuestResult {
            scenario: self.scenario,
            report: None,
            disk: None,
            problem: Some(format!("the evidence cannot be read: {error}")),
        });
        // A guest that told its own reason knows better than the controller.
        let told = out.join("logs/session.json").is_file();
        let cause = match (&result.problem, told) {
            // Good evidence counts only when the whole run was in order.
            (None, _) => disorder(root, self.name()),
            (Some(_), true) => None,
            (Some(_), false) => incident(root, self.name()),
        };
        GuestResult {
            problem: cause.or(result.problem),
            ..result
        }
    }
}

/// Why the controller itself does not vouch for a guest with good evidence.
fn disorder(root: &Path, guest: &str) -> Option<String> {
    let path = root.join("result.json");
    let run = match path.is_file() {
        true => data(&path),
        false => Err("the run ended without a summary".into()),
    };
    let run = match run {
        Ok(run) => run,
        Err(error) => return incident(root, guest).or(Some(error.to_string())),
    };
    if run["base_unchanged"] != true {
        return Some("the Windows image changed during the run".into());
    }
    // The other guest can have failed, and this one is still good.
    if run[guest] != "finished" {
        let unknown = || "the controller did not finish this guest".into();
        return incident(root, guest).or_else(|| Some(unknown()));
    }
    None
}

/// What the journal of the run says about a guest that did not finish. The
/// first trouble is the cause, and the rest follows from it.
fn incident(root: &Path, guest: &str) -> Option<String> {
    let path = root.join("events.log");
    if !path.is_file() {
        return None;
    }
    let journal = match small(&path) {
        Ok(text) => text,
        Err(error) => return Some(format!("the journal of the run cannot be read: {error}")),
    };
    let events = || journal.lines().filter_map(|line| line.split_once(' '));
    let own = events().filter_map(|(_, text)| text.strip_prefix(guest)?.strip_prefix(' '));
    let trouble = own.filter_map(|text| {
        if text == "verification time limit reached" {
            return Some("the guest did not finish in time".to_owned());
        }
        if text.starts_with("after ") && text.ends_with(": bootstrap failed") {
            return Some("the program of the check stopped in the guest".to_owned());
        }
        let causes = ["error: ", "failed to start: "];
        causes
            .iter()
            .find_map(|cause| text.strip_prefix(cause))
            .map(|cause| format!("the run of this guest failed: {cause}"))
    });
    let whole = || {
        let mut all = events().filter_map(|(_, text)| text.strip_prefix("FAILED: "));
        all.next().map(|cause| format!("the run failed: {cause}"))
    };
    trouble.into_iter().next().or_else(whole)
}

fn conclude(root: &Path, owner: Uuid, plan: &Plan) -> Result<Exam> {
    let guest = |scenario| Guest { plan, scenario }.outcome(root);
    let exam = Exam {
        schema_version: 1,
        run_id: owner.to_string(),
        job: plan.job.clone(),
        guests: Scenario::needed(&plan.job).into_iter().map(guest).collect(),
    };
    exam.validate()?;
    Ok(exam)
}

fn destination(id: Uuid) -> Result<PathBuf> {
    let root = crate::location(&std::env::current_dir()?, id)?;
    confirm_location(&root, id)?;
    Ok(root)
}

pub(crate) fn print_plan(name: &str) -> Result<()> {
    let owner = Uuid::new_v4();
    let root = destination(owner)?;
    ensure(!root.try_exists()?, "destination already in use")?;
    let plan = Plan::new(name)?;
    ensure(
        sha(Path::new(ISO))? == plan.media,
        "Microsoft ISO checksum mismatch",
    )?;
    let text = serde_json::json!({
        "inputs":plan,"pin":plan.pin()?,"owner":owner.to_string(),"destination":root
    });
    println!("{}", serde_json::to_string_pretty(&text)?);
    Ok(())
}

pub(crate) fn launch(name: &str, pin: &str, owner: &str, base: Option<(&str, &str)>) -> Result<()> {
    let id = owner_id(pin, owner)?;
    enter_home()?;
    let root = destination(id)?;
    ensure(!root.try_exists()?, "this run has already begun")?;
    let plan = Plan::new(name)?;
    ensure(
        plan.pin()? == pin,
        "package, guest agent, or controller changed after operator review",
    )?;
    let donor = match base {
        None => None,
        Some((run, digest)) => {
            let run = owner_id(digest, run)?;
            Some(Donor::approved(
                &destination(run)?,
                run,
                digest,
                plan.media,
            )?)
        }
    };
    let audit = Audit::new(id)?;
    let run = provision(&audit, &plan, pin, false, false, donor.as_ref());
    let noted = audit.note(&match &run {
        Ok(()) => "Every guest finished its check".into(),
        Err(error) => format!("FAILED: {error}"),
    });
    // A full disk must not hide why the run failed.
    let saved = save(&audit.root, id, &plan);
    for error in [&noted, &saved]
        .into_iter()
        .filter_map(|r| r.as_ref().err())
    {
        eprintln!("the result was not saved completely: {error}");
    }
    run.and(noted).and(saved)
}

/// Once into the private evidence and once next to the prepared check.
fn save(root: &Path, owner: Uuid, plan: &Plan) -> Result<()> {
    let exam = conclude(root, owner, plan)?;
    let text = serde_json::to_vec_pretty(&exam)?;
    // The copies are on different disks, and one of them is enough to read.
    let private = write_new(&root.join("exam.json"), &text);
    publish(&exam, owner, &text)?;
    private
}

fn publish(exam: &Exam, owner: Uuid, text: &[u8]) -> Result<()> {
    let results = folder(&exam.job.name)?.join(RESULTS);
    if !results.try_exists()? {
        fs::create_dir(&results)?;
    }
    regular(&results)?;
    let path = results.join(format!("{owner}.json"));
    write_new(&path, text)?;
    println!("{}: {}", exam.status().code(), path.display());
    Ok(())
}

/// Builds the result again from the evidence and compares it with both
/// saved copies. Needs no administrator, no disk and no guest.
pub(crate) fn audit(name: &str, pin: &str, owner: &str) -> Result<()> {
    let id = owner_id(pin, owner)?;
    let root = destination(id)?;
    let stored = data(&root.join("inputs.json"))?;
    let hash = |name: &str| -> Result<String> {
        let text = stored[name].as_str().filter(|s| inputs::hex_digest(s));
        Ok(text.ok_or("missing helper hash")?.to_owned())
    };
    let plan = Plan {
        media: inputs::ISO_DIGEST,
        agent: hash("agent")?,
        controller: hash("controller")?,
        job: Plan::job(name)?,
    };
    ensure(
        plan.pin()? == pin
            && serde_json::to_value(&plan)? == stored
            && small(&root.join("hardware.pin"))? == pin
            && small(&root.join("deployment.started"))? == pin,
        "reviewed check and package inputs disagree",
    )?;
    let result = data(&root.join("result.json"))?;
    ensure(
        result["run_id"] == owner && result["finished"] == true && result["base_unchanged"] == true,
        "the controller did not report a finished check",
    )?;
    for trial in plan.trials() {
        let dir = root.join(trial.name());
        audit::identities(&root, trial.name(), owner, &small(&dir.join("created.id"))?)?;
        audit::manifest(&dir.join("evidence"))?;
    }
    let exam = conclude(&root, id, &plan)?;
    let text = serde_json::to_vec_pretty(&exam)?;
    let copy = folder(name)?.join(RESULTS).join(format!("{owner}.json"));
    for path in [root.join("exam.json"), copy] {
        regular(&path)?;
        ensure(fs::read(&path)? == text, "a saved result was changed")?;
    }
    let text = serde_json::json!({
        "schema_version":1,"pin":pin,"owner":owner,"status":exam.status().code(),
        "result_sha256":inputs::digest(&text)
    });
    println!("{}", serde_json::to_string_pretty(&text)?);
    Ok(())
}

#[cfg(test)]
#[path = "exam_tests.rs"]
mod tests;
