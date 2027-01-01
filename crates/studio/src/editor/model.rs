use super::labels;
use bloatmark_packaging::{Decision, Lint, Plan, Product, Shortcut};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Only the built-in desktop exercise extends the M0 fixture. Plans opened
/// from the filesystem, including synthetic ones, are always taken as supplied.
/// Repeated hexadecimal digits deliberately mirror the fixture's placeholder
/// object references. No files are created and no size observations are inferred.
pub(super) fn desktop_demo() -> Plan {
    let mut plan = Plan::parse(bloatmark_core::DEMO_PLAN).expect("embedded M0 plan");
    for (id, target, digit) in [
        ("f04", "app/Cedar.Core.dll", "c"),
        ("f05", "app/help/shortcuts.md", "d"),
        ("f06", "app/locales/en.json", "e"),
        ("f07", "app/locales/es.json", "f"),
        ("f08", "app/locales/ru.json", "3"),
        ("f09", "app/resources/Cedar.ico", "4"),
        ("f10", "app/themes/graphite.json", "5"),
    ] {
        plan.entries.push(bloatmark_packaging::Entry {
            evidence_id: id.into(),
            kind: "file".into(),
            decision: Decision::Include,
            reason: "app_payload".into(),
            target: target.into(),
            source_ref: Some(digit.repeat(64)),
        });
    }
    for (id, kind, target, reason) in [
        ("l01", "shortcut", "menu/Start.lnk", "not_supported"),
        (
            "r01",
            "registry",
            "registry/ProductVersion",
            "not_supported",
        ),
        ("r02", "registry", "registry/DefaultIcon", "not_supported"),
        ("u01", "user_data", "profile/settings.json", "sensitive"),
    ] {
        plan.entries.push(bloatmark_packaging::Entry {
            evidence_id: id.into(),
            kind: kind.into(),
            decision: Decision::Exclude,
            reason: reason.into(),
            target: target.into(),
            source_ref: None,
        });
    }
    plan
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Blockers,
    Kind(&'static str),
    Review,
    Include,
    Exclude,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    #[default]
    All,
    Install,
    Launch,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Attention,
    Path,
    Size,
    Decision,
}

/// Paths, IDs and hashes vary by row. Localized labels are shared by all
/// entries with the same type, rule, phase and decision.
struct SearchText {
    object: String,
    labels: usize,
}

pub(crate) struct Index {
    pub(crate) visible: Vec<usize>,
    pub(crate) selection: Option<usize>,
    pub(crate) marked: BTreeSet<usize>,
    pub(crate) query: String,
    pub(crate) filter: Filter,
    pub(crate) layer: Layer,
    pub(crate) sort: Sort,
    pub(crate) review: usize,
    pub(crate) include: usize,
    pub(crate) exclude: usize,
    pub(crate) blockers: Vec<Vec<usize>>,
    pub(crate) history: Vec<Vec<usize>>,
    terms: Vec<SearchText>,
    phrases: Vec<String>,
    priority: Vec<usize>,
    alphabetical: Vec<usize>,
    by_size: Vec<usize>,
    by_decision: Vec<usize>,
    pub(super) by_id: HashMap<String, usize>,
    pub(super) sizes: Vec<Option<u64>>,
    pub(super) blocked: usize,
    pub(super) counts: HashMap<String, usize>,
}

impl Index {
    fn new() -> Self {
        Self {
            visible: vec![],
            selection: None,
            marked: BTreeSet::new(),
            query: String::new(),
            filter: Filter::default(),
            layer: Layer::default(),
            sort: Sort::default(),
            review: 0,
            include: 0,
            exclude: 0,
            blockers: vec![],
            history: vec![],
            terms: vec![],
            phrases: vec![],
            priority: vec![],
            alphabetical: vec![],
            by_size: vec![],
            by_decision: vec![],
            by_id: HashMap::new(),
            sizes: vec![],
            blocked: 0,
            counts: HashMap::new(),
        }
    }

    /// Build the expensive text/ordering index once per revision, never per frame.
    fn reindex(&mut self, plan: &Plan, lint: &Lint) {
        self.review = 0;
        self.include = 0;
        self.exclude = 0;
        self.sizes.resize(plan.entries.len(), None);
        self.counts.clear();
        self.by_id = plan
            .entries
            .iter()
            .enumerate()
            .map(|(i, entry)| (entry.evidence_id.clone(), i))
            .collect();
        self.blockers = vec![vec![]; plan.entries.len()];
        self.history = vec![vec![]; plan.entries.len()];
        for (i, b) in lint.blockers.iter().enumerate() {
            if let Some(&entry) = b.evidence_id.as_deref().and_then(|id| self.by_id.get(id)) {
                self.blockers[entry].push(i);
            }
        }
        for (i, record) in plan.history.iter().enumerate() {
            if let Some(&entry) = self.by_id.get(record.evidence_id.as_str()) {
                self.history[entry].push(i);
            }
        }
        self.blocked = self.blockers.iter().filter(|v| !v.is_empty()).count();
        self.terms.clear();
        self.terms.reserve(plan.entries.len());
        self.phrases.clear();
        let mut translations = HashMap::new();
        for entry in &plan.entries {
            match entry.decision {
                Decision::Include => self.include += 1,
                Decision::Review => self.review += 1,
                Decision::Exclude => self.exclude += 1,
            }
            *self.counts.entry(entry.kind.clone()).or_default() += 1;
            let source = labels::source_key(&plan.kind, entry);
            let labels = *translations
                .entry((
                    entry.kind.as_str(),
                    entry.reason.as_str(),
                    entry.decision.to_string(),
                    source,
                ))
                .or_insert_with(|| {
                    let n = self.phrases.len();
                    self.phrases
                        .push(labels::keywords(entry, &plan.kind, source).to_lowercase());
                    n
                });
            self.terms.push(SearchText {
                object: format!(
                    "{} {} {}",
                    entry.target,
                    entry.evidence_id,
                    entry.source_ref.as_deref().unwrap_or("")
                )
                .to_lowercase(),
                labels,
            });
        }
        self.alphabetical = (0..plan.entries.len()).collect();
        self.alphabetical
            .sort_unstable_by(|&a, &b| plan.entries[a].target.cmp(&plan.entries[b].target));
        self.by_size.clone_from(&self.alphabetical);
        self.by_size
            .sort_by_key(|i| std::cmp::Reverse(self.sizes[*i]));
        self.by_decision.clone_from(&self.alphabetical);
        self.by_decision
            .sort_by_key(|i| match plan.entries[*i].decision {
                Decision::Review => 0,
                Decision::Include => 1,
                Decision::Exclude => 2,
            });
        self.priority.clone_from(&self.by_size);
        self.priority.sort_by_key(|i| {
            (
                self.blockers[*i].is_empty(),
                plan.entries[*i].decision != Decision::Review,
            )
        });
        self.filter(plan);
    }

    pub(crate) fn filter(&mut self, plan: &Plan) {
        let q = self.query.to_lowercase();
        let terms: Vec<&str> = q.split_whitespace().collect();
        // Match the dictionary once, leaving only row-specific terms for the hot loop.
        let needed: Vec<Vec<&str>> = self
            .phrases
            .iter()
            .map(|phrase| {
                terms
                    .iter()
                    .copied()
                    .filter(|term| !phrase.contains(*term))
                    .collect()
            })
            .collect();
        self.visible.clear();
        self.visible.extend(
            match self.sort {
                Sort::Attention => &self.priority,
                Sort::Path => &self.alphabetical,
                Sort::Size => &self.by_size,
                Sort::Decision => &self.by_decision,
            }
            .iter()
            .copied()
            .filter(|&i| {
                let entry = &plan.entries[i];
                let launch = labels::first_launch(&plan.kind, entry);
                let matches_layer = match self.layer {
                    Layer::All => true,
                    Layer::Install => !launch,
                    Layer::Launch => launch,
                };
                let matches_decision = match self.filter {
                    Filter::All => true,
                    Filter::Kind(kind) => entry.kind == kind,
                    Filter::Blockers => !self.blockers[i].is_empty(),
                    Filter::Review => entry.decision == Decision::Review,
                    Filter::Include => entry.decision == Decision::Include,
                    Filter::Exclude => entry.decision == Decision::Exclude,
                };
                matches_layer
                    && matches_decision
                    && (terms.is_empty() || {
                        let row = &self.terms[i];
                        needed[row.labels]
                            .iter()
                            .all(|term| row.object.contains(*term))
                    })
            }),
        );
        if !self.selection.is_some_and(|id| self.visible.contains(&id)) {
            self.selection = self.visible.first().copied();
        }
        // Never allow a bulk command to operate on a hidden selection.
        if !self.marked.is_empty() {
            let shown: HashSet<_> = self.visible.iter().copied().collect();
            self.marked.retain(|i| shown.contains(i));
        }
    }

    pub(crate) fn reset(&mut self, plan: &Plan) {
        self.filter = Filter::All;
        self.layer = Layer::All;
        self.query.clear();
        self.filter(plan);
    }

    pub(super) fn position(&self) -> Option<usize> {
        let selected = self.selection?;
        self.visible.iter().position(|&i| i == selected)
    }

    pub(crate) fn step(&mut self, delta: isize) -> Option<usize> {
        let last = self.visible.len().checked_sub(1)?;
        let current = self.position().unwrap_or_default();
        let next = current.saturating_add_signed(delta).min(last);
        self.selection = Some(self.visible[next]);
        Some(next)
    }
}

/// Inverse of one confirmed action. Product data is kept only by the actions
/// that replace it as a whole.
#[derive(Clone)]
struct Step {
    decisions: Vec<(usize, Decision)>,
    product: Option<ProductStep>,
}

type ProductData = (Option<Product>, Vec<Shortcut>);

/// Product data replaced by an earlier plan.
#[derive(Clone)]
struct ProductStep {
    before: ProductData,
    after: ProductData,
}

impl ProductStep {
    /// Bring back every field the reuse replaced. Fields edited since then
    /// are newer than this step and stay as the operator left them.
    fn revert(self, plan: &mut Plan) {
        fn restore<T: PartialEq>(now: &mut T, before: T, after: &T) {
            if now == after {
                *now = before;
            }
        }
        let ((before, links), (after, reused)) = (self.before, self.after);
        restore(&mut plan.shortcuts, links, &reused);
        if let (Some(now), Some(before), Some(after)) = (&mut plan.product, before, after) {
            restore(&mut now.name, before.name, &after.name);
            restore(&mut now.publisher, before.publisher, &after.publisher);
            restore(&mut now.website, before.website, &after.website);
            restore(&mut now.support, before.support, &after.support);
            restore(&mut now.icon, before.icon, &after.icon);
        }
    }
}

/// Folder project with product data for offline previews. It has no source
/// digest and no stored files, so it can never be built.
pub(super) fn product_demo() -> Plan {
    let mut plan = desktop_demo();
    plan.schema_version = 2;
    plan.kind = "portable".into();
    for entry in &mut plan.entries {
        if entry.kind == "user_data" {
            entry.target = entry.target.replacen("profile/", "app/data/", 1);
            entry.reason = "sensitive".into();
        }
    }
    plan.entries
        .retain(|e| matches!(e.kind.as_str(), "file" | "user_data"));
    plan.history.clear();
    plan.product = Some(Product {
        name: "Cedar Notes".into(),
        publisher: "Cedar demo".into(),
        website: "https://example.org/cedar".into(),
        ..Default::default()
    });
    plan.shortcuts = plan
        .programs()
        .first()
        .map(|target| Shortcut {
            name: "Cedar Notes".into(),
            target: (*target).into(),
            arguments: "--new-window".into(),
        })
        .into_iter()
        .collect();
    plan
}

pub(super) struct ReusePreview {
    pub(super) previous: Plan,
    /// The earlier plan also replaces the product data and shortcuts.
    pub(super) product: bool,
    pub(super) matches: Vec<(usize, Decision)>,
    pub(super) changed_hashes: Vec<usize>,
    pub(super) remaining: usize,
}

pub(crate) struct Project {
    pub(crate) plan: Plan,
    pub(crate) path: PathBuf,
    pub(crate) index: Index,
    pub(crate) lint: Lint,
    pub(crate) dirty: bool,
    /// Store the inverse operation, not a second copy of the complete payload.
    undo: Vec<Step>,
}

impl Project {
    /// Display only lengths of locally referenced objects. Trust is established
    /// solely by the packaging backend when it rechecks the full contents.
    pub(super) fn read_sizes(&mut self, store: &Path) {
        if self.plan.kind != "portable" {
            return;
        }
        self.index.sizes = self
            .plan
            .entries
            .iter()
            .map(|e| {
                // A shortcut carries its target's digest for integrity checks.
                // Its own serialized size is unknown until it is installed.
                if e.kind != "file" {
                    return None;
                }
                let digest = e.source_ref.as_deref()?;
                if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                let m = store.join(digest).symlink_metadata().ok()?;
                m.is_file().then_some(m.len())
            })
            .collect();
        self.index.reindex(&self.plan, &self.lint);
    }

    pub(crate) fn load(path: &Path) -> Result<Self, String> {
        let plan = Plan::load(path).map_err(|e| e.to_string())?;
        Ok(Self::from_plan(plan, path.to_path_buf()))
    }

    pub(crate) fn from_plan(plan: Plan, path: PathBuf) -> Self {
        let mut index = Index::new();
        let lint = plan.lint();
        index.reindex(&plan, &lint);
        Self {
            plan,
            path,
            index,
            lint,
            dirty: false,
            undo: vec![],
        }
    }

    pub(crate) fn synthetic(&self) -> bool {
        self.plan.kind == "synthetic"
    }

    pub(crate) fn captured(&self) -> bool {
        self.plan.kind == "capture"
    }

    pub(crate) fn build_allowed(&self) -> bool {
        self.plan.kind == "portable" && self.lint.build_allowed
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Resolve a row by evidence ID on every interaction. Row ordinals can
    /// change whenever the user switches filters, order or observation layer.
    pub(super) fn select(&mut self, id: &str) -> Option<usize> {
        let i = *self.index.by_id.get(id)?;
        let position = self.index.visible.iter().position(|v| *v == i)?;
        self.index.selection = Some(i);
        Some(position)
    }

    pub(crate) fn refilter(&mut self) {
        self.index.filter(&self.plan);
    }

    pub(crate) fn recheck(&mut self) {
        self.lint = self.plan.lint();
        self.index.reindex(&self.plan, &self.lint);
    }

    pub(crate) fn decide(
        &mut self,
        indices: &[usize],
        decision: Decision,
        actor: &str,
        note: &str,
    ) -> Result<(), String> {
        let mut unique = BTreeSet::new();
        let requested: Vec<_> = indices
            .iter()
            .copied()
            .filter(|&i| unique.insert(i))
            .map(|i| (i, decision))
            .collect();
        let previous = self.apply(&requested, actor, note)?;
        if !previous.is_empty() {
            self.undo.push(Step {
                decisions: previous,
                product: None,
            });
        }
        Ok(())
    }

    /// Edit product data in place. The plan stays readable at every keystroke,
    /// and unfinished fields only show up as blockers.
    pub(super) fn edit_product(&mut self, change: impl FnOnce(&mut Product, &mut Vec<Shortcut>)) {
        let Some(product) = &mut self.plan.product else {
            return;
        };
        change(product, &mut self.plan.shortcuts);
        self.dirty = true;
        self.recheck();
    }

    pub(crate) fn undo(&mut self, actor: &str, note: &str) -> Result<(), String> {
        if let Some(step) = self.undo.last().cloned() {
            self.apply(&step.decisions, actor, note)?;
            if let Some(product) = step.product {
                product.revert(&mut self.plan);
                self.dirty = true;
                self.recheck();
            }
            self.undo.pop();
        }
        Ok(())
    }

    /// Ask the packaging layer to rehearse the operation on a private copy.
    /// No history entry is committed until the operator confirms the preview.
    pub(super) fn preview(&self, previous: Plan, actor: &str) -> Result<ReusePreview, String> {
        let mut next = self.plan.clone();
        next.reapply(&previous, actor.trim())
            .map_err(|e| e.to_string())?;
        let old = previous
            .entries
            .iter()
            .map(|e| (e.target.as_str(), e.source_ref.as_deref()))
            .collect::<HashMap<_, _>>();
        let mut matches = Vec::new();
        let mut changed_hashes = Vec::new();
        let mut remaining = 0;
        for (i, (current, after)) in self.plan.entries.iter().zip(&next.entries).enumerate() {
            if after.decision != current.decision {
                matches.push((i, after.decision));
            }
            if after.decision == Decision::Review {
                remaining += 1;
            }
            if old
                .get(current.target.as_str())
                .is_some_and(|&digest| digest != current.source_ref.as_deref())
            {
                changed_hashes.push(i);
            }
        }
        Ok(ReusePreview {
            product: (&next.product, &next.shortcuts) != (&self.plan.product, &self.plan.shortcuts),
            previous,
            matches,
            changed_hashes,
            remaining,
        })
    }

    pub(crate) fn reapply(&mut self, previous: &Plan, actor: &str) -> Result<usize, String> {
        let mut next = self.plan.clone();
        let count = next
            .reapply(previous, actor.trim())
            .map_err(|e| e.to_string())?;
        let product = ((&next.product, &next.shortcuts)
            != (&self.plan.product, &self.plan.shortcuts))
            .then(|| ProductStep {
                before: (self.plan.product.clone(), self.plan.shortcuts.clone()),
                after: (next.product.clone(), next.shortcuts.clone()),
            });
        if count > 0 || product.is_some() {
            let before = self
                .plan
                .entries
                .iter()
                .zip(&next.entries)
                .enumerate()
                .filter(|(_, (a, b))| a.decision != b.decision)
                .map(|(i, (a, _))| (i, a.decision))
                .collect::<Vec<_>>();
            self.undo.push(Step {
                decisions: before,
                product,
            });
            self.plan = next;
            self.dirty = true;
            self.index.marked.clear();
            self.recheck();
        }
        Ok(count)
    }

    /// Stage a batch as one transaction. Failure must not publish half a decision
    /// set, and undo is recorded as a new decision in the project history.
    fn apply(
        &mut self,
        changes: &[(usize, Decision)],
        actor: &str,
        note: &str,
    ) -> Result<Vec<(usize, Decision)>, String> {
        let mut previous = Vec::new();
        let mut batches = [vec![], vec![], vec![]];
        for &(i, decision) in changes {
            let entry = self.plan.entries.get(i).ok_or("invalid_entry_index")?;
            if entry.decision == decision {
                continue;
            }
            batches[match decision {
                Decision::Include => 0,
                Decision::Exclude => 1,
                Decision::Review => 2,
            }]
            .push(entry.evidence_id.clone());
            previous.push((i, entry.decision));
        }
        if !previous.is_empty() {
            let mut next = self.plan.clone();
            for (decision, ids) in [Decision::Include, Decision::Exclude, Decision::Review]
                .into_iter()
                .zip(batches)
            {
                if !ids.is_empty() {
                    next.decide_batch(&ids, decision, actor.trim(), note.trim())
                        .map_err(|e| e.to_string())?;
                }
            }
            self.plan = next;
            self.dirty = true;
            self.index.marked.clear();
            self.recheck();
        }
        Ok(previous)
    }
}
