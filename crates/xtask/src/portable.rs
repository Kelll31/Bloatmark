//! Assemble only a tested, redistributable subset. No secrets, VM data or
//! installable packages are needed for the portable reader and demo.
mod notices;
mod start;
use crate::{Result, digest, root};
use bloatmark_i18n::Lang;
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs,
    io::{Read, Write},
    path::{Component, Path},
    process::Command,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn files(dir: &Path) -> Result<Vec<String>> {
    fn visit(base: &Path, dir: &Path, result: &mut Vec<String>) -> Result {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let path = entry.path();
            if ty.is_file() {
                let name = path
                    .strip_prefix(base)?
                    .to_str()
                    .ok_or("non-UTF8 name")?
                    .replace('\\', "/");
                safe(&name)?;
                result.push(name);
            } else if ty.is_dir() {
                visit(base, &path, result)?;
            } else {
                return Err(format!("invalid file type at {}", path.display()).into());
            }
        }
        Ok(())
    }
    let mut list = vec![];
    visit(dir, dir, &mut list)?;
    list.sort();
    Ok(list)
}
fn safe(name: &str) -> Result {
    if name.is_empty()
        || name.contains([':', '\\', '\r', '\n'])
        || name.starts_with('/')
        || name.split('/').any(|p| {
            p.is_empty() || p == "." || p == ".." || p == ".git" || p.ends_with([' ', '.'])
        })
        || Path::new(name)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(format!("unsafe member path {name:?}").into());
    }
    Ok(())
}
// The only XML in a source distribution is the reviewed, unexpanded lab
// template. Enforce this on the bytes sent to the writer, including when a
// developer accidentally saves a populated Windows answer file in its place.
const LAB_TEMPLATE: &str = "tools/hyperv/src/answer.xml";
const README_DEMO: &str = "docs/images/compare-en.gif";

fn reviewed_template(data: &[u8]) -> bool {
    const SHA256: &str = "92eceb9301b881d0e4c76717c3f608a40b15e65713fcea6efb6464217671b5e7";
    std::str::from_utf8(data)
        .is_ok_and(|text| digest(text.replace("\r\n", "\n").as_bytes()) == SHA256)
}
// Both archives must carry the project's complete notice. Ignore only
// CRLF/LF differences introduced when checking out a Windows working tree.
const LICENSE: &str = include_str!("../../../LICENSE");

fn project_notice(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .is_ok_and(|s| s.replace("\r\n", "\n") == LICENSE.replace("\r\n", "\n"))
}

const PUBLIC_SERIES: &str = "site/v1/series";
fn pack(dir: &Path, names: &[String], directories: &[&str], dst: &Path) -> Result {
    let parent = dst
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    let mut zip = ZipWriter::new(file.as_file_mut());
    let mut checks = vec![];
    let mut unique = BTreeSet::new();
    for name in names {
        safe(name)?;
        if !unique.insert(name.to_lowercase()) {
            return Err("duplicate ZIP path".into());
        }
        let src = dir.join(name);
        if !src.symlink_metadata()?.file_type().is_file()
            || !src.canonicalize()?.starts_with(dir.canonicalize()?)
        {
            return Err(format!("invalid source {name}").into());
        }
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )?;
        let data = fs::read(src)?;
        if name == "LICENSE" && !project_notice(&data) {
            return Err("unexpected project license in distribution".into());
        }
        if name == LAB_TEMPLATE && !reviewed_template(&data) {
            return Err("unreviewed or populated Windows answer file".into());
        }
        zip.write_all(&data)?;
        checks.push(digest(&data));
    }
    // A valid empty catalog has an explicit series directory. There is no
    // JSON member from which an unzip utility could reconstruct this path.
    for &name in directories {
        safe(name)?;
        let src = dir.join(name);
        if !unique.insert(name.to_lowercase())
            || !src.symlink_metadata()?.file_type().is_dir()
            || !src.canonicalize()?.starts_with(dir.canonicalize()?)
        {
            return Err(format!("invalid directory {name}").into());
        }
        zip.add_directory(format!("{name}/"), SimpleFileOptions::default())?;
    }
    zip.finish()?.sync_all()?;
    let mut archive = ZipArchive::new(file.reopen()?)?;
    if archive.len() != names.len() + directories.len() {
        return Err("archive inventory mismatch".into());
    }
    for (i, name) in names.iter().enumerate() {
        let mut f = archive.by_index(i)?;
        if f.name()?.as_ref() != name.as_str() || f.enclosed_name().is_none() {
            return Err(format!("unexpected ZIP entry {i}").into());
        }
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        if digest(&buf) != checks[i] {
            return Err(format!("ZIP data changed for {name}").into());
        }
    }
    for (i, name) in directories.iter().enumerate() {
        let f = archive.by_index(names.len() + i)?;
        if !f.is_dir() || f.enclosed_name().is_none() || f.name()?.as_ref() != format!("{name}/") {
            return Err(format!("unexpected ZIP directory {name}").into());
        }
    }
    drop(archive);
    file.persist_noclobber(dst)?;
    println!(
        "{} files · {} · SHA256 {}",
        names.len(),
        dst.display(),
        digest(&fs::read(dst)?)
    );
    Ok(())
}
fn run(bin: &Path, dir: &Path, args: &[&str]) -> Result {
    let result = Command::new(bin).current_dir(dir).args(args).output()?;
    if !result.status.success() {
        return Err(format!(
            "{} exited {}: {}",
            bin.display(),
            result.status,
            String::from_utf8_lossy(&result.stderr)
        )
        .into());
    }
    Ok(())
}
fn write_sums(dir: &Path) -> Result {
    let mut list = String::new();
    for name in files(dir)? {
        writeln!(list, "{}  {name}", digest(&fs::read(dir.join(&name))?))?;
    }
    fs::write(dir.join("SHA256SUMS"), list)?;
    Ok(())
}
fn link(root: &Path, page: &Path, url: &str) -> Result {
    let (path, anchor) = url.split_once('#').unwrap_or((url, ""));
    let target = if path.is_empty() && !anchor.is_empty() {
        page.to_owned()
    } else {
        if path.contains([':', '\\', '?', '%']) || path.starts_with('/') || path.is_empty() {
            return Err(format!("nonlocal URL {url:?} in {}", page.display()).into());
        }
        page.parent()
            .ok_or("missing parent")?
            .join(path)
            .canonicalize()
            .map_err(|e| format!("broken link {url} in {}: {e}", page.display()))?
    };
    if !target.starts_with(root) || !target.is_file() {
        return Err(format!("link outside bundle {url}").into());
    }
    if !anchor.is_empty() && !fs::read_to_string(&target)?.contains(&format!(r#"id="{anchor}""#)) {
        return Err(format!("missing destination {url} in {}", page.display()).into());
    }
    Ok(())
}
// The portable reference material lives under docs/examples, outside any
// repository workflow directory. Never include a real contributor opt-out list.
const GUIDE_SAMPLES: &[(&str, &str)] = &[
    (".github/workflows/checks.yml", "checks.yml"),
    (".github/workflows/recognition.yml", "recognition.yml"),
    (
        "tests/vectors/v1/contracts/demo-plan.schema.json",
        "demo-plan.schema.json",
    ),
    (
        "tests/vectors/v1/contracts/demo-series.schema.json",
        "demo-series.schema.json",
    ),
    ("crates/cli/examples/ci_summary.rs", "ci_summary.rs"),
    ("crates/i18n/build.rs", "i18n-build.rs"),
    ("community/hidden.json", "exclusions-example.json"),
];

fn guide(src: &Path, dst: &Path, in_docs: bool) -> Result {
    let mut text = fs::read_to_string(src)?;
    // Each remote badge occupies its own line in the repository headers.
    if !in_docs
        && matches!(
            src.file_name().and_then(|name| name.to_str()),
            Some("README.md" | "README.ru.md" | "README.es.md")
        )
    {
        const REMOTE_BADGES: [&str; 3] = [
            r#"src="https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/"#,
            r#"src="https://rustyard.store/badge.svg""#,
            r#"src="https://awesome.re/mentioned-badge-flat.svg""#,
        ];
        text = text
            .split_inclusive('\n')
            .filter(|line| !REMOTE_BADGES.iter().any(|&src| line.contains(src)))
            .collect();
    }
    let (from, to) = if in_docs {
        ("../", "examples/")
    } else {
        ("", "docs/examples/")
    };
    for &(path, name) in GUIDE_SAMPLES {
        text = text.replace(&format!("]({from}{path})"), &format!("]({to}{name})"));
    }
    fs::write(dst, text)?;
    Ok(())
}

// The shipped guides use inline Markdown links. Remote references are left
// untouched, and their destinations are never requested during packaging.
fn guide_links(root: &Path, page: &Path) -> Result<usize> {
    let text = fs::read_to_string(page)?;
    let mut total = 0;
    for tail in text.split("](").skip(1) {
        let url = tail.split_once(')').ok_or("unfinished Markdown link")?.0;
        if url.starts_with("https://") || url.starts_with("http://") || url.starts_with('#') {
            continue;
        }
        let path = url.split('#').next().unwrap_or_default();
        if path.is_empty() || path.contains([':', '\\', '?', '%']) || path.starts_with('/') {
            return Err(format!("invalid Markdown link {url:?} in {}", page.display()).into());
        }
        let target = page
            .parent()
            .ok_or("missing Markdown parent")?
            .join(path)
            .canonicalize()
            .map_err(|e| format!("broken guide link {url} in {}: {e}", page.display()))?;
        if !target.starts_with(root) {
            return Err(format!("guide link outside bundle {url}").into());
        }
        total += 1;
    }
    Ok(total)
}

// The pilot is a display-only measurement. Compare the rendered data against
// the pinned in-process pair rather than validating an arbitrary public import.
// This also catches a changed number if SHA256SUMS was regenerated afterwards.
fn verify_pilot(dir: &Path) -> Result {
    use bloatmark_core::{compare, pilot};

    let [old, new] = pilot::seven_zip().ok_or("missing verified 7-Zip study")?;
    let check = |path: &Path, expected: &[u8]| -> Result {
        if fs::read(path)? != expected {
            return Err(format!(
                "7-Zip study differs from the embedded data at {}",
                path.display()
            )
            .into());
        }
        Ok(())
    };
    for name in ["demo", "site/demo"] {
        let demo = dir.join(name);
        for stale in [
            "demo.sqlite",
            "plan.json",
            "plan-include.json",
            "plan-exclude.json",
            "lint.json",
        ] {
            if demo.join(stale).try_exists()? {
                return Err("training files mixed with 7-Zip results".into());
            }
        }
        for (path, side) in [("v1.json", old), ("v2.json", new)] {
            check(&demo.join(path), &serde_json::to_vec_pretty(side)?)?;
        }
        for (path, a, b) in [
            ("comparison.json", old, new),
            ("reverse/comparison.json", new, old),
        ] {
            let mut result = compare(&a.view(), &b.view());
            if !result.compatible {
                return Err("incompatible 7-Zip study".into());
            }
            result.base_id = a.id();
            result.candidate_id = b.id();
            check(&demo.join(path), &serde_json::to_vec_pretty(&result)?)?;
        }
    }
    for &lang in Lang::all() {
        check(
            &dir.join(start::filename(lang)),
            start::page(lang)?.as_bytes(),
        )?;
    }
    Ok(())
}

pub(super) fn verify(dir: &Path) -> Result {
    let dir = dir.canonicalize()?;
    if !dir.join(PUBLIC_SERIES).is_dir() {
        return Err("portable catalog is missing the series directory".into());
    }
    let mut expected = BTreeSet::new();
    for line in fs::read_to_string(dir.join("SHA256SUMS"))?.lines() {
        let (hash, path) = line.split_once("  ").ok_or("malformed checksum")?;
        safe(path)?;
        if !expected.insert(path.to_owned()) || path == "SHA256SUMS" {
            return Err("duplicate checksum".into());
        }
        let target = dir.join(path);
        if !target.canonicalize()?.starts_with(&dir) || digest(&fs::read(&target)?) != hash {
            return Err(format!("changed item {path}").into());
        }
    }
    let actual = files(&dir)?
        .into_iter()
        .filter(|p| p != "SHA256SUMS")
        .collect::<BTreeSet<_>>();
    if expected != actual {
        return Err("checksum inventory mismatch".into());
    }
    if !actual.contains("LICENSE") || !project_notice(&fs::read(dir.join("LICENSE"))?) {
        return Err("missing or changed MIT license".into());
    }
    for required in [
        notices::FILE,
        "docs/LICENSING.md",
        "assets/licenses/iced-icons-OFL.txt",
        "demo/comparison.json",
        "demo/reverse/comparison.json",
        "demo/v1.json",
        "demo/v2.json",
        "START.html",
        "demo/comparison.svg",
        "site/index.html",
        "community/index.html",
        "bloatmark.exe",
        "bloatmark-community.exe",
        "bloatmark-studio.exe",
    ] {
        if !actual.contains(required) {
            return Err(format!("missing {required}").into());
        }
    }
    let mut links = 0usize;
    let mut pages = 0usize;
    let mut references = 0usize;
    for &lang in Lang::all() {
        if !actual.contains(&start::filename(lang)) {
            return Err(format!("missing start page for {lang}").into());
        }
    }
    for path in &actual {
        let file = dir.join(path);
        if path.ends_with(".md") {
            references += guide_links(&dir, &file)?;
        }
        if path.ends_with(".html") {
            pages += 1;
            let doc = fs::read_to_string(&file)?;
            if doc.to_lowercase().contains("<script")
                || doc.contains("[missing]")
                || doc.contains("BLOATMARK_PRIVATE_SENTINEL")
            {
                return Err(format!("invalid document {path}").into());
            }
            for tag in ["href=\"", "src=\"", "srcset=\""] {
                for attr in doc.split(tag).skip(1) {
                    let url = attr.split_once('"').ok_or("unclosed URL")?.0;
                    link(&dir, &file, url)?;
                    links += 1;
                }
            }
        }
        if path.ends_with(".exe")
            && !matches!(
                path.as_str(),
                "bloatmark.exe" | "bloatmark-studio.exe" | "bloatmark-community.exe"
            )
        {
            return Err(format!("unexpected executable {path}").into());
        }
        if path.starts_with("community/")
            && path.ends_with(".svg")
            && path.matches('.').count() != 1
        {
            return Err("localized award found".into());
        }
    }
    let people: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("community/contributors.json"))?)?;
    if people["preview"] != true {
        return Err("expected only the fictional award preview".into());
    }
    verify_pilot(&dir)?;
    if fs::read_dir(dir.join(PUBLIC_SERIES))?.next().is_some() {
        return Err("bundled pilot must stay outside the empty public catalog".into());
    }
    println!(
        "{} entries, {pages} pages and {links} local HTML links and {references} guide links verified",
        expected.len()
    );
    Ok(())
}

pub(super) fn build(bin_dir: &Path, out: &Path) -> Result {
    let folder = out
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("expected output directory")?;
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let archive = parent.join(format!("{folder}.zip"));
    if out.exists() || archive.exists() {
        return Err("use a fresh output directory".into());
    }
    let scratch = tempfile::Builder::new()
        .prefix("bundle-")
        .tempdir_in(parent)?;
    let dir = scratch.path().canonicalize()?;
    for name in [
        "bloatmark.exe",
        "bloatmark-studio.exe",
        "bloatmark-community.exe",
    ] {
        fs::copy(bin_dir.join(name), dir.join(name))?;
    }
    for name in [
        "budgets.toml",
        "LICENSE",
        "CHANGELOG.md",
        "SECURITY.md",
        "CODE_OF_CONDUCT.md",
        "README.md",
        "README.ru.md",
        "README.es.md",
        "CONTRIBUTING.md",
        "CONTRIBUTING.es.md",
        "CONTRIBUTING.ru.md",
    ] {
        if name.ends_with(".md") {
            guide(&root().join(name), &dir.join(name), false)?;
        } else {
            fs::copy(root().join(name), dir.join(name))?;
        }
    }
    for section in [
        "assets/fonts",
        "assets/brand",
        "assets/motion/frames",
        "docs/examples",
        "docs",
        "recipes",
        "labs",
    ] {
        fs::create_dir_all(dir.join(section))?;
    }
    for &(path, name) in GUIDE_SAMPLES {
        let dst = dir.join("docs/examples").join(name);
        if path == "community/hidden.json" {
            fs::write(dst, "[]\n")?;
        } else {
            fs::copy(root().join(path), dst)?;
        }
    }
    for folder in ["labs", "recipes", "locales", "assets/motion/frames"] {
        for name in files(&root().join(folder))? {
            if name.ends_with(".toml") || name.ends_with(".svg") || name.ends_with(".md") {
                let path = Path::new(folder).join(name);
                let output = dir.join(&path);
                if let Some(parent) = output.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(root().join(&path), output)?;
            }
        }
    }
    for file in files(&root().join("assets/fonts"))? {
        let path = Path::new("assets/fonts").join(file);
        fs::copy(root().join(&path), dir.join(path))?;
    }
    for name in ["puff-on-light.svg", "puff-on-dark.svg", "fugu.svg"] {
        let path = Path::new("assets/brand").join(name);
        fs::copy(root().join(&path), dir.join(path))?;
    }
    fs::write(
        dir.join("assets/motion/fugu-loop.svg"),
        bloatmark_puff::demo_svg(),
    )?;
    for path in files(&root().join("docs"))? {
        let from = Path::new("docs").join(&path);
        if path.ends_with(".md")
            || path.ends_with(".png")
            || from == Path::new(README_DEMO)
            || path.ends_with(".svg")
            || path.ends_with(".yml")
        {
            let dst = dir.join(&from);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            if path.ends_with(".md") {
                guide(&root().join(from), &dst, true)?;
            } else {
                fs::copy(root().join(from), dst)?;
            }
        }
    }
    fs::write(dir.join(notices::FILE), notices::generate()?)?;
    let icons_license = Path::new("assets/licenses/iced-icons-OFL.txt");
    fs::create_dir_all(dir.join("assets/licenses"))?;
    fs::copy(root().join(icons_license), dir.join(icons_license))?;
    let cli = dir.join("bloatmark.exe");
    run(&cli, &dir, &["demo", "--out", "demo", "--lang", "en"])?;
    run(
        &cli,
        &dir,
        &["index", "build", "--out", "site", "--lang", "en"],
    )?;
    run(
        &dir.join("bloatmark-community.exe"),
        &dir,
        &["preview", "--out", "community"],
    )?;
    for &lang in Lang::all() {
        fs::write(dir.join(start::filename(lang)), start::page(lang)?)?;
    }
    write_sums(&dir)?;
    verify(&dir)?;
    pack(&dir, &files(&dir)?, &[PUBLIC_SERIES], &archive)?;
    fs::rename(&dir, out)?;
    drop(scratch);
    Ok(())
}

pub(super) fn source(out: &Path) -> Result {
    let output = Command::new("git")
        .current_dir(root())
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()?;
    if !output.status.success() {
        return Err("cannot read source inventory".into());
    }
    let mut all = String::from_utf8(output.stdout)?
        .split_terminator('\0')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    all.sort();
    if !all.iter().any(|s| s == "Cargo.lock") {
        return Err("Cargo.lock not found".into());
    }
    if !all.iter().any(|s| s == "LICENSE") {
        return Err("source distribution requires LICENSE".into());
    }
    for name in &all {
        let (folder, _) = name.split_once('/').unwrap_or(("", name.as_str()));
        let ext = Path::new(name)
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or("");
        if !(matches!(name.as_str(), ".gitattributes" | ".gitignore" | "LICENSE")
            || name == LAB_TEMPLATE
            || name == "crates/core/src/pilot/7zip.sha256"
            || name == README_DEMO
            || matches!(
                folder,
                "" | ".cargo"
                    | ".github"
                    | "assets"
                    | "community"
                    | "crates"
                    | "design"
                    | "docs"
                    | "labs"
                    | "locales"
                    | "recipes"
                    | "tests"
                    | "tools"
            ) && matches!(
                ext,
                "rs" | "toml"
                    | "lock"
                    | "svg"
                    | "md"
                    | "yml"
                    | "json"
                    | "png"
                    | "ttf"
                    | "css"
                    | "txt"
                    | "ico"
                    | "sql"
            ))
        {
            return Err(format!("review unexpected source entry {name}").into());
        }
    }
    pack(root(), &all, &[], out)
}

// Assemble only the three public assets. Keep staging files and the expanded
// portable tree outside the finished directory. No GitHub write access.
pub(super) fn dist(bin_dir: &Path, out: &Path) -> Result {
    if out.try_exists()? {
        return Err("use a fresh output directory".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let temp = tempfile::Builder::new()
        .prefix("release-")
        .tempdir_in(parent)?;
    let assets = temp.path().join("assets");
    fs::create_dir(&assets)?;
    let stem = concat!("Bloatmark-", env!("CARGO_PKG_VERSION"));
    let windows = format!("{stem}-windows-x64");
    let binary = format!("{windows}.zip");
    let sources = format!("{stem}-source.zip");
    build(bin_dir, &temp.path().join(windows))?;
    source(&assets.join(&sources))?;
    fs::rename(temp.path().join(&binary), assets.join(&binary))?;
    let mut list = String::new();
    for name in [&binary, &sources] {
        writeln!(list, "{}  {name}", digest(&fs::read(assets.join(name))?))?;
    }
    fs::write(assets.join("SHA256SUMS"), list)?;
    fs::rename(assets, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_study_rejects_replaced_numbers_and_training_files() {
        use bloatmark_core::{compare, pilot};
        let [old, new] = pilot::seven_zip().expect("verified embedded pair");
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["demo", "site/demo"] {
            let demo = root.join(name);
            fs::create_dir_all(demo.join("reverse")).unwrap();
            for (file, v) in [("v1.json", old), ("v2.json", new)] {
                fs::write(demo.join(file), serde_json::to_vec_pretty(v).unwrap()).unwrap();
            }
            for (file, a, b) in [
                ("comparison.json", old, new),
                ("reverse/comparison.json", new, old),
            ] {
                let mut c = compare(&a.view(), &b.view());
                c.base_id = a.id();
                c.candidate_id = b.id();
                fs::write(demo.join(file), serde_json::to_vec_pretty(&c).unwrap()).unwrap();
            }
        }
        for &lang in Lang::all() {
            fs::write(root.join(start::filename(lang)), start::page(lang).unwrap()).unwrap();
        }
        verify_pilot(root).unwrap();
        for p in [
            "demo/v1.json",
            "site/demo/v2.json",
            "demo/reverse/comparison.json",
            "site/demo/comparison.json",
            "START.ru.html",
        ] {
            let file = root.join(p);
            let original = fs::read(&file).unwrap();
            let mut changed = original.clone();
            let digit = changed.iter_mut().find(|c| c.is_ascii_digit()).unwrap();
            *digit = if *digit == b'0' { b'1' } else { b'0' };
            fs::write(&file, changed).unwrap();
            assert!(verify_pilot(root).is_err(), "{p}");
            fs::write(&file, original).unwrap();
        }
        fs::write(root.join("demo/plan.json"), b"{}").unwrap();
        assert!(verify_pilot(root).is_err());
    }

    #[test]
    fn dist_preserves_existing_releases() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("SHA256SUMS");
        fs::write(&file, "published").unwrap();
        let error = dist(Path::new("unused"), dir.path()).unwrap_err();
        assert!(error.to_string().contains("fresh output"));
        assert_eq!(fs::read_to_string(file).unwrap(), "published");
    }
    #[test]
    fn both_archives_require_the_complete_mit_notice() {
        let normal = LICENSE.replace("\r\n", "\n");
        assert!(normal.starts_with("MIT License\n\nCopyright (c) 2026 Bloatmark contributors\n"));
        assert!(normal.contains("Permission is hereby granted"));
        assert!(normal.contains("THE SOFTWARE IS PROVIDED \"AS IS\""));
        assert!(project_notice(normal.replace('\n', "\r\n").as_bytes()));
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        let zip = base.join("dist.zip");
        let names = ["LICENSE".to_owned()];
        fs::write(base.join("LICENSE"), "MIT").unwrap();
        assert!(pack(base, &names, &[], &zip).is_err());
        assert!(!zip.exists());
        fs::write(base.join("LICENSE"), normal).unwrap();
        pack(base, &names, &[], &zip).unwrap();
    }
    #[test]
    fn accepts_only_the_pristine_windows_setup_template() {
        let template = include_str!("../../../tools/hyperv/src/answer.xml");
        assert!(reviewed_template(template.as_bytes()));
        let crlf = template.replace("\r\n", "\n").replace('\n', "\r\n");
        assert!(reviewed_template(crlf.as_bytes()));
        for placeholder in ["@ADMIN@", "@STANDARD@", "@COMPUTER@"] {
            let filled = template.replace(placeholder, "fixture");
            assert!(!reviewed_template(filled.as_bytes()));
        }
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        let file = base.join(LAB_TEMPLATE);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, template.replace("@ADMIN@", "fixture")).unwrap();
        let output = base.join("source.zip");
        assert!(pack(base, &[LAB_TEMPLATE.to_owned()], &[], &output).is_err());
        assert!(!output.exists());
    }

    #[test]
    fn zip_names_cannot_escape_or_alias_windows_paths() {
        for name in [
            "/tmp/app",
            "../secret",
            "C:/demo",
            "a\\b",
            "a//b",
            "a./b",
            "dir/file ",
            "x:y",
        ] {
            assert!(safe(name).is_err(), "{name}");
        }
        assert!(safe("assets/brand/fugu.svg").is_ok());
    }
    #[test]
    fn html_anchor_checks_follow_local_pages_and_reject_missing_fragments() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let page = base.join("start.html");
        fs::write(&page, "<section id=\"live\">Demo</section>").unwrap();
        assert!(link(&base, &page, "#live").is_ok());
        assert!(link(&base, &page, "start.html#live").is_ok());
        assert!(link(&base, &page, "start.html#missing").is_err());
        assert!(link(&base, &page, "#missing").is_err());
        assert!(link(&base, &page, "https://invalid.invalid/").is_err());
    }
    #[test]
    fn portable_readmes_keep_local_media_and_skip_remote_badges() {
        let temp = tempfile::tempdir().unwrap();
        let dst = temp.path().join("portable.md");
        let before = "<img src=\"docs/readme/team.svg\">\n";
        let after = "<img src=\"docs/images/compare-en.gif\">\n[GitHub](https://github.com/)\n";
        let badges = concat!(
            "<img src=\"https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/downloads-en.svg\">\n",
            "<img src=\"https://raw.githubusercontent.com/Kelll31/Bloatmark/readme-stats/stars-en.svg\">\n",
            "<br><a href=\"https://rustyard.store/apps/bloatmark/\"><img src=\"https://rustyard.store/badge.svg\" width=\"139\" height=\"24\" alt=\"Listed on Rustyard\"></a>\n",
            "<img src=\"https://awesome.re/mentioned-badge-flat.svg\">\n",
        );
        let input = format!("{before}{badges}{after}");
        for name in ["README.md", "README.ru.md", "README.es.md"] {
            let src = temp.path().join(name);
            fs::write(&src, &input).unwrap();
            guide(&src, &dst, false).unwrap();
            assert_eq!(
                fs::read_to_string(&dst).unwrap(),
                format!("{before}{after}")
            );
            guide(&src, &dst, true).unwrap();
            assert_eq!(fs::read_to_string(&dst).unwrap(), input);
        }
    }
    #[test]
    fn guide_links_check_files_and_directories_without_following_external_urls() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let file = base.join("README.md");
        fs::create_dir(base.join("locale")).unwrap();
        fs::write(
            &file,
            "[Home](README.md#home) [RU](locale/) [Reference](https://example.invalid)",
        )
        .unwrap();
        assert_eq!(guide_links(&base, &file).unwrap(), 2);
        for link in ["..", "missing.md", "C:/file.md", "/outside"] {
            fs::write(&file, format!("[link]({link})")).unwrap();
            assert!(guide_links(&base, &file).is_err());
        }
    }
    #[test]
    fn an_empty_catalog_survives_extraction_without_placeholder_rows() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        fs::create_dir_all(base.join(PUBLIC_SERIES)).unwrap();
        let zip = base.join("empty.zip");
        pack(base, &[], &[PUBLIC_SERIES], &zip).unwrap();
        let unpacked = base.join("extracted");
        ZipArchive::new(fs::File::open(zip).unwrap())
            .unwrap()
            .extract(&unpacked)
            .unwrap();
        let rows = unpacked.join(PUBLIC_SERIES);
        assert!(rows.is_dir());
        assert!(fs::read_dir(rows).unwrap().next().is_none());
    }
    #[test]
    fn archives_are_reread_and_cannot_replace_an_existing_file() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("data.txt"), "Bloatmark").unwrap();
        let dst = temp.path().join("example.zip");
        let files = vec!["data.txt".to_owned()];
        pack(temp.path(), &files, &[], &dst).unwrap();
        let first = fs::read(&dst).unwrap();
        assert!(pack(temp.path(), &files, &[], &dst).is_err());
        assert_eq!(fs::read(dst).unwrap(), first);
    }
}
