//! The index builder can only read the public DTO. Never copy a supplied tree.
use crate::{Failure, IndexCmd, Response, Result, files, report};
use bloatmark_core::{
    Kind, Metric as M, Series, compare, pilot,
    projection::{Catalog, PublicSeries, Publisher},
    summarize, valid_sha,
};
use bloatmark_i18n::Lang;
use report::{esc, page, value};
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

pub fn export(series: &[Series], out: &Path) -> Result<Response> {
    if series.iter().any(|s| s.kind != Kind::Local) {
        return Err(Failure::incomplete(
            "synthetic series are restricted to the training fixture",
        ));
    }
    let rows = series
        .iter()
        .map(|s| Catalog.project(s))
        .collect::<bloatmark_core::Result<Vec<_>>>()?;
    let ids = rows.iter().map(PublicSeries::id).collect::<Vec<_>>();
    files::output(out, |dir| api(dir, &rows))?;
    Response::document(json!({"public_ids":ids,"out":out,"uploaded":false}))
}

fn api(dir: &Path, rows: &[PublicSeries]) -> Result<()> {
    let v1 = dir.join("v1");
    fs::create_dir_all(v1.join("series"))?;
    let mut products = vec![];
    for (app, group) in grouped(rows) {
        let data = json!({"schema_version":1,"id":app,"name":"Cedar","publisher":"Bloatmark Lab","category":"fixture","aliases":["cedar"],"series":group.iter().map(|s|s.id()).collect::<Vec<_>>()});
        files::json(&v1.join(format!("products/{app}.json")), &data)?;
        products.push(data);
        for s in group {
            files::json(&v1.join(format!("series/{}.json", s.id())), &s)?;
            for &language in Lang::all() {
                files::write(
                    &v1.join("badges")
                        .join(report::image_name(&s.id(), Lang::En, language)),
                    report::badge(&s.view(), language),
                )?;
            }
        }
    }
    files::json(
        &v1.join("products.json"),
        &json!({"schema_version":1,"products":products}),
    )?;
    files::json(
        &v1.join("methods/lab-v1.json"),
        &json!({"schema_version":1,"id":"lab-v1","minimum_pairs":3,"aggregation":"median","metrics":M::ALL.map(|m|json!({"key":m,"title":m.title(Lang::En),"title_ru":m.title(Lang::Ru),"titles":Lang::all().iter().map(|&l|(l.code(),m.title(l))).collect::<BTreeMap<_,_>>(),"unit":m.unit(),"phase":m.phase()}))}),
    )
}

fn load(dir: &Path) -> Result<Vec<PublicSeries>> {
    let mut rows = Vec::new();
    let mut total = 0usize;
    let path = dir.join("v1/series");
    if !path.is_dir() {
        return Err(Failure::input("expected an export with v1/series/"));
    }
    for item in fs::read_dir(path)? {
        let f = item?;
        let name = f.file_name().to_string_lossy().to_string();
        if rows.len() >= 10000
            || !f.file_type()?.is_file()
            || !name.strip_suffix(".json").is_some_and(valid_sha)
        {
            return Err(Failure::input("unexpected file or series limit exceeded"));
        }
        let data = files::read(&f.path(), 2 << 20)?;
        total = total.saturating_add(data.len());
        if total > 128 << 20 {
            return Err(Failure::input("catalog input exceeds 128 MiB"));
        }
        let row: PublicSeries = serde_json::from_slice(&data)?;
        row.validate()?;
        if format!("{}.json", row.id()) != name || row.kind != Kind::Local {
            return Err(Failure::incomplete("invalid public digest or provenance"));
        }
        rows.push(row);
    }
    // The Cedar lab fixture declares a release sequence. Future onboardings must supply
    // their own channel-specific order. Dates order repeated observations only.
    rows.sort_by_cached_key(|s| {
        (
            match s.version.as_str() {
                "1.0.0" => 1,
                "1.1.0" => 2,
                _ => 3,
            },
            s.date.clone(),
            s.id(),
        )
    });
    Ok(rows)
}

fn grouped(rows: &[PublicSeries]) -> BTreeMap<&str, Vec<&PublicSeries>> {
    let mut map = BTreeMap::<&str, Vec<_>>::new();
    for row in rows {
        map.entry(&row.app_id).or_default().push(row);
    }
    map
}

pub fn run(cmd: IndexCmd, lang: Lang) -> Result<Response> {
    match cmd {
        #[cfg(not(feature = "gui"))]
        IndexCmd::Open { .. } => Err(Failure::new(3, lang.t("puff_no_gui"))),
        #[cfg(feature = "gui")]
        IndexCmd::Open { index } => {
            let rows = match index {
                Some(dir) => load(&dir)?,
                None => {
                    let bundled = std::env::current_exe()?.with_file_name("site");
                    if bundled.join("v1/series").is_dir() {
                        load(&bundled)?
                    } else {
                        vec![]
                    }
                }
            };
            bloatmark_studio::open_index_with_loader(rows, lang, |path| {
                load(path).map_err(|e| e.message)
            })
            .map_err(|e| Failure::new(3, e))?;
            Response::document(json!({"status":"closed"}))
        }
        IndexCmd::Build { input, out } => {
            let rows = if let Some(dir) = input {
                load(&dir)?
            } else {
                vec![]
            };
            files::output(&out, |dir| build(dir, &rows, lang))?;
            Response::document(
                json!({"index":out.join("index.html"),"series":rows.len(),"verified":0}),
            )
        }
        IndexCmd::Search { index, query } => {
            let rows = load(&index)?;
            let hits = search(&rows, &query);
            Response::document(
                json!({"results":hits.into_iter().map(|s|json!({"app_id":s.app_id,"version":s.version,"id":s.id(),"profile_sha256":s.profile_sha256})).collect::<Vec<_>>()}),
            )
        }
        IndexCmd::Compare {
            index,
            base,
            candidate,
            out,
        } => {
            let rows = load(&index)?;
            let get = |id: &str| {
                rows.iter()
                    .find(|r| r.id() == id)
                    .ok_or_else(|| Failure::input("unknown public ID"))
            };
            let (a, b) = (get(&base)?, get(&candidate)?);
            let c = compare(&a.view(), &b.view());
            files::output(&out, |dir| {
                report::public_comparison(dir, a, b, lang, false)
            })?;
            Response::status(
                if c.complete { 0 } else { 4 },
                json!({"comparison":out.join("index.html"),"compatible":c.compatible,"differences":c.differences}),
            )
        }
    }
}

fn search<'a>(rows: &'a [PublicSeries], query: &str) -> Vec<&'a PublicSeries> {
    let query = query.trim().to_ascii_lowercase();
    rows.iter()
        .filter(|s| {
            let text = format!(
                "{} {} {} {} {} {} {} {} cedar bloatmark lab fixture",
                s.app_id,
                s.version,
                s.arch,
                s.method_id,
                s.scenario_id,
                s.profile_sha256,
                s.channel,
                s.install_scope
            );
            query.split_whitespace().all(|q| text.contains(q))
        })
        .collect()
}

struct Pair<'a> {
    path: String,
    left: &'a PublicSeries,
    right: &'a PublicSeries,
    installed_delta: Option<f64>,
}

fn build(dir: &Path, rows: &[PublicSeries], default: Lang) -> Result<()> {
    api(dir, rows)?;
    report::fonts(dir)?;
    let example = pilot::seven_zip();
    if let Some(pair) = example {
        report::pilot_comparison(&dir.join("demo"), pair, default, true)?;
    }
    let groups = grouped(rows);
    let mut pairs = Vec::new();
    let mut suggestions = BTreeMap::new();
    // Linear number of immutable links per product/profile. Arbitrary pairs
    // are generated on demand by index compare.
    for group in groups.values() {
        let mut last = BTreeMap::<&str, &PublicSeries>::new();
        for row in group {
            if let Some(prev) = last.insert(&row.profile_sha256, row) {
                let key = format!("compare/{}/{}", prev.id(), row.id());
                report::public_comparison(&dir.join(&key), prev, row, default, true)?;
                suggestions.insert(prev.id(), (key.clone(), row.version.as_str()));
                suggestions.insert(row.id(), (format!("{key}/reverse"), prev.version.as_str()));
                pairs.push(Pair {
                    path: key,
                    left: prev,
                    right: row,
                    installed_delta: compare(&prev.view(), &row.view()).metrics[&M::Installed]
                        .delta,
                });
            }
        }
    }
    let latest = pairs
        .iter()
        .map(|pair| (pair.right.profile_sha256.as_str(), pair))
        .collect::<BTreeMap<_, _>>();
    let mut profiles = BTreeMap::<&str, Vec<&PublicSeries>>::new();
    for row in rows {
        let id = row.id();
        report::public_report(
            &dir.join(format!("runs/{id}")),
            row,
            default,
            suggestions
                .get(&id)
                .map(|(path, version)| (path.as_str(), *version)),
        )?;
        profiles.entry(&row.profile_sha256).or_default().push(row);
    }
    for (name, _, lang) in report::pages(default) {
        let title = lang.t("report_web_catalog");
        let index = lang.t("report_index");
        let mut nav = format!(
            r#"<a href="methods/lab-v1/{name}">{} · lab-v1</a><a href="changes/{name}">{}</a>"#,
            lang.t("report_method"),
            lang.t("report_changes")
        );
        if example.is_some() {
            write!(
                nav,
                r#"<a href="demo/{name}">7-Zip · {}</a>"#,
                lang.t("report_pilot_short")
            )
            .unwrap();
        }
        let mut body = format!(
            r#"<header class="top"><div><h1>{title}</h1>
<p class="meta">lab-v1 · {} · {} {}</p></div></header>"#,
            lang.t("report_zero_verified"),
            lang.t("report_web_count"),
            rows.len()
        );
        if rows.is_empty() {
            let hint = if example.is_some() {
                "report_demo_hint"
            } else {
                "report_pilot_unavailable"
            };
            write!(
                body,
                r#"<section class="panel quiet"><div><h2>{}</h2><p class="sub">{}</p></div>
<div class="linkrow">"#,
                lang.t("report_empty"),
                lang.t(hint)
            )
            .unwrap();
            if let Some([a, b]) = example {
                write!(
                    body,
                    r#"<a class="button primary" href="demo/{name}">{} · {} → {}</a>"#,
                    lang.t("report_demo_link"),
                    esc(&a.version),
                    esc(&b.version)
                )
                .unwrap();
            } else {
                write!(
                    body,
                    r#"<a class="button" href="methods/lab-v1/{name}">{} · lab-v1</a>"#,
                    lang.t("report_read_method")
                )
                .unwrap();
            }
            body.push_str("</div></section>");
        } else {
            write!(
                body,
                r#"<section id="profiles"><p class="sub">{} · {}</p>"#,
                lang.t("report_web_site_intro"),
                lang.t("report_find_hint")
            )
            .unwrap();
            if profiles.len() > 1 {
                write!(
                    body,
                    r##"<div class="linkrow"><a class="button" href="#profiles">{}</a>"##,
                    esc(lang.t("browser_all_profiles"))
                )
                .unwrap();
                for (id, entries) in &profiles {
                    write!(
                        body,
                        r##"<a class="button" href="#profile-{id}">{} · {}</a>"##,
                        &id[..12],
                        esc(&entries[0].scenario_id)
                    )
                    .unwrap();
                }
                body.push_str("</div>");
            }
            body.push_str(r#"<div class="profile-list">"#);
            for (id, entries) in &profiles {
                let first = entries[0];
                write!(body,r#"<section id="profile-{id}" class="panel profile"><div class="head flex"><div>
<h3>{} <code>{}</code></h3><p class="meta">{} · {} · {} · {} · {}</p></div><div class="actions"><span class="tag">{}</span>"#,
                    esc(lang.t("browser_profile")),&id[..12],esc(&first.scenario_id),esc(&first.arch),esc(&first.install_scope),esc(&first.channel),esc(&first.method_id),
                    lang.t("report_local_tag")).unwrap();
                if let Some(pair) = latest.get(id) {
                    write!(
                        body,
                        r#"<a class="button primary" href="{}/{name}">{} · {} → {}</a>"#,
                        pair.path,
                        esc(lang.t("browser_compare_go")),
                        esc(&pair.left.version),
                        esc(&pair.right.version)
                    )
                    .unwrap();
                }
                body.push_str("</div></div>");
                body.push_str(&release_table(entries, &name, lang, ""));
                body.push_str("</section>");
            }
            body.push_str("</div></section>");
        }
        files::write(
            &dir.join(&name),
            page(title, &body, lang, default, &nav, Some("")),
        )?;
        let back = format!(r#"<a href="../../{name}">{index}</a>"#);
        let method = format!(
            r#"<header class="top"><div><p class="kicker">lab-v1</p><h1>{}</h1></div>
<a class="button" href="../../v1/methods/lab-v1.json" download>↓ {}</a></header>
<div class="panel box"><p>{}</p><p>{}</p><p>{}</p>{}</div>"#,
            lang.t("report_method"),
            lang.t("report_web_method_json"),
            lang.t("report_method_hint"),
            lang.t("report_formula"),
            lang.t("report_scale_hint"),
            report::method(lang)
        );
        files::write(
            &dir.join(format!("methods/lab-v1/{name}")),
            page("lab-v1", &method, lang, default, &back, Some("../../")),
        )?;
        let mut changes = format!(
            r#"<header class="top"><h1>{}</h1></header><div class="panel box">"#,
            lang.t("report_release_changes")
        );
        if pairs.is_empty() {
            changes.push_str(lang.t("report_no_pairs"))
        }
        for pair in &pairs {
            pair_link(&mut changes, pair, "../", &name, lang)
        }
        changes.push_str("</div>");
        files::write(
            &dir.join(format!("changes/{name}")),
            page(
                lang.t("report_changes"),
                &changes,
                lang,
                default,
                &format!(r#"<a href="../{name}">{index}</a>"#),
                Some("../"),
            ),
        )?;
        for (app, entries) in &groups {
            let mut history = format!(
                r#"<header class="top"><div><p class="kicker">Bloatmark Lab · {}</p><h1>Cedar</h1></div>
<span class="tag">{}</span></header><section class="panel"><div class="head"><h2>{}</h2></div>"#,
                esc(app),
                lang.t("report_local_tag"),
                esc(lang.t("report_web_history"))
            );
            history.push_str(&release_table(entries, &name, lang, "../../"));
            write!(
                history,
                r#"</section><section class="panel box"><h2>{}</h2>"#,
                lang.t("report_comparison")
            )
            .unwrap();
            let mut count = 0;
            for pair in pairs.iter().filter(|p| p.left.app_id == **app) {
                pair_link(&mut history, pair, "../../", &name, lang);
                count += 1;
            }
            if count == 0 {
                history.push_str(lang.t("report_no_pairs"))
            }
            history.push_str("</section>");
            files::write(
                &dir.join(format!("apps/{app}/{name}")),
                page("Cedar", &history, lang, default, &back, Some("../../")),
            )?;
        }
    }
    Ok(())
}

fn pair_link(html: &mut String, pair: &Pair<'_>, root: &str, name: &str, lang: Lang) {
    let a = pair.left;
    let b = pair.right;
    write!(
        html,
        r#"<div class="line"><a href="{root}{}/{name}"><b>Cedar {} → {}</b></a>
<span>{} · <code>{}</code> · {}</span><span>{} <b>{}</b></span><span class="tag">{}</span></div>"#,
        pair.path,
        esc(&a.version),
        esc(&b.version),
        esc(&a.scenario_id),
        &a.profile_sha256[..12],
        esc(&report::date(b.date.as_deref(), lang)),
        lang.t("report_kpi_installed"),
        value(M::Installed, pair.installed_delta, true, lang),
        lang.t("report_local_tag")
    )
    .unwrap();
}

fn release_table(rows: &[&PublicSeries], name: &str, lang: Lang, root: &str) -> String {
    let columns = [
        (M::Installed, "browser_allocated"),
        (M::Resident, "browser_idle_ram"),
        (M::Cpu, "browser_idle_cpu"),
        (M::Program, "browser_residue"),
    ];
    let mut html = format!(
        r#"<div class="releases" role="table"><div class="release fields" role="row"><span role="columnheader">{}</span>"#,
        esc(lang.t("browser_app"))
    );
    for (_, key) in columns {
        write!(
            html,
            r#"<span role="columnheader">{}</span>"#,
            esc(lang.t(key))
        )
        .unwrap();
    }
    html.push_str("</div>");
    let rows = rows
        .iter()
        .rev()
        .map(|s| {
            let view = s.view();
            (*s, columns.map(|(m, _)| summarize(&view, m).median))
        })
        .collect::<Vec<_>>();
    let limit = rows
        .iter()
        .filter_map(|(_, values)| values[1])
        .fold(0., f64::max);
    for (s, values) in rows {
        let id = s.id();
        let product = if root.is_empty() {
            format!(r#"<a href="apps/{}/{name}">Cedar</a>"#, esc(&s.app_id))
        } else {
            "Cedar".into()
        };
        write!(
            html,
            r#"<div class="release" role="row"><div role="rowheader"><b class="release-name">{product} <a href="{root}runs/{id}/{name}">{}</a></b>
<small>{} · {} · {}</small></div>"#,
            esc(&s.version),
            esc(&report::date(s.date.as_deref(), lang)),
            esc(&s.arch),
            &s.profile_sha256[..12]
        )
        .unwrap();
        for ((metric, key), n) in columns.into_iter().zip(values) {
            let text = value(metric, n, false, lang);
            write!(
                html,
                r#"<div role="cell"><span class="sr">{}</span> <b>{text}</b>"#,
                esc(lang.t(key))
            )
            .unwrap();
            if metric == M::Resident
                && let Some(n) = n
            {
                let width = if limit > 0. { n * 100. / limit } else { 0. };
                write!(html,r#"<span class="meter next" aria-hidden="true"><i style="width:{width:.2}%"></i></span>"#).unwrap();
            }
            html.push_str("</div>");
        }
        html.push_str("</div>");
    }
    html.push_str("</div>");
    html
}
