//! GitHub-ready Markdown and offline HTML are generated from the same ledger.
//! No contributor-provided HTML, URLs, filenames, labels or PR descriptions.
use crate::{
    awards::{Profile, Roster, TIERS, TRACKS},
    html_escape as escape, svg,
};
use bloatmark_i18n::Lang;
use std::{fmt::Write as _, fs, io, path::Path};
pub const BRANCH: &str = "recognition";
const STYLE: &str = concat!(
    include_str!("../../../assets/ui/tokens.css"),
    "\n",
    include_str!("style.css")
);

fn suffix(lang: Lang) -> String {
    if lang == Lang::En {
        String::new()
    } else {
        format!(".{lang}")
    }
}
fn name(stem: &str, ext: &str, l: Lang) -> String {
    format!("{stem}{}.{ext}", suffix(l))
}
fn lang_links(lang: Lang, web: bool) -> String {
    Lang::all()
        .iter()
        .map(|&l| {
            if web {
                let current = if lang == l {
                    r#" aria-current="page""#
                } else {
                    ""
                };
                format!(
                    r#"<a lang="{l}" hreflang="{l}" href="{}"{current}>{}</a>"#,
                    name("index", "html", l),
                    l.native()
                )
            } else {
                format!("[{}]({})", l.native(), name("README", "md", l))
            }
        })
        .collect::<Vec<_>>()
        .join(if web { "" } else { " · " })
}
fn page(lang: Lang, title: &str, body: &str, preview: bool, person: bool) -> String {
    let warning = if preview {
        format!(
            r#"<aside><b>DEMO</b>{}</aside>"#,
            escape(lang.t("crew_preview_note"))
        )
    } else {
        String::new()
    };
    let root = if person { "../../" } else { "" };
    let mark = include_str!("../../../assets/brand/puff-on-dark.svg");
    let links = lang_links(lang, true);
    let index = name("index", "html", lang);
    let note = escape(lang.t("crew_replication_note"));
    let locale = lang.code();
    let heading = escape(title);
    format!(
        r#"<!doctype html>
<html lang="{locale}"><head><meta charset="utf-8"><meta name="viewport" content="width=1060">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src 'self' file:; style-src 'unsafe-inline'; object-src 'none'; form-action 'none'; base-uri 'none'">
<meta name="referrer" content="no-referrer"><meta name="robots" content="noindex">
<title>{heading} · Bloatmark</title><style>{STYLE}</style></head>
<body><header><nav><a class="brand" aria-label="Bloatmark" href="{root}{index}">{mark}</a><div class="langs">{links}</div></nav></header>
<main>{warning}{body}</main><footer>{note}</footer></body></html>"#
    )
}
fn source(repo: &str, num: u64, preview: bool) -> String {
    if preview {
        format!("#pr-{num}")
    } else {
        format!("https://github.com/{repo}/pull/{num}")
    }
}
fn embed(repo: &str, p: &Profile, stem: &str, preview: bool) -> String {
    let file = format!("{stem}.svg");
    let readme = "README.md";
    let id = p.person.id;
    let alt = if preview {
        format!("Bloatmark DEMO · {stem}")
    } else {
        format!("Bloatmark · @{0} · {stem}", p.person.login)
    };
    if preview {
        return format!("[![{alt}](./{file})](./{readme})");
    }
    format!(
        "[![{alt}](https://raw.githubusercontent.com/{repo}/{BRANCH}/people/{id}/{file})](https://github.com/{repo}/blob/{BRANCH}/people/{id}/{readme})"
    )
}

fn intro(lang: Lang, preview: bool) -> String {
    let note = if preview {
        format!("\n> **DEMO** · {}\n", lang.t("crew_preview_note"))
    } else {
        String::new()
    };
    format!("{}\n{note}\n", lang_links(lang, false))
}

fn details(dir: &Path, repo: &str, p: &Profile, lang: Lang, preview: bool) -> io::Result<()> {
    let t = |k| lang.t(k);
    let tier = svg::title(p.tier);
    let login = &p.person.login;
    let serial = p.number;
    let id = p.person.id;
    let card = "card.svg";
    let badge = "badge.svg";
    let heading = format!("@{login}");
    let progress = if let Some(next) = p.next() {
        lang.render(
            "crew_progress",
            &[
                ("tier", svg::title(next)),
                ("count", &(next.threshold - p.merges).to_string()),
            ],
        )
    } else {
        t("crew_highest").to_owned()
    };
    let mut html = format!(
        r#"<a class="back" href="../../{}">← {}</a>
<div class="intro"><div class="lead"><span class="overline">{} № {serial:04}</span><h1>{heading}</h1>
<p>{}</p></div><img class="card" src="{card}" alt="Bloatmark · {}"></div>"#,
        name("index", "html", lang),
        t("crew_back"),
        t("crew_profile"),
        escape(&progress),
        escape(tier)
    );
    let mut md = intro(lang, preview);
    writeln!(md,"[← {}](../../{})\n\n# {heading} · {tier} · № {serial:04}\n\n![{tier}]({card})\n\n{progress}\n",t("crew_back"),name("README","md",lang)).unwrap();
    let hint = t(if preview {
        "crew_preview_code"
    } else {
        "crew_how"
    });
    write!(
        html,
        "<section><h2>{}</h2><p>{}</p>",
        t("crew_share"),
        escape(hint)
    )
    .unwrap();
    writeln!(md, "## {}\n\n{hint}\n", t("crew_share")).unwrap();
    for (stem, label) in [("badge", t("crew_compact")), ("card", t("crew_card"))] {
        let markdown = embed(repo, p, stem, preview);
        let image = if stem == "badge" {
            format!(
                r#"<img class="badge" src="{badge}" alt="{}">"#,
                escape(tier)
            )
        } else {
            String::new()
        };
        write!(html,r#"<div class="snippet"><label for="{stem}">{label}</label>{image}<textarea id="{stem}" rows="3" readonly spellcheck="false">{}</textarea></div>"#,escape(&markdown)).unwrap();
        writeln!(md, "### {label}\n").unwrap();
        if stem == "badge" {
            writeln!(md, "![{label}]({badge})\n").unwrap();
        }
        writeln!(md, "\x60\x60\x60markdown\n{markdown}\n\x60\x60\x60\n").unwrap();
    }
    html.push_str("</section>");
    if !p.stamps.is_empty() {
        let earned = t("crew_earned");
        write!(html, r#"<section><h2>{earned}</h2><div class="stamps">"#).unwrap();
        writeln!(md, "## {earned}\n").unwrap();
        for (&key, &pr) in &p.stamps {
            let stamp = svg::track(key);
            let stem = format!("stamp-{key}");
            let filename = format!("{stem}.svg");
            let link = source(repo, pr, preview);
            let markdown = embed(repo, p, &stem, preview);
            write!(html,r#"<div class="seal"><a href="{link}"><img width="276" height="38" src="{filename}" alt="{}"><span>#{pr} ↗</span></a><details><summary>Markdown</summary><textarea aria-label="Markdown · {}" rows="4" readonly>{}</textarea></details></div>"#,escape(stamp),escape(stamp),escape(&markdown)).unwrap();
            writeln!(md,"[![{stamp}]({filename})]({link}) · [#{pr}]({link})\n\n<details><summary>Markdown · {stamp}</summary>\n\n\x60\x60\x60markdown\n{markdown}\n\x60\x60\x60\n\n</details>\n").unwrap();
        }
        html.push_str("</div></section>");
    }
    write!(html,r#"<section><h2>{}</h2><table><thead><tr><th>PR</th><th>{}</th><th>{}</th></tr></thead><tbody>"#,t("crew_source"),t("crew_date"),t("crew_credit")).unwrap();
    writeln!(
        md,
        "## {}\n\n| PR | {} | {} |\n| --- | --- | --- |",
        t("crew_source"),
        t("crew_date"),
        t("crew_credit")
    )
    .unwrap();
    for c in p.evidence.iter().rev() {
        let num = c.pull;
        let url = source(repo, num, preview);
        let date = &c.date;
        let track = if !c.merged {
            t("crew_no_pr").to_string()
        } else if c.tracks.is_empty() {
            t("crew_no_track").to_string()
        } else {
            c.tracks
                .iter()
                .map(|k| svg::track(k))
                .collect::<Vec<_>>()
                .join(" · ")
        };
        write!(html,r#"<tr id="pr-{num}"><td><a href="{url}">#{num}</a></td><td>{date}</td><td>{}</td></tr>"#,escape(&track)).unwrap();
        writeln!(md, "| [#{num}]({url}) | {date} | {track} |").unwrap();
    }
    html.push_str("</tbody></table></section>");
    writeln!(md, "\n{}\n\nGitHub ID · {id}", t("crew_replication_note")).unwrap();
    fs::write(dir.join(name("README", "md", lang)), md)?;
    fs::write(
        dir.join(name("index", "html", lang)),
        page(lang, &heading, &html, preview, true),
    )
}

fn catalog(dir: &Path, book: &Roster, lang: Lang, preview: bool) -> io::Result<()> {
    let t = |k| lang.t(k);
    let title = t("crew_title");
    let label = t("crew_intro");
    let mut html = format!(
        r#"<div class="top"><div><h1>{title}</h1><p>{}</p></div><div class="count"><small>{}</small>{}</div></div>"#,
        escape(label),
        t("crew_people"),
        book.profiles.len()
    );
    let mut md = intro(lang, preview);
    writeln!(md, "# Bloatmark · {title}\n\n{label}\n").unwrap();
    if book.profiles.is_empty() {
        write!(html, "<p>{}</p>", t("crew_empty")).unwrap();
        writeln!(md, "{}\n", t("crew_empty")).unwrap();
    } else {
        write!(html,r#"<table class="gallery"><thead><tr><th>№</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>"#,
            t("crew_profile"),t("crew_level"),t("crew_merges"),t("crew_stamps"),t("crew_evidence")).unwrap();
        writeln!(
            md,
            "| № | {} | {} | {} | {} |\n| --- | --- | --- | --- | --- |",
            t("crew_profile"),
            t("crew_level"),
            t("crew_merges"),
            t("crew_stamps")
        )
        .unwrap();
        for p in &book.profiles {
            let id = p.person.id;
            let number = p.number;
            let login = &p.person.login;
            let tier = svg::title(p.tier);
            let dir = format!("people/{id}");
            let href = format!("{dir}/{}", name("index", "html", lang));
            write!(html,r#"<tr><td>{number:04}</td><td><a href="{href}">@{login}</a></td><td lang="en"><img width="256" height="30" loading="lazy" src="{dir}/badge.svg" alt="Bloatmark · {}"></td><td>{}</td><td>{}</td><td><a href="{href}">{}</a></td></tr>"#,
                escape(tier),p.merges,p.stamps.len(),t("crew_proof")).unwrap();
            writeln!(
                md,
                "| {number} | [@{login}]({dir}/{}) | {tier} | {} | {} |",
                name("README", "md", lang),
                p.merges,
                p.stamps.len()
            )
            .unwrap();
        }
        html.push_str("</tbody></table>");
    }
    write!(
        html,
        r#"<section><h2>{}</h2><div class="ranks">"#,
        t("crew_levels")
    )
    .unwrap();
    writeln!(md, "\n## {}\n", t("crew_levels")).unwrap();
    for tier in TIERS {
        let file = format!("{}.svg", tier.key);
        let alt = svg::title(tier);
        let hint = if tier.threshold > 0 {
            format!("{} · {}", t("crew_merges"), tier.threshold)
        } else {
            t("crew_no_pr").to_string()
        };
        write!(
            html,
            r#"<div><img lang="en" src="levels/{file}" alt="{alt}"><small>{}</small></div>"#,
            escape(&hint)
        )
        .unwrap();
        writeln!(md, "![{alt}](levels/{file}) · {hint}\n").unwrap();
    }
    html.push_str("</div></section>");
    writeln!(md, "{}", t("crew_replication_note")).unwrap();
    fs::write(dir.join(name("README", "md", lang)), md)?;
    fs::write(
        dir.join(name("index", "html", lang)),
        page(lang, title, &html, preview, false),
    )
}

pub fn levels(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for tier in TIERS {
        fs::write(
            dir.join(format!("{}.svg", tier.key)),
            svg::badge(tier, None),
        )?;
    }
    for key in TRACKS {
        fs::write(dir.join(format!("stamp-{key}.svg")), svg::stamp(key, false))?;
    }
    Ok(())
}

pub fn export(dir: &Path, book: &Roster, preview: bool) -> io::Result<()> {
    levels(&dir.join("levels"))?;
    let marker = serde_json::json!({"schema_version":1,"repo":book.repo,"source":if preview{"preview"}else{"github"}});
    fs::write(
        dir.join("bloatmark-recognition.json"),
        serde_json::to_vec_pretty(&marker)?,
    )?;
    let data = serde_json::json!({"preview":preview,"schema_version":book.schema_version,"repo":book.repo,"profiles":book.profiles});
    fs::write(
        dir.join("contributors.json"),
        serde_json::to_vec_pretty(&data)?,
    )?;
    for p in &book.profiles {
        let path = dir.join("people").join(p.person.id.to_string());
        fs::create_dir_all(&path)?;
        // A single English set is shared by every language and profile snippet.
        fs::write(path.join("card.svg"), svg::card(p, preview))?;
        fs::write(
            path.join("badge.svg"),
            svg::badge(p.tier, Some((p, preview))),
        )?;
        for key in p.stamps.keys() {
            fs::write(
                path.join(format!("stamp-{key}.svg")),
                svg::stamp(key, preview),
            )?;
        }
        for &lang in Lang::all() {
            details(&path, &book.repo, p, lang, preview)?;
        }
    }
    for &lang in Lang::all() {
        catalog(dir, book, lang, preview)?;
    }
    Ok(())
}
