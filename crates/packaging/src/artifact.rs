use crate::{
    Error, Inspection, Plan, Result, Verification, native, portable,
    project::{Project, WIX_VERSION},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    pub schema_version: u32,
    pub project: String,
    pub source: String,
    pub file_count: usize,
    pub wix_version: String,
    pub product_code: String,
    pub upgrade_code: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub schema_version: u32,
    pub status: String,
    pub file: String,
    pub sha256: String,
    pub source_sha256: String,
    pub backend: String,
    pub toolchain: String,
    pub inspection: Inspection,
    pub database_api: String,
    pub ice: String,
    pub verification: Verification,
}

pub trait PackageBackend {
    fn build(&self, plan: &Plan, store: &Path, out: &Path) -> Result<Build>;
}

pub struct Native;
pub struct Wix;

fn write_project(project: &Project, out: &Path) -> Result<Export> {
    portable::new_dir(out)?;
    let dir = out.join("payload");
    portable::new_dir(&dir)?;
    let mut hashes = BTreeSet::new();
    for file in &project.files {
        if hashes.insert(&file.digest) {
            portable::write_new(&dir.join(&file.digest), &file.bytes)?;
        }
    }
    if let Some(icon) = project.product_icon() {
        portable::write_new(&out.join(project.icon_name()), icon)?;
    }
    let xml = format!(
        "<Project Sdk=\"WixToolset.Sdk/{WIX_VERSION}\">\n  <PropertyGroup>\n    <InstallerPlatform>x64</InstallerPlatform>\n    <OutputType>Package</OutputType>\n  </PropertyGroup>\n</Project>\n"
    );
    portable::write_new(&out.join("Package.wixproj"), xml.as_bytes())?;
    let source = project.wix_source(native::code_page(project).id());
    portable::write_new(&out.join("Package.wxs"), source.as_bytes())?;
    portable::write_new(&out.join(".gitignore"), b"payload/\nbin/\nobj/\n")?;
    let result = Export {
        schema_version: 1,
        project: "Package.wixproj".into(),
        source: "Package.wxs".into(),
        file_count: project.files.len(),
        wix_version: WIX_VERSION.into(),
        product_code: project.product.clone(),
        upgrade_code: project.upgrade.clone(),
    };
    portable::write_new(
        &out.join("export.json"),
        &serde_json::to_vec_pretty(&result)?,
    )?;
    Ok(result)
}

pub fn export_wix(plan: &Plan, store: &Path, out: &Path) -> Result<Export> {
    write_project(&Project::resolve(plan, store)?, out)
}

fn wix_binary() -> Result<PathBuf> {
    let path=std::env::var_os("BLOATMARK_WIX").map(PathBuf::from)
        .ok_or_else(|| Error::Unavailable(format!("configure BLOATMARK_WIX with an absolute path to WiX {WIX_VERSION} after reviewing its terms")))?;
    if !path.is_absolute()
        || !path.is_file()
        || !path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("wix.exe"))
    {
        return Err(Error::Unavailable(
            "BLOATMARK_WIX must be an absolute path to wix.exe".into(),
        ));
    }
    portable::check_path(&path)?;
    // Never pass EULA acceptance, download tools, or locate an executable in
    // the project directory. Only an explicitly configured compiler is used.
    let output = Command::new(&path).arg("--version").output()?;
    let version = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || version.trim().split('+').next() != Some(WIX_VERSION) {
        return Err(Error::Unavailable(format!("expected WiX {WIX_VERSION}")));
    }
    Ok(path)
}

fn finish(
    source_sha256: &str,
    project: &Project,
    out: &Path,
    backend: &str,
    toolchain: &str,
) -> Result<Build> {
    let path = out.join("package.msi");
    let bytes = portable::read_local(&path, native::MAX_MSI)?;
    let inspection = if backend == "wix" {
        native::verify_wix_bytes(bytes, project)?
    } else {
        native::verify_bytes(bytes, project)?
    };
    #[cfg(windows)]
    let database_api = {
        crate::windows::cross_check(&path, &inspection, project)?;
        if backend != "wix" {
            crate::windows::check_summary(&path, project)?;
        }
        "passed"
    };
    #[cfg(not(windows))]
    let database_api = "skipped: Windows Installer is unavailable";
    let result = Build {
        schema_version: 1,
        status: "built_unverified".into(),
        file: "package.msi".into(),
        sha256: inspection.sha256.clone(),
        source_sha256: source_sha256.into(),
        backend: backend.into(),
        toolchain: toolchain.into(),
        database_api: database_api.into(),
        ice: run_ice(out)?,
        verification: Verification::pending(&inspection.sha256),
        inspection,
    };
    portable::write_new(
        &out.join("build.json"),
        &serde_json::to_vec_pretty(&result)?,
    )?;
    Ok(result)
}

#[cfg(not(windows))]
fn run_ice(_out: &Path) -> Result<String> {
    Ok("skipped: Microsoft Windows SDK is unavailable".into())
}

/// ICE databases contain executable validation actions. Never take the
/// validator or CUB file from the input, working directory or a PATH search.
#[cfg(windows)]
fn run_ice(out: &Path) -> Result<String> {
    let skipped =
        "skipped: Windows Installer SDK Msival2.exe and darice.cub were not found together";
    let Some(dir) =
        crate::deployment::sdk_directory(&["Msival2.exe", "darice.cub"], &["x64", "x86"])?
    else {
        return Ok(skipped.into());
    };
    let (tool, cube) = (dir.join("Msival2.exe"), dir.join("darice.cub"));
    let output = Command::new(tool)
        .current_dir(out)
        .arg("package.msi")
        .arg(cube)
        .args(["-f", "-l", "ice.log"])
        .output()?;
    if !output.status.success() || !out.join("ice.log").is_file() {
        return Err(Error::Verification(format!(
            "Msival2 returned {:?} or produced no diagnostic file",
            output.status.code()
        )));
    }
    // ICE results can be localized. Leave warnings and errors for review
    // instead of interpreting a successful process exit as a passed suite.
    Ok("executed: review ice.log before verification".into())
}

impl PackageBackend for Native {
    fn build(&self, plan: &Plan, store: &Path, out: &Path) -> Result<Build> {
        let project = Project::resolve(plan, store)?;
        build_native(&project, &plan.source_sha256, out)
    }
}

pub(crate) fn build_native(project: &Project, source_sha256: &str, out: &Path) -> Result<Build> {
    let bytes = native::assemble(project)?;
    portable::new_dir(out)?;
    portable::write_new(&out.join("package.msi"), &bytes)?;
    drop(bytes);
    finish(
        source_sha256,
        project,
        out,
        "native",
        "msi 0.11.1 / cab 0.6.0",
    )
}

impl PackageBackend for Wix {
    fn build(&self, plan: &Plan, store: &Path, out: &Path) -> Result<Build> {
        let project = Project::resolve(plan, store)?;
        let wix = wix_binary()?;
        portable::new_dir(out)?;
        let source = out.join("source");
        write_project(&project, &source)?;
        let output = Command::new(wix)
            .current_dir(&source)
            .args([
                "build",
                "Package.wxs",
                "-arch",
                "x64",
                "-o",
                "../package.msi",
            ])
            .output()?;
        if !output.status.success() {
            return Err(Error::Unavailable(format!(
                "WiX exited with {:?}. Check installed dependencies and your EULA status. No license was accepted",
                output.status.code()
            )));
        }
        finish(&plan.source_sha256, &project, out, "wix", WIX_VERSION)
    }
}

pub fn build(plan: &Plan, store: &Path, out: &Path, backend: &str) -> Result<Build> {
    match backend {
        "native" => Native.build(plan, store, out),
        "wix" => Wix.build(plan, store, out),
        _ => Err(Error::Invalid("backend must be native or wix".into())),
    }
}
