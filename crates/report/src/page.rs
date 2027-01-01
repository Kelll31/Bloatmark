//! Parts that the reports about packages share.
use crate::{esc, labels::grouped, style::STYLE};
use bloatmark_i18n::Lang;

const LAYOUT: &str = "
.item{border-block-start:1px solid var(--line)}
.item>summary{padding:6px 12px;display:flex;gap:10px;align-items:baseline}
.item>summary:hover{background:var(--selected)}
.item>summary b{flex:1;font:var(--bm-numbers)/1.35 var(--mono)}
.item table{width:auto;min-width:50%;margin:0 12px 10px 24px}
.item .hint{margin:0 12px 8px 32px}
.item th{font-weight:400;color:var(--muted);white-space:nowrap;vertical-align:top}
.item td{vertical-align:top;max-width:60ch}
.item td,.item summary b,.files td{white-space:pre-wrap;overflow-wrap:anywhere}
.added{color:var(--blue)}.removed{color:var(--coral)}.changed{color:var(--gold)}
.num{text-align:end}
.verdict li{margin-block-start:6px}
.files th{font-weight:400;color:var(--muted)}
.passed{color:var(--blue)}.attention{color:var(--gold)}.failed,.not_run{color:var(--coral)}
@media print{.item{break-inside:avoid}}
";

pub(crate) fn document(lang: Lang, title: &str, body: &str) -> String {
    format!(
        r##"<!doctype html>
<html lang="{code}"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="referrer" content="no-referrer"><meta name="robots" content="noindex">
<title>{title} · Bloatmark</title><style>{style}{LAYOUT}</style></head>
<body id="top"><a class="skip" href="#content">{skip}</a>
<nav><div class="bar"><b>Bloatmark</b><div class="tools"><label class="tool theme"><input type="checkbox" id="theme"> {light}</label></div></div></nav>
<main id="content"><div class="top"><div class="identity"><h1>{title}</h1></div></div>
{body}</main><footer>Bloatmark · v{version} · {notice}</footer></body></html>
"##,
        code = lang.code(),
        title = esc(title),
        style = STYLE.as_str(),
        skip = lang.t("report_web_skip"),
        light = lang.t("report_web_light"),
        version = env!("CARGO_PKG_VERSION"),
        notice = lang.t("msi_print"),
    )
}

pub(crate) fn cut(lang: Lang, limit: usize, total: usize) -> String {
    if total <= limit {
        return String::new();
    }
    let values = [("shown", grouped(limit)), ("total", grouped(total))];
    let values = values.each_ref().map(|(key, value)| (*key, value.as_str()));
    format!(
        "<p class=\"note warning\">{}</p>",
        lang.render("msi_shown_first", &values)
    )
}

pub(crate) fn heading(lang: Lang, id: &str, title: &str, note: Option<&str>) -> String {
    let note = note.map(|key| format!("<p>{}</p>", lang.t(key)));
    format!(
        "<section class=\"panel\" id=\"{id}\"><div class=\"head\"><h2>{}</h2>{}</div>",
        esc(title),
        note.unwrap_or_default()
    )
}
