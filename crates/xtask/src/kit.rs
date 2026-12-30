//! Read the original reference as data. Do not execute code from the archive.
use crate::{Result, digest, root};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path},
};

fn same(actual: &[u8], expected: &[u8], name: &str) -> Result {
    if actual != expected {
        return Err(format!("content mismatch in {name}").into());
    }
    Ok(())
}
fn tokens() -> Result {
    let t: Value = serde_json::from_str(include_str!("../../../design/tokens.json"))?;
    let css = include_str!("../../../assets/ui/tokens.css");
    for theme in ["dark", "light", "invariant"] {
        for (role, value) in t[theme].as_object().ok_or("missing palette")? {
            if !css.contains(&format!(
                "--{role}: {};",
                value.as_str().ok_or("expected color")?
            )) {
                return Err(format!("missing CSS token {theme}.{role}").into());
            }
        }
    }
    let cases: Value = serde_json::from_str(include_str!("../../../design/qa.json"))?;
    if cases["cases"].as_array().is_none_or(|a| a.len() != 10) {
        return Err("P01 to P10 expected".into());
    }
    let strings: Value = serde_json::from_str(include_str!("../../../design/strings.json"))?;
    for (key, value) in strings.as_object().ok_or("expected dictionary")? {
        if !value.as_array().is_some_and(|v| {
            v.len() == 2
                && v.iter()
                    .all(|s| s.as_str().is_some_and(|s| !s.trim().is_empty()))
        }) {
            return Err(format!("missing design label {key}").into());
        }
    }
    Ok(())
}
pub(super) fn check(dir: &Path) -> Result {
    tokens()?;
    let dir = dir.canonicalize()?;
    let mut names = BTreeSet::new();
    for line in fs::read_to_string(dir.join("MANIFEST.sha256"))?.lines() {
        let (hash, file) = line.split_once("  ").ok_or("invalid manifest")?;
        if file.contains([':', '\\'])
            || Path::new(file)
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            || !names.insert(file.to_owned())
        {
            return Err("invalid or duplicate path".into());
        }
        let path = dir.join(file).canonicalize()?;
        if !path.starts_with(&dir) || !path.is_file() || path.metadata()?.len() > 16 * 1024 * 1024 {
            return Err("invalid reference file".into());
        }
        let data = fs::read(path)?;
        if digest(&data) != hash {
            return Err(format!("SHA-256 mismatch for {file}").into());
        }
        if file.starts_with("examples/") || file.starts_with("contracts/") {
            same(
                &data,
                &fs::read(root().join("tests/vectors/v1").join(file))?,
                file,
            )?;
        }
        if [
            "assets/fonts/",
            "assets/brand/",
            "assets/icons/",
            "assets/motion/frames/",
            "assets/ui/",
        ]
        .iter()
        .any(|p| file.starts_with(p))
            || matches!(
                file,
                "design/tokens.json" | "design/qa.json" | "design/strings.json"
            )
        {
            let copy = match file {
                "design/tokens.json" | "design/qa.json" | "assets/ui/tokens.css" => {
                    root().join("design/reference").join(
                        Path::new(file)
                            .file_name()
                            .expect("known reference filename"),
                    )
                }
                _ => root().join(file),
            };
            same(&data, &fs::read(copy)?, file)?;
        }
    }
    if names.len() != 122 {
        return Err(format!("Puff 1.1 contains 122 files, found {}", names.len()).into());
    }
    let book = fs::read_to_string(dir.join("Bloatmark-Design.html"))?;
    let demo = fs::read_to_string(dir.join("reference/Bloatmark-Puff.html"))?;
    let payload = book
        .split_once("application/octet-stream\">")
        .and_then(|(_, s)| s.split_once('<'))
        .ok_or("missing design payload")?
        .0;
    same(&STANDARD.decode(payload)?, demo.as_bytes(), "Puff HTML")?;
    for (prefix, end, group, names, ext) in [
        (
            "data:font/ttf;base64,",
            ')',
            "fonts",
            &[
                "Fraunces_700Bold",
                "Inter_400Regular",
                "Inter_700Bold",
                "DMMono_400Regular",
            ][..],
            "ttf",
        ),
        (
            "data:image/svg+xml;base64,",
            '"',
            "brand",
            &["fugu", "puff-on-dark", "puff-on-light"][..],
            "svg",
        ),
    ] {
        let streams = demo.split(prefix).skip(1).collect::<Vec<_>>();
        if streams.len() != names.len() {
            return Err(format!("unexpected {group} inventory").into());
        }
        for (name, data) in names.iter().zip(streams) {
            let decoded = STANDARD.decode(data.split_once(end).ok_or("truncated asset")?.0)?;
            same(
                &decoded,
                &fs::read(root().join(format!("assets/{group}/{name}.{ext}")))?,
                name,
            )?;
        }
    }
    println!(
        "Puff 1.1 · {} files · original HTML, fonts, graphics, tokens and v1 fixtures match",
        names.len()
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn typed_tokens_have_matching_web_colors_and_test_scenarios() {
        super::tokens().unwrap();
    }
}
