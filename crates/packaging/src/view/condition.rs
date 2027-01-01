//! Conditions of Windows Installer, as far as the tables alone can answer
//! them. A value that only the computer knows makes the answer unknown.
use super::{
    actions::{SET_PROPERTY, TYPE_MASK, runs_code},
    read::{self, Package},
};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
};

/// Nested parentheses. Real conditions use a few.
const MAX_DEPTH: usize = 64;
/// Length of all evaluated conditions of a package. One long condition can
/// be shared by thousands of actions.
const MAX_WORK: usize = 1024 * 1024;
/// Longer values are not compared.
const MAX_VALUE: usize = 1024;

/// What is known about a value when setup starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Known<'a> {
    Text(&'a str),
    /// Not empty, but what it holds is not known.
    Filled,
    Unknown,
}

const EMPTY: Known<'static> = Known::Text("");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Compare {
    Equal,
    Different,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    /// Text inside, at the start or at the end of another text.
    Part,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token<'a> {
    Open,
    Close,
    Not,
    Join(Join),
    Compare(Compare, bool),
    Name(&'a str),
    /// State of a feature or a component, or a variable of the system.
    State,
    Text(&'a str),
    Number(i32, &'a str),
}

/// From the weakest to the strongest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    Implies,
    Same,
    Either,
    Or,
    And,
}

const JOINS: [Join; 5] = [Join::Implies, Join::Same, Join::Either, Join::Or, Join::And];

fn word(text: &str) -> Token<'_> {
    let is = |name: &str| text.eq_ignore_ascii_case(name);
    let joins = [
        ("AND", Join::And),
        ("OR", Join::Or),
        ("XOR", Join::Either),
        ("EQV", Join::Same),
        ("IMP", Join::Implies),
    ];
    if is("NOT") {
        return Token::Not;
    }
    if let Some((_, join)) = joins.iter().find(|(name, _)| is(name)) {
        return Token::Join(*join);
    }
    text.parse()
        .map_or(Token::Name(text), |n| Token::Number(n, text))
}

/// `None` for a text that is not a condition.
fn tokens(text: &str) -> Option<Vec<Token<'_>>> {
    const SIGNS: [(&str, Compare); 9] = [
        ("<>", Compare::Different),
        ("<=", Compare::LessOrEqual),
        (">=", Compare::GreaterOrEqual),
        ("><", Compare::Part),
        ("<<", Compare::Part),
        (">>", Compare::Part),
        ("=", Compare::Equal),
        ("<", Compare::Less),
        (">", Compare::Greater),
    ];
    let name = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let end = |text: &str| text.find(|c| !name(c)).unwrap_or(text.len());
    let mut out = vec![];
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let (token, used) = match first {
            '(' => (Token::Open, 1),
            ')' => (Token::Close, 1),
            '"' => {
                let inside = &rest[1..1 + rest[1..].find('"')?];
                (Token::Text(inside), inside.len() + 2)
            }
            '%' | '$' | '?' | '&' | '!' => {
                let used = end(&rest[1..]);
                (used > 0).then_some((Token::State, used + 1))?
            }
            '-' => {
                let used = 1 + end(&rest[1..]);
                let text = &rest[..used];
                (Token::Number(text.parse().ok()?, text), used)
            }
            c if name(c) => {
                let used = end(rest);
                (word(&rest[..used]), used)
            }
            _ => {
                let plain = rest.strip_prefix('~');
                let signs = plain.unwrap_or(rest);
                let (sign, compare) = SIGNS.iter().find(|(sign, _)| signs.starts_with(sign))?;
                let used = rest.len() - signs.len() + sign.len();
                (Token::Compare(*compare, plain.is_some()), used)
            }
        };
        out.push(token);
        rest = rest[used..].trim_start();
    }
    Some(out)
}

struct Parser<'a, F> {
    tokens: Vec<Token<'a>>,
    at: usize,
    depth: usize,
    value: F,
}

/// The outer level is a broken condition, the inner one an unknown answer.
type Answer = Option<Option<bool>>;

impl<'a, F: Fn(&str) -> Known<'a>> Parser<'a, F> {
    fn next(&mut self) -> Option<Token<'a>> {
        let token = self.tokens.get(self.at).copied();
        self.at += 1;
        token
    }

    fn accepts(&mut self, token: Token<'a>) -> bool {
        let found = self.tokens.get(self.at) == Some(&token);
        self.at += usize::from(found);
        found
    }

    fn joined(&mut self, level: usize) -> Answer {
        let Some(join) = JOINS.get(level) else {
            return self.term();
        };
        let mut left = self.joined(level + 1)?;
        while self.accepts(Token::Join(*join)) {
            let right = self.joined(level + 1)?;
            left = match join {
                Join::And => and(left, right),
                Join::Or => or(left, right),
                Join::Implies => or(left.map(|v| !v), right),
                Join::Either => left.zip(right).map(|(a, b)| a != b),
                Join::Same => left.zip(right).map(|(a, b)| a == b),
            };
        }
        Some(left)
    }

    fn term(&mut self) -> Answer {
        let mut negated = false;
        while self.accepts(Token::Not) {
            negated = !negated;
        }
        let found = if self.accepts(Token::Open) {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return None;
            }
            let found = self.joined(0)?;
            self.depth -= 1;
            self.accepts(Token::Close).then_some(found)?
        } else {
            self.comparison()?
        };
        Some(found.map(|found| found != negated))
    }

    fn comparison(&mut self) -> Answer {
        let left = self.next()?;
        let a = self.known(left)?;
        let Some(Token::Compare(compare, any_case)) = self.tokens.get(self.at).copied() else {
            return Some(match (left, a) {
                (Token::Number(n, _), _) => Some(n != 0),
                (_, Known::Text(text)) => Some(!text.is_empty()),
                (_, Known::Filled) => Some(true),
                (_, Known::Unknown) => None,
            });
        };
        self.at += 1;
        let right = self.next()?;
        let b = self.known(right)?;
        let number = match (left, right) {
            (Token::Number(n, _), _) => Some((n, b, true)),
            (_, Token::Number(n, _)) => Some((n, a, false)),
            _ => None,
        };
        Some(match number {
            Some((n, other, first)) => numbers(n, other, first, compare),
            None => texts(a, b, compare, any_case),
        })
    }

    fn known(&self, token: Token<'a>) -> Option<Known<'a>> {
        Some(match token {
            Token::Name(name) => (self.value)(name),
            Token::Text(text) | Token::Number(_, text) => Known::Text(text),
            Token::State => Known::Unknown,
            _ => return None,
        })
    }
}

fn and(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

fn or(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    and(a.map(|v| !v), b.map(|v| !v)).map(|v| !v)
}

/// A text that is not a number differs from every number.
fn numbers(n: i32, other: Known, first: bool, compare: Compare) -> Option<bool> {
    let Known::Text(text) = other else {
        return None;
    };
    if text.len() > MAX_VALUE {
        return None;
    }
    let Ok(other) = text.trim().parse::<i32>() else {
        return Some(compare == Compare::Different);
    };
    let (a, b) = if first { (n, other) } else { (other, n) };
    match compare {
        Compare::Equal => Some(a == b),
        Compare::Different => Some(a != b),
        Compare::Less => Some(a < b),
        Compare::LessOrEqual => Some(a <= b),
        Compare::Greater => Some(a > b),
        Compare::GreaterOrEqual => Some(a >= b),
        Compare::Part => None,
    }
}

fn texts(a: Known, b: Known, compare: Compare, any_case: bool) -> Option<bool> {
    fn lower(text: &str) -> impl Iterator<Item = char> {
        text.chars().flat_map(char::to_lowercase)
    }
    let equal = match (a, b) {
        (Known::Text(a), Known::Text(b)) if a.len().max(b.len()) > MAX_VALUE => return None,
        (Known::Text(a), Known::Text(b)) if any_case => lower(a).eq(lower(b)),
        (Known::Text(a), Known::Text(b)) => a == b,
        (Known::Filled, Known::Text("")) | (Known::Text(""), Known::Filled) => false,
        _ => return None,
    };
    match compare {
        Compare::Equal => Some(equal),
        Compare::Different => Some(!equal),
        _ => None,
    }
}

/// `None` when the answer depends on something the values do not tell.
fn holds<'a>(text: &'a str, value: impl Fn(&str) -> Known<'a>) -> Option<bool> {
    let tokens = tokens(text)?;
    if tokens.is_empty() {
        return Some(true);
    }
    let mut parser = Parser {
        tokens,
        at: 0,
        depth: 0,
        value,
    };
    let found = parser.joined(0)?;
    (parser.at == parser.tokens.len()).then_some(found)?
}

/// Empty when the product is not installed yet.
const FIRST_INSTALL: [&str; 6] = [
    "Installed",
    "PATCH",
    "Preselected",
    "REMOVE",
    "RESUME",
    "UPGRADINGPRODUCTCODE",
];
const LEVEL: &str = "UILevel";
/// Values of `UILevel`.
pub(super) const WITH_WINDOW: &str = "5";
pub(super) const SILENT: &str = "2";

/// Set by Windows, unlike other names in capital letters.
const BY_WINDOWS: [&str; 10] = [
    "ACTION",
    "CLIENTPROCESSID",
    "COMPANYNAME",
    "DATABASE",
    "ORIGINALDATABASE",
    "PRIMARYFOLDER",
    "ROOTDRIVE",
    "SOURCEDIR",
    "TARGETDIR",
    "USERNAME",
];

/// Values of properties in a first installation without parameters.
pub(super) struct Defaults<'a> {
    values: HashMap<&'a str, &'a str>,
    /// Properties that the package looks up or assigns while it runs.
    assigned: HashSet<&'a str>,
    /// A library or a script can assign any property.
    runs_code: bool,
    level: Option<&'static str>,
    work: Cell<usize>,
}

impl<'a> Defaults<'a> {
    pub(super) fn new(package: &'a Package) -> Self {
        let actions = || package.rows("CustomAction");
        let set = actions().filter(|row| row.bits("Type") & TYPE_MASK == SET_PROPERTY);
        let hidden = |cell: &read::Cell| matches!(cell, read::Cell::Secret(_));
        let mut assigned: HashSet<_> = set.map(|row| row.text("Source")).collect();
        assigned.extend(package.rows("AppSearch").map(|row| row.text("Property")));
        let secret = package.rows("Property");
        let secret = secret.filter(|row| hidden(row.cell("Value")));
        assigned.extend(secret.map(|row| row.text("Property")));
        let values = package.rows("Property");
        Self {
            values: values
                .map(|row| (row.text("Property"), row.text("Value")))
                .collect(),
            assigned,
            runs_code: actions().any(|row| runs_code(row.bits("Type"))),
            level: None,
            work: Cell::new(0),
        }
    }

    /// The same values when setup shows its window, or none.
    pub(super) fn at_level(self, level: &'static str) -> Self {
        Self {
            level: Some(level),
            ..self
        }
    }

    /// `None` also when the conditions together are too long to evaluate.
    pub(super) fn holds(&self, text: &'a str, value: impl Fn(&str) -> Known<'a>) -> Option<bool> {
        self.work.set(self.work.get().saturating_add(text.len()));
        (self.work.get() <= MAX_WORK).then(|| holds(text, value))?
    }

    pub(super) fn get(&self, name: &str) -> Known<'a> {
        if FIRST_INSTALL.contains(&name) {
            return EMPTY;
        }
        if let (LEVEL, Some(level)) = (name, self.level) {
            return Known::Text(level);
        }
        if self.assigned.contains(name) {
            return Known::Unknown;
        }
        if let Some(value) = self.values.get(name) {
            return Known::Text(value);
        }
        // Only names in capital letters can come from the command line.
        let public = !name.chars().any(char::is_lowercase) && !BY_WINDOWS.contains(&name);
        if name == "ALLUSERS" || (public && !self.runs_code) {
            return EMPTY;
        }
        Known::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(name: &str) -> Known<'static> {
        match name {
            "ONE" => Known::Text("1"),
            "NAME" => Known::Text("Tool"),
            "FOUND" => Known::Filled,
            "NONE" => EMPTY,
            _ => Known::Unknown,
        }
    }

    #[test]
    fn conditions_follow_the_windows_installer_rules() {
        for (text, answer) in [
            ("", Some(true)),
            ("ONE", Some(true)),
            ("NOT NONE", Some(true)),
            ("NOT NOT NONE", Some(false)),
            ("0", Some(false)),
            ("1=1", Some(true)),
            ("-1 < 0", Some(true)),
            ("ONE=1", Some(true)),
            ("ONE = \"1\"", Some(true)),
            ("ONE >= 2", Some(false)),
            ("2 > ONE", Some(true)),
            ("NAME=1", Some(false)),
            ("NAME<>1", Some(true)),
            ("NAME=\"tool\"", Some(false)),
            ("NAME~=\"tool\"", Some(true)),
            ("FOUND=\"\"", Some(false)),
            ("FOUND<>\"\"", Some(true)),
            ("FOUND=\"{1}\"", None),
            // `And` binds stronger than `Or`.
            ("ONE OR ONE AND NONE", Some(true)),
            ("(ONE OR ONE) and NONE", Some(false)),
            ("NONE IMP ONE", Some(true)),
            ("ONE XOR ONE", Some(false)),
            ("ONE EQV NONE", Some(false)),
            // An unknown part matters only when it decides.
            ("VersionNT >= 600 AND NONE", Some(false)),
            ("VersionNT >= 600 OR ONE", Some(true)),
            ("VersionNT >= 600 AND ONE", None),
            ("&Feature=3 OR $Component>2", None),
            ("%PATH", None),
            // Not conditions.
            ("ONE ONE", None),
            ("(ONE", None),
            ("\"open", None),
            ("ONE # 1", None),
        ] {
            assert_eq!(holds(text, value), answer, "{text}");
        }
        // Longer than the values that are worth comparing.
        let long = |_: &str| Known::Text(Box::leak("A".repeat(MAX_VALUE + 1).into_boxed_str()));
        assert_eq!(holds("LEFT~=RIGHT", long), None);
        let deep = "(".repeat(100_000) + "ONE" + &")".repeat(100_000);
        assert_eq!(holds(deep.leak(), value), None);
    }
}
