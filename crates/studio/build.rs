//! Compile the approved, checked-in tokens and icon inventory. No network or node.
mod windows_resources {
    include!("../../tools/windows.rs");
    pub(super) fn compile() {
        main();
    }
}

use serde_json::Value;
use std::{env, fmt::Write, fs, path::PathBuf};

fn main() {
    windows_resources::compile();
    println!("cargo:rerun-if-changed=../../design/tokens.json");
    println!("cargo:rerun-if-changed=../../assets/icons");
    let tokens: Value =
        serde_json::from_slice(&fs::read("../../design/tokens.json").expect("Puff design tokens"))
            .expect("valid Puff token JSON");
    assert_eq!(tokens["version"], "1.2");
    let mut output = String::new();
    for (theme, name) in [("dark", "DARK"), ("light", "LIGHT")] {
        writeln!(output, "pub const {name}: Palette = Palette {{").unwrap();
        for group in [theme, "invariant"] {
            for (key, value) in tokens[group].as_object().unwrap() {
                let hex = value.as_str().unwrap().strip_prefix('#').unwrap();
                assert!(key.bytes().all(|b| b.is_ascii_lowercase()));
                assert_eq!(hex.len(), 6);
                let value = u32::from_str_radix(hex, 16).expect("hex triplet");
                writeln!(output, "{key}: rgb(0x{value:06x}),").unwrap();
            }
        }
        writeln!(output, "}};").unwrap();
    }
    for (section, tokens_in_section) in [
        (
            "layout",
            &[
                "maxContent",
                "maxHeader",
                "pad",
                "header",
                "logo",
                "minWidth",
                "minHeight",
                "compactWidth",
            ][..],
        ),
        (
            "dimensions",
            &[
                "button",
                "smallButton",
                "stage",
                "appIcon",
                "heroIcon",
                "radius",
                "bar",
                "focus",
                "title",
                "heading",
                "body",
                "numbers",
                "metric",
            ][..],
        ),
        (
            "motion",
            &["swimMs", "bubblesMs", "changeMs", "minMiB", "maxMiB"][..],
        ),
    ] {
        for &key in tokens_in_section {
            let name = key.chars().fold(String::new(), |mut s, c| {
                if c.is_ascii_uppercase() {
                    s.push('_')
                }
                s.push(c.to_ascii_uppercase());
                s
            });
            writeln!(
                output,
                "pub const {name}: f32 = {}.0;",
                tokens[section][key].as_u64().unwrap()
            )
            .unwrap();
        }
    }
    let gaps: Vec<f32> = serde_json::from_value(tokens["dimensions"]["gap"].clone()).unwrap();
    writeln!(output, "pub const GAPS: [f32;{}] = {gaps:?};", gaps.len()).unwrap();
    for (key, name) in [("ui", "INTER_FAMILY"), ("numbers", "MONO_FAMILY")] {
        writeln!(
            output,
            "pub const {name}: &str = {:?};",
            tokens["type"][key].as_str().unwrap()
        )
        .unwrap();
    }
    let mut icons = fs::read_dir("../../assets/icons")
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "svg"))
        .collect::<Vec<_>>();
    icons.sort();
    writeln!(
        output,
        "fn icon_bytes(name:&str)->&'static [u8] {{ match name {{"
    )
    .unwrap();
    for path in icons {
        let name = path.file_stem().unwrap().to_str().unwrap();
        assert!(name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'));
        writeln!(output, "{name:?} => include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../assets/icons/{name}.svg\")),").unwrap();
    }
    output.push_str("_ => include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../assets/icons/info.svg\")), }}");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("tokens.rs"),
        output,
    )
    .unwrap();
}
