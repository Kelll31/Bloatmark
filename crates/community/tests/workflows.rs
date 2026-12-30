//! Parse the actual checked-in YAML and check important trust boundaries.
use std::{collections::BTreeSet, fs, path::Path};
use yaml_rust2::{Yaml, YamlLoader};

fn doc(source: &str) -> Yaml {
    let mut list = YamlLoader::load_from_str(source).expect("invalid YAML");
    assert_eq!(list.len(), 1);
    list.pop().unwrap()
}

fn jobs(file: &Yaml) -> Vec<&Yaml> {
    file["jobs"].as_hash().unwrap().values().collect()
}

fn actions(job: &Yaml) -> impl Iterator<Item = &str> {
    job["steps"]
        .as_vec()
        .unwrap()
        .iter()
        .filter_map(|s| s["uses"].as_str())
}
fn commands(job: &Yaml) -> String {
    job["steps"]
        .as_vec()
        .unwrap()
        .iter()
        .filter_map(|s| s["run"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn pull_request_checks_read_only_and_screen_before_candidate_code() {
    let y = doc(include_str!("../../../.github/workflows/checks.yml"));
    assert_eq!(y["permissions"]["contents"].as_str(), Some("read"));
    assert_eq!(y["permissions"].as_hash().unwrap().len(), 1);
    assert!(y["on"]["pull_request_target"].is_badvalue());
    assert!(!y["on"]["pull_request"].is_badvalue());
    let intake = &y["jobs"]["intake"];
    assert!(
        intake["steps"][0]["with"]["ref"]
            .as_str()
            .unwrap()
            .contains("pull_request.base.sha")
    );
    assert_eq!(intake["steps"][0]["with"]["fetch-depth"].as_i64(), Some(0));
    assert!(commands(intake).contains("screen --merge-base"));
    for job in jobs(&y) {
        if job == &y["jobs"]["provenance"] {
            continue; // Independently checked below. No pull request can enter it.
        }
        assert!(job["permissions"].is_badvalue());
        if job != intake {
            assert_eq!(job["needs"].as_str(), Some("intake"));
        }
        assert_eq!(
            job["steps"][0]["with"]["persist-credentials"].as_bool(),
            Some(false)
        );
        let cmd = commands(job);
        for bad in [
            "git push",
            "lab run",
            "--prepare-branch",
            "actions/checkout@main",
            "gh api",
            "msiexec",
        ] {
            assert!(!cmd.contains(bad));
        }
        assert!(matches!(
            job["runs-on"].as_str(),
            Some("ubuntu-latest" | "windows-latest")
        ));
    }
}

#[test]
fn provenance_only_reads_the_tested_artifacts_from_public_main() {
    let y = doc(include_str!("../../../.github/workflows/checks.yml"));
    let job = &y["jobs"]["provenance"];
    let gate = job["if"].as_str().unwrap();
    assert_eq!(
        gate.split_whitespace().collect::<Vec<_>>().join(" "),
        "github.event_name == 'push' && github.ref == 'refs/heads/main' && github.repository == 'Kelll31/Bloatmark' && github.event.repository.private == false"
    );
    let needs: BTreeSet<_> = job["needs"]
        .as_vec()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    assert_eq!(
        needs,
        BTreeSet::from(["portable", "dependencies", "windows"])
    );
    let permissions = &job["permissions"];
    assert_eq!(permissions.as_hash().unwrap().len(), 3);
    assert_eq!(permissions["contents"].as_str(), Some("read"));
    assert_eq!(permissions["id-token"].as_str(), Some("write"));
    assert_eq!(permissions["attestations"].as_str(), Some("write"));
    assert_eq!(job["steps"].as_vec().unwrap().len(), 2);
    assert!(commands(job).is_empty());
    let operations: Vec<_> = actions(job)
        .map(|name| name.split_once('@').unwrap().0)
        .collect();
    assert_eq!(operations, ["actions/download-artifact", "actions/attest"]);
    let input = &job["steps"][0]["with"];
    assert_eq!(input.as_hash().unwrap().len(), 2);
    assert_eq!(input["name"].as_str(), Some("bloatmark-release"));
    assert_eq!(input["path"].as_str(), Some("dist"));
    let attest = &job["steps"][1]["with"];
    assert_eq!(attest.as_hash().unwrap().len(), 1);
    assert_eq!(
        attest["subject-path"].as_str().unwrap().trim(),
        "dist/*.zip\ndist/SHA256SUMS"
    );
}

#[test]
fn recognition_requires_owner_opt_in_and_has_no_pr_event() {
    let y = doc(include_str!("../../../.github/workflows/recognition.yml"));
    assert!(y["permissions"].as_hash().unwrap().is_empty());
    assert!(y["on"]["pull_request"].is_badvalue() && y["on"]["pull_request_target"].is_badvalue());
    assert_eq!(y["on"].as_hash().unwrap().len(), 2);
    let job = &y["jobs"]["refresh"];
    let gate = job["if"].as_str().unwrap();
    for check in [
        "BLOATMARK_RECOGNITION == 'enabled'",
        "github.ref_name == github.event.repository.default_branch",
        "github.event.repository.private == false",
    ] {
        assert!(gate.contains(check));
    }
    let cmds = commands(job);
    assert!(cmds.contains("--prepare-branch") && cmds.contains(":refs/heads/recognition"));
    assert_eq!(cmds.matches("git ").count(), 1);
    assert!(!cmds.contains("--force"));
    assert_eq!(job["permissions"]["pull-requests"].as_str(), Some("read"));
}

#[test]
fn external_actions_are_pinned_to_full_revisions() {
    for source in [
        include_str!("../../../.github/workflows/checks.yml"),
        include_str!("../../../.github/workflows/recognition.yml"),
        include_str!("../../../docs/examples/ci.yml"),
    ] {
        for job in jobs(&doc(source)) {
            for action in actions(job) {
                let (name, sha) = action.split_once('@').unwrap();
                assert!(matches!(
                    name,
                    "actions/checkout"
                        | "actions/upload-artifact"
                        | "actions/download-artifact"
                        | "actions/attest"
                ));
                assert_eq!(sha.len(), 40);
                assert!(sha.bytes().all(|c| c.is_ascii_hexdigit()));
            }
        }
    }
}

#[test]
fn all_issue_forms_have_distinct_fields_and_text_only_guidance() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/ISSUE_TEMPLATE");
    let mut forms = BTreeSet::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let data = doc(&fs::read_to_string(&path).unwrap());
        if path.ends_with("config.yml") {
            assert!(data["blank_issues_enabled"].as_bool().is_some());
            continue;
        }
        assert!(forms.insert(data["name"].as_str().unwrap().to_string()));
        assert!(!data["description"].as_str().unwrap().is_empty());
        let mut ids = BTreeSet::new();
        for field in data["body"].as_vec().unwrap() {
            if field["type"].as_str() == Some("markdown") {
                continue;
            }
            assert!(matches!(
                field["type"].as_str(),
                Some("input" | "textarea" | "dropdown" | "checkboxes")
            ));
            assert!(ids.insert(field["id"].as_str().unwrap()));
            assert!(!field["attributes"]["label"].as_str().unwrap().is_empty());
        }
        assert!(ids.contains("privacy"));
    }
    assert_eq!(forms.len(), 6);
}
