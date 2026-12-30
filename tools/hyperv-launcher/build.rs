use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let path = PathBuf::from("../../target/hyperv-lab/hardware-plan.json");
    println!("cargo:rerun-if-changed={}", path.display());
    let input = fs::read_to_string(path).unwrap_or_else(|_| "null".to_owned());
    fs::write(dir.join("reviewed.json"), input).unwrap();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = "../../assets/brand/Bloatmark.ico";
    println!("cargo:rerun-if-changed={icon}");
    fs::copy(icon, dir.join("brand.ico")).unwrap();
    fs::write(
        dir.join("app.rc"),
        r#"1 ICON "brand.ico"
1 VERSIONINFO
FILEVERSION 0,1,0,0
PRODUCTVERSION 0,1,0,0
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
    VALUE "FileDescription", "Bloatmark Hyper-V Lab\0"
    VALUE "FileVersion", "0.1.0\0"
    VALUE "ProductName", "Bloatmark\0"
    VALUE "ProductVersion", "0.1.0\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
    VALUE "Translation", 0x409, 1200
 END
END
"#,
    )
    .unwrap();
    if Command::new("rc.exe")
        .current_dir(&dir)
        .args(["/nologo", "/fo", "app.res", "app.rc"])
        .status()
        .is_ok_and(|s| s.success())
    {
        println!("cargo:rustc-link-arg={}", dir.join("app.res").display());
    }
}
