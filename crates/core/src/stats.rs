use crate::{Kind, Metric, Series, Status, Unit};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    pub n: usize,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub median: Option<f64>,
    pub eligible: bool,
    pub exclusions: BTreeMap<String, usize>,
    // Store 2 × median exactly. Even two 53-bit observations fit i64 when added.
    #[serde(skip)]
    pub(crate) twice: Option<i64>,
}

pub fn summarize(s: &Series, k: Metric) -> Stats {
    let mut values = Vec::new();
    let mut exclusions = BTreeMap::new();
    for r in &s.runs {
        let v = r.metrics.get(&k).copied().flatten();
        let reason = match (r.status, v) {
            (Status::Complete, Some(value)) if r.issues.is_empty() => {
                values.push(value);
                continue;
            }
            (Status::Failed, _) => "failed",
            (Status::Partial, _) => "partial",
            (_, None) => "not_measured",
            _ => "quality_issue",
        };
        *exclusions.entry(reason.to_string()).or_default() += 1;
    }
    values.sort_unstable();
    let n = values.len();
    let twice = (n > 0).then(|| values[(n - 1) / 2] + values[n / 2]);
    Stats {
        n,
        min: values.first().copied(),
        max: values.last().copied(),
        median: twice.map(|v| v as f64 / 2.0),
        eligible: n >= 3 && s.environment.method_id == "lab-v1",
        exclusions,
        twice,
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Difference {
    pub field: String,
    pub base: String,
    pub candidate: String,
}

pub fn differences(a: &Series, b: &Series) -> Vec<Difference> {
    let mut diff = vec![];
    let mut check = |key: &str, l: &str, r: &str| {
        if l != r {
            diff.push(Difference {
                field: key.into(),
                base: l.into(),
                candidate: r.into(),
            })
        }
    };
    check("kind", a.kind.key(), b.kind.key());
    // v1 has no general category-equivalence registry.
    check("app_id", &a.app_id, &b.app_id);
    macro_rules! field {($($key:ident),*)=>{$(check(stringify!($key),&a.environment.$key,&b.environment.$key);)*}}
    field!(
        image_sha256,
        os_build,
        arch,
        lab_profile,
        method_id,
        scenario_id,
        collector_version,
        install_scope,
        channel
    );
    if let (Some(x), Some(y)) = (&a.context, &b.context) {
        check("host_profile", &x.host_profile, &y.host_profile);
        check("network", &x.network, &y.network);
        check("login", &x.login, &y.login);
        check("coverage", &x.coverage.join(","), &y.coverage.join(","));
    }
    if a.environment.method_id == b.environment.method_id && a.environment.method_id != "lab-v1" {
        check("unsupported_method", &a.environment.method_id, "lab-v1");
    }
    if a.id() != b.id() {
        let keys = |s: &Series| {
            s.runs
                .iter()
                .flat_map(|run| [run.run_id.clone(), run.baseline_id.clone()])
                .collect::<BTreeSet<_>>()
        };
        let common = keys(a).intersection(&keys(b)).count();
        if common > 0 {
            check(
                "independent_run_ids",
                "0 shared",
                &format!("{common} shared"),
            )
        }
    }
    diff
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Increased,
    Decreased,
    Appeared,
    Unchanged,
    Insufficient,
    Incompatible,
}

#[derive(Debug, Clone, Serialize)]
pub struct ComparisonRow {
    pub unit: Unit,
    pub base: Stats,
    pub candidate: Stats,
    pub delta: Option<f64>,
    pub percent: Option<f64>,
    pub percentage_points: Option<f64>,
    pub change: Change,
    pub ranges_overlap: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    pub schema_version: u32,
    pub kind: Kind,
    pub base_id: String,
    pub candidate_id: String,
    pub compatible: bool,
    pub complete: bool,
    pub differences: Vec<Difference>,
    pub metrics: BTreeMap<Metric, ComparisonRow>,
}

pub fn compare(a: &Series, b: &Series) -> Comparison {
    let differences = differences(a, b);
    let compatible = differences.is_empty();
    let mut metrics = BTreeMap::new();
    let mut complete = compatible;
    for k in Metric::for_kind(a.kind) {
        let base = summarize(a, k);
        let candidate = summarize(b, k);
        let valid = compatible && base.eligible && candidate.eligible;
        complete &= valid;
        let (delta, percent, change, ranges_overlap) = if valid {
            let av = base.twice.unwrap();
            let bv = candidate.twice.unwrap();
            let d = bv - av;
            let change = match d.cmp(&0) {
                std::cmp::Ordering::Equal => Change::Unchanged,
                std::cmp::Ordering::Less => Change::Decreased,
                _ if av == 0 => Change::Appeared,
                _ => Change::Increased,
            };
            (
                Some(d as f64 / 2.),
                if av > 0 {
                    Some(d as f64 * 100. / av as f64)
                } else {
                    None
                },
                change,
                base.max >= candidate.min && candidate.max >= base.min,
            )
        } else {
            (
                None,
                None,
                if compatible {
                    Change::Insufficient
                } else {
                    Change::Incompatible
                },
                false,
            )
        };
        let percentage_points = delta
            .filter(|_| k.unit() == Unit::BasisPoints)
            .map(|d| d / 100.);
        metrics.insert(
            k,
            ComparisonRow {
                unit: k.unit(),
                base,
                candidate,
                delta,
                percent,
                percentage_points,
                change,
                ranges_overlap,
            },
        );
    }
    Comparison {
        schema_version: 1,
        kind: a.kind,
        base_id: a.id(),
        candidate_id: b.id(),
        compatible,
        complete,
        differences,
        metrics,
    }
}
