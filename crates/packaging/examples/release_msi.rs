//! Package the current workspace version from a directory that `xtask verify`
//! has accepted. The operator passes the reviewed digest of its SHA256SUMS.
//! `--lab-next` labels a private build of the following prerelease instead,
//! which only serves to test upgrades. Never install either package here.
use bloatmark_packaging::release;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn publish(msi: &Path, out: &Path, version: &str, sha256: &str) -> Result<()> {
    let name = format!("Bloatmark-{version}-windows-x64.msi");
    std::fs::create_dir(out)?;
    std::fs::copy(msi, out.join(&name))?;
    std::fs::write(
        out.join(format!("{name}.sha256")),
        format!("{sha256}  {name}\n"),
    )?;
    Ok(())
}

fn main() -> Result<()> {
    let mut args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let lab = args.first().is_some_and(|a| a == Path::new("--lab-next"));
    if lab {
        args.remove(0);
    }
    let [portable, sums, out] = args.as_slice() else {
        return Err("Usage: release_msi [--lab-next] <portable-directory> <SHA256SUMS digest> <unused-output-directory>".into());
    };
    if out.try_exists()? {
        return Err("choose a new output directory".into());
    }
    let version = if lab {
        release::lab_next()?
    } else {
        release::CURRENT.into()
    };
    // PowerShell prints digests in upper case.
    let sums = sums.to_str().unwrap_or_default().to_ascii_lowercase();
    if sums.len() != 64 || !sums.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("the SHA256SUMS digest must have 64 hexadecimal digits".into());
    }
    std::fs::create_dir_all(out)?;
    let built = release::build_release(portable, &version, &sums, &out.join("build"))?;
    let info = &built.inspection;
    if info.custom_actions != 0 || !info.warnings.is_empty() {
        return Err("unexpected custom action or package warning".into());
    }
    // A private upgrade fixture never receives a public file name.
    if !lab {
        publish(
            &out.join("build/package.msi"),
            &out.join("public"),
            &version,
            &built.sha256,
        )?;
    }
    println!(
        "{} · {} · {} files · {} · database {} · ICE {}",
        info.product_name,
        info.version,
        info.file_count,
        built.sha256,
        built.database_api,
        built.ice
    );
    Ok(())
}
