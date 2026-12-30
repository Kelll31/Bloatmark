//! Public recognition data from the repository's default branch. The only
//! transport is read-only gh api. Responses, including PR bodies, live in
//! memory only and never enter diagnostics or the serialized history.

use super::{History, Merge, Person};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::process::{Command, Stdio};
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

type Result<T> = std::result::Result<T, String>;
type Transport<'a> = dyn FnMut(&str) -> Result<Value> + 'a;

pub fn valid_login(login: &str) -> bool {
    (1..=39).contains(&login.len())
        && !login.starts_with('-')
        && !login.ends_with('-')
        && !login.contains("--")
        && login
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

pub fn valid_repo(repo: &str) -> bool {
    repo.split_once('/').is_some_and(|(owner, name)| {
        valid_login(owner)
            && (1..=100).contains(&name.len())
            && !matches!(name, "." | "..")
            && !name.to_ascii_lowercase().ends_with(".git")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    })
}

/// The caller chooses whether to save a complete history. No write operation
/// is available to this module, locally or through the GitHub API.
pub fn collect(repo: &str) -> Result<History> {
    collect_with(repo, &mut gh)
}

fn gh(endpoint: &str) -> Result<Value> {
    // No shell interpolation, prompts, token arguments or remote error text.
    let mut child = Command::new("gh")
        .args([
            "api",
            "--hostname",
            "github.com",
            "--method",
            "GET",
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "X-GitHub-Api-Version: 2026-03-10",
            "--",
            endpoint,
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_DEBUG")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "could not start GitHub CLI".to_owned())?;
    let result = read_response(child.stdout.take().expect("piped stdout"), 32 * 1024 * 1024);
    if result.is_err() {
        let _ = child.kill();
    }
    if !child.wait().is_ok_and(|status| status.success()) {
        return Err("GitHub API request failed, history discarded".into());
    }
    result
}

fn read_response(input: impl Read, max_bytes: u64) -> Result<Value> {
    let mut buffer = Vec::new();
    input
        .take(max_bytes + 1)
        .read_to_end(&mut buffer)
        .map_err(|_| "could not read GitHub API response")?;
    if buffer.len() as u64 > max_bytes {
        return Err("GitHub API response exceeded the size limit".into());
    }
    serde_json::from_slice(&buffer).map_err(|_| "invalid or truncated GitHub API response".into())
}

fn string<'a>(obj: &'a Value, name: &str) -> Result<&'a str> {
    obj.get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing or invalid GitHub field {name}"))
}

fn positive(obj: &Value, name: &str) -> Result<u64> {
    obj.get(name)
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("missing or invalid GitHub field {name}"))
}

fn account(value: &Value) -> Result<Option<Person>> {
    if value.is_null()
        || matches!(
            value.get("type").and_then(Value::as_str),
            Some("Bot" | "Organization" | "Mannequin")
        )
    {
        return Ok(None);
    }
    let login = string(value, "login")?;
    if login.eq_ignore_ascii_case("ghost") || login.to_ascii_lowercase().ends_with("[bot]") {
        return Ok(None);
    }
    if string(value, "type")? != "User" || !valid_login(login) {
        return Err("invalid GitHub user".into());
    }
    Ok(Some(Person {
        id: positive(value, "id")?,
        login: login.into(),
    }))
}

fn branch_query(branch: &str) -> Result<String> {
    use std::fmt::Write as _;
    if branch.is_empty()
        || branch.len() > 1024
        || branch.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("invalid default branch".into());
    }
    // Encode even braces. gh replaces unescaped placeholders from local git.
    let mut query = String::new();
    for byte in branch.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            query.push(byte as char);
        } else {
            write!(&mut query, "%{byte:02X}").expect("write to string");
        }
    }
    Ok(query)
}

fn labels(pr: &Value) -> Result<Vec<String>> {
    let labels = pr["labels"]
        .as_array()
        .ok_or("missing pull request labels")?;
    let mut names = BTreeSet::new();
    for label in labels {
        let name = string(label, "name")?;
        if name.is_empty()
            || name.trim() != name
            || name.len() > 256
            || name.chars().any(char::is_control)
        {
            return Err("invalid pull request label".into());
        }
        names.insert(name.to_ascii_lowercase());
    }
    Ok(names.into_iter().collect())
}

fn files(fetch: &mut Transport<'_>, base: &str, expected: u64) -> Result<Vec<String>> {
    // The REST endpoint exposes at most 3,000 changed files. Count against
    // PR detail, including exact multiples of 100, before granting credit.
    if expected > 3000 {
        return Err("GitHub file listing limit exceeded".into());
    }
    let mut remaining = expected as usize;
    let mut names = BTreeSet::new();
    for page in 1..=expected.div_ceil(100) {
        let response = fetch(&format!("{base}/files?per_page=100&page={page}"))?;
        let rows = response.as_array().ok_or("invalid file list")?;
        if rows.len() != remaining.min(100) {
            return Err("truncated or inconsistent pull request file list".into());
        }
        remaining -= rows.len();
        for row in rows {
            let path = string(row, "filename")?;
            if path.len() > 4096
                || path.contains(['\\', ':'])
                || path.chars().any(char::is_control)
                || path.split('/').any(|part| matches!(part, "" | "." | ".."))
                || !names.insert(path.to_owned())
            {
                return Err("invalid or duplicate pull request path".into());
            }
        }
    }
    Ok(names.into_iter().collect())
}

// Both labels are controlled by repository maintainers. The editable PR
// body never determines the recipient. Account IDs remain stable on rename.
// https://docs.github.com/en/rest/users/users#get-a-user-using-their-id
fn ideas(
    fetch: &mut Transport<'_>,
    cache: &mut BTreeMap<u64, Option<Person>>,
    labels: &[String],
) -> Result<Vec<Person>> {
    if !labels.iter().any(|label| label == "credit-idea") {
        return Ok(vec![]);
    }
    let ids = labels
        .iter()
        .filter_map(|label| {
            let suffix = label.strip_prefix("idea-by-")?;
            let id = suffix.parse::<u64>().ok()?;
            (id > 0 && suffix == id.to_string()).then_some(id)
        })
        .collect::<BTreeSet<_>>();
    let mut credited = Vec::new();
    for id in ids {
        if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(id) {
            let verified = fetch(&format!("user/{id}"))?;
            if positive(&verified, "id")? != id {
                return Err("GitHub account ID does not match the attribution label".into());
            }
            slot.insert(account(&verified)?);
        }
        if let Some(person) = &cache[&id] {
            credited.push(person.clone());
        }
    }
    Ok(credited)
}

fn collect_with(repo: &str, transport: &mut Transport<'_>) -> Result<History> {
    let fetch: &mut Transport<'_> = &mut |path| {
        transport(path).map_err(|_| "GitHub API request failed, history discarded".to_owned())
    };
    if !valid_repo(repo) {
        return Err("expected a GitHub repository owner/name".into());
    }
    let metadata = fetch(&format!("repos/{repo}"))?;
    let canonical = string(&metadata, "full_name")?;
    if metadata.get("private").and_then(Value::as_bool) != Some(false)
        || metadata
            .get("visibility")
            .is_some_and(|v| v.as_str() != Some("public"))
    {
        return Err("public recognition requires a public repository".into());
    }
    if !canonical.eq_ignore_ascii_case(repo) {
        return Err("repository identity changed".into());
    }
    let branch = string(&metadata, "default_branch")?;
    let query = branch_query(branch)?;
    let mut authors = BTreeMap::new();
    let mut users = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut merges = Vec::new();
    let mut previous_short = false;
    // Ascending creation order keeps later arrivals at the end. Always read
    // the following page, so a short page followed by records fails closed.
    for page in 1.. {
        let response = fetch(&format!(
            "repos/{canonical}/pulls?state=closed&base={query}&sort=created&direction=asc&per_page=100&page={page}"
        ))?;
        let pulls = response
            .as_array()
            .ok_or("invalid GitHub pull request page")?;
        if pulls.is_empty() {
            break;
        }
        if previous_short || pulls.len() > 100 || page > 10_000 {
            return Err("inconsistent or incomplete pull request pagination".into());
        }
        previous_short = pulls.len() < 100;
        for pr in pulls {
            let number = positive(pr, "number")?;
            if !seen.insert(number)
                || string(&pr["base"], "ref")? != branch
                || string(pr, "state")? != "closed"
            {
                return Err("duplicate pull request or wrong branch/state".into());
            }
            if pr.get("merged_at").is_some_and(Value::is_null) {
                continue;
            }
            let Some(listed_author) =
                account(pr.get("user").ok_or("missing pull request author")?)?
            else {
                continue;
            };
            let timestamp = string(pr, "merged_at")?;
            let utc = OffsetDateTime::parse(timestamp, &Rfc3339)
                .map_err(|_| "invalid GitHub merge date")?
                .checked_to_offset(UtcOffset::UTC)
                .ok_or("merge timestamp outside the UTC range")?;
            let merged_at = utc
                .format(&Rfc3339)
                .map_err(|_| "invalid GitHub merge date")?;
            let base = format!("repos/{canonical}/pulls/{number}");
            let detail = fetch(&base)?;
            let author =
                account(&detail["user"])?.ok_or("pull request author changed during collection")?;
            if positive(&detail, "number")? != number
                || detail.get("merged").and_then(Value::as_bool) != Some(true)
                || string(&detail, "merged_at")? != timestamp
                || string(&detail["base"], "ref")? != branch
                || author.id != listed_author.id
            {
                return Err("pull request details changed during collection".into());
            }
            let count = detail
                .get("changed_files")
                .and_then(Value::as_u64)
                .ok_or("missing changed_files count")?;
            let labels = labels(&detail)?;
            let files = files(fetch, &base, count)?;
            let ideas = ideas(fetch, &mut users, &labels)?;
            let candidate = (utc, number, author.login.clone());
            let newest = authors
                .entry(author.id)
                .or_insert_with(|| candidate.clone());
            if candidate > *newest {
                *newest = candidate;
            }
            merges.push(Merge {
                number,
                merged_at,
                author,
                labels,
                files,
                ideas,
            });
        }
    }
    // A numeric account ID survives a rename. Prefer a current direct lookup,
    // otherwise use the spelling on that author's latest merged PR.
    let mut names: BTreeMap<_, _> = authors
        .into_iter()
        .map(|(id, (_, _, name))| (id, name))
        .collect();
    for person in users.into_values().flatten() {
        names.insert(person.id, person.login);
    }
    for entry in &mut merges {
        for person in std::iter::once(&mut entry.author).chain(&mut entry.ideas) {
            person.login.clone_from(&names[&person.id]);
        }
    }
    merges.sort_by_key(|entry| entry.number);
    Ok(History {
        schema_version: 1,
        repo: canonical.into(),
        merges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const REPO: &str = "Owner/Bloatmark";
    const ROOT: &str = "repos/Owner/Bloatmark";
    const PAGE: &str = "repos/Owner/Bloatmark/pulls?state=closed&base=main&sort=created&direction=asc&per_page=100&page=";

    fn metadata() -> Value {
        json!({"full_name": REPO, "private": false, "default_branch":"main"})
    }

    fn user(login: &str, id: u64) -> Value {
        json!({"type": "User", "login": login, "id": id})
    }

    fn pull(number: u64, login: &str, id: u64) -> Value {
        json!({
            "number":number, "user":user(login,id), "state":"closed", "base":{"ref":"main"},
            "merged":true, "merged_at":"2026-03-04T10:00:00Z",
            "changed_files":1, "body":"private-contact@example.test", "labels":[]
        })
    }

    fn one(detail: Value, files: Value) -> Result<History> {
        let listing = pull(1, "Author", 42);
        collect_with(REPO, &mut |path| match path {
            ROOT => Ok(metadata()),
            p if p == format!("{PAGE}1") => Ok(json!([listing])),
            p if p == format!("{PAGE}2") => Ok(json!([])),
            "repos/Owner/Bloatmark/pulls/1" => Ok(detail.clone()),
            "repos/Owner/Bloatmark/pulls/1/files?per_page=100&page=1" => Ok(files.clone()),
            _ => Err("unexpected API request".into()),
        })
    }

    #[test]
    fn transport_response_is_bounded_and_never_echoes_a_malformed_body() {
        assert_eq!(read_response(&b"[]"[..], 2).unwrap(), json!([]));
        assert!(read_response(&b"[12]"[..], 3).is_err());
        let error = read_response(&b"[\"sensitive\""[..], 64).unwrap_err();
        assert!(!error.contains("sensitive"));
    }

    #[test]
    fn repo_login_and_branch_query_are_strict() {
        for name in ["x", "Person-2", "123", &"z".repeat(39)] {
            assert!(valid_login(name));
        }
        for name in [
            "",
            "-abc",
            "ab-",
            "a--b",
            "a_b",
            "x/y",
            "x?y",
            "@a",
            "robot[bot]",
            &"a".repeat(40),
        ] {
            assert!(!valid_login(name));
        }
        for repo in ["Org/.github", "a/Repo_2.0", "org/name-with-dash"] {
            assert!(valid_repo(repo));
        }
        for repo in [
            "",
            "a/",
            "org/a/b",
            "-x/y",
            "org/.",
            "org/..",
            "org/project.git",
            "org/path?secret",
            "a/name\n",
            "a/名",
            "a/b#ref",
            "a/b%2Fc",
        ] {
            assert!(!valid_repo(repo));
            assert!(collect_with(repo, &mut |_| panic!("invalid name reached transport")).is_err());
        }
        assert_eq!(
            branch_query("trunk/v2&x={repo}").unwrap(),
            "trunk%2Fv2%26x%3D%7Brepo%7D"
        );
        assert!(branch_query("\nsecret").is_err());
    }

    #[test]
    fn paging_bot_exclusion_and_rename_use_verified_ids_without_retaining_bodies() {
        let old = pull(1, "Old-Login", 42);
        let mut current = pull(101, "Current", 42);
        current["merged_at"] = json!("2026-04-04T12:30:00+02:30");
        current["changed_files"] = json!(101);
        current["labels"] = json!([{"name":"Feature"}, {"name":"credit-idea"}, {"name":"idea-by-88"}, {"name":"idea-by-123"}]);
        current["body"] = json!(
            "private-contact@example.test\nIdea by @ChangedName\nIdea by @Impostor\nIdea by @Helper\n> Idea by @Skipped\n"
        );
        let mut bot = pull(2, "tools[bot]", 44);
        bot["user"]["type"] = json!("Bot");
        let mut removed = pull(3, "User", 40);
        removed["user"] = Value::Null;
        let mut first = vec![old.clone(), bot, removed];
        for number in 4..=100 {
            let mut closed = pull(number, "Unmerged", 45);
            closed["merged_at"] = Value::Null;
            first.push(closed);
        }
        let mut looked_up = 0;
        let history = collect_with(REPO, &mut |path| match path {
            ROOT => Ok(metadata()),
            p if p == format!("{PAGE}1") => Ok(json!(first)),
            p if p == format!("{PAGE}2") => Ok(json!([current])),
            p if p == format!("{PAGE}3") => Ok(json!([])),
            "repos/Owner/Bloatmark/pulls/1" => Ok(old.clone()),
            "repos/Owner/Bloatmark/pulls/101" => Ok(current.clone()),
            "repos/Owner/Bloatmark/pulls/1/files?per_page=100&page=1" => {
                Ok(json!([{"filename":"src/lib.rs", "patch":"do-not-retain"}]))
            }
            "repos/Owner/Bloatmark/pulls/101/files?per_page=100&page=1" => Ok(Value::Array(
                (0..100)
                    .map(|i| json!({"filename":format!("recipes/{i}.toml")}))
                    .collect(),
            )),
            "repos/Owner/Bloatmark/pulls/101/files?per_page=100&page=2" => {
                Ok(json!([{"filename":"docs/Документ.md"}]))
            }
            "user/88" => {
                looked_up += 1;
                Ok(user("Dev", 88))
            }
            "user/123" => Ok(json!({"type":"Bot","id":123,"login":"Helper"})),
            _ => panic!("unexpected endpoint {path}"),
        })
        .unwrap();
        assert_eq!(history.schema_version, 1);
        assert_eq!(history.merges.len(), 2);
        let a = &history.merges[0];
        let b = &history.merges[1];
        assert_eq!(a.author, b.author);
        assert_eq!(a.author.login, "Current");
        assert!(a.ideas.is_empty());
        assert_eq!(b.merged_at, "2026-04-04T10:00:00Z");
        assert_eq!(b.files.len(), 101);
        assert_eq!(
            b.labels,
            ["credit-idea", "feature", "idea-by-123", "idea-by-88"]
        );
        assert_eq!(
            b.ideas,
            [Person {
                id: 88,
                login: "Dev".into()
            }]
        );
        assert_eq!(looked_up, 1);
        let serialized = serde_json::to_string(&history).unwrap();
        for forbidden in [
            "private-contact",
            "Impostor",
            "ChangedName",
            "do-not-retain",
            "Old-Login",
            "tools[bot]",
            "Unmerged",
            "Skipped",
        ] {
            assert!(!serialized.contains(forbidden));
        }
    }

    #[test]
    fn only_a_pair_of_labels_confirms_a_numeric_human_account() {
        let mut detail = pull(1, "Author", 42);
        let file = json!([{"filename":"docs/readme.md"}]);
        detail["body"] = json!("Idea by @Dev");
        for labels in [
            json!([]),
            json!([{"name":"credit-idea"}]),
            json!([{"name":"idea-by-88"}]),
            json!([{"name":"credit-idea"}, {"name":"idea-by-0"}, {"name":"idea-by-088"},
                   {"name":"idea-by-+88"}, {"name":"idea-by-88-extra"}, {"name":"idea-by-@Dev"}]),
        ] {
            detail["labels"] = labels;
            assert!(
                one(detail.clone(), file.clone()).unwrap().merges[0]
                    .ideas
                    .is_empty()
            );
        }
        detail["labels"] = json!([{"name":"credit-idea"}, {"name":"idea-by-88"}]);
        assert!(one(detail, file).is_err()); // transport cannot confirm account 88
        let mut cache = BTreeMap::new();
        let labels = vec!["credit-idea".into(), "idea-by-88".into()];
        assert!(ideas(&mut |_| Ok(user("Bob", 22)), &mut cache, &labels).is_err());
        assert!(
            ideas(
                &mut |_| Ok(json!({"type":"Organization","login":"Alice","id":88})),
                &mut cache,
                &labels
            )
            .unwrap()
            .is_empty()
        );
    }

    #[test]
    fn each_recipient_needs_its_own_label_and_lookup_is_reused() {
        let labels = vec![
            "credit-idea".into(),
            "idea-by-11".into(),
            "idea-by-55".into(),
            "idea-by-11".into(),
        ];
        let mut cache = BTreeMap::new();
        let people = ideas(
            &mut |path| match path {
                "user/11" => Ok(user("Renamed", 11)),
                "user/55" => Ok(user("Contributor", 55)),
                _ => panic!("unexpected lookup"),
            },
            &mut cache,
            &labels,
        )
        .unwrap();
        assert_eq!(people.len(), 2);
        assert_eq!(people[0].login, "Renamed");
        assert_eq!(people[1].id, 55);
        let again = ideas(
            &mut |_| panic!("duplicate lookup"),
            &mut cache,
            &labels[..2],
        )
        .unwrap();
        assert_eq!(again, people[..1]);
    }

    #[test]
    fn transport_failure_or_inconsistent_pagination_returns_no_history() {
        let valid = pull(1, "Author", 42);
        let error = collect_with(REPO, &mut |_| Err("secret HTTP diagnostics".into())).unwrap_err();
        assert!(!error.contains("secret"));
        for invalid in [
            json!({"private":true, "full_name":REPO, "default_branch":"main"}),
            json!({"private":false,"visibility":"internal","full_name":REPO,"default_branch":"main"}),
            json!({"full_name":"another/repo","private":false,"default_branch":"main"}),
        ] {
            assert!(
                collect_with(REPO, &mut |p| {
                    assert_eq!(p, ROOT);
                    Ok(invalid.clone())
                })
                .is_err()
            );
        }
        for response in [
            Err("network failure".to_owned()),
            Ok(json!([valid])),
            Ok(json!({})),
        ] {
            let result = collect_with(REPO, &mut |p| match p {
                ROOT => Ok(metadata()),
                p if p == format!("{PAGE}1") => Ok(
                    json!([{"number":1,"state":"closed","base":{"ref":"main"},"merged_at":null}]),
                ),
                p if p == format!("{PAGE}2") => response.clone(),
                _ => panic!("unexpected endpoint {p}"),
            });
            assert!(result.is_err());
        }
        for rows in [
            json!([]),
            json!([{"filename":"../secret"}]),
            json!([{"filename":"c:/secret"}]),
            json!([{"path":"missing"}]),
        ] {
            assert!(one(valid.clone(), rows).is_err());
        }
        let mut changed = valid.clone();
        changed["changed_files"] = json!(3001);
        assert!(one(changed, json!([])).is_err());
        for (key, value) in [
            ("merged", json!(false)),
            ("base", json!({"ref":"other"})),
            ("number", json!(2)),
            ("user", user("Other", 100)),
            ("labels", json!([{"name":"bad\nlabel"}])),
        ] {
            let mut changed = valid.clone();
            changed[key] = value;
            assert!(one(changed, json!([{"filename":"valid.md"}])).is_err());
        }
    }
}
