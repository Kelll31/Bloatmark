//! A deliberately failing fixture budget provides a reproducible CI gate test.
//! Only known Rust labels and numeric results enter the Markdown summary.
use bloatmark_core::{Budget, DEMO_A, DEMO_B, Metric, Policy, Series, compare};
use std::fmt::Write as _;
use std::io::Write as _;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a = Series::parse_demo(DEMO_A)?;
    let b = Series::parse_demo(DEMO_B)?;
    let c = compare(&a, &b);
    let result = Budget::parse(include_str!("../../../budgets.toml"))?.check(&c)?;
    let blocked = result
        .findings
        .iter()
        .filter(|f| f.outcome == Policy::Fail)
        .map(|f| f.metric)
        .collect::<Vec<_>>();
    if !c.complete || blocked != [Metric::Autoruns, Metric::Installed] {
        return Err("unexpected fixture budget outcome".into());
    }
    let mut text = String::from(
        "## Bloatmark · DEMO · synthetic Cedar\n\n| Metric | A | B | Delta | Gate |\n| --- | ---: | ---: | ---: | --- |\n",
    );
    for f in &result.findings {
        let r = &c.metrics[&f.metric];
        writeln!(
            text,
            "| `{}` | {} | {} | {} | {:?} |",
            f.metric,
            r.base.median.unwrap(),
            r.candidate.median.unwrap(),
            r.delta.unwrap(),
            f.outcome
        )?;
    }
    text.push_str("\nTwo intentional fixture violations reproduced. The VM job was skipped on this hosted runner.\n");
    print!("{text}");
    if let Some(path) = std::env::var_os("GITHUB_STEP_SUMMARY") {
        std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)?
            .write_all(text.as_bytes())?;
    }
    Ok(())
}
