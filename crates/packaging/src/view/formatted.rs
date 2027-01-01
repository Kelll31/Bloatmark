//! Texts with references in square brackets and optional parts in braces.

/// What stands in the place of one reference.
pub(super) enum Part {
    /// The value. It can be empty.
    Text(String),
    /// Known only during installation, but never empty.
    Filled,
    Unknown,
}

/// Replaces the references whose values are known, and leaves the others as
/// they are written. A part in braces loses them when all its references have
/// a value, and disappears when one of them is empty. `None` when the result
/// is longer than the limit.
pub(super) fn formatted<'t>(
    text: &'t str,
    limit: usize,
    mut value: impl FnMut(&'t str) -> Part,
) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, tail)) = opened(rest) {
        let left = limit.checked_sub(out.len())?;
        out.push_str(&plain(before, left, &mut value)?);
        // Everything between double braces is a comment.
        // Without its end no brace after it has a meaning.
        if let Some(tail) = tail.strip_prefix('{') {
            let Some((_, after)) = tail.split_once("}}") else {
                rest = &rest[before.len()..];
                break;
            };
            rest = after;
            continue;
        }
        let left = limit.checked_sub(out.len())?;
        let Some((inside, after)) = tail.split_once('}') else {
            // Nothing after it ends a part either.
            rest = &rest[before.len()..];
            break;
        };
        out.push_str(&optional(inside, left, &mut value)?);
        rest = after;
    }
    let left = limit.checked_sub(out.len())?;
    out.push_str(&plain(rest, left, &mut value)?);
    (out.len() <= limit).then_some(out)
}

/// Splits at an opening brace that is not written as `[\{]`. The part ends at
/// the first closing brace, whatever stands around it, and an opening one
/// inside is an ordinary character.
fn opened(text: &str) -> Option<(&str, &str)> {
    let mut found = text.match_indices('{').filter(|(at, _)| {
        let escaped = text[..*at].ends_with("[\\") && text[at + 1..].starts_with(']');
        !escaped
    });
    let (at, _) = found.next()?;
    Some((&text[..at], &text[at + 1..]))
}

fn optional<'t>(
    inside: &'t str,
    limit: usize,
    value: &mut impl FnMut(&'t str) -> Part,
) -> Option<String> {
    if inside.is_empty() {
        return Some(String::new());
    }
    let (mut references, mut empty, mut unknown) = (0, false, false);
    let mut noted = |name: &'t str| {
        let part = value(name);
        references += 1;
        match &part {
            Part::Text(text) => empty |= text.is_empty(),
            Part::Filled => {}
            Part::Unknown => unknown = true,
        }
        part
    };
    let text = plain(inside, limit, &mut noted)?;
    Some(if empty {
        String::new()
    } else if references == 0 || unknown {
        format!("{{{text}}}")
    } else {
        text
    })
}

/// A text without braces.
fn plain<'t>(
    text: &'t str,
    limit: usize,
    value: &mut impl FnMut(&'t str) -> Part,
) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once('[') {
        // `[\]]` is one character, so its name is longer than it seems.
        let name = match tail.strip_prefix("\\]]") {
            Some(after) => Some(("\\]", after)),
            None => tail.split_once(']'),
        };
        let Some((name, after)) = name else {
            break;
        };
        out.push_str(before);
        match value(name) {
            Part::Text(text) => out.push_str(&text),
            Part::Filled | Part::Unknown => out.extend(["[", name, "]"]),
        }
        rest = after;
        if out.len() > limit {
            return None;
        }
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn braces_hold_a_part_that_depends_on_its_references() {
        let value = |name: &str| match name {
            "ONE" => Part::Text("1".into()),
            "NONE" => Part::Text(String::new()),
            "FOUND" => Part::Filled,
            _ => Part::Unknown,
        };
        for (text, result) in [
            ("a[ONE]b[NONE]c[FOUND]d[X]", "a1bc[FOUND]d[X]"),
            ("{[ONE]x}y", "1xy"),
            ("{[NONE]x}y", "y"),
            ("{[NONE][X]}y", "y"),
            ("{[FOUND]x}y", "[FOUND]xy"),
            ("{[X]x}y", "{[X]x}y"),
            ("{}y", "y"),
            // Without a reference the braces are ordinary characters.
            ("{x}y", "{x}y"),
            ("{a{[ONE]}b", "a{1b"),
            ("{a{[NONE]}b", "b"),
            (
                "{\"a\":{\"b\":\"[ONE]\"},\"c\":1}",
                "\"a\":{\"b\":\"1\",\"c\":1}",
            ),
            ("[\\{]a[ONE][\\}]", "[\\{]a1[\\}]"),
            ("[\\]]x[ONE]", "[\\]]x1"),
            ("{[ONE]a[\\}]}y", "1a[\\]}y"),
            ("a{{[ONE]b}}c", "ac"),
            ("{{\"a\":\"[ONE]\"}}", ""),
            ("{{[ONE]} y}{[ONE]}", "{{1} y}{1}"),
            ("a}[ONE", "a}[ONE"),
            ("{[ONE}", "{[ONE}"),
        ] {
            assert_eq!(
                formatted(text, 100, value).as_deref(),
                Some(result),
                "{text}"
            );
        }
        assert_eq!(formatted("[ONE][ONE]", 1, value), None);
        assert_eq!(formatted("{[ONE][ONE]}", 1, value), None);
    }
}
