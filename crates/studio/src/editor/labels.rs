use bloatmark_i18n::Lang;
use bloatmark_packaging::{Decision, Entry, Reason};

pub(super) fn rejection(lang: Lang, reason: Reason) -> &'static str {
    lang.t(match reason {
        Reason::Name => "editor_rejected_name",
        Reason::TooLong => "editor_rejected_long",
        Reason::Duplicate => "editor_rejected_duplicate",
        Reason::Link => "editor_rejected_link",
        Reason::TooLarge => "editor_rejected_large",
        Reason::Unreadable => "editor_rejected_unreadable",
    })
}

pub(super) fn scope(lang: Lang, scope: &str) -> &str {
    match scope {
        "machine" => lang.t("studio_machine"),
        "user" => lang.t("studio_scope_user"),
        other => other,
    }
}

pub(super) fn kind(lang: Lang, k: &str) -> &str {
    match k {
        "file" => lang.t("studio_file"),
        "user_data" => lang.t("studio_user_data"),
        "registry" => lang.t("studio_registry"),
        "shortcut" => lang.t("studio_shortcut"),
        "service" => lang.t("studio_service"),
        "driver" => lang.t("studio_driver"),
        "task" => lang.t("studio_task"),
        "startup" => lang.t("studio_startup"),
        other => other,
    }
}

pub(super) fn state(lang: Lang, d: Decision) -> &'static str {
    match d {
        Decision::Include => lang.t("studio_included"),
        Decision::Exclude => lang.t("studio_excluded"),
        Decision::Review => lang.t("studio_needs_review"),
    }
}

pub(super) fn decision(lang: Lang, d: Decision) -> &'static str {
    match d {
        Decision::Include => lang.t("studio_include"),
        Decision::Exclude => lang.t("studio_exclude"),
        Decision::Review => lang.t("studio_review"),
    }
}

pub(super) fn reason(lang: Lang, reason: &str) -> &str {
    match reason {
        "app_payload" => lang.t("studio_application_file"),
        "pending" => lang.t("studio_manual_review"),
        "optional" => lang.t("studio_optional"),
        "sensitive" => lang.t("studio_private_user_data"),
        "system_noise" => lang.t("studio_background_change"),
        "not_supported" => lang.t("studio_unsupported"),
        "ambiguous" => lang.t("studio_uncertain_origin"),
        "first_launch" => lang.t("studio_first_launch"),
        other => other,
    }
}

pub(super) fn category(lang: Lang, code: &str) -> &str {
    match code {
        "app" => lang.t("studio_category_app"),
        "profile" => lang.t("studio_category_profile"),
        other => kind(lang, other),
    }
}

pub(super) fn attribution(lang: Lang, code: &str) -> &str {
    match code {
        "ambiguous" => lang.t("studio_ambiguous"),
        "corroborated" => lang.t("studio_corroborated"),
        other => other,
    }
}

pub(super) fn operation(lang: Lang, code: &str) -> &str {
    match code {
        "create" => lang.t("studio_created"),
        "delete" => lang.t("studio_deleted"),
        "modify" => lang.t("studio_modified"),
        "rename" => lang.t("studio_renamed"),
        "replacement" => lang.t("studio_replaced"),
        other => other,
    }
}

pub(super) fn bytes(value: Option<u64>) -> String {
    value.map_or_else(|| "—".into(), |n| n.to_string())
}

pub(super) fn shared<'a>(lang: Lang, prefix: &str, code: &'a str, fallback: &'a str) -> &'a str {
    lang.lookup(&format!("{prefix}_{code}")).unwrap_or(fallback)
}

pub(super) fn first_launch(origin: &str, entry: &Entry) -> bool {
    match origin {
        "synthetic" => entry.kind == "user_data",
        "capture" => entry.evidence_id.starts_with("s12-"),
        _ => false,
    }
}

pub(super) fn source_key(origin: &str, entry: &Entry) -> &'static str {
    match (origin, first_launch(origin, entry)) {
        ("synthetic", true) => "studio_s1_s2_demo",
        ("synthetic", false) => "studio_s0_s1_demo",
        ("capture", true) => "studio_s1_s2_guest",
        ("capture", false) => "studio_s0_s1_guest",
        _ => "studio_portable_folder",
    }
}

pub(super) fn keywords(entry: &Entry, origin: &str, source: &str) -> String {
    use std::fmt::Write as _;
    let mut result = format!(
        "{} {} {} {origin}",
        entry.kind, entry.reason, entry.decision
    );
    for &lang in Lang::all() {
        let _ = write!(
            result,
            " {} {} {} {} {}",
            kind(lang, &entry.kind),
            reason(lang, &entry.reason),
            state(lang, entry.decision),
            decision(lang, entry.decision),
            lang.t(source),
        );
    }
    result
}

pub(super) fn filename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Keep both the component stem and extension when a virtual row is narrow.
pub(crate) fn shorten(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.into();
    }
    let tail = (limit / 3).clamp(2, 12);
    let prefix = value
        .chars()
        .take(limit.saturating_sub(tail + 1))
        .collect::<String>();
    let suffix = value
        .chars()
        .rev()
        .take(tail)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<String>();
    format!("{prefix}…{suffix}")
}

pub(super) fn size(lang: Lang, value: Option<u64>) -> String {
    let Some(n) = value else { return "—".into() };
    let (unit, divisor) = match n {
        0..=1023 => return format!("{n}{}", lang.t("studio_unit_byte")),
        1024..=1_048_575 => ("KiB", 1024.),
        1_048_576..=1_073_741_823 => ("MiB", 1_048_576.),
        _ => ("GiB", 1_073_741_824.),
    };
    let value = n as f64 / divisor;
    let digits = if value >= 100. {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    format!(
        "{} {unit}",
        digits.replace('.', lang.t("studio_decimal_separator"))
    )
}
