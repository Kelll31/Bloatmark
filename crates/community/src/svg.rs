//! Small, self-contained illustrations for GitHub Markdown. The source mark is
//! the original 512 MB puffer, never a downloaded contributor avatar.
use super::{
    awards::{Profile, TIERS, Tier},
    html_escape as escape,
};
use std::fmt::Write as _;

const MARK: &str = include_str!("../../../assets/brand/Bloatmark-512MB.svg");
pub(super) fn fish(x: i32, y: i32, size: u32) -> String {
    let start = MARK.find("<g ").expect("brand group");
    let end = MARK.rfind("</svg>").expect("brand end");
    format!(
        r#"<svg x="{x}" y="{y}" width="{size}" height="{size}" viewBox="-116 -112 232 232" aria-hidden="true">{}</svg>"#,
        &MARK[start..end]
    )
}

/// Achievement artwork and names are always English, including on localized pages.
pub fn title(tier: Tier) -> &'static str {
    match tier.key {
        "idea" => "Idea maker",
        "explorer" => "Explorer",
        "diver" => "Diver",
        "navigator" => "Navigator",
        "captain" => "Captain",
        "admiral" => "Admiral",
        _ => "Contributor",
    }
}
pub fn track(key: &str) -> &'static str {
    match key {
        "idea" => "Idea",
        "language" => "Translation",
        "recipe" => "Recipe",
        "replication" => "Replication",
        "classification" => "Classification",
        "docs" => "Documentation",
        "quality" => "Testing",
        "fix" => "Bug fix",
        "studio" => "Interface",
        "packaging" => "Packaging",
        "infra" => "Infrastructure",
        "engine" => "Core",
        _ => "Contribution",
    }
}

fn canvas(w: u32, h: u32, r: u32, desc: &str, body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" role="img" aria-labelledby="award">
<title id="award">{}</title>
<rect width="{w}" height="{h}" rx="{r}" fill="#091820"/>
<g font-family="Segoe UI,DejaVu Sans,Arial,sans-serif" fill="#fff6e3">{body}</g>
</svg>"##,
        escape(desc)
    )
}

fn marks(level: Tier, x: u32, y: u32) -> String {
    let mut group = String::new();
    for (i, t) in TIERS.iter().skip(1).enumerate() {
        let fill = if level.threshold >= t.threshold {
            level.color
        } else {
            "#334954"
        };
        let x = x + 15 * i as u32;
        write!(
            group,
            r#"<rect x="{x}" y="{y}" width="11" height="4" rx="2" fill="{fill}"/>"#
        )
        .unwrap();
    }
    group
}
pub fn card(p: &Profile, preview: bool) -> String {
    let login = escape(&p.person.login);
    let name = escape(title(p.tier));
    let color = p.tier.color;
    let track_count = p.stamps.len();
    let n = p.merges;
    let no = p.number;
    let word = if preview { "Preview" } else { "Contributor" };
    let label = escape(&format!("{word}  #{no:04}"));
    let info = escape(&format!("Merged PRs  {n}     ·     Stamps  {track_count}"));
    let levels = marks(p.tier, 448, 27);
    let logo = fish(374, 26, 155);
    let fit = if login.len() >= 25 {
        r#" textLength="317" lengthAdjust="spacingAndGlyphs""#
    } else {
        ""
    };
    canvas(
        544,
        184,
        18,
        &format!("Bloatmark · {word} #{no} · @{login} · {name} · {info}"),
        &format!(
            r##"
<defs><clipPath id="window"><rect width="544" height="184" rx="18"/></clipPath></defs>
<g clip-path="url(#window)" stroke="#203946" fill="none">
<circle cx="451" cy="106" r="84"/><circle cx="451" cy="106" r="108"/><circle cx="451" cy="106" r="133"/>
<path d="M398 137h-17m12-8h-18m9-53h-13m16-8h-9" stroke="{color}" stroke-width="2" stroke-linecap="round"/>
<circle cx="518" cy="66" r="4" stroke="{color}"/><circle cx="505" cy="56" r="2" fill="{color}" stroke="none"/>
</g>
<text x="24" y="36" font-family="Georgia,DejaVu Serif,serif" font-size="23" font-weight="700" letter-spacing="-1">Bloatmark</text>
<text x="181" y="34" fill="#aac0c7" font-size="12" font-weight="600">{label}</text>
<text x="23" y="86" fill="{color}" font-size="32" font-weight="700" letter-spacing="-.9">{name}</text>
<text x="25" y="115" font-size="18" font-weight="600"{fit}>@{login}</text>
<path d="M24 134H314" stroke="#30434d"/>
<text x="25" y="160" fill="#b9cdd4" font-size="14">{info}</text>
{logo}{levels}"##
        ),
    )
}

pub fn badge(tier: Tier, owner: Option<(&Profile, bool)>) -> String {
    let (meta, desc) = match owner {
        Some((_, true)) => ("DEMO".to_owned(), "DEMO · ".to_owned()),
        Some((p, false)) => (
            format!("#{:04}", p.number),
            format!("@{} · ", p.person.login),
        ),
        None => (
            if tier.threshold > 0 {
                format!("{}+", tier.threshold)
            } else {
                "IDEA".to_owned()
            },
            String::new(),
        ),
    };
    let name = escape(title(tier));
    let color = tier.color;
    let logo = fish(7, 3, 32);
    canvas(
        324,
        38,
        9,
        &format!("{desc}Bloatmark · {name} · {meta}"),
        &format!(
            r##"{logo}
<text x="46" y="24" font-weight="700" font-size="14">Bloatmark</text>
<path d="M142 10v18" stroke="#41525b"/>
<text x="154" y="24" fill="{color}" font-size="13" font-weight="600">{name}</text>
<text x="312" y="24" text-anchor="end" fill="#c3d6db" font-size="11">{meta}</text>"##
        ),
    )
}
fn icon(key: &str) -> &'static str {
    match key {
        "language" => "M12 2a10 10 0 1 1 0 20 10 10 0 1 1 0-20M2 12h20M12 2q-9 10 0 20 9-10 0-20Z",
        "idea" => "M9 17c0-4-4-4-4-9a7 7 0 0 1 14 0c0 5-4 5-4 9ZM10 21h4m-2-4v-6m-2-2 2 2 2-2",
        "recipe" => "M6 3h12v18H6zM9 7h6M9 11h6M9 15h3",
        "classification" => "M3 4h7v7H3zM14 4h7v7h-7zM3 15h7v6H3zM14 18l3 3 5-6",
        "replication" => "M19 11a7 7 0 0 0-12-5L4 9m0-5v5h5m-4 4a7 7 0 0 0 12 5l3-3m0 5v-5h-5",
        "docs" => "M2 4q6-1 10 2 4-3 10-2v15q-6-1-10 2-4-3-10-2ZM12 6v15",
        "quality" => "M12 2l8 3v6q0 7-8 11-8-4-8-11V5ZM8 12l3 3 5-6",
        "fix" => "M15 3a6 6 0 0 0-6 8L3 17q-2 4 3 4l7-7a6 6 0 0 0 8-7l-4 4-4-4 4-4Z",
        "studio" => "M2 4h20v16H2ZM2 9h20M8 9v11",
        "packaging" => "M3 7l9-5 9 5v10l-9 5-9-5ZM3 7l9 5 9-5M12 12v10M8 5l9 5",
        "infra" => "M3 3h18v7H3zM3 14h18v7H3zM6 7h1m0 10h1",
        _ => "M8 6l-6 6 6 6M16 6l6 6-6 6M14 3l-4 18",
    }
}
pub fn stamp(key: &str, preview: bool) -> String {
    let name = escape(track(key));
    let caption = if preview { "DEMO" } else { "Bloatmark" };
    let path = icon(key);
    canvas(
        276,
        38,
        9,
        &format!("{caption} · {name}"),
        &format!(
            r##"
    <path d="{path}" transform="translate(9 7)" fill="none" stroke="#ffcf47" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
    <text x="43" y="24" font-size="13" font-weight="600">{name}</text>
    <text x="264" y="23" text-anchor="end" fill="#88dfcc" font-size="12" font-weight="600">{caption}</text>"##
        ),
    )
}
