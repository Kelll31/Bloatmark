// Windows PE resources shared by the CLI and the native editor.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
include!("version.rs");

fn compiler() -> Option<PathBuf> {
    let compiler = if cfg!(target_arch = "aarch64") {
        "arm64/rc.exe"
    } else {
        "x64/rc.exe"
    };
    if let Some(rc) = env::var_os("RC") {
        return Some(rc.into());
    }
    if let Some(rc) = env::var_os("PATH").and_then(|p| {
        env::split_paths(&p)
            .map(|p| p.join("rc.exe"))
            .find(|p| p.is_file())
    }) {
        return Some(rc);
    }
    let sdk = env::var_os("WindowsSdkDir")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("ProgramFiles(x86)").map(|d| PathBuf::from(d).join("Windows Kits/10"))
        })?;
    let mut kits: Vec<_> = fs::read_dir(sdk.join("bin"))
        .ok()?
        .flatten()
        .map(|d| d.path().join(compiler))
        .filter(|p| p.is_file())
        .collect();
    kits.sort_by_cached_key(|p| {
        p.ancestors()
            .nth(2)
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .split('.')
            .filter_map(|v| v.parse::<u32>().ok())
            .collect::<Vec<_>>()
    });
    kits.pop()
}
fn main() {
    let icon = Path::new("../../assets/brand/Bloatmark.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed=../../tools/windows.rs");
    println!("cargo:rerun-if-changed=../../tools/version.rs");
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let Some(rc) = compiler() else {
        println!("cargo:warning=rc.exe not found. The executable will use the default file icon.");
        return;
    };
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let filename = env::var("CARGO_PKG_NAME").unwrap();
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let digits = ["MAJOR", "MINOR", "PATCH"]
        .map(|k| env::var(format!("CARGO_PKG_VERSION_{k}")).unwrap())
        .join(",");
    // The fourth field orders prereleases. Windows ignores the text version.
    let build = release_ordinal(&env::var("CARGO_PKG_VERSION_PRE").unwrap())
        .expect("a final version or an alpha.N, beta.N or rc.N prerelease");
    let description = if filename == "bloatmark-studio" {
        "Bloatmark Studio"
    } else if filename == "bloatmark-community" {
        "Bloatmark Community"
    } else {
        "Bloatmark Index and CLI"
    };
    fs::copy(icon, dir.join("fugu.ico")).unwrap();
    fs::write(
        dir.join("app.rc"),
        format!(
            r#"
1 ICON "fugu.ico"
1 VERSIONINFO
FILEVERSION {digits},{build}
PRODUCTVERSION {digits},{build}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "{description}\0"
      VALUE "FileVersion", "{version}\0"
      VALUE "InternalName", "{filename}\0"
      VALUE "OriginalFilename", "{filename}.exe\0"
      VALUE "ProductName", "Bloatmark\0"
      VALUE "ProductVersion", "{version}\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
        ),
    )
    .unwrap();
    let ok = Command::new(rc)
        .current_dir(&dir)
        .args(["/nologo", "/fo", "app.res", "app.rc"])
        .status()
        .expect("Windows SDK resource compiler");
    assert!(ok.success(), "could not compile Windows icon");
    println!(
        "cargo:rustc-link-arg-bin={filename}={}",
        dir.join("app.res").display()
    );
}
