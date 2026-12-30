//! Snapshot accounting uses file identity, not link count or a folded path.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{Result, config::is_sha, digest, incomplete, invalid};

pub trait SnapshotProvider {
    fn snapshot(&self, number: u8) -> Result<Snapshot>;
}

#[derive(Debug, Clone, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub category: String,
    /// Relative to a named root. Registry keys include a hive, view, key and value.
    pub path: String,
    /// File volume, 128-bit file ID and creation time, or a scoped registry ID.
    pub identity: String,
    pub logical_bytes: Option<u64>,
    pub allocated_bytes: Option<u64>,
    pub modified_100ns: Option<u64>,
    pub sha256: Option<String>,
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub number: u8,
    pub utc: String,
    pub entries: Vec<Entry>,
    pub issues: Vec<String>,
    pub used_volume_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Change {
    pub evidence_id: String,
    pub kind: String,
    pub path: String,
    pub category: String,
    pub attribution: String,
    pub reason: String,
    pub before_path: Option<String>,
    pub before_bytes: Option<u64>,
    pub after_bytes: Option<u64>,
    pub sha256: Option<String>,
}

impl Snapshot {
    pub(crate) fn check(&self) -> Result<()> {
        if self.number > 6 || self.entries.len() > 8192 || self.issues.len() > 256 {
            return Err(invalid("invalid snapshot number or too many objects"));
        }
        let mut paths = BTreeSet::new();
        let mut files = BTreeMap::new();
        for entry in &self.entries {
            if !matches!(
                entry.category.as_str(),
                "app" | "profile" | "shortcut" | "startup" | "registry" | "service" | "task"
            ) || entry.path.len() > 32767
                || entry.path.contains(['\\', ':'])
                || entry.path.chars().any(char::is_control)
                || entry.path.split('/').any(|p| matches!(p, "." | ".." | ""))
                || !entry.path.starts_with(&format!("{}/", entry.category))
                || entry.identity.is_empty()
                || entry.identity.len() > 512
                || entry.sha256.as_deref().is_some_and(|s| !is_sha(s))
                || entry.flags.len() > 32
                || !paths.insert(&entry.path)
            {
                return Err(invalid("invalid or duplicate local snapshot entry"));
            }
            if let Some(size) = entry.allocated_bytes
                && let Some(previous) = files.insert(&entry.identity, size)
                && previous != size
            {
                return Err(invalid("inconsistent allocation for the same file ID"));
            }
        }
        Ok(())
    }

    /// A link count larger than the names covered by this snapshot means
    /// that another root may own the storage. Inconsistent counts can also
    /// arise if a link was created or removed between two observations.
    pub(crate) fn has_unresolved_links(&self) -> bool {
        let mut names = BTreeMap::<&str, u32>::new();
        for entry in &self.entries {
            *names.entry(&entry.identity).or_default() += 1;
        }
        self.entries.iter().any(|entry| {
            let mut links = entry.flags.iter().filter_map(|s| s.strip_prefix("links_"));
            if let Some(value) = links.next() {
                let observed = names[entry.identity.as_str()];
                return observed < 2
                    || value.parse::<u32>() != Ok(observed)
                    || links.next().is_some();
            }
            false
        })
    }

    pub(crate) fn has_coverage_gap(&self) -> bool {
        !self.issues.is_empty()
            || self.has_unresolved_links()
            || self.entries.iter().any(|entry| {
                entry
                    .flags
                    .iter()
                    .any(|flag| matches!(flag.as_str(), "alternate_stream" | "reparse_point"))
            })
    }

    /// The caller selects one coverage group. An unreadable object is never
    /// silently converted to zero, and cross-root links stay ambiguous.
    pub fn allocated(&self, categories: &[&str]) -> Result<u64> {
        self.check()?;
        if self.has_coverage_gap() {
            return Err(incomplete("partial snapshot"));
        }
        let mut seen = BTreeSet::new();
        let mut total = 0u64;
        for entry in &self.entries {
            if !categories.contains(&entry.category.as_str()) || !seen.insert(&entry.identity) {
                continue;
            }
            let size = entry
                .allocated_bytes
                .ok_or_else(|| incomplete("missing allocation"))?;
            total = total
                .checked_add(size)
                .ok_or_else(|| invalid("allocation overflow"))?;
        }
        if self.entries.iter().any(|entry| {
            !categories.contains(&entry.category.as_str()) && seen.contains(&entry.identity)
        }) {
            return Err(incomplete("file linked across coverage groups"));
        }
        Ok(total)
    }
}

fn describe(
    kind: &str,
    a: &Snapshot,
    b: &Snapshot,
    old: Option<&Entry>,
    new: Option<&Entry>,
    coverage_gap: bool,
) -> Change {
    let entry = new.or(old).expect("a change has at least one endpoint");
    let ambiguous = coverage_gap
        || entry.flags.iter().any(|flag| {
            matches!(
                flag.as_str(),
                "unexpected" | "reparse_point" | "unknown_attribution"
            )
        });
    let key = format!(
        "S{}-S{}-{kind}-{}-{}-{}",
        a.number,
        b.number,
        entry.path,
        entry.identity,
        entry.sha256.as_deref().unwrap_or("")
    );
    Change {
        evidence_id: format!("e-{}", &digest(key.as_bytes())[..24]),
        kind: kind.into(),
        path: entry.path.clone(),
        category: entry.category.clone(),
        attribution: if ambiguous {
            "ambiguous"
        } else {
            "corroborated"
        }
        .into(),
        reason: if ambiguous {
            "scope_or_access_gap"
        } else {
            "cedar_root_and_snapshot_delta"
        }
        .into(),
        before_path: old.map(|e| e.path.clone()),
        before_bytes: old.and_then(|e| e.allocated_bytes),
        after_bytes: new.and_then(|e| e.allocated_bytes),
        sha256: new.and_then(|e| e.sha256.clone()),
    }
}

/// Match exact paths before pairing lost and gained names by file identity.
/// Reuse of a path by another object is a replacement, not a modification.
pub fn diff(a: &Snapshot, b: &Snapshot) -> Result<Vec<Change>> {
    a.check()?;
    b.check()?;
    if a.number >= b.number {
        return Err(invalid("snapshot order must be S0 through S6"));
    }
    let coverage_gap = a.has_coverage_gap() || b.has_coverage_gap();
    let mut before = a
        .entries
        .iter()
        .map(|e| (&e.path, e))
        .collect::<BTreeMap<_, _>>();
    let mut after = b
        .entries
        .iter()
        .map(|e| (&e.path, e))
        .collect::<BTreeMap<_, _>>();
    let mut rows = Vec::new();
    for old in &a.entries {
        if let Some(new) = after.remove(&old.path) {
            before.remove(&old.path);
            if old != new {
                let kind = if old.identity == new.identity {
                    "modify"
                } else {
                    "replacement"
                };
                rows.push(describe(kind, a, b, Some(old), Some(new), coverage_gap));
            }
        }
    }
    let mut names_by_id: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
    for lost in before.into_values().rev() {
        names_by_id.entry(&lost.identity).or_default().push(lost);
    }
    for gained in after.into_values() {
        let lost = names_by_id
            .get_mut(gained.identity.as_str())
            .and_then(Vec::pop);
        rows.push(describe(
            if lost.is_some() { "rename" } else { "create" },
            a,
            b,
            lost,
            Some(gained),
            coverage_gap,
        ));
    }
    for lost in names_by_id.into_values().flatten() {
        rows.push(describe("delete", a, b, Some(lost), None, coverage_gap));
    }
    rows.sort_by(|l, r| l.path.cmp(&r.path));
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snap(n: u8, entries: &[(&str, &str)]) -> Snapshot {
        Snapshot {
            number: n,
            utc: crate::timestamp(),
            issues: Vec::new(),
            used_volume_bytes: None,
            entries: entries
                .iter()
                .map(|(path, id)| Entry {
                    category: "app".into(),
                    path: format!("app/{path}"),
                    identity: id.to_string(),
                    logical_bytes: Some(2),
                    allocated_bytes: Some(4096),
                    modified_100ns: None,
                    sha256: None,
                    flags: Vec::new(),
                })
                .collect(),
        }
    }
    #[test]
    fn links_rename_identity_replacement_and_case_sensitive_names() {
        let a = snap(
            0,
            &[
                ("Ж", "1"),
                ("ж", "1"),
                ("file", "2"),
                ("old", "3"),
                ("gone", "4"),
            ],
        );
        let mut b = snap(
            1,
            &[
                ("Ж", "1"),
                ("ж", "1"),
                ("file", "22"),
                ("new", "3"),
                ("extra", "1"),
            ],
        );
        b.entries[0].modified_100ns = Some(1);
        assert_eq!(a.allocated(&["app"]).unwrap(), 4 * 4096);
        assert_eq!(b.allocated(&["app"]).unwrap(), 3 * 4096);
        let rows = diff(&a, &b).unwrap();
        assert_eq!(
            rows.iter().map(|c| c.kind.as_str()).collect::<Vec<_>>(),
            ["create", "replacement", "delete", "rename", "modify"]
        );
        assert_eq!(rows[3].before_path.as_deref(), Some("app/old"));
    }
    #[test]
    fn external_or_unstable_hard_links_are_ambiguous() {
        let baseline = snap(0, &[]);
        let mut s = snap(1, &[("a", "1"), ("b", "1")]);
        for e in &mut s.entries {
            e.flags.push("links_2".into());
        }
        assert_eq!(s.allocated(&["app"]).unwrap(), 4096);
        s.entries[1].flags[0] = "links_3".into();
        assert_eq!(s.allocated(&["app"]).unwrap_err().code(), 4);
        s.entries.pop();
        assert!(s.has_coverage_gap());
        assert_eq!(diff(&baseline, &s).unwrap()[0].attribution, "ambiguous");
        assert_eq!(s.allocated(&["app"]).unwrap_err().code(), 4);
    }

    #[test]
    fn unreadable_and_overflow_are_not_zero() {
        let mut a = snap(0, &[("a", "1"), ("b", "2")]);
        a.entries[0].allocated_bytes = Some(u64::MAX);
        assert!(a.allocated(&["app"]).is_err());
        a.issues.push("access_denied".into());
        assert_eq!(a.allocated(&["app"]).unwrap_err().code(), 4);
        assert!(snap(2, &[("../outside", "id")]).check().is_err());
    }
}
