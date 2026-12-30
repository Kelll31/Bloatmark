//! Second owned Win32 packaging fixture. Compile and read back the local
//! Bloatmark CLI/Studio binary. Never start, install, sign or upload it.
use bloatmark_packaging::*;
use std::fs;
use std::path::PathBuf;

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [release, out] = args.as_slice() else {
        return Err(
            "Usage: bloatmark_package <release-bin-directory> <unused-output-directory>".into(),
        );
    };
    fs::create_dir(out)?;
    let temp = tempfile::tempdir_in(out)?;
    let store = out.join("objects");
    fs::copy(
        release.join("bloatmark.exe"),
        temp.path().join("bloatmark.exe"),
    )?;
    // Windows Installer needs a numeric product version. The EXE keeps the
    // complete pre-release name in its string resources.
    let version = concat!(
        env!("CARGO_PKG_VERSION_MAJOR"),
        ".",
        env!("CARGO_PKG_VERSION_MINOR"),
        ".",
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let mut plan = portable(temp.path(), &store, "local.bloatmark", version, true)?;
    plan.decide(
        "f00001",
        Decision::Include,
        "workspace-example",
        "Workspace-built CLI and Studio",
    )?;
    // MSIX registers its own entry point. The MSI links the no-argument
    // Windows entry point to the local Index and Studio in the Start menu.
    plan.save(&out.join("files.json"))?;
    plan.decide(
        "menu",
        Decision::Include,
        "workspace-example",
        "Launch the Bloatmark index",
    )?;
    plan.save(&out.join("plan.json"))?;
    let reviewed = Plan::load(&out.join("plan.json"))?;
    let source = export_wix(&reviewed, &store, &out.join("wix"))?;
    let dir = out.join("build");
    let built = build(&reviewed, &store, &dir, "native")?;
    let readback = inspect(&dir.join("package.msi"))?;
    if built.inspection != readback
        || readback.product_code != format!("{{{}}}", source.product_code)
        || readback.file_count != 1
        || readback.component_count != 1
        || readback.custom_actions != 0
        || readback.version != version
        || readback.product_name != "Bloatmark"
        || !["Shortcut", "Icon"]
            .iter()
            .all(|t| readback.tables.iter().any(|name| name == t))
        || verification(&dir)?.status != "not_run"
    {
        return Err("Bloatmark package read-back mismatch".into());
    }
    println!("{version} MSI  {} ({})", built.sha256, built.status);
    #[cfg(windows)]
    match export_msix(
        &Plan::load(&out.join("files.json"))?,
        &store,
        &out.join("msix"),
        "app/bloatmark.exe",
    ) {
        Ok(x) => println!("{version} MSIX {} ({})", x.sha256, x.status),
        Err(Error::Unavailable(reason)) => eprintln!("MSIX skipped: {reason}"),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
