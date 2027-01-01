//! Why Windows Installer stopped, from its log.

const MAX_REASONS: usize = 6;
const MAX_LENGTH: usize = 400;

/// The log is UTF-16 with a mark at the beginning, or single bytes.
pub(super) fn decode(bytes: &[u8]) -> String {
    match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(wide) => {
            let (units, _) = wide.as_chunks::<2>();
            let units: Vec<_> = units.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
            String::from_utf16_lossy(&units)
        }
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// The name in `Action ended 12:00:00: Name. Return value 3.`
fn failed_action(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("Action ended ")?;
    let rest = rest.strip_suffix("Return value 3.")?.trim_end();
    let (_, name) = rest.split_once(": ")?;
    Some(name.trim_end_matches('.'))
}

/// `Error 1721. There is a problem…` at the beginning or after the thread.
fn error(line: &str) -> Option<&str> {
    let at = line.find("Error ")?;
    let before = &line[..at];
    let number: String = line[at + 6..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let after = &line[at + 6 + number.len()..];
    let alone = before.is_empty() || before.ends_with("-- ") || before.ends_with("]: ");
    (number.len() >= 4 && after.starts_with(['.', ':']) && alone).then_some(&line[at..])
}

/// `Product: Name -- message`, which Windows also writes into its event log.
fn message(line: &str) -> Option<&str> {
    let at = line.find("Product: ")?;
    let (_, text) = line[at..].split_once(" -- ")?;
    let routine = ["Installation ", "Removal ", "Configuration "];
    (!routine.iter().any(|start| text.starts_with(start))).then_some(text)
}

fn custom_action(line: &str) -> Option<&str> {
    let at = line.find("CustomAction ")?;
    line[at..]
        .contains("returned actual error code")
        .then_some(&line[at..])
}

/// The first of each kind tells most, and the rest are its consequences.
pub(super) fn reasons(log: &str) -> Vec<String> {
    let mut found: Vec<String> = vec![];
    for line in log.lines().map(str::trim) {
        let reason = error(line)
            .or_else(|| message(line))
            .or_else(|| custom_action(line))
            .or_else(|| failed_action(line));
        let Some(reason) = reason else { continue };
        let reason: String = reason.chars().take(MAX_LENGTH).collect();
        let known = found
            .iter()
            .any(|known| known.contains(&reason) || reason.contains(known.as_str()));
        if !known {
            found.push(reason);
        }
        if found.len() == MAX_REASONS {
            break;
        }
    }
    found
}
