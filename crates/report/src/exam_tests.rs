use super::*;
use bloatmark_packaging::exam::NoteCode;

const RUN: &str = "11111111-2222-4333-8444-555555555555";

fn sample(previous: bool) -> Exam {
    let input = |version: &str, digit: &str| {
        serde_json::json!({
            "file":"<b>tool</b>.msi","bytes":1234567,"sha256":digit.repeat(64),
            "product_name":"<script>alert(1)</script>","manufacturer":"Example",
            "version":version,"product_code":"{11111111-1111-1111-1111-111111111111}",
            "upgrade_code":""
        })
    };
    let job = serde_json::json!({
        "schema_version":1,"name":"tool","current":input("2.0","a"),
        "previous":previous.then(|| input("1.0","b")),
        "parameters":["A=<i>"],"program":"bin\\tool.exe"
    });
    let job: bloatmark_packaging::exam::Job = serde_json::from_value(job).unwrap();
    let guests = Scenario::needed(&job).into_iter().map(|scenario| {
        let mut report = Report::new(scenario, job.clone());
        for check in &mut report.checks {
            *check = Check::done(check.id, vec![]);
        }
        GuestResult {
            scenario,
            report: Some(report),
            disk: Some(Disk::default()),
            problem: None,
        }
    });
    let guests = guests.collect();
    Exam {
        schema_version: 1,
        run_id: RUN.into(),
        job,
        guests,
    }
}

#[test]
fn every_code_has_words_in_every_language() {
    for &lang in Lang::all() {
        let mut texts = vec![];
        texts.extend(Status::ALL.iter().map(|s| status(lang, *s).to_owned()));
        texts.extend(Status::ALL.iter().map(|s| verdict(lang, *s).to_owned()));
        texts.extend(Scenario::ALL.iter().map(|s| scenario(lang, *s).to_owned()));
        texts.extend(CheckId::ALL.iter().map(|c| check(lang, *c).to_owned()));
        let notes = NoteCode::ALL.iter().map(|code| Note::new(*code, ["item"]));
        texts.extend(notes.map(|found| note(lang, &found)));
        texts.extend(LIMITS.iter().map(|key| lang.t(key).to_owned()));
        assert!(
            texts.iter().all(|text| !text.contains("[missing]")),
            "{lang}"
        );
    }
}

#[test]
fn text_of_a_package_stays_text() {
    for &lang in Lang::all() {
        let page = page(&sample(true), lang);
        assert!(!page.contains("<script") && !page.contains("<b>tool") && !page.contains("<i>"));
        assert!(page.contains("&lt;script&gt;") && !page.contains("[missing]"));
        assert!(page.contains(RUN) && page.contains(lang.t("exam_limit_trust")));
    }
}

#[test]
fn a_failure_is_named_with_its_cause() {
    let mut exam = sample(false);
    let report = exam.guests[0].report.as_mut().unwrap();
    let note = Note::new(NoteCode::InstallerFailed, ["Error 1925. <no rights>"]);
    let check = &mut report.checks[0];
    *check = Check::done(check.id, vec![note]);
    check.exit_code = Some(1603);
    let page = page(&exam, Lang::En);
    assert!(page.contains("<h2 class=\"failed\">Failed</h2>"));
    assert!(page.contains("Exit code 1603") && page.contains("Error 1925. &lt;no rights&gt;"));
}

#[test]
fn an_unfinished_guest_is_not_shown_as_passed() {
    let mut exam = sample(true);
    exam.guests[1] = GuestResult {
        scenario: Scenario::Upgrade,
        report: None,
        disk: None,
        problem: Some("the guest did not finish in time".into()),
    };
    let page = page(&exam, Lang::En);
    assert!(page.contains("<h2 class=\"not_run\">Not done</h2>"));
    assert!(page.contains("the guest did not finish in time"));
    assert!(page.contains(Lang::En.t("exam_no_report")));
}

#[test]
fn files_that_were_not_looked_for_are_counted() {
    let mut exam = sample(false);
    exam.guests[0].disk = Some(Disk {
        not_checked: 7,
        ..Disk::default()
    });
    let page = page(&exam, Lang::En);
    assert!(page.contains("Could not be looked for: 7."));
    assert!(page.contains("<h2 class=\"attention\">"));
}

#[test]
fn a_cut_list_says_how_long_it_was() {
    let mut exam = sample(false);
    let report = exam.guests[0].report.as_mut().unwrap();
    let paths = (0..1234).map(|n| format!(r"C:\left\{n}"));
    let last = report.checks.last_mut().unwrap();
    *last = Check::done(last.id, vec![Note::new(NoteCode::FilesLeft, paths)]);
    let page = page(&exam, Lang::En);
    assert!(page.contains("1\u{a0}234") && page.contains("warning"));
}
