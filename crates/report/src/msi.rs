//! What a package contains, or how two packages differ, as one HTML page.
use crate::{
    esc,
    labels::{self, grouped},
    page::{cut, document, heading},
};
use bloatmark_i18n::Lang;
use bloatmark_packaging::view::{
    Comparison, Contents, Counts, Item, Pair, STORAGES, SectionId, State, changes,
};
use std::fmt::Write as _;

/// A page with more items than this is hard to open in a browser. The page
/// always says how many items it left out.
const MAX_ITEMS: usize = 5000;
const MAX_ROWS: usize = 300;
/// Longer lists start closed.
const OPEN_ITEMS: usize = 100;

/// Name, size, digest and signature of each package in its own column.
fn identity(lang: Lang, packages: &[&Contents]) -> String {
    let mut out = String::from("<section class=\"panel\"><table class=\"files\">");
    if packages.len() > 1 {
        let (before, after) = (lang.t("msi_before"), lang.t("msi_after"));
        write!(
            out,
            "<thead><tr><td></td><th scope=\"col\">{before}</th><th scope=\"col\">{after}</th></tr></thead>"
        )
        .unwrap();
    }
    let mut row = |key: &str, cell: &dyn Fn(&Contents) -> String| {
        write!(out, "<tr><th scope=\"row\">{}</th>", lang.t(key)).unwrap();
        for contents in packages {
            write!(out, "<td>{}</td>", esc(&cell(contents))).unwrap();
        }
        out.push_str("</tr>");
    };
    row("msi_file", &|c| labels::safe(lang, &c.package.name));
    row("msi_fact_size", &|c| {
        lang.render("msi_bytes", &[("count", &grouped(c.package.bytes))])
    });
    row("msi_fact_sha256", &|c| c.package.sha256.clone());
    row("msi_signature", &|c| {
        let code = if c.package.signed {
            "present"
        } else {
            "absent"
        };
        lang.t(&format!("msi_signature_{code}")).into()
    });
    out.push_str("</table></section>");
    out
}

fn verdict(lang: Lang, comparison: &Comparison) -> String {
    let relation = &comparison.relation;
    let (title, text) = labels::outcome(lang, relation.outcome);
    let mut out = format!(
        "<section class=\"panel verdict\"><div class=\"box\"><h2>{title}</h2><p>{text}</p>"
    );
    let mut notes: Vec<_> = relation
        .notes
        .iter()
        .map(|note| labels::note(lang, *note, relation))
        .collect();
    if comparison.unverified_files > 0 {
        let count = grouped(comparison.unverified_files);
        notes.push(lang.render("msi_unverified", &[("count", &count)]));
    }
    if !notes.is_empty() {
        out.push_str("<ul>");
        for note in notes {
            write!(out, "<li>{}</li>", esc(&note)).unwrap();
        }
        out.push_str("</ul>");
    }
    if !relation.lower_files.is_empty() {
        let summary = lang.t("msi_section_files");
        write!(
            out,
            "<details><summary class=\"hint\">{summary} ▾</summary><ul>"
        )
        .unwrap();
        for path in relation.lower_files.iter().take(MAX_ROWS) {
            write!(
                out,
                "<li><code>{}</code></li>",
                esc(&labels::safe(lang, path))
            )
            .unwrap();
        }
        write!(
            out,
            "</ul>{}</details>",
            cut(lang, MAX_ROWS, relation.lower_files.len())
        )
        .unwrap();
    }
    write!(
        out,
        "<p class=\"hint\">{}</p></div></section>",
        lang.t("msi_based_on_tables")
    )
    .unwrap();
    out
}

fn facts(lang: Lang, item: &Item) -> String {
    let mut out = String::from("<table>");
    for fact in &item.facts {
        let (label, value) = (
            labels::label(lang, &fact.label),
            labels::value(lang, &fact.value),
        );
        write!(
            out,
            "<tr><th scope=\"row\">{}</th><td>{}</td></tr>",
            esc(&label),
            esc(&value)
        )
        .unwrap();
    }
    out.push_str("</table>");
    out
}

fn differences(lang: Lang, before: &Item, after: &Item) -> String {
    let (old, new) = (lang.t("msi_before"), lang.t("msi_after"));
    let mut out = format!(
        "<table><thead><tr><td></td><th scope=\"col\">{old}</th><th scope=\"col\">{new}</th></tr></thead>"
    );
    for change in changes(before, after) {
        let (old, new) = labels::sides(lang, &change);
        let cell = |side: Option<String>| side.map_or("—".into(), |side| esc(&side));
        write!(
            out,
            "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td></tr>",
            esc(&labels::label(lang, &change.label)),
            cell(old),
            cell(new)
        )
        .unwrap();
    }
    out.push_str("</table>");
    out
}

/// One row that opens into its facts. A raw table row has no kind to name.
fn entry(lang: Lang, state: Option<State>, item: &Item, body: &str, open: bool) -> String {
    let state = state.map_or(String::new(), |state| {
        format!(
            "<span class=\"tag {}\">{}</span>",
            state.code(),
            labels::state(lang, state)
        )
    });
    let kind = match item.kind {
        "row" | "property" => "",
        _ => labels::kind(lang, item),
    };
    let source = match item.kind {
        "row" => String::new(),
        _ => format!("<p class=\"hint\">{}</p>", esc(&labels::source(lang, item))),
    };
    format!(
        "<details class=\"item\"{}><summary>{state}<b>{}</b><span class=\"hint\">{kind}</span></summary>{body}{source}</details>",
        if open { " open" } else { "" },
        esc(&labels::title(lang, item)),
    )
}

/// Properties have one value each, so nothing has to be opened.
fn properties(lang: Lang, items: &[Item]) -> String {
    let mut out = String::from("<table class=\"files\">");
    for item in items {
        let mut facts = item.facts.iter();
        let value = facts.find(|fact| fact.label.code() == "value");
        let value = value.map(|fact| labels::value(lang, &fact.value));
        write!(
            out,
            "<tr><th scope=\"row\">{}</th><td>{}</td></tr>",
            esc(&labels::title(lang, item)),
            esc(&value.unwrap_or_default())
        )
        .unwrap();
    }
    out.push_str("</table>");
    out
}

fn list(lang: Lang, items: &[Item], limit: usize) -> String {
    let mut out = String::new();
    if items.iter().all(|item| item.kind == "property") {
        let shown = &items[..items.len().min(limit)];
        return properties(lang, shown) + &cut(lang, limit, items.len());
    }
    for item in items.iter().take(limit) {
        out.push_str(&entry(lang, None, item, &facts(lang, item), false));
    }
    out.push_str(&cut(lang, limit, items.len()));
    out
}

fn compared(lang: Lang, before: &[Item], after: &[Item], pairs: &[Pair], limit: usize) -> String {
    let total = Counts::of(pairs).differences();
    let mut out = String::new();
    let different = pairs.iter().filter(|pair| pair.state != State::Same);
    for pair in different.take(limit) {
        let old = pair.before.and_then(|i| before.get(i));
        let new = pair.after.and_then(|i| after.get(i));
        let (item, body) = match (old, new) {
            (Some(old), Some(new)) => (new, differences(lang, old, new)),
            (Some(item), None) | (None, Some(item)) => (item, facts(lang, item)),
            (None, None) => continue,
        };
        out.push_str(&entry(
            lang,
            Some(pair.state),
            item,
            &body,
            total <= OPEN_ITEMS,
        ));
    }
    out.push_str(&cut(lang, limit, total));
    out
}

fn counts(out: &mut String, name: &str, link: Option<&str>, counts: Counts) {
    let name = match link {
        Some(link) => format!("<a href=\"#{link}\">{}</a>", esc(name)),
        None => esc(name),
    };
    write!(out, "<tr><th scope=\"row\">{name}</th>").unwrap();
    for n in [counts.added, counts.removed, counts.changed, counts.same] {
        write!(out, "<td class=\"num\">{}</td>", grouped(n)).unwrap();
    }
    out.push_str("</tr>");
}

fn columns(lang: Lang, first: &str) -> String {
    let mut out = format!("<table><thead><tr><th scope=\"col\">{}</th>", lang.t(first));
    for state in State::ALL {
        let name = labels::state(lang, state);
        write!(out, "<th scope=\"col\" class=\"num\">{name}</th>").unwrap();
    }
    out.push_str("</tr></thead>");
    out
}

/// Differences between two packages.
pub fn compare(before: &Contents, after: &Contents, comparison: &Comparison, lang: Lang) -> String {
    let mut body = identity(lang, &[before, after]);
    body.push_str(&verdict(lang, comparison));
    body.push_str(&heading(lang, "summary", lang.t("msi_summary"), None));
    body.push_str(&columns(lang, "msi_section"));
    let changed = |id: SectionId| Counts::of(comparison.section(id));
    for id in SectionId::ALL {
        let link = (changed(id).differences() > 0).then_some(id.code());
        counts(&mut body, labels::section(lang, id), link, changed(id));
    }
    body.push_str("</table></section>");
    for id in SectionId::ALL
        .into_iter()
        .filter(|id| changed(*id).differences() > 0)
    {
        body.push_str(&heading(lang, id.code(), labels::section(lang, id), None));
        let pairs = comparison.section(id);
        let (old, new) = (before.section(id), after.section(id));
        body.push_str(&compared(lang, old, new, pairs, MAX_ITEMS));
        body.push_str("</section>");
    }
    body.push_str(&heading(
        lang,
        "tables",
        lang.t("msi_tables"),
        Some("msi_tables_note"),
    ));
    let different: Vec<_> = comparison
        .tables
        .iter()
        .map(|table| (table, Counts::of(&table.pairs)))
        .filter(|(_, counts)| counts.differences() > 0)
        .collect();
    if different.is_empty() {
        write!(
            body,
            "<p class=\"note\">{}</p>",
            lang.t("msi_no_differences")
        )
        .unwrap();
    } else {
        body.push_str(&columns(lang, "msi_table"));
        for (table, found) in &different {
            counts(&mut body, &labels::safe(lang, &table.name), None, *found);
        }
        body.push_str("</table>");
    }
    for (table, _) in different {
        let (old, new) = (before.table(&table.name), after.table(&table.name));
        write!(
            body,
            "<details class=\"item\"><summary><b>{}</b></summary>{}</details>",
            esc(&labels::safe(lang, &table.name)),
            compared(lang, &old, &new, &table.pairs, MAX_ROWS)
        )
        .unwrap();
    }
    body.push_str("</section>");
    write!(body, "<p class=\"hint\">{}</p>", lang.t("msi_hidden_note")).unwrap();
    document(lang, lang.t("msi_report_compare"), &body)
}

/// Contents of one package.
pub fn show(contents: &Contents, lang: Lang) -> String {
    let mut body = identity(lang, &[contents]);
    let filled = SectionId::ALL
        .into_iter()
        .filter(|id| !contents.section(*id).is_empty());
    for id in filled {
        let items = contents.section(id);
        let title = format!("{} · {}", labels::section(lang, id), grouped(items.len()));
        body.push_str(&heading(lang, id.code(), &title, None));
        body.push_str(&list(lang, items, MAX_ITEMS));
        body.push_str("</section>");
    }
    let other = contents.other_changes();
    if !other.is_empty() {
        let title = lang.t("msi_other_changes");
        body.push_str(&heading(lang, "other", title, None));
        body.push_str("<table>");
        for (name, rows) in other {
            let rows = grouped(rows);
            write!(
                body,
                "<tr><th scope=\"row\">{name}</th><td class=\"num\">{rows}</td></tr>"
            )
            .unwrap();
        }
        body.push_str("</table></section>");
    }
    body.push_str(&heading(
        lang,
        "tables",
        lang.t("msi_tables"),
        Some("msi_tables_note"),
    ));
    for (name, rows) in contents.tables() {
        let note = if name == STORAGES {
            format!("<p class=\"hint\">{}</p>", lang.t("msi_storages_note"))
        } else {
            String::new()
        };
        write!(
            body,
            "<details class=\"item\"><summary><b>{}</b><span class=\"hint\">{}</span></summary>{note}{}</details>",
            esc(&labels::safe(lang, &name)),
            grouped(rows),
            list(lang, &contents.table(&name), MAX_ROWS)
        )
        .unwrap();
    }
    body.push_str("</section>");
    write!(body, "<p class=\"hint\">{}</p>", lang.t("msi_hidden_note")).unwrap();
    document(lang, lang.t("msi_report_show"), &body)
}

#[cfg(test)]
#[path = "msi_tests.rs"]
mod tests;
