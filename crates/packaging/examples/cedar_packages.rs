//! Compile local packages for this workspace's two Cedar binaries.
//! Does not execute a payload, install a package, sign or publish anything.
use bloatmark_packaging::*;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [release, out] = args.as_slice() else {
        return Err(
            "Usage: cedar_packages <path-to-release-binaries> <unused-output-directory>".into(),
        );
    };
    fs::create_dir(out)?;
    let store = out.join("objects");
    let mut builds = Vec::new();
    for (name, version) in [("v1", "1.0.0"), ("v2", "1.1.0")] {
        let input = tempfile::tempdir_in(out)?;
        let binary = release.join(format!("cedar-{name}.exe"));
        fs::copy(&binary, input.path().join("Cedar.exe"))?;
        let root = out.join(name);
        fs::create_dir(&root)?;
        let mut plan = portable(input.path(), &store, "local.cedar", version, true)?;
        let note = "Owned Cedar executable compiled from crates/lab";
        plan.decide("f00001", Decision::Include, "cedar-example", note)?;
        // MSIX has an application entry point of its own. It must not silently
        // discard an approved MSI shortcut or HKLM value.
        plan.save(&root.join("files.json"))?;
        #[cfg(windows)]
        match export_msix(&plan, &store, &root.join("msix"), "app/Cedar.exe") {
            Ok(x) => println!("{version} MSIX {} ({})", x.sha256, x.status),
            Err(Error::Unavailable(reason)) => eprintln!("MSIX skipped: {reason}"),
            Err(e) => return Err(e.into()),
        }
        plan.decide_batch(
            &["menu".into(), "version".into()],
            Decision::Include,
            "cedar-example",
            "Cedar menu shortcut and version key",
        )?;
        plan.save(&root.join("plan.json"))?;
        export_wix(&plan, &store, &root.join("wix"))?;
        let build_dir = root.join("build");
        let result = build(&plan, &store, &build_dir, "native")?;
        let msi = build_dir.join("package.msi");
        let expected = plan
            .entries
            .iter()
            .find(|e| e.evidence_id == "f00001")
            .and_then(|e| e.source_ref.as_deref())
            .ok_or("missing Cedar digest")?;
        let checked = check_cedar_artifact(&msi, version, expected)?;
        if checked != result.inspection {
            return Err("Cedar preflight disagrees with the build".into());
        }
        write_job(
            &root.join("guest-preflight.json"),
            &serde_json::to_vec_pretty(&checked)?,
        )?;
        println!("{version} MSI  {} ({})", result.sha256, result.status);
        #[cfg(windows)]
        transform(&msi, &root.join("mst"), "ARPCOMMENTS", "Cedar lab fixture")?;
        export_intune(&msi, &root.join("intune"))?;
        builds.push(result);
    }
    let job = serde_json::json!({
        "schema_version":1,"baseline_sha256":builds[0].sha256,"candidate_sha256":builds[1].sha256
    });
    write_job(&out.join("job.json"), &serde_json::to_vec_pretty(&job)?)?;
    Ok(())
}

fn write_job(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = fs::File::create_new(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}
