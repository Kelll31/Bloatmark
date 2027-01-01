//! Names of ordinary program files, as Windows stores and compares them.
//! Version 1 plans, captures and releases keep the ASCII grammar in `model`.
use serde::Serialize;
use std::{fmt, io};

const MAX_PART: usize = 200;
const MAX_TARGET: usize = 224;
const MAX_DEPTH: usize = 24;
/// `MAX_PATH` without its terminating zero.
const MAX_INSTALLED: usize = 259;
const INSTALL_ROOT: &str = "C:\\Program Files\\";

/// Why one path of an imported folder cannot be packaged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Reserved, invisible or otherwise ambiguous characters.
    Name,
    TooLong,
    /// Windows treats another path of the folder as the same one.
    Duplicate,
    /// Symbolic link, junction or special file.
    Link,
    TooLarge,
    /// Locked, protected or changed while it was read.
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejected {
    /// Path inside the chosen folder, separated by `/`.
    pub path: String,
    pub reason: Reason,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Name => "reserved or invisible characters in the name",
            Self::TooLong => "path is too long after installation",
            Self::Duplicate => "same path as another file on Windows",
            Self::Link => "link, junction or special file",
            Self::TooLarge => "file is larger than 128 MiB",
            Self::Unreadable => "file is locked or cannot be read",
        })
    }
}

pub(crate) fn describe(files: &[Rejected]) -> String {
    files.iter().fold(
        format!("{} item(s) cannot be packaged", files.len()),
        |text, file| format!("{text}\n  {}: {}", visible(&file.path), file.reason),
    )
}

/// A name as it can be shown safely. Characters that hide or reorder text
/// become escapes, so the operator sees why a name was refused.
pub fn visible(name: &str) -> String {
    escaped(name, |text, c| text.extend(c.escape_unicode()))
}

/// The same for a finished JSON document, which keeps its meaning.
pub fn visible_json(json: &str) -> String {
    escaped(json, |text, c| {
        if c == '\n' {
            return text.push(c);
        }
        for unit in c.encode_utf16(&mut [0; 2]) {
            text.push_str(&format!("\\u{unit:04x}"));
        }
    })
}

/// Writes a document without holding its text in memory. Hidden characters
/// become escapes, as in `visible_json`.
pub fn write_visible_json(
    out: impl io::Write,
    value: &impl Serialize,
    pretty: bool,
) -> serde_json::Result<()> {
    let out = Visible(out);
    match pretty {
        true => serde_json::to_writer_pretty(out, value),
        false => serde_json::to_writer(out, value),
    }
}

struct Visible<W>(W);

impl<W: io::Write> io::Write for Visible<W> {
    /// The serializer passes whole characters.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let text = std::str::from_utf8(bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        match text.is_ascii() && !text.contains(|c: char| c.is_ascii_control()) {
            true => self.0.write_all(bytes)?,
            false => self.0.write_all(visible_json(text).as_bytes())?,
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

fn escaped(name: &str, escape: impl Fn(&mut String, char)) -> String {
    let mut before = '\0';
    name.chars().fold(String::new(), |mut text, c| {
        let joins = JOINERS.contains(&c) && joined(before);
        before = c;
        if joins || (printable(c) && !unseen(c)) {
            text.push(c);
        } else {
            escape(&mut text, c);
        }
        text
    })
}

/// They shape letters of some languages and emoji, and mean nothing after
/// other letters.
const JOINERS: [char; 4] = ['\u{200c}', '\u{200d}', '\u{fe0e}', '\u{fe0f}'];

/// Arabic, Syriac, the scripts of South and Southeast Asia, Mongolian,
/// symbols and emoji.
fn joined(before: char) -> bool {
    matches!(
        before,
        '\u{600}'..='\u{8ff}'
            | '\u{900}'..='\u{dff}'
            | '\u{1000}'..='\u{109f}'
            | '\u{1780}'..='\u{18af}'
            | '\u{2190}'..='\u{2bff}'
            | '\u{fb50}'..='\u{fdff}'
            | '\u{fe0f}'
            | '\u{fe70}'..='\u{fefc}'
            | '\u{1f000}'..='\u{1faff}'
    )
}

/// Characters without a picture. A name may contain them, so they are only
/// made visible.
fn unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200d}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// Simple case folding close to the NTFS upcase table. It equals ASCII
/// lowercase for ASCII names, so version 1 component codes do not change.
pub(crate) fn fold(text: &str) -> String {
    fn single(mut mapped: impl Iterator<Item = char>, original: char) -> char {
        match (mapped.next(), mapped.next()) {
            (Some(c), None) => c,
            _ => original,
        }
    }
    text.chars()
        .map(|c| {
            let upper = single(c.to_uppercase(), c);
            let folded = single(upper.to_lowercase(), upper);
            // NTFS keeps letters such as the Turkish dotless i or the long s
            // apart from the ordinary letter that Unicode maps them to.
            if folded == c || single(folded.to_uppercase(), folded) == c {
                folded
            } else {
                c
            }
        })
        .collect()
}

/// Characters that hide or reorder what the operator reads and approves.
pub(crate) fn printable(c: char) -> bool {
    !(c.is_control()
        || matches!(
            c,
            '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
        )
        || (c as u32) & 0xfffe == 0xfffe
        || matches!(c, '\u{fdd0}'..='\u{fdef}'))
}

fn device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let mut tail = stem.chars().skip(3);
    matches!(
        stem.as_str(),
        "AUX" | "CON" | "PRN" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) || ((stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(tail.next(), Some('0'..='9' | '¹' | '²' | '³'))
        && tail.next().is_none())
}

/// The builder writes its own `F~00001.TXT` style short names.
fn generated_alias(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or_default().as_bytes();
    stem.len() == 7
        && b"DFSdfs".contains(&stem[0])
        && stem[1] == b'~'
        && stem[2..].iter().all(u8::is_ascii_hexdigit)
}

pub(crate) fn wide_part(part: &str) -> bool {
    !(part.is_empty()
        || part.encode_utf16().count() > MAX_PART
        || part.starts_with(' ')
        || part.ends_with(['.', ' '])
        || part.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || !part.chars().all(printable)
        || device(part)
        || generated_alias(part))
}

/// `None` when the path can be installed below the product folder.
pub(crate) fn problem(app_id: &str, target: &str) -> Option<Reason> {
    let relative = target.strip_prefix("app/").unwrap_or(target);
    let units = |text: &str| text.encode_utf16().count();
    if units(target) > MAX_TARGET
        || target.split('/').count() > MAX_DEPTH
        || target.split('/').any(|part| units(part) > MAX_PART)
        || INSTALL_ROOT.len() + units(app_id) + 1 + units(relative) > MAX_INSTALLED
    {
        Some(Reason::TooLong)
    } else if target.split('/').all(wide_part) {
        None
    } else {
        Some(Reason::Name)
    }
}

pub(crate) fn xml(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_program_names_are_accepted_and_ambiguous_ones_are_not() {
        for name in [
            "My App (x64)+.exe",
            "Справка по работе.txt",
            "日本語.txt",
            "naïve~1.txt",
            "[a];b=c,d.txt",
            ".config",
            "COM10.txt",
            "a%20b&c'd.txt",
        ] {
            assert!(wide_part(name), "{name}");
        }
        for name in [
            "",
            " a",
            "a ",
            "a.",
            "..",
            "a:b",
            "a\u{202e}b",
            "a\u{200e}b",
            "a\nb",
            "con",
            "nul .txt",
            "COM1.log",
            "lpt².txt",
            "F~0000a.TXT",
            "d~12345",
        ] {
            assert!(!wide_part(name), "{name:?}");
        }
        assert!(!wide_part(&"я".repeat(MAX_PART + 1)));
    }

    #[test]
    fn folding_matches_ascii_lowercase_and_unicode_case_pairs() {
        assert_eq!(fold("Bin/CEDAR-1.exe"), "bin/cedar-1.exe");
        assert_eq!(fold("ФАЙЛ"), fold("файл"));
        assert_eq!(fold("ß"), "ß");
        for (a, b) in [
            ("ı", "i"),
            ("ſ", "s"),
            ("ς", "σ"),
            ("ẞ", "ß"),
            ("\u{212a}", "k"),
        ] {
            assert_ne!(fold(a), fold(b), "{a}");
        }
        for (a, b) in [("Σ", "σ"), ("Ё", "ё"), ("Ñ", "ñ"), ("Ⅷ", "ⅷ")] {
            assert_eq!(fold(a), fold(b), "{a}");
        }
    }

    #[test]
    fn installed_length_counts_the_product_folder() {
        let id = "a".repeat(64);
        let fits = format!("app/{}", "x".repeat(MAX_INSTALLED - 17 - 65));
        assert_eq!(problem(&id, &fits), None);
        assert_eq!(problem(&id, &format!("{fits}x")), Some(Reason::TooLong));
    }

    #[test]
    fn refused_names_are_shown_with_their_hidden_characters() {
        assert_eq!(visible("отчёт (1).txt"), "отчёт (1).txt");
        assert_eq!(visible("a\u{202e}b\u{1b}[2J"), "a\\u{202e}b\\u{1b}[2J");
        assert_eq!(visible("to\u{200b}ol\u{ad}"), "to\\u{200b}ol\\u{ad}");
        assert_eq!(visible("a\u{200d}b"), "a\\u{200d}b");
        assert_eq!(visible("é\u{200d}ж\u{fe0f}"), "é\\u{200d}ж\\u{fe0f}");
        for hidden in ['\u{206a}', '\u{206f}', '\u{fff9}', '\u{1bca0}', '\u{1d173}'] {
            assert!(visible(&format!("a{hidden}")).is_ascii());
        }
        assert_eq!(visible("❤\u{fe0f}\u{200d}🔥"), "❤\u{fe0f}\u{200d}🔥");
        let json = serde_json::to_string_pretty(&["a\u{202e}b\u{e0041}"]).unwrap();
        let shown = visible_json(&json);
        assert!(shown.is_ascii(), "{shown}");
        let same: [String; 1] = serde_json::from_str(&shown).unwrap();
        assert_eq!(same[0], "a\u{202e}b\u{e0041}");
        let mut written = vec![];
        write_visible_json(&mut written, &["a\u{202e}b\u{e0041}"], true).unwrap();
        assert_eq!(String::from_utf8(written).unwrap(), shown);
        assert_eq!(
            visible("می\u{200c}خواهم ❤\u{fe0f}"),
            "می\u{200c}خواهم ❤\u{fe0f}"
        );
    }
}
