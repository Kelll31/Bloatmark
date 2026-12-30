//! Build the public alpha with --alpha-only, or also build the two private
//! upgrade fixtures when the flag is omitted. Never install the packages.
use bloatmark_packaging::release;
use std::path::{Path, PathBuf};

fn jobs(alpha_only: bool) -> Vec<(&'static str, &'static str, Option<PathBuf>)> {
    let mut jobs = vec![("alpha", "0.1.0", None)];
    if alpha_only {
        return jobs;
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let previous = repo
        .join("out/lab-only/bloatmark/objects")
        .join(release::PREVIOUS_SHA256);
    let next = repo
        .join("out/hyperv/fixtures/bloatmark-0.1.1/objects")
        .join(release::NEXT_SHA256);
    jobs.push(("previous", "0.0.65535", Some(previous)));
    jobs.push(("next", "0.1.1", Some(next)));
    jobs
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let (alpha_only, portable, out) = match args.as_slice() {
        [portable, out] if !portable.as_os_str().to_string_lossy().starts_with("--") => {
            (false, portable, out)
        }
        [flag, portable, out] if flag == Path::new("--alpha-only") => (true, portable, out),
        _ => return Err(
            "Usage: alpha_msi [--alpha-only] <published-zip-directory> <unused-output-directory>"
                .into(),
        ),
    };
    if out.try_exists()? {
        return Err("choose a new output directory".into());
    }
    let mut products = std::collections::BTreeSet::new();
    let mut upgrade = None;
    for (name, version, replacement) in jobs(alpha_only) {
        let result = release::build(portable, version, replacement.as_deref(), &out.join(name))?;
        let info = &result.inspection;
        if !products.insert(info.product_code.clone())
            || upgrade.get_or_insert(info.upgrade_code.clone()) != &info.upgrade_code
            || info.file_count != 295
            || info.component_count != 296
            || info.custom_actions != 0
            || !info.warnings.is_empty()
        {
            return Err("unexpected release identity or payload".into());
        }
        println!(
            "{name} · {} · {} · {} · {}",
            info.product_name, info.version, result.sha256, result.database_api
        );
    }
    Ok(())
}

#[test]
fn public_build_has_no_private_inputs() {
    assert_eq!(jobs(true), [("alpha", "0.1.0", None)]);
    let all = jobs(false);
    assert_eq!(all.len(), 3);
    assert_eq!(all[0], jobs(true)[0]);
    assert!(all[1..].iter().all(|job| job.2.is_some()));
}
