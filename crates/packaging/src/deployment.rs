//! Opt-in local deployment material. No signing, tenants or assignments.
use crate::{
    Error, Plan, Result, names, native, portable,
    project::{PUBLISHER, Project, bloatmark_example},
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transform {
    pub schema_version: u32,
    pub status: String,
    pub input_sha256: String,
    pub sha256: String,
    pub property: String,
    pub file: String,
}

pub fn transform(msi: &Path, out: &Path, property: &str, value: &str) -> Result<Transform> {
    if !matches!(property, "ARPCOMMENTS" | "ARPCONTACT")
        || value.is_empty()
        || value.len() > 128
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" .,_-@".contains(&b))
    {
        return Err(Error::Blocked(
            "only ARPCOMMENTS or ARPCONTACT and 1–128 plain ASCII characters are allowed".into(),
        ));
    }
    #[cfg(windows)]
    {
        let data = portable::read_local(msi, native::MAX_MSI)?;
        let info = native::inspect_bytes(data.clone())?;
        if Uuid::parse_str(&info.product_code).is_err() {
            return Err(Error::Blocked(
                "MST requires a valid base ProductCode".into(),
            ));
        }
        portable::new_dir(out)?;
        let bytes = crate::windows::mst(&data, out, property, value)?;
        let result = Transform {
            schema_version: 1,
            status: "applied_to_copy".into(),
            input_sha256: info.sha256,
            property: property.into(),
            sha256: portable::digest(&bytes),
            file: "change.mst".into(),
        };
        portable::write_new(&out.join("change.mst"), &bytes)?;
        portable::write_new(
            &out.join("transform.json"),
            &serde_json::to_vec_pretty(&result)?,
        )?;
        Ok(result)
    }
    #[cfg(not(windows))]
    {
        let _ = (msi, out);
        Err(Error::Unavailable(
            "MST generation needs Windows Installer".into(),
        ))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Intune {
    pub schema_version: u32,
    pub status: String,
    pub file: String,
    pub sha256: String,
    pub detect_product_code: String,
    pub detect_version: String,
    pub install: String,
    pub uninstall: String,
    pub return_codes: std::collections::BTreeMap<i32, String>,
}

pub fn export_intune(msi: &Path, out: &Path) -> Result<Intune> {
    let bytes = portable::read_local(msi, native::MAX_MSI)?;
    let info = native::inspect_bytes(bytes.clone())?;
    let code = Uuid::parse_str(&info.product_code)
        .map_err(|_| Error::Blocked("ProductCode is not a GUID".into()))?
        .braced()
        .to_string()
        .to_uppercase();
    if !crate::model::msi_version(&info.version) {
        return Err(Error::Blocked(
            "Intune detection requires a canonical MSI version".into(),
        ));
    }
    let result = Intune {
        schema_version: 1,
        status: "local_materials_unverified".into(),
        file: "package.msi".into(),
        sha256: info.sha256,
        detect_product_code: code.clone(),
        detect_version: info.version,
        install: "msiexec.exe /i package.msi /qn /norestart".into(),
        uninstall: format!("msiexec.exe /x {code} /qn /norestart"),
        return_codes: [
            (0, "success".into()),
            (3010, "reboot_required".into()),
            (1641, "reboot_initiated".into()),
        ]
        .into(),
    };
    portable::new_dir(out)?;
    portable::write_new(&out.join("package.msi"), &bytes)?;
    portable::write_new(
        &out.join("intune.json"),
        &serde_json::to_vec_pretty(&result)?,
    )?;
    Ok(result)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Msix {
    pub schema_version: u32,
    pub status: String,
    pub file: String,
    pub sha256: String,
    pub executable: String,
    pub file_count: usize,
    pub sdk: String,
}

/// Find the newest matching local SDK by numeric version. All the named
/// files must live next to each other in one SDK architecture directory.
pub(crate) fn sdk_directory(names: &[&str], architectures: &[&str]) -> Result<Option<PathBuf>> {
    if !cfg!(windows) {
        return Ok(None);
    }
    let Some(programs) = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from) else {
        return Ok(None);
    };
    let base = programs.join("Windows Kits").join("10").join("bin");
    if !base.is_absolute() || !base.is_dir() {
        return Ok(None);
    }
    let mut compilers = vec![];
    for item in std::fs::read_dir(base)? {
        let path = item?.path();
        let Some(version) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Ok(parts) = version
            .split('.')
            .map(str::parse::<u32>)
            .collect::<std::result::Result<Vec<_>, _>>()
        else {
            continue;
        };
        if parts.len() != 4 {
            continue;
        }
        for &arch in architectures {
            let folder = path.join(arch);
            if names.iter().all(|n| folder.join(n).is_file()) {
                compilers.push((parts.clone(), folder));
            }
        }
    }
    compilers.sort();
    let Some((_, dir)) = compilers.pop() else {
        return Ok(None);
    };
    for &file in names {
        portable::check_path(&dir.join(file))?;
    }
    Ok(Some(dir))
}

fn makeappx() -> Result<PathBuf> {
    let dir = sdk_directory(&["makeappx.exe"], &["x64"])?
        .ok_or_else(|| Error::Unavailable("Windows SDK x64 MakeAppx.exe not found".into()))?;
    Ok(dir.join("makeappx.exe"))
}

// This format targets simple x64 desktop Win32 executables. Reject a DLL,
// arbitrary bytes, or a differently targeted PE before invoking the SDK.
fn amd64_exe(data: &[u8]) -> bool {
    if !data.starts_with(b"MZ") {
        return false;
    }
    let Some(offset) = data
        .get(60..64)
        .and_then(|s| <[u8; 4]>::try_from(s).ok())
        .map(u32::from_le_bytes)
    else {
        return false;
    };
    let Some(pe) = data.get(offset as usize..) else {
        return false;
    };
    pe.starts_with(b"PE\0\0\x64\x86")
        && pe.len() >= 26
        && pe[22] & 2 != 0
        && pe[23] & 0x20 == 0
        && pe[24..26] == [0x0b, 0x02]
}

const LOGOS: [(&str, u32); 3] = [
    ("Store.png", 50),
    ("Square150.png", 150),
    ("Square44.png", 44),
];

fn logo(size: u32, branded: bool) -> Result<Vec<u8>> {
    if branded {
        let data: &[u8] = match size {
            44 => include_bytes!("../../../assets/brand/fugu-44.png"),
            50 => include_bytes!("../../../assets/brand/fugu-50.png"),
            150 => include_bytes!("../../../assets/brand/fugu-150.png"),
            _ => return Err(Error::Invalid("unavailable logo size".into())),
        };
        return Ok(data.to_vec());
    }
    let mut pixels = Vec::new();
    for y in 0..size {
        for x in 0..size {
            let (x, y) = (x * 100 / size, y * 100 / size);
            let rgb = if (20..63).contains(&x) && (30..42).contains(&y) {
                [239, 244, 251]
            } else if (20..80).contains(&x) && (55..67).contains(&y) {
                [76, 215, 179]
            } else {
                [20, 34, 52]
            };
            pixels.extend_from_slice(&rgb);
        }
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, size, size);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| Error::Invalid(e.to_string()))?;
    writer
        .write_image_data(&pixels)
        .map_err(|e| Error::Invalid(e.to_string()))?;
    writer.finish().map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(png)
}

fn manifest(project: &Project, executable: &str) -> String {
    let name = &project.app_id;
    let version = &project.version;
    let background = if project.details.is_none() && bloatmark_example(name, executable) {
        "#091820"
    } else {
        "transparent"
    };
    let display_name = names::xml(project.display_name());
    let publisher = names::xml(project.manufacturer());
    let executable = names::xml(&executable.replace('/', "\\"));
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
 xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
 xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
 IgnorableNamespaces="uap rescap">
  <Identity Name="{name}" Publisher="CN={PUBLISHER}" Version="{version}.0" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>{display_name}</DisplayName>
    <PublisherDisplayName>{publisher}</PublisherDisplayName>
    <Logo>Assets\Store.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.22621.0" />
  </Dependencies>
  <Resources><Resource Language="en-US" /></Resources>
  <Applications>
    <Application Id="Desktop" Executable="{executable}" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="{display_name}" Description="{display_name}" BackgroundColor="{background}"
        Square150x150Logo="Assets\Square150.png" Square44x44Logo="Assets\Square44.png" />
    </Application>
  </Applications>
  <Capabilities><rescap:Capability Name="runFullTrust" /></Capabilities>
</Package>
"#
    )
}

pub fn export_msix(plan: &Plan, store: &Path, out: &Path, executable: &str) -> Result<Msix> {
    let project = Project::resolve(plan, store)?;
    // The MSIX entry itself opens the chosen program from the Start menu.
    let reproduced = project.details.is_some()
        && project
            .links()
            .iter()
            .all(|link| link.file.target == executable && link.arguments.is_empty());
    if project.registry_guid.is_some() || (project.has_shortcut() && !reproduced) {
        return Err(Error::Blocked(
            "MSIX does not reproduce the optional MSI menu or registry settings".into(),
        ));
    }
    if !(3..=50).contains(&project.app_id.len()) || project.app_id.contains('_') {
        return Err(Error::Blocked(
            "MSIX identity needs 3–50 alphanumeric, dash or dot characters".into(),
        ));
    }
    if !executable.to_ascii_lowercase().ends_with(".exe")
        || !project
            .files
            .iter()
            .any(|f| f.target == executable && amd64_exe(&f.bytes))
    {
        return Err(Error::Blocked(
            "select an included x64 PE executable under app/".into(),
        ));
    }
    let tool = makeappx()?;
    let sdk = tool
        .parent()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_owned();
    portable::new_dir(out)?;
    let layout = out.join("layout");
    portable::new_dir(&layout)?;
    let assets = layout.join("Assets");
    portable::new_dir(&assets)?;
    let branded = project.details.is_none() && bloatmark_example(&project.app_id, executable);
    for (name, size) in LOGOS {
        portable::write_new(&assets.join(name), &logo(size, branded)?)?;
    }
    portable::write_new(
        &layout.join("AppxManifest.xml"),
        manifest(&project, executable).as_bytes(),
    )?;
    for f in &project.files {
        let path = layout.join(&f.target);
        if let Some(parent) = path.parent() {
            portable::ensure_dir(parent)?;
        }
        portable::write_new(&path, &f.bytes)?;
    }
    let output = std::process::Command::new(&tool)
        .current_dir(out)
        .args(["pack", "/no", "/d", "layout", "/p", "package.msix"])
        .output()?;
    if !output.status.success() {
        portable::write_new(&out.join("makeappx.stdout.log"), &output.stdout)?;
        portable::write_new(&out.join("makeappx.stderr.log"), &output.stderr)?;
        return Err(Error::Verification(format!(
            "MakeAppx pack returned {:?}. See local makeappx logs",
            output.status.code()
        )));
    }
    let probe = tempfile::tempdir_in(out)?;
    let unpacked = std::path::absolute(probe.path().join("unpacked"))?;
    let output = std::process::Command::new(&tool)
        .current_dir(out)
        .args(["unpack", "/no", "/p", "package.msix", "/d"])
        .arg(&unpacked)
        .output()?;
    if !output.status.success() {
        return Err(Error::Verification(format!(
            "MakeAppx unpack returned {:?}",
            output.status.code()
        )));
    }
    for f in &project.files {
        if portable::digest(&portable::read_local(
            &unpacked.join(&f.target),
            portable::MAX_TOTAL,
        )?) != f.digest
        {
            return Err(Error::Verification(
                "MSIX payload differs after extraction".into(),
            ));
        }
    }
    for (name, size) in LOGOS {
        let icon = portable::read_local(&unpacked.join("Assets").join(name), 1024 * 1024)?;
        if icon != logo(size, branded)? {
            return Err(Error::Verification(
                "MSIX logo differs after extraction".into(),
            ));
        }
    }
    let result = Msix {
        schema_version: 1,
        status: "unsigned_payload_checked".into(),
        file: "package.msix".into(),
        sdk,
        sha256: portable::digest(&portable::read_local(
            &out.join("package.msix"),
            native::MAX_MSI,
        )?),
        executable: executable.into(),
        file_count: project.files.len(),
    };
    portable::write_new(&out.join("msix.json"), &serde_json::to_vec_pretty(&result)?)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_fake_executables() {
        assert!(!amd64_exe(&[]));
        assert!(!amd64_exe(b"MZ"));
        let mut bad = vec![0xff; 64];
        bad[0..2].copy_from_slice(b"MZ");
        assert!(!amd64_exe(&bad));
    }

    #[test]
    fn bloatmark_brand_is_scoped_to_its_own_msix() {
        assert!(bloatmark_example("local.bloatmark", "app/bloatmark.exe"));
        assert!(!bloatmark_example("local.cedar", "app/bloatmark.exe"));
        assert!(!bloatmark_example("local.bloatmark", "app/Cedar.exe"));
        for (_, size) in LOGOS {
            let other = logo(size, false).unwrap();
            let branded = logo(size, true).unwrap();
            assert_ne!(other, branded);
            assert!(other.starts_with(b"\x89PNG"));
            let mut reader = png::Decoder::new(std::io::Cursor::new(branded))
                .read_info()
                .unwrap();
            assert_eq!(reader.info().size(), (size, size));
            assert_eq!(reader.info().color_type, png::ColorType::Rgba);
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut pixels).unwrap();
            let mut alpha = pixels.as_chunks::<4>().0.iter().map(|p| p[3]);
            assert!(alpha.clone().any(|a| a == 0));
            assert!(alpha.any(|a| a == 255));
        }
    }
}
