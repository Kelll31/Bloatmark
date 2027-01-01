use crate::{
    Error, Result, names, portable,
    product::{self, Product, Shortcut},
    project,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Write;
use std::path::Path;
use std::str::FromStr;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const MAX_JSON: u64 = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;
pub(crate) const MAX_FILES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Include,
    Exclude,
    Review,
}

impl fmt::Display for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Include => "include",
            Self::Exclude => "exclude",
            Self::Review => "review",
        })
    }
}

impl FromStr for Decision {
    type Err = Error;
    fn from_str(raw: &str) -> Result<Self> {
        match raw {
            "include" => Ok(Self::Include),
            "exclude" => Ok(Self::Exclude),
            "review" => Ok(Self::Review),
            _ => Err(Error::Invalid(
                "decision must be include, exclude or review".into(),
            )),
        }
    }
}

fn required_nullable<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::deserialize(d)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub evidence_id: String,
    pub kind: String,
    pub decision: Decision,
    pub reason: String,
    #[serde(deserialize_with = "required_nullable")]
    pub source_ref: Option<String>,
    pub target: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DecisionRecord {
    pub evidence_id: String,
    pub before: Decision,
    pub after: Decision,
    pub actor: String,
    pub note: String,
    pub utc: String,
    pub source_ref: Option<String>,
    pub target: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema_version: u32,
    pub kind: String,
    pub app_id: String,
    pub version: String,
    pub source_sha256: String,
    pub arch: String,
    pub scope: String,
    pub upgrade_code: String,
    /// Present in every version 2 plan, absent from version 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<Product>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shortcuts: Vec<Shortcut>,
    pub entries: Vec<Entry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<DecisionRecord>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Blocker {
    pub code: String,
    pub evidence_id: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Lint {
    pub status: String,
    pub build_allowed: bool,
    pub blockers: Vec<Blocker>,
}

impl Lint {
    fn block(&mut self, entry: Option<&Entry>, code: &str, message: impl Into<String>) {
        self.blockers.push(Blocker {
            evidence_id: entry.map(|e| e.evidence_id.clone()),
            code: code.to_owned(),
            message: message.into(),
        });
    }
    pub(crate) fn require_ready(&self) -> Result<()> {
        if self.build_allowed {
            return Ok(());
        }
        let messages: Vec<_> = self
            .blockers
            .iter()
            .take(8)
            .map(|b| {
                format!(
                    "{}: {}",
                    b.evidence_id.as_deref().unwrap_or(&b.code),
                    b.message
                )
            })
            .collect();
        Err(Error::Blocked(messages.join(", ")))
    }
}

pub(crate) fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn valid_id(s: &str) -> bool {
    (2..=64).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(&c))
}

/// The product ID also names the folder in Program Files.
pub fn valid_product_id(s: &str) -> bool {
    valid_id(s) && safe_part(s)
}

pub(crate) fn valid_version(s: &str) -> bool {
    s.len() <= 96
        && s.split('.').count() == 3
        && s.split('.')
            .all(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
}

pub fn msi_version(s: &str) -> bool {
    valid_version(s)
        && s.split('.').zip([255, 255, 65535]).all(|(c, max)| {
            c.parse::<u32>()
                .is_ok_and(|v| v <= max && v.to_string() == c)
        })
}

/// The v1 packaging grammar is deliberately smaller than Win32. Windows
/// device aliases, ADS, separators, trailing dots/spaces and 8.3 aliases are
/// rejected even on Unix, so plans are portable without reinterpretation.
pub(crate) fn safe_part(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    !(s.is_empty()
        || s.len() > 95
        || s.ends_with(['.', ' '])
        || matches!(
            stem.as_str(),
            "AUX" | "CON" | "PRN" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
        )
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit())
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)))
}

pub(crate) fn safe_target(path: &str) -> bool {
    path.len() <= 224 && path.split('/').count() <= 24 && path.split('/').all(safe_part)
}

fn check_actor(actor: &str, note: &str) -> Result<()> {
    if actor.trim().is_empty()
        || actor.len() > 96
        || note.len() > 512
        || actor.chars().chain(note.chars()).any(char::is_control)
    {
        return Err(Error::Invalid(
            "supply a printable operator name (1–96 bytes) and note (0–512 bytes)".into(),
        ));
    }
    Ok(())
}

impl Plan {
    /// Version 2 accepts any name Windows accepts. Older plans keep the
    /// grammar they were reviewed with.
    fn accepts(&self, target: &str) -> bool {
        if self.schema_version == 2 {
            names::problem(&self.app_id, target).is_none()
        } else {
            safe_target(target)
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() as u64 > MAX_JSON {
            return Err(Error::Invalid("plan exceeds 64 MiB".into()));
        }
        let mut plan: Self = serde_json::from_slice(bytes)?;
        plan.validate()?;
        // Never carry an old decision onto a different key path or object.
        let latest = plan.latest();
        let stale: Vec<_> = plan
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                latest
                    .get(e.evidence_id.as_str())
                    .is_some_and(|r| {
                        r.source_ref != e.source_ref
                            || r.target != e.target
                            || r.after != e.decision
                    })
                    .then_some(i)
            })
            .collect();
        for i in stale {
            plan.entries[i].decision = Decision::Review;
        }
        Ok(plan)
    }

    pub fn load(path: &Path) -> Result<Self> {
        Self::parse(&portable::read_local(path, MAX_JSON)?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        portable::check_path(path)?;
        let mut normalized = self.clone();
        normalized
            .entries
            .sort_by(|a, b| a.evidence_id.cmp(&b.evidence_id));
        let mut data = serde_json::to_vec_pretty(&normalized)?;
        data.push(b'\n');
        if data.len() as u64 > MAX_JSON {
            return Err(Error::Invalid("plan exceeds 64 MiB".into()));
        }
        let parent = path.parent().unwrap_or(Path::new("."));
        portable::ensure_dir(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        })?;
        tmp.write_all(&data)?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path)
            .map_err(|e| match e.error.kind() {
                std::io::ErrorKind::AlreadyExists => {
                    Error::Invalid("output plan exists, choose another path".into())
                }
                _ => Error::Io(e.error),
            })?;
        Ok(())
    }

    fn latest(&self) -> BTreeMap<&str, &DecisionRecord> {
        self.history
            .iter()
            .map(|r| (r.evidence_id.as_str(), r))
            .collect()
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if !matches!(
            (self.schema_version, self.kind.as_str()),
            (1, _) | (2, "portable")
        ) {
            return Err(Error::Invalid(format!(
                "unsupported plan schema_version {} for a {} plan",
                self.schema_version, self.kind
            )));
        }
        product::validate(self)?;
        let wide = self.schema_version == 2;
        let demo = self.kind == "synthetic";
        let captured = self.kind == "capture";
        if !demo && !captured && self.kind != "portable" {
            return Err(Error::Invalid(
                "expected a synthetic, capture or authorized portable plan".into(),
            ));
        }
        if !valid_id(&self.app_id)
            || !valid_version(&self.version)
            || !valid_hash(&self.source_sha256)
            || !matches!(self.arch.as_str(), "x86" | "x64" | "arm64")
            || !(self.scope == "machine" || (captured && self.scope == "user"))
            || !uuid::Uuid::parse_str(&self.upgrade_code)
                .is_ok_and(|g| g.hyphenated().to_string().to_uppercase() == self.upgrade_code)
        {
            return Err(Error::Invalid(
                "invalid product identity, digest, arch, scope or UpgradeCode".into(),
            ));
        }
        if self.entries.is_empty()
            || self.entries.len() > if demo { 256 } else { MAX_ENTRIES }
            || self.history.len() > 200_000
        {
            return Err(Error::Invalid(
                "entry count or decision history outside format limits".into(),
            ));
        }
        let mut ids = BTreeSet::new();
        for e in &self.entries {
            if !valid_id(&e.evidence_id) || !ids.insert(e.evidence_id.as_str()) {
                return Err(Error::Invalid("duplicate or invalid evidence_id".into()));
            }
            let known_kind = matches!(
                e.kind.as_str(),
                "file" | "registry" | "shortcut" | "service" | "driver" | "user_data"
            ) || (captured && matches!(e.kind.as_str(), "startup" | "task"));
            let known_reason = matches!(
                e.reason.as_str(),
                "app_payload" | "system_noise" | "sensitive" | "not_supported" | "pending"
            ) || (self.kind == "portable" && e.reason == "optional")
                || (captured && matches!(e.reason.as_str(), "ambiguous" | "first_launch"));
            if !known_kind
                || !known_reason
                || (wide && e.kind == "shortcut")
                || (captured && !crate::capture::valid_entry(e))
                || e.source_ref.as_ref().is_some_and(|s| !valid_hash(s))
                || e.target.is_empty()
                || e.target.len()
                    > if demo {
                        95
                    } else {
                        224 * if wide { 3 } else { 1 }
                    }
                || (demo
                    && !e
                        .target
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_./-".contains(&b)))
            {
                return Err(Error::Invalid(format!(
                    "invalid fields in {}",
                    e.evidence_id
                )));
            }
        }
        for r in &self.history {
            check_actor(&r.actor, &r.note)?;
            if !ids.contains(r.evidence_id.as_str())
                || r.source_ref.as_ref().is_some_and(|s| !valid_hash(s))
                || !self.accepts(&r.target)
                || OffsetDateTime::parse(&r.utc, &Rfc3339).is_err()
            {
                return Err(Error::Invalid("invalid decision history".into()));
            }
        }
        Ok(())
    }

    pub fn decide(&mut self, id: &str, decision: Decision, actor: &str, note: &str) -> Result<()> {
        self.decide_batch(&[id.to_owned()], decision, actor, note)
    }

    pub fn decide_batch(
        &mut self,
        ids: &[String],
        decision: Decision,
        actor: &str,
        note: &str,
    ) -> Result<()> {
        check_actor(actor, note)?;
        if self.history.len().saturating_add(ids.len()) > 200_000 {
            return Err(Error::Invalid("decision history limit".into()));
        }
        let wanted: BTreeSet<_> = ids.iter().map(String::as_str).collect();
        let indices: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| wanted.contains(e.evidence_id.as_str()).then_some(i))
            .collect();
        if wanted.len() != ids.len() || indices.len() != ids.len() || indices.is_empty() {
            return Err(Error::Invalid(
                "empty, duplicate or unknown evidence_id".into(),
            ));
        }
        for &i in &indices {
            let e = &self.entries[i];
            if decision == Decision::Include && !can_include(e, &self.kind) {
                return Err(Error::Blocked(format!(
                    "{} cannot be included: protected or unsupported item",
                    e.evidence_id
                )));
            }
            if !self.accepts(&e.target) {
                return Err(Error::Blocked("unsafe destination".into()));
            }
        }
        let utc = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|_| Error::Invalid("invalid system time".into()))?;
        for i in indices {
            let e = &mut self.entries[i];
            self.history.push(DecisionRecord {
                evidence_id: e.evidence_id.clone(),
                before: e.decision,
                after: decision,
                actor: actor.into(),
                note: note.into(),
                utc: utc.clone(),
                source_ref: e.source_ref.clone(),
                target: e.target.clone(),
            });
            e.decision = decision;
        }
        Ok(())
    }

    /// Reuse only decisions that still describe the same class, object and
    /// normalized key path. No approval crosses a product or origin boundary.
    pub fn reapply(&mut self, previous: &Plan, actor: &str) -> Result<usize> {
        check_actor(actor, "")?;
        self.validate()?;
        previous.validate()?;
        if self.kind != previous.kind
            || self.app_id != previous.app_id
            || self.arch != previous.arch
            || self.scope != previous.scope
            || self.upgrade_code != previous.upgrade_code
        {
            return Err(Error::Blocked("incompatible project family".into()));
        }
        let latest = previous.latest();
        let by_target: BTreeMap<_, _> = previous
            .entries
            .iter()
            .map(|e| (e.target.as_str(), e))
            .collect();
        let mut included = Vec::new();
        let mut excluded = Vec::new();
        for e in self
            .entries
            .iter()
            .filter(|e| e.decision == Decision::Review)
        {
            if let Some(old) = by_target.get(e.target.as_str())
                && let Some(record) = latest.get(old.evidence_id.as_str())
                && old.source_ref.is_some()
                && e.source_ref == old.source_ref
                && e.kind == old.kind
                && e.reason == old.reason
                && record.source_ref == e.source_ref
                && record.target == e.target
                && record.after == old.decision
                && old.decision != Decision::Review
            {
                if old.decision == Decision::Include {
                    included.push(e.evidence_id.clone());
                } else {
                    excluded.push(e.evidence_id.clone());
                }
            }
        }
        let mut next = self.clone();
        let note = format!("Reapplied from {}", previous.source_sha256);
        for (ids, decision) in [
            (&included, Decision::Include),
            (&excluded, Decision::Exclude),
        ] {
            if !ids.is_empty() {
                next.decide_batch(ids, decision, actor, &note)?;
            }
        }
        next.reuse_product(previous);
        *self = next;
        Ok(included.len() + excluded.len())
    }

    /// Product data moves with the decisions. A shortcut stays only while
    /// its program is still in the folder.
    fn reuse_product(&mut self, previous: &Plan) {
        if self.schema_version != 2 || previous.schema_version != 2 {
            return;
        }
        let targets: BTreeMap<_, _> = self
            .entries
            .iter()
            .map(|e| (names::fold(&e.target), &e.target))
            .collect();
        let kept: Vec<_> = previous
            .shortcuts
            .iter()
            .filter_map(|old| {
                let target = (*targets.get(&names::fold(&old.target))?).clone();
                Some(product::Shortcut {
                    target,
                    ..old.clone()
                })
            })
            .collect();
        // A renamed program must not cost the package its only shortcut.
        if !kept.is_empty() || previous.shortcuts.is_empty() {
            self.shortcuts = kept;
        }
        self.product = previous.product.clone();
    }

    /// Programs a shortcut can open. Excluded files are left out.
    pub fn programs(&self) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|e| product::is_program(e) && e.decision != Decision::Exclude)
            .map(|e| e.target.as_str())
            .collect()
    }

    pub fn lint(&self) -> Lint {
        let mut lint = Lint {
            status: "blocked".into(),
            build_allowed: false,
            blockers: vec![],
        };
        if let Err(error) = self.validate() {
            lint.block(None, "invalid_plan", error.to_string());
            return lint;
        }
        let synthetic = self.kind == "synthetic";
        let captured = self.kind == "capture";
        if captured {
            lint.block(
                None,
                "capture_no_payload",
                "Capture has no approved payload. Match the original files in an authorized portable import",
            );
        }
        if !msi_version(&self.version) {
            lint.block(
                None,
                "msi_version",
                "MSI needs canonical major.minor.build within 255.255.65535",
            );
        }
        if self.arch != "x64" || self.scope != "machine" {
            lint.block(
                None,
                "unsupported_platform",
                "Only machine x64 is supported",
            );
        }
        if !safe_part(&self.app_id) {
            lint.block(None, "unsafe_app_id", "Invalid installation directory");
        }
        if self.kind == "portable" {
            if project::upgrade_code(&self.app_id) != self.upgrade_code {
                lint.block(
                    None,
                    "upgrade_code_changed",
                    "UpgradeCode must match this product family",
                );
            }
            if !portable::manifest(self).is_ok_and(|(digest, _)| digest == self.source_sha256) {
                lint.block(
                    None,
                    "source_digest_changed",
                    "Portable source changed. Import it again and review its contents",
                );
            }
        }
        for (code, message) in product::problems(self) {
            lint.block(None, code, message);
        }
        let latest = self.latest();
        let mut paths = BTreeSet::new();
        let mut executables = BTreeMap::new();
        for e in &self.entries {
            if e.kind == "file"
                && e.decision == Decision::Include
                && e.target.to_ascii_lowercase().ends_with(".exe")
                && let Some(hash) = &e.source_ref
            {
                *executables.entry(hash).or_insert(0usize) += 1;
            }
        }
        let mut files = 0usize;
        let mut needs_review = false;
        for e in &self.entries {
            let item = Some(e);
            if !self.accepts(&e.target) {
                lint.block(
                    item,
                    "unsafe_target",
                    "Invalid path, device alias or redirection",
                );
            }
            if e.decision == Decision::Review {
                needs_review = true;
                lint.block(
                    item,
                    "review_required",
                    "An operator must include or exclude this item",
                );
            }
            if e.reason == "not_supported" && matches!(e.kind.as_str(), "driver" | "service") {
                lint.block(
                    item,
                    "unsupported_action",
                    "A required installation action cannot be reproduced",
                );
            }
            if self.kind == "portable"
                && e.decision != Decision::Review
                && (e.decision == Decision::Include || e.reason == "pending")
                && !latest.get(e.evidence_id.as_str()).is_some_and(|r| {
                    r.after == e.decision && r.source_ref == e.source_ref && r.target == e.target
                })
            {
                lint.block(
                    item,
                    "missing_approval",
                    "An explicit decision for this destination and digest is required",
                );
            }
            if e.decision == Decision::Include {
                if !can_include(e, &self.kind) {
                    lint.block(
                        item,
                        "forbidden_payload",
                        "Unapproved root, protected data or unsupported object",
                    );
                }
                if e.kind == "file" {
                    files += 1;
                    if e.source_ref.is_none() {
                        lint.block(item, "missing_digest", "No source SHA-256");
                    }
                }
                if e.kind == "shortcut"
                    && e.source_ref.as_ref().and_then(|hash| executables.get(hash)) != Some(&1)
                {
                    lint.block(
                        item,
                        "missing_executable",
                        "A shortcut requires a unique included executable",
                    );
                }
                if !paths.insert(names::fold(&e.target)) {
                    lint.block(
                        item,
                        "path_conflict",
                        "Two destinations map to the same Windows path",
                    );
                }
            }
        }
        for path in &paths {
            if path
                .match_indices('/')
                .any(|(i, _)| paths.contains(&path[..i]))
            {
                lint.block(
                    None,
                    "path_conflict",
                    "A file collides with a destination directory",
                );
            }
        }
        if files == 0 {
            lint.block(None, "empty_payload", "There are no included files");
        }
        if files > MAX_FILES {
            lint.block(
                None,
                "entry_limit",
                "Too many files for the selected MSI backend",
            );
        }
        if synthetic {
            lint.block(
                None,
                "synthetic_source",
                "Synthetic plans contain no real binaries. Building is always disabled",
            );
        }
        lint.status = if needs_review {
            "review_required"
        } else if lint.blockers.is_empty() {
            "ready"
        } else if synthetic && lint.blockers.len() == 1 {
            "synthetic_only"
        } else {
            "blocked"
        }
        .into();
        lint.build_allowed = lint.blockers.is_empty();
        lint
    }
}

/// Entries that no decision can bring into the package. Optional entries,
/// such as the version record, are only off by default and do not count.
pub fn left_out(plan: &Plan) -> Vec<usize> {
    (0..plan.entries.len())
        .filter(|&i| !can_include(&plan.entries[i], &plan.kind))
        .collect()
}

pub fn can_include(e: &Entry, origin: &str) -> bool {
    if origin == "capture" && (e.reason != "pending" || !e.evidence_id.starts_with("s01-create-")) {
        return false;
    }
    if matches!(
        e.reason.as_str(),
        "sensitive" | "system_noise" | "not_supported" | "first_launch" | "ambiguous"
    ) || !(safe_target(&e.target)
        || (origin == "portable" && e.target.split('/').all(names::wide_part)))
    {
        return false;
    }
    match e.kind.as_str() {
        "file" => {
            e.target.starts_with("app/")
                && !portable::sensitive(&e.target)
                && e.source_ref.is_some()
        }
        "shortcut" => {
            origin == "portable" && e.target == "menu/Start.lnk" && e.source_ref.is_some()
        }
        "registry" => {
            origin == "portable" && e.target == "registry/ProductVersion" && e.source_ref.is_none()
        }
        _ => false,
    }
}
