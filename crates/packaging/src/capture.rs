//! Review-only projection of validated, local lab diffs. The projection never
//! imports bytes and never treats a snapshot path as a source on the host.

use crate::{Decision, Entry, Error, Plan, Result, model, portable, project};
use bloatmark_lab::{Change, Inspection};

/// Use the three outputs of a single [bloatmark_lab::inspect_layers] call.
/// Each review key contains the layer, operation and original evidence ID.
pub fn capture(info: &Inspection, install: &[Change], first_launch: &[Change]) -> Result<Plan> {
    if info.schema_version != 1
        || info.kind != "local"
        || info.role != "experiment"
        || !matches!(info.status.as_str(), "complete" | "partial")
        || !model::valid_hash(&info.evidence_sha256)
    {
        return Err(Error::Invalid(
            "capture requires an inspected local experiment with installation evidence".into(),
        ));
    }
    let count = install.len().saturating_add(first_launch.len());
    if !(1..=32_768).contains(&count) {
        return Err(Error::Invalid(
            "capture requires 1–32768 observed changes in S0/S1 and S1/S2".into(),
        ));
    }
    let uncertain = info
        .issues
        .iter()
        .any(|issue| issue == "unknown_attribution");
    let mut entries = Vec::with_capacity(count);
    for (layer, changes) in [("s01", install), ("s12", first_launch)] {
        for change in changes {
            entries.push(observation(layer, change, uncertain)?);
        }
    }
    entries.sort_by(|a, b| a.evidence_id.cmp(&b.evidence_id));
    let plan = Plan {
        schema_version: 1,
        kind: "capture".into(),
        app_id: info.app_id.clone(),
        version: info.version.clone(),
        source_sha256: info.evidence_sha256.clone(),
        arch: info.arch.clone(),
        scope: info.install_scope.clone(),
        upgrade_code: project::upgrade_code(&info.app_id),
        product: None,
        shortcuts: Vec::new(),
        entries,
        history: Vec::new(),
    };
    plan.validate()?;
    Ok(plan)
}

fn observation(layer: &str, change: &Change, uncertain: bool) -> Result<Entry> {
    let category = change.category.as_str();
    if !matches!(
        category,
        "app" | "profile" | "registry" | "shortcut" | "startup" | "service" | "task"
    ) || !matches!(
        change.kind.as_str(),
        "create" | "modify" | "replacement" | "delete" | "rename"
    ) || !matches!(change.attribution.as_str(), "corroborated" | "ambiguous")
        || !model::valid_id(&change.evidence_id)
        || change
            .sha256
            .as_deref()
            .is_some_and(|s| !model::valid_hash(s))
        || !change.path.starts_with(&format!("{category}/"))
        || change.path.contains(['\\', ':'])
        || change.path.chars().any(char::is_control)
        || change.path.split('/').any(|p| matches!(p, "." | ".." | ""))
    {
        return Err(Error::Invalid("invalid change in capture".into()));
    }
    let evidence_id = format!("{layer}-{}-{}", change.kind, change.evidence_id);
    let valid_path = model::safe_target(&change.path);
    let protected =
        category == "profile" || (category == "app" && portable::sensitive(&change.path));
    let kind = match category {
        "app" if change.path.to_ascii_lowercase().ends_with(".sys") => "driver",
        "app" if layer == "s12" || protected => "user_data",
        "app" => "file",
        "profile" => "user_data",
        other => other,
    };
    // Opaque references let the reviewer find the original observation
    // without leaking profile names or pretending to normalize arbitrary paths.
    let target = if valid_path && !protected {
        change.path.clone()
    } else {
        format!("{category}/observed-{}", change.evidence_id)
    };
    let (decision, reason) = if layer == "s12" {
        (Decision::Exclude, "first_launch")
    } else if kind == "user_data" {
        (Decision::Exclude, "sensitive")
    } else if uncertain || change.attribution == "ambiguous" {
        (Decision::Review, "ambiguous")
    } else if kind != "file" || !valid_path || change.kind != "create" || change.sha256.is_none() {
        (Decision::Exclude, "not_supported")
    } else {
        (Decision::Review, "pending")
    };
    Ok(Entry {
        evidence_id,
        kind: kind.into(),
        decision,
        reason: reason.into(),
        source_ref: if kind == "user_data" {
            None
        } else {
            change.sha256.clone()
        },
        target,
    })
}

pub(crate) fn valid_entry(entry: &Entry) -> bool {
    let mut pieces = entry.evidence_id.splitn(3, '-');
    matches!(pieces.next(), Some("s01" | "s12"))
        && matches!(
            pieces.next(),
            Some("create" | "modify" | "replacement" | "delete" | "rename")
        )
        && pieces.next().is_some_and(model::valid_id)
        && model::safe_target(&entry.target)
        && (entry.evidence_id.starts_with("s12-") == (entry.reason == "first_launch"))
}
