//! Recognition is a deterministic projection of merges. Never accept totals,
//! a rank, a user-supplied achievement, or a filename as proof of a person.
use crate::{History, Merge, Person, github};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Tier {
    pub key: &'static str,
    pub threshold: usize,
    pub color: &'static str,
}
pub const TIERS: [Tier; 6] = [
    Tier {
        key: "idea",
        threshold: 0,
        color: "#c2b9f8",
    },
    Tier {
        key: "explorer",
        threshold: 1,
        color: "#88dfcc",
    },
    Tier {
        key: "diver",
        threshold: 3,
        color: "#90cdfb",
    },
    Tier {
        key: "navigator",
        threshold: 10,
        color: "#ffcf47",
    },
    Tier {
        key: "captain",
        threshold: 25,
        color: "#ffa67b",
    },
    Tier {
        key: "admiral",
        threshold: 50,
        color: "#e3bbff",
    },
];
pub fn tier(merges: usize) -> Tier {
    TIERS[TIERS.partition_point(|t| t.threshold <= merges) - 1]
}

pub const TRACKS: [&str; 12] = [
    "idea",
    "language",
    "recipe",
    "replication",
    "classification",
    "docs",
    "quality",
    "fix",
    "studio",
    "packaging",
    "infra",
    "engine",
];
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Credit {
    pub pull: u64,
    pub date: String,
    pub tracks: BTreeSet<&'static str>,
    pub merged: bool,
}
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Profile {
    pub person: Person,
    pub number: usize,
    pub merges: usize,
    pub tier: Tier,
    /// First source PR for each stamp.
    pub stamps: BTreeMap<&'static str, u64>,
    pub evidence: Vec<Credit>,
}
impl Profile {
    pub fn next(&self) -> Option<Tier> {
        TIERS.iter().copied().find(|t| t.threshold > self.merges)
    }
}
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Roster {
    pub schema_version: u8,
    pub repo: String,
    pub profiles: Vec<Profile>,
}
fn label(m: &Merge, name: &str) -> bool {
    m.labels.iter().any(|it| it.eq_ignore_ascii_case(name))
}
fn classify(m: &Merge) -> BTreeSet<&'static str> {
    let mut tracks = BTreeSet::new();
    for path in &m.files {
        let path = path.as_str();
        let base = path.rsplit('/').next().unwrap_or(path);
        if path.starts_with("locales/") || path.starts_with("crates/i18n/") {
            tracks.insert("language");
        }
        if path.starts_with("recipes/") && path.ends_with(".toml") {
            tracks.insert("recipe");
        }
        if (path.starts_with("docs/") || !path.contains('/')) && path.ends_with(".md") {
            tracks.insert("docs");
        }
        if path.starts_with("tests/")
            || path.contains("/tests/")
            || base == "tests.rs"
            || base.ends_with("_test.rs")
        {
            tracks.insert("quality");
        }
        if path.starts_with("crates/studio/") || path.starts_with("crates/cli/src/report/") {
            tracks.insert("studio");
        }
        if path.starts_with("crates/packaging/") {
            tracks.insert("packaging");
        }
        if path.starts_with(".github/")
            || path.starts_with("tools/")
            || path.starts_with("crates/community/")
        {
            tracks.insert("infra");
        }
        if [
            "crates/cli/",
            "crates/core/",
            "crates/lab/",
            "crates/storage/",
        ]
        .iter()
        .any(|p| path.starts_with(p))
            && path.ends_with(".rs")
            && !path.contains("/tests/")
            && base != "tests.rs"
            && !path.starts_with("crates/cli/src/report/")
        {
            tracks.insert("engine");
        }
    }
    for &track in &TRACKS[1..] {
        if label(m, &format!("credit-{track}")) {
            tracks.insert(track);
        }
    }
    if label(m, "bug") || label(m, "bugfix") {
        tracks.insert("fix");
    }
    if label(m, "translation") {
        tracks.insert("language");
    }
    tracks
}

pub fn roster(history: &History, hidden: &BTreeSet<u64>) -> Result<Roster, String> {
    if history.schema_version != 1 || !github::valid_repo(&history.repo) {
        return Err("unsupported history or repository".into());
    }
    let mut chronological = Vec::new();
    let mut numbers = BTreeSet::new();
    for m in &history.merges {
        if m.number == 0 || !numbers.insert(m.number) {
            return Err("duplicate or invalid PR number".into());
        }
        let at = OffsetDateTime::parse(&m.merged_at, &Rfc3339)
            .map_err(|_| format!("invalid merge time for #{}", m.number))?;
        chronological.push((at, m.number, m));
    }
    chronological.sort_by_key(|&(at, n, _)| (at, n));
    let mut people = BTreeMap::new();
    let mut profiles: Vec<Profile> = Vec::new();
    for (time, number, m) in chronological {
        if label(m, "skip-credit") {
            continue;
        }
        let date = time.to_offset(time::UtcOffset::UTC).date().to_string();
        let mut record =
            |p: &Person, merged: bool, tracks: BTreeSet<&'static str>| -> Result<(), String> {
                if p.id == 0 || !github::valid_login(&p.login) {
                    return Err(format!("invalid identity for #{number}"));
                }
                let idx = *people.entry(p.id).or_insert_with(|| {
                    let idx = profiles.len();
                    profiles.push(Profile {
                        person: p.clone(),
                        number: idx + 1,
                        merges: 0,
                        tier: tier(0),
                        stamps: BTreeMap::new(),
                        evidence: vec![],
                    });
                    idx
                });
                let profile = &mut profiles[idx];
                profile.person.login.clone_from(&p.login);
                if merged {
                    profile.merges += 1;
                    profile.tier = tier(profile.merges);
                }
                for &track in &tracks {
                    profile.stamps.entry(track).or_insert(number);
                }
                profile.evidence.push(Credit {
                    pull: number,
                    date: date.clone(),
                    tracks,
                    merged,
                });
                Ok(())
            };
        record(&m.author, true, classify(m))?;
        if label(m, "credit-idea") {
            let mut ids = BTreeSet::from([m.author.id]);
            let mut unique = m
                .ideas
                .iter()
                .filter(|p| label(m, &format!("idea-by-{}", p.id)) && ids.insert(p.id))
                .collect::<Vec<_>>();
            unique.sort_by_key(|p| p.id);
            for p in unique {
                record(p, false, BTreeSet::from(["idea"]))?;
            }
        }
    }
    // A hidden profile does not renumber other contributors.
    profiles.retain(|p| !hidden.contains(&p.person.id));
    let mut names = BTreeSet::new();
    if profiles
        .iter()
        .any(|p| !names.insert(p.person.login.to_ascii_lowercase()))
    {
        return Err("conflicting account names, refusing ambiguous credit".into());
    }
    Ok(Roster {
        schema_version: 1,
        repo: history.repo.clone(),
        profiles,
    })
}

/// Made-up identities for an explicitly marked design preview. No HTTP, real
/// profile URLs or real PR links appear in the generated preview.
pub fn sample() -> History {
    let mut merges = Vec::new();
    for (id, login, n) in [
        (1, "reef-demo", 10),
        (2, "coral-demo", 1),
        (3, "delta-demo", 3),
        (4, "north-demo", 25),
        (5, "fugu-demo", 50),
    ] {
        for i in 0..n {
            let number = merges.len() as u64 + 1;
            let file = match i % 5 {
                0 => "locales/es/report.toml",
                1 => "docs/METHOD.md",
                2 => "crates/core/tests/metrics.rs",
                3 => "crates/studio/src/theme.rs",
                _ => "recipes/cedar-v1.toml",
            };
            let mut m = Merge {
                number,
                merged_at: format!("2026-01-{:02}T{:02}:00:00Z", 1 + number / 24, number % 24),
                author: Person {
                    id,
                    login: login.into(),
                },
                labels: vec![],
                files: vec![file.to_string()],
                ideas: vec![],
            };
            if number == 1 {
                m.labels.extend(["credit-idea".into(), "idea-by-6".into()]);
                m.ideas.push(Person {
                    id: 6,
                    login: "wave-demo".into(),
                });
            }
            if i == 6 {
                m.labels.push("credit-replication".into());
            }
            merges.push(m);
        }
    }
    History {
        schema_version: 1,
        repo: "example/bloatmark-preview".into(),
        merges,
    }
}
