use super::*;
use bloatmark_packaging::exam::{Check, Note, NoteCode, Status};
use serde_json::json;

fn input(tag: &str) -> Value {
    json!({
        "file":"tool.msi","bytes":10,"sha256":inputs::digest(tag.as_bytes()),
        "product_name":"Tool","manufacturer":"Example","version":tag,
        "product_code":format!("{{{}}}", Uuid::new_v4()).to_uppercase(),"upgrade_code":""
    })
}

fn plan(previous: bool) -> Plan {
    let job = json!({
        "schema_version":1,"name":"tool","current":input("2.0"),
        "previous":previous.then(|| input("1.0")),"parameters":[],"program":null
    });
    Plan {
        media: inputs::ISO_DIGEST,
        agent: "a".repeat(64),
        controller: "b".repeat(64),
        job: serde_json::from_value(job).unwrap(),
    }
}

fn names(plan: &Plan) -> Vec<&'static str> {
    plan.trials().iter().map(|trial| trial.name()).collect()
}

fn put(path: &Path, value: &impl Serialize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

/// Evidence of a guest in which every check was fine.
fn good(root: &Path, plan: &Plan, scenario: Scenario) -> PathBuf {
    let out = root.join(scenario.guest()).join("evidence");
    let mut report = Report::new(scenario, plan.job.clone());
    for check in &mut report.checks {
        *check = Check::done(check.id, vec![Note::plain(NoteCode::NothingLeft)]);
    }
    put(&out.join("reports/exam.json"), &report);
    let session =
        json!({"schema_version":1,"kind":scenario.guest(),"status":"finished","reason":null});
    put(&out.join("logs/session.json"), &session);
    put(&out.join("disk-check.json"), &Disk::default());
    out
}

#[test]
fn a_second_guest_exists_only_for_an_earlier_version() {
    assert_eq!(names(&plan(false)), ["exam-clean"]);
    assert_eq!(names(&plan(true)), ["exam-clean", "exam-upgrade"]);
    assert_eq!(plan(true).goal(), "finished");
    assert!(
        names(&plan(true))
            .iter()
            .all(|name| !alpha::application(name))
    );
}

#[test]
fn the_pin_covers_packages_parameters_and_tools() {
    let plan = plan(true);
    let pin = plan.pin().unwrap();
    let changed = |edit: fn(&mut Plan)| {
        let mut other = Plan {
            media: plan.media,
            agent: plan.agent.clone(),
            controller: plan.controller.clone(),
            job: plan.job.clone(),
        };
        edit(&mut other);
        assert_ne!(other.pin().unwrap(), pin);
    };
    changed(|plan| plan.agent = "c".repeat(64));
    changed(|plan| plan.controller = "c".repeat(64));
    changed(|plan| plan.job.current.sha256 = "c".repeat(64));
    changed(|plan| plan.job.previous = None);
    changed(|plan| plan.job.parameters = vec!["A=1".into()]);
}

#[test]
fn a_name_cannot_leave_the_folder_of_checks() {
    assert_eq!(folder("tool-2").unwrap(), Path::new(r"out\exam\tool-2"));
    for bad in ["", "..", r"..\x", "a/b", "C:", "Tool", "a b", "-a"] {
        assert!(folder(bad).is_err(), "{bad}");
    }
}

#[test]
fn every_step_of_the_guest_is_a_known_answer() {
    for check in CheckId::ALL {
        assert!(STAGES.contains(&check.code()), "{check:?}");
        let log = check.log();
        assert!(!log.contains('_') && logs().contains(&log));
    }
}

/// What the controller says about a run in which every guest finished.
fn summary(root: &Path, plan: &Plan) {
    let mut run = json!({"finished":true,"base_unchanged":true});
    for scenario in Scenario::needed(&plan.job) {
        run[scenario.guest()] = "finished".into();
    }
    put(&root.join("result.json"), &run);
}

#[test]
fn good_evidence_of_a_run_in_disorder_never_passes() {
    let (root, plan, id) = (tempfile::tempdir().unwrap(), plan(true), Uuid::new_v4());
    for scenario in Scenario::needed(&plan.job) {
        good(root.path(), &plan, scenario);
    }
    let problems = || {
        let exam = conclude(root.path(), id, &plan).unwrap();
        let problems = exam.guests.iter().map(|guest| guest.problem.clone());
        (exam.status(), problems.collect::<Vec<_>>())
    };
    let said = |text: &str| Some(text.to_owned());
    let missing = said("the run ended without a summary");
    assert_eq!(problems(), (Status::NotRun, vec![missing.clone(), missing]));

    summary(root.path(), &plan);
    assert_eq!(problems(), (Status::Passed, vec![None, None]));
    let file = root.path().join("result.json");
    let mut run = data(&file).unwrap();
    run["finished"] = false.into();
    run["exam-upgrade"] = "incomplete".into();
    put(&file, &run);
    let log = "t exam-upgrade error: the disk stayed mounted\n";
    fs::write(root.path().join("events.log"), log).unwrap();
    let reason = said("the run of this guest failed: the disk stayed mounted");
    assert_eq!(problems(), (Status::NotRun, vec![None, reason]));

    run["base_unchanged"] = false.into();
    put(&file, &run);
    let changed = said("the Windows image changed during the run");
    assert_eq!(problems(), (Status::NotRun, vec![changed.clone(), changed]));
}

#[test]
fn complete_evidence_becomes_a_result() {
    let (root, plan, id) = (tempfile::tempdir().unwrap(), plan(true), Uuid::new_v4());
    for scenario in Scenario::needed(&plan.job) {
        good(root.path(), &plan, scenario);
    }
    summary(root.path(), &plan);
    let exam = conclude(root.path(), id, &plan).unwrap();
    assert_eq!(exam.status(), Status::Passed);
    assert!(exam.guests.iter().all(|guest| guest.problem.is_none()));
}

#[test]
fn missing_or_foreign_evidence_never_passes() {
    let (root, own, id) = (tempfile::tempdir().unwrap(), plan(false), Uuid::new_v4());
    let result = || conclude(root.path(), id, &own).unwrap();
    assert_eq!(result().status(), Status::NotRun);
    let out = good(root.path(), &own, Scenario::Clean);
    summary(root.path(), &own);
    assert_eq!(result().status(), Status::Passed);

    let stays = Disk {
        looked_for: 1,
        not_checked: 0,
        still_there: vec![r"C:\a".into()],
    };
    put(&out.join("disk-check.json"), &stays);
    assert_eq!(result().status(), Status::Failed);
    fs::remove_file(out.join("disk-check.json")).unwrap();
    assert_eq!(result().status(), Status::NotRun);

    let out = good(root.path(), &own, Scenario::Clean);
    let stopped =
        json!({"schema_version":1,"kind":"exam-clean","status":"failed","reason":"no space"});
    put(&out.join("logs/session.json"), &stopped);
    assert_eq!(result().guests[0].problem.as_deref(), Some("no space"));
    assert_eq!(result().status(), Status::NotRun);
    fs::remove_file(out.join("logs/session.json")).unwrap();
    assert_eq!(result().status(), Status::NotRun);

    good(root.path(), &plan(false), Scenario::Clean);
    let foreign = &result().guests[0];
    assert!(foreign.report.is_none() && foreign.problem.is_some());
}

#[test]
fn an_unfinished_guest_names_the_first_trouble_of_its_run() {
    let (root, plan, id) = (tempfile::tempdir().unwrap(), plan(true), Uuid::new_v4());
    let problem = |log: &str| {
        fs::write(root.path().join("events.log"), log).unwrap();
        let exam = conclude(root.path(), id, &plan).unwrap();
        exam.guests[1].problem.clone().unwrap()
    };
    for (log, expected) in [
        ("", "the guest left no summary"),
        (
            "t exam-clean error: other\nt exam-upgrade after 9000 s: launch\n\
             t exam-upgrade verification time limit reached\nt exam-upgrade error: late\n",
            "the guest did not finish in time",
        ),
        (
            "t exam-upgrade after 90 s: bootstrap failed\n",
            "the program of the check stopped in the guest",
        ),
        (
            "t exam-upgrade failed to start: no memory\nt FAILED: matrix\n",
            "the run of this guest failed: no memory",
        ),
        ("t FAILED: no space\n", "the run failed: no space"),
    ] {
        assert_eq!(problem(log), expected);
    }
    // The own words of the guest win.
    let session = json!({
        "schema_version":1,"kind":"exam-upgrade","status":"failed","reason":"no licence"
    });
    let place = root.path().join("exam-upgrade/evidence/logs/session.json");
    put(&place, &session);
    assert_eq!(problem("t FAILED: matrix\n"), "no licence");
}

#[test]
fn removed_files_are_looked_for_on_the_disk_of_the_guest() {
    let disk = tempfile::tempdir().unwrap();
    fs::create_dir_all(disk.path().join(r"Program Files\Tool")).unwrap();
    fs::write(disk.path().join(r"Program Files\Tool\left.dll"), "x").unwrap();
    let gone = [
        r"C:\Program Files\Tool\left.dll",
        r"c:\Program Files\Tool\gone.dll",
        r"C:\Never\was.txt",
        r"D:\other.txt",
        r"C:\..\host.txt",
        "é",
    ]
    .map(String::from);
    let found = second_look(disk.path(), &gone).unwrap();
    assert_eq!((found.looked_for, found.not_checked), (3, 3));
    assert_eq!(found.still_there, [gone[0].clone()]);
}
