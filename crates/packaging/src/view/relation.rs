//! What happens when one package is installed over another. The answer comes
//! from the tables alone, and doubts about it are listed as notes.
use super::{
    actions::{SET_PROPERTY, TYPE_MASK},
    compare::Pair,
    condition::{Defaults, Known},
    contents::{Contents, Item, SectionId, Value},
    read::{Cell, Package, Row},
    treatment::treated,
    upgrade::{EXECUTE, LANGUAGES_EXCLUDED, MAX_INCLUSIVE, MIN_INCLUSIVE, scheduled},
};
use serde::Serialize;
use std::collections::HashSet;

pub(super) const WINDOW: &str = "InstallUISequence";
pub(super) const LAUNCH: &str = "LaunchConditions";

/// What happens when the second package is installed over the first one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The same file.
    Identical,
    /// Windows finds the old version and removes it.
    Replaces,
    /// The new package finds the old version and is written to stop.
    Refuses,
    /// The new package only learns that the old version is present.
    Detects,
    /// Same product code: Windows refuses unless asked for a minor update.
    SameProduct,
    /// Same package code: Windows takes both files for one package.
    SamePackage,
    /// Nothing in the new package finds the old one.
    SideBySide,
    /// The version of the old package cannot be read.
    Undetermined,
}

impl Outcome {
    pub const ALL: [Self; 8] = [
        Self::Identical,
        Self::Replaces,
        Self::Refuses,
        Self::Detects,
        Self::SameProduct,
        Self::SamePackage,
        Self::SideBySide,
        Self::Undetermined,
    ];
    pub fn code(self) -> &'static str {
        match self {
            Self::Identical => "identical",
            Self::Replaces => "replaces",
            Self::Refuses => "refuses",
            Self::Detects => "detects",
            Self::SameProduct => "same_product",
            Self::SamePackage => "same_package",
            Self::SideBySide => "side_by_side",
            Self::Undetermined => "undetermined",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Note {
    /// One is for the user, the other for the computer. Windows does not
    /// find an old version installed in the other way.
    ScopeDiffers,
    /// The scope is chosen during setup, and both must be installed alike.
    ScopeChosen,
    PlatformDiffers,
    /// Versions differ only in the fourth number, which Windows ignores.
    FourthNumber,
    OlderVersion,
    SameVersion,
    /// The version is not three or four numbers.
    UnreadableVersion,
    /// The rule matches, but the old version is never removed.
    RemovalMissing,
    RemovalConditional,
    /// Only the listed features of the old version are removed.
    RemovalPartial,
    /// A first installation does not search for old versions.
    SearchMissing,
    /// A silent installation does not search, or searches too late.
    SearchOnlyInWindow,
    /// The computer decides whether the search runs.
    SearchConditional,
    /// A check reads the result of the search together with values that only
    /// the computer knows.
    StopPossible,
    /// The new package stops only when its window is shown.
    StopInWindow,
    /// The new package stops only when no window is shown.
    StopWithoutWindow,
    /// The window does not hand the result of its search over to the
    /// installation, because the name of the property has small letters.
    PrivateResult,
    /// The same can happen to users without administrator rights, because
    /// `SecureCustomProperties` does not list the property.
    UnlistedResult,
    /// Files with a lower version than before may stay old or disappear.
    LowerFileVersions,
    /// The product codes differ, but the package codes do not.
    PackageCodeReused,
}

impl Note {
    pub const ALL: [Self; 20] = [
        Self::ScopeDiffers,
        Self::ScopeChosen,
        Self::PlatformDiffers,
        Self::FourthNumber,
        Self::OlderVersion,
        Self::SameVersion,
        Self::UnreadableVersion,
        Self::RemovalMissing,
        Self::RemovalConditional,
        Self::RemovalPartial,
        Self::SearchMissing,
        Self::SearchOnlyInWindow,
        Self::SearchConditional,
        Self::StopPossible,
        Self::StopInWindow,
        Self::StopWithoutWindow,
        Self::PrivateResult,
        Self::UnlistedResult,
        Self::LowerFileVersions,
        Self::PackageCodeReused,
    ];
    pub fn code(self) -> &'static str {
        match self {
            Self::ScopeDiffers => "scope_differs",
            Self::ScopeChosen => "scope_chosen",
            Self::PlatformDiffers => "platform_differs",
            Self::FourthNumber => "fourth_number",
            Self::OlderVersion => "older_version",
            Self::SameVersion => "same_version",
            Self::UnreadableVersion => "unreadable_version",
            Self::RemovalMissing => "removal_missing",
            Self::RemovalConditional => "removal_conditional",
            Self::RemovalPartial => "removal_partial",
            Self::SearchMissing => "search_missing",
            Self::SearchOnlyInWindow => "search_only_in_window",
            Self::SearchConditional => "search_conditional",
            Self::StopPossible => "stop_possible",
            Self::StopInWindow => "stop_in_window",
            Self::StopWithoutWindow => "stop_without_window",
            Self::PrivateResult => "private_result",
            Self::UnlistedResult => "unlisted_result",
            Self::LowerFileVersions => "lower_file_versions",
            Self::PackageCodeReused => "package_code_reused",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Relation {
    pub outcome: Outcome,
    pub notes: Vec<Note>,
    /// Paths of files whose version goes down.
    pub lower_files: Vec<String>,
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.trim().split('.').map(|n| n.parse().ok()).collect()
}

/// Windows Installer compares the first three numbers.
fn product_version(version: &str) -> Option<[u32; 3]> {
    let numbers = numbers(version)?;
    let at = |i| numbers.get(i).copied().unwrap_or(0);
    (numbers.len() <= 4).then(|| [at(0), at(1), at(2)])
}

fn matches(row: Row, version: [u32; 3], language: &str) -> bool {
    let bits = row.bits("Attributes");
    let bound = |column| match row.text(column) {
        "" => Some(None),
        text => product_version(text).map(Some),
    };
    let (Some(low), Some(high)) = (bound("VersionMin"), bound("VersionMax")) else {
        return false;
    };
    let above =
        low.is_none_or(|low| version > low || (version == low && bits & MIN_INCLUSIVE != 0));
    let below =
        high.is_none_or(|high| version < high || (version == high && bits & MAX_INCLUSIVE != 0));
    let listed = match row.text("Language") {
        "" => true,
        list => {
            let listed = list.split(',').any(|item| item.trim() == language.trim());
            listed != (bits & LANGUAGES_EXCLUDED != 0)
        }
    };
    above && below && listed
}

/// Who a package is installed for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    User,
    Computer,
    /// The user, an action or the command line decides.
    Chosen,
}

fn scope(package: &Package) -> Scope {
    const SCOPE: &str = "ALLUSERS";
    let assigned: HashSet<_> = package
        .rows("CustomAction")
        .filter(|row| row.bits("Type") & TYPE_MASK == SET_PROPERTY && row.text("Source") == SCOPE)
        .map(|row| row.text("Action"))
        .collect();
    let mut steps = [EXECUTE, WINDOW].into_iter().flat_map(|t| package.rows(t));
    let defaults = Defaults::new(package);
    let runs = |row: Row| {
        let known = defaults.holds(row.text("Condition"), |name| defaults.get(name));
        scheduled(row).is_some() && known != Some(false)
    };
    if steps.any(|row| assigned.contains(row.text("Action")) && runs(row)) {
        return Scope::Chosen;
    }
    let shown = ["Control", "CheckBox", "RadioButton", "ComboBox", "ListBox"];
    let mut shown = shown.into_iter().flat_map(|table| package.rows(table));
    let mut events = package.rows("ControlEvent");
    if shown.any(|row| row.text("Property") == SCOPE)
        || events.any(|row| row.text("Event") == format!("[{SCOPE}]"))
    {
        return Scope::Chosen;
    }
    match package.property(SCOPE) {
        None | Some(Cell::Null) => Scope::User,
        Some(Cell::Text(value)) if &**value == "1" => Scope::Computer,
        _ => Scope::Chosen,
    }
}

pub(super) fn relation(old: &Contents, new: &Contents, files: &[Pair]) -> Relation {
    let (a, b) = (&old.package, &new.package);
    if a.sha256 == b.sha256 {
        return Relation {
            outcome: Outcome::Identical,
            notes: vec![],
            lower_files: vec![],
        };
    }
    let same = |x: &str, y: &str| !x.is_empty() && x.eq_ignore_ascii_case(y);
    let code = |p: &Package| p.summary.package_code.clone().unwrap_or_default();
    let same_package = same(&code(a), &code(b));
    let same_product = same(
        a.property_text("ProductCode"),
        b.property_text("ProductCode"),
    );
    let mut notes = differences(a, b);
    let outcome = if same_product && same_package {
        Outcome::SamePackage
    } else if same_product {
        Outcome::SameProduct
    } else {
        if same_package {
            notes.push(Note::PackageCodeReused);
        }
        search(a, b, &mut notes)
    };
    let written = match outcome {
        Outcome::Replaces => written(b),
        _ => Written::Usual,
    };
    let lower_files = lower_files(old, new, files, written);
    let kept = matches!(outcome, Outcome::Replaces | Outcome::SameProduct);
    if kept && !lower_files.is_empty() {
        notes.push(Note::LowerFileVersions);
    }
    Relation {
        outcome,
        notes,
        lower_files,
    }
}

/// Which files Windows writes over existing ones.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Written {
    /// Those with a higher version.
    Usual,
    /// Those with another version.
    Different,
    All,
}

fn written(package: &Package) -> Written {
    match Defaults::new(package).get("REINSTALLMODE") {
        Known::Text(mode) if mode.contains(['a', 'A']) => Written::All,
        Known::Text(mode) if mode.contains(['d', 'D']) => Written::Different,
        _ => Written::Usual,
    }
}

fn differences(a: &Package, b: &Package) -> Vec<Note> {
    let mut notes = vec![];
    if let (Scope::User, Scope::Computer) | (Scope::Computer, Scope::User) = (scope(a), scope(b)) {
        notes.push(Note::ScopeDiffers);
    }
    // A package without a platform is for 32-bit Windows.
    let platform = |p: &Package| p.summary.platform.clone().unwrap_or("Intel".into());
    if platform(a) != platform(b) {
        notes.push(Note::PlatformDiffers);
    }
    let versions = [a, b].map(|p| p.property_text("ProductVersion"));
    match versions.map(product_version) {
        [Some(before), Some(after)] if after < before => notes.push(Note::OlderVersion),
        [Some(before), Some(after)] if after == before => {
            let [x, y] = versions.map(|v| numbers(v).and_then(|n| n.get(3).copied()).unwrap_or(0));
            notes.push(if x == y {
                Note::SameVersion
            } else {
                Note::FourthNumber
            });
        }
        [Some(_), Some(_)] => {}
        _ => notes.push(Note::UnreadableVersion),
    }
    notes
}

fn search(a: &Package, b: &Package, notes: &mut Vec<Note>) -> Outcome {
    let code = a.property_text("UpgradeCode");
    let language = a.property_text("ProductLanguage");
    let related: Vec<_> = b
        .rows("Upgrade")
        .filter(|row| !code.is_empty() && row.text("UpgradeCode").eq_ignore_ascii_case(code))
        .collect();
    if related.is_empty() {
        return Outcome::SideBySide;
    }
    let Some(version) = product_version(a.property_text("ProductVersion")) else {
        return Outcome::Undetermined;
    };
    let mut found = related;
    found.retain(|row| matches(*row, version, language));
    if found.is_empty() {
        return Outcome::SideBySide;
    }
    match (scope(a), scope(b)) {
        // Windows searches only among the products of the same scope.
        (Scope::User, Scope::Computer) | (Scope::Computer, Scope::User) => {
            return Outcome::SideBySide;
        }
        (Scope::Chosen, _) | (_, Scope::Chosen) => notes.push(Note::ScopeChosen),
        _ => {}
    }
    treated(b, &found, notes)
}

/// Windows keeps an installed file when its version is higher, and also when
/// the new file has no version at all.
fn lower_files(old: &Contents, new: &Contents, files: &[Pair], written: Written) -> Vec<String> {
    let [before, after] = [old, new].map(|contents| contents.section(SectionId::Files));
    let both = files
        .iter()
        .filter_map(|pair| Some((before.get(pair.before?)?, after.get(pair.after?)?)));
    let mut lower: Vec<_> = both
        .filter(|(a, b)| a.kind == "install" && b.kind == "install" && a.identity == b.identity)
        .filter(|(_, b)| !b.facts.iter().any(|f| f.label.code() == "version_of"))
        .filter(|(a, b)| {
            let new = file_version(b);
            let stays = match written {
                Written::Usual => true,
                Written::Different => new.is_none(),
                Written::All => false,
            };
            stays && file_version(a).is_some_and(|old| new.is_none_or(|new| new < old))
        })
        .map(|(_, b)| match &b.title {
            Value::Text(text) => text.to_string(),
            _ => b.identity.clone(),
        })
        .collect();
    lower.sort();
    lower
}

/// Missing numbers are zeros.
fn file_version(item: &Item) -> Option<[u32; 4]> {
    let fact = item.facts.iter().find(|f| f.label.code() == "version")?;
    let Value::Text(text) = &fact.value else {
        return None;
    };
    let numbers = numbers(text)?;
    let at = |i| numbers.get(i).copied().unwrap_or(0);
    Some([at(0), at(1), at(2), at(3)])
}
