use super::*;
use crate::release;
use std::path::Path;

#[test]
fn alpha_jobs_pin_the_release_and_its_correct_neighbour_in_order() {
    let pins = || ("a".repeat(64), "b".repeat(64));
    for (profile, wrong, versions, first, second) in [
        (
            Fixture::AlphaInstall,
            Fixture::AlphaUpgrade,
            ["0.1.0", "0.1.1"],
            release::ALPHA_SHA256,
            release::NEXT_SHA256,
        ),
        (
            Fixture::AlphaUpgrade,
            Fixture::AlphaInstall,
            ["0.0.65535", "0.1.0"],
            release::PREVIOUS_SHA256,
            release::ALPHA_SHA256,
        ),
    ] {
        assert_eq!(profile.versions().unwrap(), versions);
        let input = serde_json::json!({
            "schema_version": 1,
            "baseline_sha256": "1".repeat(64),
            "candidate_sha256": "2".repeat(64),
            "baseline_exe_sha256": first,
            "candidate_exe_sha256": second,
        });
        let bytes = serde_json::to_vec(&input).unwrap();
        let (_, actual) = approved_job(profile, &bytes, pins()).unwrap();
        assert_eq!(actual.each_ref().map(String::as_str), [first, second]);
        assert!(approved_job(wrong, &bytes, pins()).is_err());
        assert!(approved_job(Fixture::Cedar, &bytes, pins()).is_err());
        for (field, invalid) in [
            (
                "baseline_exe_sha256",
                serde_json::json!(release::STUDIO_SHA256),
            ),
            (
                "candidate_exe_sha256",
                serde_json::json!(release::STUDIO_SHA256),
            ),
            ("schema_version", serde_json::json!(2)),
            ("path", serde_json::json!("alternative.msi")),
            ("version", serde_json::json!("0.1.0")),
            (
                "studio_exe_sha256",
                serde_json::json!(release::STUDIO_SHA256),
            ),
        ] {
            let mut bad = input.clone();
            bad[field] = invalid;
            assert!(approved_job(profile, &serde_json::to_vec(&bad).unwrap(), pins()).is_err());
        }
        let mut reversed = input.clone();
        reversed["baseline_exe_sha256"] = second.into();
        reversed["candidate_exe_sha256"] = first.into();
        assert!(approved_job(profile, &serde_json::to_vec(&reversed).unwrap(), pins()).is_err());
        let mut missing = input;
        missing
            .as_object_mut()
            .unwrap()
            .remove("candidate_exe_sha256");
        assert!(approved_job(profile, &serde_json::to_vec(&missing).unwrap(), pins()).is_err());
    }
}

#[test]
fn release_jobs_name_the_checksum_lists_and_keep_their_direction() {
    let pins = || ("a".repeat(64), "b".repeat(64));
    let alpha = release::PUBLISHED_SUMS_SHA256;
    let (current, next) = ("c".repeat(64), "d".repeat(64));
    let job = |a: &str, b: &str| {
        serde_json::json!({
            "schema_version": 1,
            "baseline_sha256": "1".repeat(64),
            "candidate_sha256": "2".repeat(64),
            "baseline_sums_sha256": a,
            "candidate_sums_sha256": b,
        })
    };
    let accepts = |kind, value: &serde_json::Value| {
        approved_job(kind, &serde_json::to_vec(value).unwrap(), pins()).is_ok()
    };
    let upgrade = job(alpha, &current);
    let later = job(&current, &next);
    assert!(accepts(Fixture::ReleaseUpgrade, &upgrade));
    assert!(accepts(Fixture::ReleaseNext, &later));
    assert!(!accepts(Fixture::ReleaseNext, &upgrade));
    assert!(!accepts(Fixture::ReleaseUpgrade, &later));
    assert!(!accepts(Fixture::ReleaseUpgrade, &job(&current, alpha)));
    assert!(!accepts(Fixture::ReleaseUpgrade, &job(alpha, alpha)));
    assert!(!accepts(Fixture::ReleaseNext, &job(&current, &current)));
    assert!(!accepts(Fixture::ReleaseNext, &job(&current, "short")));
    for kind in [Fixture::Cedar, Fixture::Bloatmark, Fixture::AlphaUpgrade] {
        assert!(!accepts(kind, &upgrade));
    }
    let mut extra = upgrade.clone();
    extra["baseline_exe_sha256"] = release::ALPHA_SHA256.into();
    assert!(!accepts(Fixture::ReleaseUpgrade, &extra));
}

#[test]
fn both_alpha_links_require_full_distinct_component_ids() {
    let root = Path::new(r"C:\Program Files\Bloatmark");
    let menu = Path::new(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs");
    let studio = Path::new(STUDIO_EXE);
    assert_eq!(studio, root.join("bloatmark-studio.exe"));
    for profile in [
        Fixture::AlphaInstall,
        Fixture::AlphaUpgrade,
        Fixture::ReleaseUpgrade,
        Fixture::ReleaseNext,
    ] {
        assert!(profile.full() && profile.desktop());
        assert_eq!(profile.exe(), root.join("bloatmark.exe"));
        let links = profile.links();
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].path, menu.join("Bloatmark.lnk"));
        assert_eq!(links[0].exe, profile.exe());
        assert_eq!(links[1].path, menu.join("Bloatmark Studio.lnk"));
        assert_eq!(links[1].exe, studio);
        let component = profile.component(&profile.exe());
        assert_ne!(component, profile.component(studio));
        assert_ne!(component, main_component(Fixture::Bloatmark));
        assert!(!profile.singleton(296));
        assert!(!profile.singleton(1));
    }
    assert!(Fixture::Bloatmark.singleton(1));
    assert!(!Fixture::Bloatmark.singleton(2));
}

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
    let detail =
        cedar_launch_error(Some(-1073741515), Duration::from_millis(482), Some(false)).to_string();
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
    assert_eq!(
        Fixture::Cedar.exe(),
        Path::new(r"C:\Program Files\local.cedar\Cedar.exe")
    );
    assert_eq!(
        Fixture::Bloatmark.exe(),
        Path::new(r"C:\Program Files\local.bloatmark\bloatmark.exe")
    );
    let menu = |fixture: Fixture| fixture.links().remove(0).path;
    assert!(menu(Fixture::Cedar).ends_with("local.cedar.lnk"));
    assert!(menu(Fixture::Bloatmark).ends_with("Bloatmark.lnk"));
    assert_eq!(
        main_component(Fixture::Cedar),
        "{50298006-5CAF-856F-A85E-25FF83A7F773}"
    );
    assert_eq!(
        main_component(Fixture::Bloatmark),
        "{FA06F1CC-752A-87F3-AA51-F78871010539}"
    );
}

fn main_component(fixture: Fixture) -> String {
    fixture.component(&fixture.exe())
}

#[test]
fn folder_guests_check_every_file_and_both_links_of_one_program() {
    let pins = || ("a".repeat(64), "b".repeat(64));
    let job = serde_json::json!({
        "schema_version": 1,
        "baseline_sha256": "1".repeat(64),
        "candidate_sha256": "2".repeat(64),
        "baseline_exe_sha256": "c".repeat(64),
        "candidate_exe_sha256": "d".repeat(64),
    });
    let job = serde_json::to_vec(&job).unwrap();
    for trial in &folder::TRIALS {
        let fixture = Fixture::Folder(trial);
        assert!(fixture.full() && !fixture.desktop());
        assert!(approved_job(fixture, &job, pins()).is_ok());
        assert_eq!(fixture.versions().unwrap(), trial.versions());
        assert_eq!(fixture.exe().parent(), Some(fixture.directory().as_path()));
        let links = fixture.links();
        assert_eq!(links.len(), 2);
        assert_ne!(links[0].path, links[1].path);
        assert!(links.iter().all(|link| link.exe == fixture.exe()));
        assert_eq!(links[1].arguments, "index open");
        assert!(!fixture.singleton(4));
    }
}
