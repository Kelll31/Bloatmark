//! Identity of the product, its requirements and its remaining properties.
use super::{
    contents::{Item, Value},
    paths::Paths,
    read::{Cell, Package},
};

/// Shown in the product section instead of the list of properties.
const IDENTITY: [(&str, &str); 6] = [
    ("product_name", "ProductName"),
    ("manufacturer", "Manufacturer"),
    ("product_version", "ProductVersion"),
    ("product_code", "ProductCode"),
    ("upgrade_code", "UpgradeCode"),
    ("product_language", "ProductLanguage"),
];
const SCOPE: &str = "ALLUSERS";

const SHORT_NAMES: i32 = 1;
const COMPRESSED: i32 = 2;
const ADMINISTRATIVE: i32 = 4;
const NO_ELEVATION: i32 = 8;

fn named(
    code: &'static str,
    source: (&str, &str),
    value: Option<impl Into<Value>>,
) -> Option<Item> {
    let item = Item::new("property", code, Value::Code(code), source).maybe("value", value);
    (!item.facts.is_empty()).then_some(item)
}

fn scope(package: &Package) -> Value {
    match package.property(SCOPE) {
        None | Some(Cell::Null) => Value::Code("per_user"),
        Some(Cell::Text(value)) if &**value == "1" => Value::Code("per_machine"),
        Some(Cell::Text(value)) if &**value == "2" => Value::Code("chosen_at_install"),
        Some(Cell::Text(value)) => value.into(),
        Some(_) => Value::Code("unknown"),
    }
}

fn source(flags: i32) -> Value {
    let mut codes = vec![if flags & COMPRESSED != 0 {
        "files_compressed"
    } else {
        "files_loose"
    }];
    for (bit, code) in [
        (SHORT_NAMES, "short_names"),
        (ADMINISTRATIVE, "administrative"),
        (NO_ELEVATION, "no_elevation"),
    ] {
        if flags & bit != 0 {
            codes.push(code);
        }
    }
    Value::Codes(codes)
}

pub(super) fn items(package: &Package) -> Vec<Item> {
    let summary = &package.summary;
    let info =
        |code, value: &Option<String>| named(code, ("SummaryInformation", ""), value.as_deref());
    let languages = summary.languages.iter().map(|n| n.to_string());
    let languages = languages.collect::<Vec<_>>().join(", ");
    let mut items: Vec<_> = IDENTITY
        .into_iter()
        .map(|(code, property)| {
            let value = match package.property(property) {
                Some(Cell::Text(value)) => Some(value),
                _ => None,
            };
            named(code, ("Property", property), value)
        })
        .collect();
    let of_summary = ("SummaryInformation", "");
    items.extend([
        named("scope", ("Property", SCOPE), Some(scope(package))),
        info("platform", &summary.platform),
        named("package_languages", of_summary, Some(languages)),
        info("package_code", &summary.package_code),
        named(
            "installer_version",
            of_summary,
            summary
                .schema
                .map(|n| format!("{}.{:02}", n / 100, n % 100)),
        ),
        named("source_kind", of_summary, summary.source.map(source)),
        info("title", &summary.title),
        info("subject", &summary.subject),
        info("author", &summary.author),
        info("comments", &summary.comments),
        info("creator", &summary.creator),
        named("created", of_summary, summary.created.map(Value::Time)),
        named(
            "code_page",
            ("_StringPool", ""),
            Some(package.code_page.to_string()),
        ),
    ]);
    items.into_iter().flatten().collect()
}

pub(super) fn properties(package: &Package, paths: &Paths) -> Vec<Item> {
    let own = |name: &str| name == SCOPE || IDENTITY.iter().any(|(_, known)| *known == name);
    let items = package
        .rows("Property")
        .filter(|row| !own(row.text("Property")))
        .map(|row| {
            let name = row.text("Property");
            let value = match row.cell("Value") {
                Cell::Text(value) => value.into(),
                Cell::Secret(value) => Value::Secret(value.clone()),
                _ => Value::Code("empty"),
            };
            Item::new("property", name, name, ("Property", name)).fact("value", value)
        });
    paths.counted(items).collect()
}
