//! Collect notices for the default Windows x64 portable programs. Both Cargo
//! queries are offline. Metadata alone also contains unrelated developer tools.
use crate::{Result, digest, root};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const TARGET: &str = "x86_64-pc-windows-msvc";
pub(super) const FILE: &str = "THIRD-PARTY-NOTICES.txt";
const ICED_LICENSE: &str = "fc9086ba4eba4b77e4c603906362742bc3715ffa2c7810c6074fe7780d3a0398";
const ICED_FONT: &str = "2289860dbd2201295bf451deb155561abf4b1fb06899d6f1f81eb294bfebb7ec";

fn reviewed(bytes: &[u8], expected: &str, item: &str) -> Result<()> {
    if digest(bytes) != expected {
        return Err(format!("review updated Iced {item} before packaging").into());
    }
    Ok(())
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}
#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    license: Option<String>,
    source: Option<String>,
    manifest_path: PathBuf,
}

fn cargo(args: &[&str]) -> Result<String> {
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root())
        .args(args)
        .args(["--locked", "--offline"])
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "offline cargo {} failed: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn notice_name(file: &str) -> bool {
    let upper = file.to_ascii_uppercase();
    matches!(
        upper.split(['.', '-']).next(),
        Some("LICENSE" | "LICENCE" | "COPYING" | "COPYRIGHT" | "NOTICE" | "UNLICENSE" | "AUTHORS")
    )
}

fn read(path: &Path) -> Result<String> {
    let info = path.symlink_metadata()?;
    if !info.is_file() || info.len() > 256 * 1024 {
        return Err("unreviewed notice type or size".into());
    }
    let body = fs::read_to_string(path)?.replace("\r\n", "\n");
    if body.trim().is_empty() || body.contains('\0') {
        return Err("empty or binary license notice".into());
    }
    Ok(body)
}

// Supplemental files and upstream revisions are documented in assets/licenses.
// Keep each exception bound to a specific reviewed release.
fn supplement(id: &str, iced: &Path) -> Result<Vec<String>> {
    let names: &[&str] = match id {
        "clipboard-win 5.5.1" => &["clipboard-win-BSL.txt"],
        "lyon_geom 1.0.20" | "lyon_path 1.0.19" => &["lyon-MIT.txt"],
        "zune-core 0.4.12" | "zune-jpeg 0.4.21" => &["zune-notice.txt", "zune-ZLIB.txt"],
        "iced_core 0.14.0"
        | "iced_debug 0.14.0"
        | "iced_futures 0.14.0"
        | "iced_graphics 0.14.0"
        | "iced_program 0.14.0"
        | "iced_renderer 0.14.0"
        | "iced_runtime 0.14.0"
        | "iced_tiny_skia 0.14.1"
        | "iced_widget 0.14.2"
        | "iced_winit 0.14.1" => return Ok(vec![read(iced)?]),
        _ => return Err(format!("review missing upstream license for {id}").into()),
    };
    names
        .iter()
        .map(|name| read(&root().join("assets/licenses").join(name)))
        .collect()
}

fn package_texts(id: &str, package: &Package, iced: &Path) -> Result<Vec<String>> {
    let folder = package
        .manifest_path
        .parent()
        .ok_or("missing crate directory")?;
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let item = entry?;
        if item.file_name().to_str().is_some_and(notice_name) && item.file_type()?.is_file() {
            files.push(item.path());
        }
    }
    files.sort();
    if files.is_empty() {
        return supplement(id, iced);
    }
    files.iter().map(|path| read(path)).collect()
}

pub(super) fn generate() -> Result<String> {
    let tree = cargo(&[
        "tree",
        "--target",
        TARGET,
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--no-dedupe",
        "--format",
        "{p}",
        "-p",
        "bloatmark",
        "-p",
        "bloatmark-studio",
        "-p",
        "bloatmark-community",
    ])?;
    let metadata: Metadata = serde_json::from_str(&cargo(&[
        "metadata",
        "--format-version",
        "1",
        "--filter-platform",
        TARGET,
    ])?)?;
    let mut packages = BTreeMap::new();
    for p in metadata.packages {
        let key = format!("{} {}", p.name, p.version);
        if packages.insert(key, p).is_some() {
            return Err("duplicate Cargo source identity".into());
        }
    }
    let iced = packages
        .get("iced 0.14.0")
        .and_then(|p| p.manifest_path.parent())
        .ok_or("review Iced license for updated workspace")?
        .join("LICENSE");
    let icons = packages
        .get("iced_graphics 0.14.0")
        .and_then(|p| p.manifest_path.parent())
        .ok_or("review Iced icon font for updated workspace")?
        .join("fonts/Iced-Icons.ttf");
    reviewed(&fs::read(&iced)?, ICED_LICENSE, "license")?;
    reviewed(&fs::read(icons)?, ICED_FONT, "icon font")?;
    let mut names = BTreeSet::new();
    for line in tree.lines().filter(|s| !s.trim().is_empty()) {
        let mut words = line.split_whitespace();
        let name = words.next().ok_or("missing Cargo name")?;
        let version = words
            .next()
            .and_then(|v| v.strip_prefix('v'))
            .ok_or("missing Cargo version")?;
        let id = format!("{name} {version}");
        let p = packages.get(&id).ok_or("Cargo tree and metadata differ")?;
        if let Some(source) = &p.source {
            if source != "registry+https://github.com/rust-lang/crates.io-index" {
                return Err(format!("review non-registry package {id}").into());
            }
            names.insert(id);
        }
    }
    if names.is_empty() {
        return Err("empty dependency graph".into());
    }
    let mut doc = format!(
        "Bloatmark | Windows x64 | Third-party notices\n\nDefault Cargo dependencies of the reader, Studio and community tool.\n{} package versions. The identifiers in brackets refer to the full notices below.\nFont licenses are in assets/fonts and assets/licenses/iced-icons-OFL.txt.\nSee docs/LICENSING.md for artwork credits and the Iced source review.\n\n",
        names.len()
    );
    let mut bodies = Vec::new();
    for id in names {
        let p = &packages[&id];
        let declaration = p
            .license
            .as_deref()
            .ok_or("review missing package license expression")?;
        write!(doc, "{id} | {declaration} |")?;
        for body in package_texts(&id, p, &iced)? {
            let i = bodies.iter().position(|v| v == &body).unwrap_or_else(|| {
                bodies.push(body);
                bodies.len() - 1
            });
            write!(doc, " [{}]", i + 1)?;
        }
        doc.push('\n');
    }
    for (i, body) in bodies.iter().enumerate() {
        writeln!(doc, "\n----- [{}] -----\n\n{body}", i + 1)?;
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_embedded_iced_assets_need_review() {
        let contents = b"reviewed text";
        assert!(reviewed(contents, &digest(contents), "license").is_ok());
        assert!(reviewed(contents, ICED_LICENSE, "license").is_err());
        assert!(reviewed(contents, ICED_FONT, "icon font").is_err());
        let credit = read(&root().join("assets/licenses/iced-icons-OFL.txt")).unwrap();
        for text in [
            "fontello.com",
            "Dave Gandy",
            "SIL OPEN FONT LICENSE Version 1.1",
            "DISCLAIMER",
        ] {
            assert!(credit.contains(text));
        }
    }
    #[test]
    fn supplemental_texts_require_reviewed_versions() {
        assert_eq!(
            supplement("zune-core 0.4.12", Path::new("unused"))
                .unwrap()
                .len(),
            2
        );
        assert!(supplement("zune-core 0.99.0", Path::new("unused")).is_err());
        assert!(
            read(&root().join("assets/licenses/lyon-MIT.txt"))
                .unwrap()
                .contains("Copyright (c) 2013")
        );
    }
    #[test]
    fn notice_names_do_not_match_unrelated_files() {
        for file in ["LICENSE", "LICENSE-APACHE", "copyright.txt", "NOTICE.md"] {
            assert!(notice_name(file));
        }
        for file in ["LICENSES", "secrets.txt", "COPYING2", "README.md"] {
            assert!(!notice_name(file));
        }
    }
}
