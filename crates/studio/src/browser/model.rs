//! Public projections are the only catalog input. Each workspace owns its
//! search, sorting, selected order and last report. Re-filtering never edits
//! the underlying record array or silently replaces a selected release.
use bloatmark_core::{
    Change, Comparison, ComparisonRow, DEMO_A, DEMO_B, Kind, Metric, Point, Series, Stats, Status,
    Unit, compare, pilot,
    projection::{Catalog, PublicSeries, Publisher},
    summarize,
};
use bloatmark_i18n::Lang;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(super) const MIB: f64 = 1_048_576.;
pub(super) const PAGE: usize = 40;
pub(super) use pilot::METRICS as PILOT_METRICS;

#[derive(Debug)]
pub(crate) struct Record {
    pub series: PublicSeries,
    pub id: String,
    pub stats: BTreeMap<Metric, Stats>,
    search: String,
    pilot: bool,
}

impl Record {
    fn display_name(id: &str) -> &str {
        match id {
            "demo.cedar" | "lab.cedar" => "Cedar",
            pilot::APP_ID => "7-Zip",
            _ => id,
        }
    }

    fn new(series: PublicSeries) -> Self {
        let view = series.view();
        let stats = Metric::ALL
            .into_iter()
            .map(|k| (k, summarize(&view, k)))
            .collect();
        let id = series.id();
        let search = [
            Self::display_name(&series.app_id),
            &series.app_id,
            &series.version,
            &series.artifact_sha256,
            &series.profile_sha256,
            &series.method_id,
            &series.arch,
            &series.channel,
            &series.collector_version,
            &series.install_scope,
            series.date.as_deref().unwrap_or(""),
            &series.scenario_id,
            &id,
        ]
        .join(" ")
        .to_lowercase();
        Self {
            pilot: series.app_id == pilot::APP_ID && pilot::is_pilot(&series),
            series,
            id,
            stats,
            search,
        }
    }

    pub fn name(&self) -> &str {
        Self::display_name(&self.series.app_id)
    }

    pub fn is_pilot(&self) -> bool {
        self.pilot
    }

    pub fn caption(&self) -> String {
        format!("{} {}", self.name(), self.version())
    }

    pub fn version(&self) -> String {
        let text = &self.series.version;
        if text.len() <= 12 {
            text.clone()
        } else {
            format!("{}…{}", &text[..6], &text[text.len() - 5..])
        }
    }

    pub fn measured(&self) -> usize {
        self.series
            .trials
            .iter()
            .filter(|r| r.status == Status::Complete && !r.quality_issue)
            .count()
    }

    pub fn median(&self, metric: Metric) -> Option<f64> {
        self.stats[&metric].median
    }

    pub fn mib(&self, k: Metric) -> Option<f64> {
        self.median(k).map(|bytes| bytes / MIB)
    }

    pub fn fish_mib(&self, k: Metric) -> Option<f64> {
        match k {
            Metric::Resident => self.mib(Metric::Resident),
            Metric::ClosedResident => self.mib(Metric::ClosedResident),
            _ => None,
        }
    }

    /// The public schema keeps only one complete, unflagged run's trace.
    /// Its label is the trial ordinal. The private run ID is never exposed.
    pub fn trace(&self, k: Metric) -> Option<(usize, &[Point])> {
        let (index, trace) = self
            .series
            .trials
            .iter()
            .enumerate()
            .find_map(|(i, trial)| trial.trace.as_ref().map(|trace| (i + 1, trace)))?;
        match k {
            Metric::Resident | Metric::Commit | Metric::Cpu => Some((index, &trace.idle)),
            Metric::ClosedResident | Metric::ClosedCommit | Metric::ClosedCpu => {
                Some((index, &trace.closed))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    Name,
    Version,
    Value(Metric),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Changes {
    All,
    Largest,
    Increase,
    Decrease,
    New,
    Same,
    Missing,
}

impl Changes {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Largest,
        Self::Increase,
        Self::Decrease,
        Self::New,
        Self::Same,
        Self::Missing,
    ];
    pub fn label(self, lang: Lang) -> &'static str {
        lang.t(match self {
            Self::All => "studio_compare_all",
            Self::Largest => "studio_compare_rank",
            Self::Increase => "studio_compare_increased",
            Self::Decrease => "studio_compare_decreased",
            Self::New => "studio_compare_new",
            Self::Same => "studio_compare_same",
            Self::Missing => "studio_compare_missing",
        })
    }

    fn accepts(self, row: Option<&ComparisonRow>) -> bool {
        matches!(
            (self, row.map(|r| &r.change)),
            (Self::All | Self::Largest, _)
                | (Self::Increase, Some(Change::Increased))
                | (Self::Decrease, Some(Change::Decreased))
                | (Self::New, Some(Change::Appeared))
                | (Self::Same, Some(Change::Unchanged))
                | (
                    Self::Missing,
                    None | Some(Change::Insufficient | Change::Incompatible)
                )
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Download,
    Install,
    Running,
    Closed,
    Uninstall,
}

impl Stage {
    pub const ALL: [Self; 5] = [
        Self::Download,
        Self::Install,
        Self::Running,
        Self::Closed,
        Self::Uninstall,
    ];
    pub fn label(self, lang: Lang) -> &'static str {
        lang.t(match self {
            Self::Download => "browser_download",
            Self::Install => "browser_install",
            Self::Running => "browser_running",
            Self::Closed => "browser_closed",
            Self::Uninstall => "browser_uninstall",
        })
    }
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Download => "dl",
            Self::Install => "box",
            Self::Running => "pc",
            Self::Closed => "off",
            Self::Uninstall => "bin",
        }
    }

    pub const fn metrics(self) -> &'static [Metric] {
        use Metric as M;
        match self {
            Self::Download => &[M::Download],
            Self::Install => &[M::Installed, M::Services, M::Autoruns, M::Launch],
            Self::Running => &[M::Resident, M::Commit, M::Cpu, M::Read, M::Write],
            Self::Closed => &[
                M::ClosedResident,
                M::ClosedCommit,
                M::ClosedCpu,
                M::ClosedRead,
                M::ClosedWrite,
            ],
            Self::Uninstall => &[M::Program, M::User, M::Unknown],
        }
    }

    pub fn of(metric: Metric) -> Self {
        Self::ALL
            .into_iter()
            .find(|stage| stage.metrics().contains(&metric))
            .expect("each metric belongs to one stage")
    }
}

/// Use a shared zero line whenever a disk delta frees space. All-positive
/// measurements retain the full width of the track.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Scale {
    peak: f64,
    pub signed: bool,
}

impl Scale {
    pub fn include(&mut self, value: f64) {
        self.peak = self.peak.max(value.abs());
        self.signed |= value < 0.;
    }

    pub fn ratio(self, n: f64) -> f64 {
        if self.peak > 0. {
            (n / self.peak).clamp(-1., 1.)
        } else {
            0.
        }
    }
}

impl FromIterator<f64> for Scale {
    fn from_iter<I: IntoIterator<Item = f64>>(input: I) -> Self {
        let mut scale = Self::default();
        for n in input {
            scale.include(n);
        }
        scale
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Collection {
    pub rows: Arc<[Record]>,
    pub visible: Vec<usize>,
    pub profiles: Vec<String>,
    pub scenarios: Vec<String>,
    pub query: String,
    pub profile: Option<String>,
    pub scenario: Option<String>,
    pub only_eligible: bool,
    pub eligible_count: usize,
    pub metric: Metric,
    pub order: Sort,
    pub descending: bool,
    pub scale: Scale,
    pub page: usize,
    pub chosen: Vec<usize>,
    pub comparison: Option<Comparison>,
    pub changes: Changes,
    pub phase: Option<Stage>,
    pub current: Option<usize>,
    pub report: Metric,
    pub trace_page: usize,
}

impl Collection {
    /// There is deliberately no path or projection parameter. The built-in
    /// pair is available only after the core accepts its measured data.
    pub fn pilot() -> Option<Self> {
        let pair = pilot::seven_zip()?;
        if !pair.iter().all(pilot::is_pilot) {
            return None;
        }
        let result = Self::from_checked(pair.to_vec(), true);
        (result.rows.len() == 2 && result.comparison.as_ref().is_some_and(|c| c.compatible))
            .then_some(result)
    }

    pub fn is_pilot(&self) -> bool {
        self.rows.first().is_some_and(Record::is_pilot)
    }

    pub fn stages(&self) -> &'static [Stage] {
        if self.is_pilot() {
            &[Stage::Download, Stage::Install, Stage::Running]
        } else {
            &Stage::ALL
        }
    }

    pub fn demo() -> Self {
        let rows = [DEMO_A, DEMO_B]
            .into_iter()
            .map(|bytes| {
                let series = Series::parse_demo(bytes).expect("tested built-in Cedar series");
                Catalog.project(&series).expect("tested demo projection")
            })
            .collect();
        Self::new(rows, Kind::Synthetic).expect("tested demo catalog")
    }

    pub fn new(rows: Vec<PublicSeries>, kind: Kind) -> Result<Self, ()> {
        for row in &rows {
            row.validate().map_err(|_| ())?;
            if row.kind != kind {
                return Err(());
            }
        }
        Ok(Self::from_checked(rows, kind == Kind::Synthetic))
    }

    fn from_checked(rows: Vec<PublicSeries>, preselect_pair: bool) -> Self {
        let mut ids = BTreeSet::new();
        let mut records = Vec::with_capacity(rows.len());
        let mut profiles = BTreeSet::new();
        let mut scenarios = BTreeSet::new();
        for row in rows {
            let record = Record::new(row);
            if ids.insert(record.id.clone()) {
                profiles.insert(record.series.profile_sha256.clone());
                scenarios.insert(record.series.scenario_id.clone());
                records.push(record);
            }
        }
        let count = records.len();
        let mut result = Self {
            rows: records.into(),
            profiles: profiles.into_iter().collect(),
            scenarios: scenarios.into_iter().collect(),
            visible: Vec::new(),
            query: String::new(),
            profile: None,
            scenario: None,
            only_eligible: false,
            eligible_count: 0,
            metric: Metric::Resident,
            order: Sort::Value(Metric::Resident),
            descending: true,
            scale: Scale::default(),
            page: 0,
            chosen: Vec::new(),
            comparison: None,
            changes: Changes::All,
            phase: None,
            current: count.checked_sub(1),
            report: Metric::Resident,
            trace_page: 0,
        };
        result.filter();
        if count > 0 {
            result.toggle(0);
        }
        if preselect_pair && count == 2 {
            result.toggle(1);
        }
        result
    }

    pub fn retain_selection(&mut self, previous: &Self) {
        let find = |i: usize| {
            self.rows
                .iter()
                .position(|row| row.id == previous.rows[i].id)
        };
        let selected = previous
            .chosen
            .iter()
            .copied()
            .filter_map(find)
            .collect::<Vec<_>>();
        let current = previous.current.and_then(find);
        if selected.is_empty() && current.is_none() {
            return;
        }
        self.chosen = selected;
        self.current = current.or(self.current);
        self.metric = previous.metric;
        self.order = previous.order;
        self.descending = previous.descending;
        self.only_eligible = previous.only_eligible;
        self.profile = previous
            .profile
            .clone()
            .filter(|p| self.profiles.contains(p));
        self.scenario = previous
            .scenario
            .clone()
            .filter(|s| self.scenarios.contains(s));
        self.query.clone_from(&previous.query);
        self.report = previous.report;
        self.changes = previous.changes;
        self.phase = previous.phase;
        self.filter();
        self.recompute();
    }

    /// A third release must be confirmed by the operator.
    pub fn toggle(&mut self, i: usize) -> bool {
        if i >= self.rows.len() {
            return false;
        }
        if let Some(position) = self.chosen.iter().position(|&old| old == i) {
            self.chosen.remove(position);
        } else if self.chosen.len() == 2 {
            return true;
        } else {
            self.chosen.push(i);
        }
        self.recompute();
        false
    }

    pub fn set_pair(&mut self, left: usize, right: usize) {
        if left == right || left >= self.rows.len() || right >= self.rows.len() {
            return;
        }
        self.chosen = vec![left, right];
        self.recompute();
    }

    pub fn swap(&mut self) {
        self.chosen.reverse();
        self.recompute();
    }

    fn recompute(&mut self) {
        self.comparison = match self.chosen.as_slice() {
            &[a, b] => Some(compare(
                &self.rows[a].series.view(),
                &self.rows[b].series.view(),
            )),
            _ => None,
        };
    }

    pub fn suggestion(&self, id: usize) -> Option<usize> {
        let report = self.rows.get(id)?;
        let compatible = |&i: &usize| {
            let row = &self.rows[i];
            i != id
                && report.series.profile_sha256 == row.series.profile_sha256
                && compare(&report.series.view(), &row.series.view()).compatible
        };
        self.chosen
            .iter()
            .copied()
            .chain(0..self.rows.len())
            .find(compatible)
    }

    pub fn filter(&mut self) {
        let query = self.query.to_lowercase();
        let words = query.split_whitespace().collect::<Vec<_>>();
        self.visible.clear();
        self.scale = Scale::default();
        self.eligible_count = 0;
        self.page = 0;
        for (i, row) in self.rows.iter().enumerate() {
            if self
                .profile
                .as_ref()
                .is_some_and(|p| p != &row.series.profile_sha256)
                || self
                    .scenario
                    .as_ref()
                    .is_some_and(|s| s != &row.series.scenario_id)
            {
                continue;
            }
            if let Some(n) = row.median(self.metric) {
                self.scale.include(n);
            }
            if (!self.only_eligible || row.stats[&self.metric].eligible)
                && words.iter().all(|term| row.search.contains(*term))
            {
                self.visible.push(i);
                self.eligible_count += usize::from(row.stats[&self.metric].eligible);
            }
        }
        self.visible.sort_by(|&a, &b| {
            let (a, b) = (&self.rows[a], &self.rows[b]);
            let (x, y) = if self.descending { (b, a) } else { (a, b) };
            let order = match self.order {
                Sort::Name => x.name().cmp(y.name()),
                Sort::Version => version_order(&x.series.version, &y.series.version),
                Sort::Value(metric) => match (a.median(metric), b.median(metric)) {
                    (Some(_), Some(_)) => x
                        .median(metric)
                        .unwrap()
                        .total_cmp(&y.median(metric).unwrap()),
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, None) => std::cmp::Ordering::Equal,
                },
            };
            order
                .then_with(|| a.name().cmp(b.name()))
                .then_with(|| version_order(&a.series.version, &b.series.version))
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    pub fn sort(&mut self, order: Sort) {
        self.descending = if self.order == order {
            !self.descending
        } else {
            matches!(order, Sort::Value(_))
        };
        self.order = order;
        if let Sort::Value(metric) = order {
            self.metric = metric;
        }
        self.filter();
    }

    pub fn reset_filter(&mut self) {
        self.query.clear();
        self.profile = None;
        self.scenario = None;
        self.only_eligible = false;
        self.filter();
    }

    pub fn active(&self) -> Option<&Record> {
        self.rows.get(self.current?)
    }

    pub fn report_keys(&self) -> Vec<Metric> {
        let Some(record) = self.active() else {
            return vec![];
        };
        if record.is_pilot() {
            return PILOT_METRICS.to_vec();
        }
        let demo = record.series.kind == Kind::Synthetic;
        Stage::ALL
            .into_iter()
            .flat_map(|stage| stage.metrics().iter().copied())
            .filter(|&k| {
                !demo
                    || k == Metric::ClosedResident
                    || record.series.trials[0].metrics.contains_key(&k)
            })
            .collect()
    }

    pub fn metric_keys(&self) -> Vec<Metric> {
        let Some(cmp) = &self.comparison else {
            return Vec::new();
        };
        let mut keys = self
            .report_keys()
            .into_iter()
            .filter(|m| {
                (cmp.metrics.contains_key(m) || *m == Metric::ClosedResident)
                    && self.phase.is_none_or(|phase| phase.metrics().contains(m))
                    && (!cmp.compatible || self.changes.accepts(cmp.metrics.get(m)))
            })
            .collect::<Vec<_>>();
        if cmp.compatible && self.changes == Changes::Largest {
            keys.sort_by(|a, b| magnitude(cmp, *b).total_cmp(&magnitude(cmp, *a)));
        }
        keys
    }
}

fn version_order(a: &str, b: &str) -> std::cmp::Ordering {
    // The wire format permits components longer than a u64.
    fn parts(version: &str) -> impl Iterator<Item = (usize, &str)> {
        version.split('.').map(|part| {
            let digits = part.trim_start_matches('0');
            (digits.len(), digits)
        })
    }
    parts(a).cmp(parts(b)).then_with(|| a.cmp(b))
}

/// CPU uses percentage points. New counters have no percentage baseline.
fn magnitude(cmp: &Comparison, k: Metric) -> f64 {
    cmp.metrics
        .get(&k)
        .and_then(|row| row.percent.filter(|_| row.unit != Unit::BasisPoints))
        .map(f64::abs)
        .unwrap_or(-1.)
}

pub(super) fn highlight(cmp: &Comparison) -> Option<Metric> {
    cmp.metrics
        .keys()
        .copied()
        .filter(|&metric| magnitude(cmp, metric) > 0.)
        .max_by(|a, b| magnitude(cmp, *a).total_cmp(&magnitude(cmp, *b)))
}
