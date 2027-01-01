//! Product data and Start menu shortcuts of a version 2 plan.
//! Unfinished fields keep the plan readable and only block the build.
use crate::{Decision, Entry, Error, Plan, Result, model, names, portable};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

/// Windows Installer allows no more in ProductName.
const MAX_PRODUCT: usize = 63;
const MAX_NAME: usize = 100;
const MAX_ARGUMENTS: usize = 255;
const MAX_LINK: usize = 255;
/// Longest text field in bytes that a plan can hold.
pub const MAX_FIELD: usize = 1024;
pub const MAX_SHORTCUTS: usize = 32;
const MAX_ICON: u64 = 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Product {
    pub name: String,
    pub publisher: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub website: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub support: String,
    /// SHA-256 of an `.ico` file in the object store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Shortcut {
    pub name: String,
    /// Included program, `app/….exe`.
    pub target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub arguments: String,
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn label(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && units(text) <= max && text.chars().all(names::printable)
}

fn link(text: &str) -> bool {
    let Some(rest) = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
    else {
        return text.is_empty();
    };
    text.len() <= MAX_LINK
        && !rest.is_empty()
        && !rest.starts_with(['/', '?', '#', ':'])
        && rest
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"\"<>\\^`{|}".contains(&b))
}

/// Shortcut.Arguments is a Formatted column. Brackets would otherwise be
/// replaced with installer properties.
pub(crate) fn formatted(arguments: &str) -> String {
    arguments.chars().fold(String::new(), |mut out, c| {
        if matches!(c, '[' | ']' | '{' | '}') {
            out.push_str("[\\");
            out.push(c);
            out.push(']');
        } else {
            out.push(c);
        }
        out
    })
}

pub(crate) fn is_program(entry: &Entry) -> bool {
    entry.kind == "file" && names::fold(&entry.target).ends_with(".exe")
}

/// Windows file name for a shortcut that starts as the product name.
fn shortcut_name(product: &str) -> String {
    let safe: String = product
        .chars()
        .map(|c| {
            if names::wide_part(&c.to_string()) || c == ' ' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    safe.trim_matches([' ', '.']).to_owned()
}

/// A folder with exactly one program gets one editable suggestion.
pub(crate) fn suggest(product: &Product, entries: &[Entry]) -> Vec<Shortcut> {
    let mut programs = entries
        .iter()
        .filter(|e| is_program(e) && e.source_ref.is_some());
    match (programs.next(), programs.next()) {
        (Some(program), None) => vec![Shortcut {
            name: shortcut_name(&product.name),
            target: program.target.clone(),
            arguments: String::new(),
        }],
        _ => Vec::new(),
    }
}

/// Hard format limits. Everything an operator can still correct is a blocker.
pub(crate) fn validate(plan: &Plan) -> Result<()> {
    let bounded = |text: &String| text.len() <= MAX_FIELD;
    let valid = match (&plan.product, plan.schema_version) {
        (None, 1) => plan.shortcuts.is_empty(),
        (Some(p), 2) => {
            [&p.name, &p.publisher, &p.website, &p.support]
                .into_iter()
                .all(bounded)
                && p.icon.as_deref().is_none_or(model::valid_hash)
                && plan.shortcuts.len() <= MAX_SHORTCUTS
                && plan
                    .shortcuts
                    .iter()
                    .all(|s| [&s.name, &s.target, &s.arguments].into_iter().all(bounded))
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(Error::Invalid(
            "product data and shortcuts do not match the plan version or its limits".into(),
        ))
    }
}

type Problem = (&'static str, String);

fn product_problems(product: &Product) -> Vec<Problem> {
    let mut found = Vec::new();
    if !label(&product.name, MAX_PRODUCT) {
        found.push((
            "product_name",
            "Enter a printable product name of 1–63 characters".into(),
        ));
    }
    if !label(&product.publisher, MAX_NAME) {
        found.push((
            "product_publisher",
            "Enter a printable publisher name of 1–100 characters".into(),
        ));
    }
    for text in [&product.website, &product.support] {
        if !link(text) {
            found.push((
                "product_link",
                format!("Use a full http:// or https:// address in Latin characters: {text}"),
            ));
        }
    }
    found
}

fn shortcut_problems(plan: &Plan) -> Vec<Problem> {
    let programs: BTreeSet<_> = plan
        .entries
        .iter()
        .filter(|e| is_program(e) && e.decision == Decision::Include)
        .map(|e| e.target.as_str())
        .collect();
    let mut used = BTreeSet::new();
    let mut found = Vec::new();
    for item in &plan.shortcuts {
        // Windows adds the extension itself.
        let name = names::fold(&item.name);
        if !names::wide_part(&item.name)
            || name.ends_with(".lnk")
            || units(&item.name) > MAX_NAME
            || !used.insert(name)
        {
            found.push((
                "shortcut_name",
                format!("Use a unique Windows file name: {}", item.name),
            ));
        }
        if !programs.contains(item.target.as_str()) {
            found.push((
                "shortcut_target",
                format!("Choose an included program for {}", item.name),
            ));
        }
        if units(&formatted(&item.arguments)) > MAX_ARGUMENTS
            || !item.arguments.chars().all(names::printable)
        {
            found.push((
                "shortcut_arguments",
                format!("Arguments of {} are too long or unprintable", item.name),
            ));
        }
    }
    found
}

pub(crate) fn problems(plan: &Plan) -> Vec<Problem> {
    let Some(product) = &plan.product else {
        return Vec::new();
    };
    [product_problems(product), shortcut_problems(plan)].concat()
}

/// Structure of an icon file: every image lies inside the file and starts
/// with a PNG signature or a bitmap header.
fn valid_icon(data: &[u8]) -> bool {
    let word = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| {
        let bytes = data.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes) as usize)
    };
    let Some(count) = word(4).map(usize::from) else {
        return false;
    };
    word(0) == Some(0)
        && word(2) == Some(1)
        && (1..=64).contains(&count)
        && (0..count).all(|i| {
            let entry = 6 + i * 16;
            let (Some(size), Some(offset)) = (long(entry + 8), long(entry + 12)) else {
                return false;
            };
            offset >= 6 + count * 16
                && size > 0
                && offset
                    .checked_add(size)
                    .and_then(|end| data.get(offset..end))
                    .is_some_and(|image| {
                        image.starts_with(b"\x89PNG\r\n\x1a\n")
                            || image.starts_with(&40u32.to_le_bytes())
                    })
        })
}

/// Check an icon file and keep a copy in the object store. The digest goes
/// into [`Product::icon`].
pub fn store_icon(store: &Path, path: &Path) -> Result<String> {
    let data = portable::read_local(path, MAX_ICON)?;
    if !valid_icon(&data) {
        return Err(Error::Invalid(
            "choose a valid .ico file of up to 1 MiB".into(),
        ));
    }
    portable::ensure_dir(store)?;
    portable::put(store, &data)
}

pub(crate) fn checked_icon(data: Vec<u8>) -> Result<Vec<u8>> {
    if data.len() as u64 > MAX_ICON || !valid_icon(&data) {
        return Err(Error::Blocked("stored product icon is invalid".into()));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_plain_web_addresses() {
        for text in ["", "https://example.org", "http://example.org/a?b=1&c=2"] {
            assert!(link(text), "{text}");
        }
        for text in [
            "example.org",
            "https://",
            "https:///x",
            "file:///c:/x",
            "https://a b",
            "https://пример.рф",
        ] {
            assert!(!link(text), "{text}");
        }
        assert!(!link(&format!("https://{}", "a".repeat(MAX_LINK))));
    }

    #[test]
    fn suggested_shortcut_name_is_a_file_name() {
        assert_eq!(shortcut_name("Editor: draft/2."), "Editor- draft-2");
        assert!(names::wide_part(&shortcut_name("Мой редактор & Co")));
    }
}
