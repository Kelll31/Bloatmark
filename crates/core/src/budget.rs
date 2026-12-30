use crate::{Comparison, MAX_SAFE, Metric, Result, require};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub schema_version: u32,
    pub rules: Vec<Rule>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub metric: Metric,
    pub max_delta: i64,
    pub max_percent: Option<u32>,
    pub zero_base: Policy,
    pub missing: Policy,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    Fail,
    Warn,
    Allow,
}

#[derive(Debug, Serialize)]
pub struct Finding {
    pub metric: Metric,
    pub outcome: Policy,
    pub reason: &'static str,
    pub overlapping_ranges: bool,
}
#[derive(Debug, Serialize)]
pub struct BudgetResult {
    pub schema_version: u32,
    pub passed: bool,
    pub findings: Vec<Finding>,
}

impl Budget {
    pub fn parse(toml_text: &str) -> Result<Self> {
        let budget: Self = toml::from_str(toml_text)
            .map_err(|e| crate::Error::Invalid(e.message().to_string()))?;
        require(
            budget.schema_version == 1 && !budget.rules.is_empty(),
            "expected v1 budget with rules",
        )?;
        let mut keys = BTreeSet::new();
        for r in &budget.rules {
            require(
                keys.insert(r.metric) && (0..=MAX_SAFE).contains(&r.max_delta),
                "invalid or duplicate budget rule",
            )?;
        }
        Ok(budget)
    }
    pub fn check(&self, comparison: &Comparison) -> Result<BudgetResult> {
        require(!comparison.display_only, "display-only pilot")?;
        require(comparison.compatible, "different profiles or protocols")?;
        let mut findings = Vec::new();
        for r in &self.rules {
            let Some(row) = comparison.metrics.get(&r.metric) else {
                findings.push(Finding {
                    metric: r.metric,
                    outcome: r.missing,
                    reason: "missing",
                    overlapping_ranges: false,
                });
                continue;
            };
            let (outcome, reason) = if row.delta.is_none() {
                (r.missing, "missing")
            } else {
                let base = i128::from(row.base.twice.unwrap());
                let d = i128::from(row.candidate.twice.unwrap()) - base;
                if d <= 2 * i128::from(r.max_delta) {
                    (Policy::Allow, "within_absolute_limit")
                } else if let Some(percent) = r.max_percent {
                    if base <= 0 {
                        (r.zero_base, "nonpositive_base")
                    } else if d * 100 > base * i128::from(percent) {
                        (Policy::Fail, "both_limits_exceeded")
                    } else {
                        (Policy::Allow, "within_relative_limit")
                    }
                } else {
                    (Policy::Fail, "absolute_limit_exceeded")
                }
            };
            findings.push(Finding {
                metric: r.metric,
                outcome,
                reason,
                overlapping_ranges: row.ranges_overlap && row.delta != Some(0.0),
            });
        }
        Ok(BudgetResult {
            schema_version: 1,
            passed: !findings.iter().any(|f| f.outcome == Policy::Fail),
            findings,
        })
    }
}
