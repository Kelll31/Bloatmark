//! Names of everything found in a package, for the window and the report.
use bloatmark_i18n::Lang;
use bloatmark_packaging::{
    view::{Change, Item, Label, Note, Outcome, ReadError, Relation, SectionId, State, Value},
    visible,
};
use time::OffsetDateTime;

/// Longer values are cut when shown. They are always compared in full.
const MAX_SHOWN: usize = 2000;

fn coded(lang: Lang, group: &str, code: &str) -> &'static str {
    lang.t(&format!("msi_{group}_{code}"))
}

/// Length of the part around a difference, and of what stands before it.
const EXCERPT: usize = 200;
const LEAD: usize = 40;

/// Groups of three digits, separated by a space that does not break.
pub fn grouped(n: impl ToString) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() * 2);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(digit);
    }
    out
}

/// Text from a package on one line, without characters that hide or reorder
/// what follows them.
pub fn safe(lang: Lang, text: &str) -> String {
    let mut chars = text.char_indices();
    let end = chars.nth(MAX_SHOWN).map_or(text.len(), |(at, _)| at);
    let line = text[..end].replace("\r\n", "\n").replace('\t', " ");
    let mut out = line
        .split('\n')
        .map(visible)
        .collect::<Vec<_>>()
        .join(" ↵ ");
    if end < text.len() {
        let left = grouped(text[end..].chars().count());
        let left = lang.render("msi_clipped", &[("count", &left)]);
        out.push_str(&format!("… ({left})"));
    }
    out
}

pub fn label(lang: Lang, label: &Label) -> String {
    match label {
        Label::Code(code) => coded(lang, "fact", code).into(),
        Label::Name(name) => safe(lang, name),
    }
}

pub fn value(lang: Lang, value: &Value) -> String {
    match value {
        Value::Text(text) => safe(lang, text),
        Value::Code(code) => coded(lang, "value", code).into(),
        Value::Codes(codes) => {
            let names = codes.iter().map(|code| coded(lang, "value", code));
            names.collect::<Vec<_>>().join(", ")
        }
        Value::Bytes(n) => lang.render("msi_bytes", &[("count", &grouped(n))]),
        Value::Time(seconds) => moment(*seconds),
        Value::Secret(_) => coded(lang, "value", "secret").into(),
    }
}

fn moment(seconds: i64) -> String {
    let Ok(time) = OffsetDateTime::from_unix_timestamp(seconds) else {
        return seconds.to_string();
    };
    let (year, month, day) = time.to_calendar_date();
    let (hour, minute, second) = time.to_hms();
    let month = u8::from(month);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// The page shows neither what follows the longest part of a text nor the
/// spaces around it.
fn alike(old: &str, new: &str, shown: (&str, &str)) -> bool {
    let same = old.chars().zip(new.chars()).take_while(|(a, b)| a == b);
    shown.0.trim() == shown.1.trim() || same.count() >= MAX_SHOWN
}

/// Parts of two texts that look the same on the page, from shortly before
/// the first difference. Characters without a picture become escapes.
fn excerpts(old: &str, new: &str) -> (String, String) {
    let same = old.chars().zip(new.chars()).take_while(|(a, b)| a == b);
    let start = same.count().saturating_sub(LEAD);
    let part = |text: &str, slashes: bool| {
        let inner = text.len() - text.trim_start().len()..text.trim_end().len();
        let outer = |at: usize| !inner.contains(&at);
        let mut chars = text.char_indices().skip(start);
        let mut out = String::from(if start > 0 { "…" } else { "" });
        for (at, c) in chars.by_ref().take(EXCERPT) {
            match c {
                '\t' => out.push_str("\\t"),
                '\r' => out.push_str("\\r"),
                '\n' => out.push_str("\\n"),
                '\\' if slashes => out.push_str("\\\\"),
                // Nobody sees a space at the end of a line.
                c if outer(at) && c.is_whitespace() => out.extend(c.escape_unicode()),
                c => out.push(c),
            }
        }
        if chars.next().is_some() {
            out.push('…');
        }
        visible(&out)
    };
    let shown = (part(old, false), part(new, false));
    if shown.0 != shown.1 {
        return shown;
    }
    // One text spells the escape of a character that the other one holds.
    (part(old, true), part(new, true))
}

/// Both sides of a change. Different values must not look equal.
pub fn sides(lang: Lang, change: &Change) -> (Option<String>, Option<String>) {
    if let (Some(Value::Secret(_)), Some(Value::Secret(_))) = (&change.before, &change.after) {
        let shown = |code| Some(coded(lang, "value", code).to_owned());
        return (shown("secret"), shown("secret_other"));
    }
    let shown = |side: &Option<Value>| {
        side.as_ref().map(|side| match (side, change.label.code()) {
            (Value::Code(code), "kind") => coded(lang, "kind", code).into(),
            (side, _) => value(lang, side),
        })
    };
    let sides = (shown(&change.before), shown(&change.after));
    match (&change.before, &change.after) {
        (Some(Value::Text(old)), Some(Value::Text(new)))
            if alike(
                old,
                new,
                (
                    sides.0.as_deref().unwrap_or_default(),
                    sides.1.as_deref().unwrap_or_default(),
                ),
            ) =>
        {
            let (old, new) = excerpts(old, new);
            (Some(old), Some(new))
        }
        _ => sides,
    }
}

pub fn title(lang: Lang, item: &Item) -> String {
    value(lang, &item.title)
}

pub fn kind(lang: Lang, item: &Item) -> &'static str {
    coded(lang, "kind", item.kind)
}

pub fn section(lang: Lang, id: SectionId) -> &'static str {
    coded(lang, "section", id.code())
}

pub fn state(lang: Lang, state: State) -> &'static str {
    coded(lang, "state", state.code())
}

pub fn source(lang: Lang, item: &Item) -> String {
    let (table, key) = (safe(lang, &item.source.table), safe(lang, &item.source.key));
    if key.is_empty() {
        return table;
    }
    lang.render("msi_source_row", &[("table", &table), ("key", &key)])
}

pub fn outcome(lang: Lang, outcome: Outcome) -> (&'static str, &'static str) {
    let code = outcome.code();
    let text = format!("{code}_text");
    (coded(lang, "outcome", code), coded(lang, "outcome", &text))
}

pub fn note(lang: Lang, note: Note, relation: &Relation) -> String {
    let count = grouped(relation.lower_files.len());
    lang.render(&format!("msi_note_{}", note.code()), &[("count", &count)])
}

pub fn error(lang: Lang, error: &ReadError) -> &'static str {
    let code = match error {
        ReadError::Io(_) => "io",
        ReadError::NotMsi => "not_msi",
        ReadError::NotPackage => "not_package",
        ReadError::TooLarge => "too_large",
        ReadError::Unsupported(_) => "unsupported",
        ReadError::Damaged(_) => "damaged",
    };
    coded(lang, "error", code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bloatmark_packaging::view::{FACTS, KINDS, VALUES};

    #[test]
    fn every_code_has_a_name_in_every_language() {
        for &lang in Lang::all() {
            for (group, codes) in [
                ("kind", &KINDS[..]),
                ("fact", &FACTS[..]),
                ("value", &VALUES[..]),
                ("value", &["secret", "secret_other"]),
            ] {
                for code in codes {
                    assert_ne!(coded(lang, group, code), "[missing]", "{group} {code}");
                }
            }
            for id in SectionId::ALL {
                assert_ne!(section(lang, id), "[missing]");
            }
            for state in State::ALL {
                assert_ne!(self::state(lang, state), "[missing]");
            }
            for found in Outcome::ALL {
                let (title, text) = outcome(lang, found);
                assert!(title != "[missing]" && text != "[missing]", "{found:?}");
            }
            let relation = Relation {
                outcome: Outcome::Replaces,
                notes: vec![],
                lower_files: vec![],
            };
            for found in Note::ALL {
                let text = note(lang, found, &relation);
                assert!(!text.contains("[missing]"), "{found:?}");
            }
        }
    }

    #[test]
    fn text_from_a_package_cannot_disguise_itself() {
        let shown = safe(Lang::En, "photo\u{202e}gpj.exe\r\nnext\tcell");
        assert_eq!(shown, "photo\\u{202e}gpj.exe ↵ next cell");
        let shown = safe(Lang::En, &"я".repeat(MAX_SHOWN + 1234));
        assert!(shown.ends_with("… (1\u{a0}234 more characters)"), "{shown}");
        assert_eq!(
            value(Lang::En, &Value::Bytes(1_234_567)),
            "1\u{a0}234\u{a0}567 bytes"
        );
        assert_eq!(value(Lang::En, &Value::Time(0)), "1970-01-01 00:00:00 UTC");
    }

    #[test]
    fn different_texts_do_not_look_equal() {
        let long = |end: &str| "x".repeat(MAX_SHOWN + 500) + end;
        for (old, new, parts) in [
            (long("A"), long("B"), ["xA", "xB"]),
            (long("A"), long("inserted A"), ["xA", "xinserted A"]),
            (long(""), long("tail"), ["x", "xtail"]),
            ("a".into(), "a ".into(), ["a", "a\\u{20}"]),
            ("  a".into(), "a".into(), ["\\u{20}\\u{20}a", "a"]),
            ("a\u{a0}".into(), "a".into(), ["a\\u{a0}", "a"]),
            ("a\tb".into(), "a b".into(), ["a\\tb", "a b"]),
            ("a\r\nb".into(), "a\nb".into(), ["a\\r\\nb", "a\\nb"]),
            (
                "a\u{202e}".into(),
                "a\\u{202e}".into(),
                ["a\\u{202e}", "a\\\\u{202e}"],
            ),
        ] {
            let side = |text: &String| Some(Value::Text(text.as_str().into()));
            let change = Change {
                label: Label::Code("value"),
                before: side(&old),
                after: side(&new),
            };
            let (old, new) = sides(Lang::En, &change);
            let (old, new) = (old.unwrap(), new.unwrap());
            assert!(
                old.ends_with(parts[0]) && new.ends_with(parts[1]),
                "{old} {new}"
            );
            assert_ne!(old, new);
        }
    }

    #[test]
    fn two_hidden_values_do_not_look_equal() {
        let hidden = |text: &str| Some(Value::Secret(text.into()));
        let change = Change {
            label: Label::Code("value"),
            before: hidden("one"),
            after: hidden("two"),
        };
        let (before, after) = sides(Lang::En, &change);
        assert_ne!(before, after);
        assert!(!format!("{before:?}{after:?}").contains("two"));
    }
}
