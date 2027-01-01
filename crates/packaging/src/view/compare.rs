//! Differences between two packages.
use super::{
    contents::{Contents, Fact, Item, Label, SectionId, Value},
    read::{Cell, Package},
    relation::{Relation, relation},
};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Added,
    Removed,
    Changed,
    Same,
}

impl State {
    pub const ALL: [Self; 4] = [Self::Added, Self::Removed, Self::Changed, Self::Same];
    pub fn code(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Changed => "changed",
            Self::Same => "same",
        }
    }
}

/// Positions of the same thing in both lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub state: State,
    pub before: Option<usize>,
    pub after: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub label: Label,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub same: usize,
}

impl Counts {
    pub fn of(pairs: &[Pair]) -> Self {
        let count = |state| pairs.iter().filter(|pair| pair.state == state).count();
        Self {
            added: count(State::Added),
            removed: count(State::Removed),
            changed: count(State::Changed),
            same: count(State::Same),
        }
    }
    pub fn differences(self) -> usize {
        self.added + self.removed + self.changed
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableDiff {
    pub name: String,
    pub pairs: Vec<Pair>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub relation: Relation,
    pub sections: Vec<(SectionId, Vec<Pair>)>,
    /// Every table of either package, row by row.
    pub tables: Vec<TableDiff>,
    /// Files that look equal, but whose bytes neither package describes.
    pub unverified_files: usize,
}

impl Comparison {
    pub fn section(&self, id: SectionId) -> &[Pair] {
        let mut sections = self.sections.iter();
        sections
            .find(|(found, _)| *found == id)
            .map_or(&[], |(_, pairs)| pairs)
    }
}

pub fn compare(before: &Contents, after: &Contents) -> Comparison {
    let names: BTreeSet<_> = [before, after]
        .iter()
        .flat_map(|contents| contents.tables())
        .map(|(name, _)| name)
        .collect();
    let sections: Vec<_> = SectionId::ALL
        .map(|id| (id, pairs(before.section(id), after.section(id))))
        .into();
    let files = sections
        .iter()
        .find(|(id, _)| *id == SectionId::Files)
        .map_or(&[][..], |(_, pairs)| pairs);
    Comparison {
        relation: relation(before, after, files),
        unverified_files: unverified(before, after, files),
        tables: names
            .into_iter()
            .map(|name| TableDiff {
                pairs: pairs(&before.table(&name), &after.table(&name)),
                name,
            })
            .collect(),
        sections,
    }
}

/// Files are in cabinets unless their own attributes say otherwise.
const SOURCE_COMPRESSED: i32 = 2;

type Content<'a> = (&'a str, &'static str, &'a Value, &'a [Fact]);

fn content(item: &Item) -> Content<'_> {
    (&item.identity, item.kind, &item.title, &item.facts)
}

/// Finds the same things in two lists. Equal items meet first, then items
/// with the same identity in their order, those with the same alias before
/// others, and then those with the same alias alone.
pub fn pairs(before: &[Item], after: &[Item]) -> Vec<Pair> {
    let mut to: Vec<Option<usize>> = vec![None; before.len()];
    let mut taken = vec![false; after.len()];
    meet(before, after, &mut to, &mut taken, |item| {
        Some(content(item))
    });
    // Rows for different computers can install one path.
    meet(before, after, &mut to, &mut taken, |item| {
        Some((item.identity.as_str(), item.alias.as_deref()?))
    });
    meet(before, after, &mut to, &mut taken, |item| {
        Some(item.identity.as_str())
    });
    meet(before, after, &mut to, &mut taken, |item| {
        item.alias.as_deref()
    });
    // An added item is placed next to its neighbour in the new package.
    let mut from = vec![None; after.len()];
    for (i, j) in to.iter().enumerate() {
        if let Some(j) = j {
            from[*j] = Some(i);
        }
    }
    let mut added: Vec<Vec<usize>> = vec![vec![]; before.len() + 1];
    let mut slot = 0;
    for (j, from) in from.iter().enumerate() {
        match from {
            Some(i) => slot = i + 1,
            None => added[slot].push(j),
        }
    }
    let new = |j: &usize| Pair {
        state: State::Added,
        before: None,
        after: Some(*j),
    };
    let mut out: Vec<_> = added[0].iter().map(new).collect();
    for (i, j) in to.into_iter().enumerate() {
        out.push(Pair {
            state: match j {
                None => State::Removed,
                Some(j) if content(&before[i]) == content(&after[j]) => State::Same,
                Some(_) => State::Changed,
            },
            before: Some(i),
            after: j,
        });
        out.extend(added[i + 1].iter().map(new));
    }
    out
}

fn meet<'a, K: std::hash::Hash + Eq>(
    before: &'a [Item],
    after: &'a [Item],
    to: &mut [Option<usize>],
    taken: &mut [bool],
    key: impl Fn(&'a Item) -> Option<K>,
) {
    let mut free: HashMap<K, VecDeque<usize>> = HashMap::new();
    for (j, item) in after.iter().enumerate().filter(|(j, _)| !taken[*j]) {
        if let Some(key) = key(item) {
            free.entry(key).or_default().push_back(j);
        }
    }
    for (i, item) in before.iter().enumerate() {
        if to[i].is_some() {
            continue;
        }
        let found = key(item).and_then(|key| free.get_mut(&key)?.pop_front());
        if let Some(j) = found {
            to[i] = Some(j);
            taken[j] = true;
        }
    }
}

/// What differs between two versions of one thing.
pub fn changes(before: &Item, after: &Item) -> Vec<Change> {
    let mut out = vec![];
    let mut put = |label: Label, before: Option<&Value>, after: Option<&Value>| {
        if before != after {
            out.push(Change {
                label,
                before: before.cloned(),
                after: after.cloned(),
            });
        }
    };
    let kinds = [before.kind, after.kind].map(Value::Code);
    put(Label::Code("kind"), Some(&kinds[0]), Some(&kinds[1]));
    put(
        Label::Code("title"),
        Some(&before.title),
        Some(&after.title),
    );
    let find = |item: &'_ Item, label: &Label| {
        let mut facts = item.facts.iter();
        facts.position(|fact| fact.label == *label)
    };
    for fact in &before.facts {
        let other = find(after, &fact.label).map(|i| &after.facts[i].value);
        put(fact.label.clone(), Some(&fact.value), other);
    }
    for fact in &after.facts {
        if find(before, &fact.label).is_none() {
            put(fact.label.clone(), None, Some(&fact.value));
        }
    }
    out
}

/// Digests of the cabinets, when all of them are inside the package.
fn cabinets(package: &Package) -> Option<HashSet<&str>> {
    let digests = package
        .rows("Media")
        .filter_map(|row| match row.cell("Cabinet") {
            Cell::Text(name) => Some(name),
            _ => None,
        })
        .map(|name| Some(&*package.streams.get(name.strip_prefix('#')?)?.sha256))
        .collect::<Option<HashSet<_>>>()?;
    (!digests.is_empty()).then_some(digests)
}

/// A file outside the cabinets can differ even when the cabinets are equal.
fn packed(item: &Item, package: &Package) -> bool {
    let marked = |name| {
        let found = item.facts.iter().find(|f| f.label.code() == "attributes");
        matches!(found, Some(Fact { value: Value::Codes(codes), .. }) if codes.contains(&name))
    };
    let usual = package.summary.source.unwrap_or(0) & SOURCE_COMPRESSED != 0;
    marked("compressed") || (usual && !marked("not_compressed"))
}

fn unverified(before: &Contents, after: &Contents, files: &[Pair]) -> usize {
    let sides = [before, after];
    let digests = sides.map(|contents| cabinets(&contents.package));
    let equal = matches!(&digests, [Some(a), Some(b)] if a == b);
    let hashed = |item: &Item| item.facts.iter().any(|fact| fact.label.code() == "md5");
    let [old, new] = sides.map(|contents| contents.section(SectionId::Files));
    // A cabinet names its files by their keys.
    let verified = |a: &Item, b: &Item| {
        equal
            && a.source.key == b.source.key
            && packed(a, &before.package)
            && packed(b, &after.package)
    };
    let same = files.iter().filter(|pair| pair.state == State::Same);
    same.filter_map(|pair| Some((old.get(pair.before?)?, new.get(pair.after?)?)))
        .filter(|(a, b)| a.kind == "install" && !hashed(a) && !verified(a, b))
        .count()
}
