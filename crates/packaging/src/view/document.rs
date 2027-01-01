//! The same facts for scripts. Codes stay codes, hidden values stay hidden.
use super::{Comparison, Contents, Counts, Item, Pair, SectionId, State, changes};
use serde_json::{Value, json};

fn identity(contents: &Contents) -> Value {
    let package = &contents.package;
    json!({
        "file": package.name,
        "bytes": package.bytes,
        "sha256": package.sha256,
        "signed": package.signed,
    })
}

fn tables(contents: &Contents) -> Value {
    let rows = |(name, rows)| json!({"name": name, "rows": rows});
    contents.tables().into_iter().map(rows).collect()
}

impl Contents {
    pub fn document(&self) -> Value {
        json!({
            "package": identity(self),
            "sections": self.sections,
            "tables": tables(self),
        })
    }
}

fn different(before: &[Item], after: &[Item], pairs: &[Pair]) -> Vec<Value> {
    let different = pairs.iter().filter(|pair| pair.state != State::Same);
    different
        .map(|pair| {
            let old = pair.before.and_then(|i| before.get(i));
            let new = pair.after.and_then(|i| after.get(i));
            let changes = match (old, new) {
                (Some(old), Some(new)) => changes(old, new),
                _ => vec![],
            };
            json!({"state": pair.state, "before": old, "after": new, "changes": changes})
        })
        .collect()
}

impl Comparison {
    /// Every difference between the packages this comparison was made from.
    pub fn document(&self, before: &Contents, after: &Contents) -> Value {
        let section = |id: SectionId| {
            let pairs = self.section(id);
            json!({
                "id": id,
                "counts": Counts::of(pairs),
                "differences": different(before.section(id), after.section(id), pairs),
            })
        };
        let table = |name: &str, pairs: &[Pair]| json!({"name": name, "counts": Counts::of(pairs)});
        json!({
            "before": identity(before),
            "after": identity(after),
            "relation": self.relation,
            "unverified_files": self.unverified_files,
            "sections": SectionId::ALL.map(section),
            "tables": self
                .tables
                .iter()
                .map(|found| table(&found.name, &found.pairs))
                .collect::<Vec<_>>(),
        })
    }
}
