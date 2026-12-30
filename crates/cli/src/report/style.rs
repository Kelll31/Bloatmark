//! Keep exported pages detached from runtime assets. Build the CSS once
//! from the same desktop tokens as the native app and offline SVG exports.
use serde_json::Value;
use std::{fmt::Write as _, sync::LazyLock};

const TOKENS: &str = include_str!("../../../../assets/ui/tokens.css");
static SPEC: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../design/tokens.json"))
        .expect("checked desktop tokens")
});

pub(super) fn color(group: &str, role: &str) -> &'static str {
    SPEC[group][role].as_str().expect("checked palette role")
}

pub(super) static STYLE: LazyLock<String> = LazyLock::new(|| {
    let mut css = TOKENS.replace("body.light,", "body:has(#theme:checked),body.light,");
    css.push_str("\n:root{");
    for group in ["layout", "dimensions"] {
        for (key, n) in SPEC[group].as_object().expect("desktop dimensions") {
            if let Some(px) = n.as_u64() {
                write!(css, "--bm-{key}:{px}px;").unwrap();
            }
        }
    }
    css.push_str("}\n");
    css.push_str(&SCREEN.replace("@compact@", &SPEC["layout"]["compactWidth"].to_string()));
    let light = TOKENS
        .split_once("body.light,")
        .and_then(|(_, part)| part.split_once('{'))
        .and_then(|(_, part)| part.split_once('}'))
        .expect("light token block")
        .0;
    write!(
        css,
        "\n@media print{{:root,body,body:has(#theme:checked){{{light}}}\n{PAPER}\n}}"
    )
    .unwrap();
    css
});

const SCREEN: &str = r###"
*{box-sizing:border-box;min-width:0}
body{margin:0;background:var(--bg);color:var(--text);font:var(--bm-body)/1.45 var(--display);font-variant-numeric:tabular-nums;overflow-wrap:anywhere;--focus:var(--blue)}
@media screen{body{min-width:var(--bm-minWidth)}}
main,.bar,footer{width:100%;margin-inline:auto;max-width:var(--bm-maxContent);padding-inline:var(--pad)}
main{padding-block:16px 22px}
p,h1,h2,h3,dl,dd,dt,figure{margin:0}
h1,h2,h3{line-height:1.28}
h1{font-size:var(--bm-title);letter-spacing:-.03em}
h2{font-size:var(--bm-heading);letter-spacing:-.015em}
h3{font-size:14px}
p+p,h2+p,h3+p{margin-top:5px}
b,strong,dt{font-weight:700}
code,.version,.metric>span:not(:first-child),.change b,.big,.release b,.facts dd,td{font:var(--bm-numbers)/1.35 var(--mono)}
code,.hint,.meta,.trail,.note,.sample,.mute,small,dd,footer,.sub{color:var(--muted)}
code,.hint,.trail,.sample,.meta,.note,small,.fields,footer{font-size:12px}
h1 .version{font-size:19px;letter-spacing:-.04em}
.warning,.warn h2{color:var(--coral)}
a{color:var(--blue);text-decoration:none;text-underline-offset:3px}
a:hover{text-decoration:underline}
summary,label{cursor:pointer}
summary::-webkit-details-marker{display:none}
summary{list-style:none}
:focus-visible,input.sr:focus-visible+label,.theme:has(input:focus-visible){outline:var(--bm-focus) solid var(--focus);outline-offset:2px;z-index:2}
:target{scroll-margin:20px}
.sr,.skip:not(:focus){position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%);white-space:nowrap;margin:0}
.skip:focus{position:absolute;top:8px;left:var(--pad);background:var(--raised);padding:8px 14px;z-index:4}
.print-only{display:none}
nav{border-bottom:1px solid var(--line);background:var(--raised)}
.bar{max-width:var(--bm-maxHeader);height:var(--bm-header);display:flex;align-items:center;gap:32px}
.brand,.links a,.tool,.button,.locale a,.phase-grid label{display:inline-flex;align-items:center;justify-content:center;text-decoration:none;color:var(--text)}
.brand{width:var(--bm-logo);flex-shrink:0;margin-inline-start:-4px}
.brand svg{display:block;width:100%;height:auto}
.links,.tools,.actions,.linkrow,.origin,.flex,.top,.line,.quiet{display:flex;align-items:center;gap:8px}
.links{gap:22px}
.links a{min-height:var(--bm-button);font-weight:700;color:var(--muted)}
.links a:hover,.locale a:hover,.tool:hover,.button:hover{color:var(--text)}
.tools{margin-inline-start:auto}
.tool,.button,.locale a{min-height:var(--bm-button);border:1px solid var(--edge);background:var(--raised);border-radius:var(--bm-radius);padding:4px 11px;gap:6px;font-size:13px;font-weight:700}
.button,.tool{white-space:nowrap}
.tool{min-height:var(--bm-smallButton);font-size:12px;padding:4px 9px;background:var(--bg)}
.tool input{width:13px;height:13px;accent-color:var(--blue);margin:0}
.locale{position:relative}
.locale>div{position:absolute;right:0;top:calc(100% + 6px);display:grid;min-width:144px;border:1px solid var(--edge);border-radius:var(--bm-radius);background:var(--raised);padding:4px;z-index:4}
.locale a{justify-content:flex-start;border-color:transparent}
.locale a[aria-current],.locale a:hover,.tool:hover,.button:hover,.phase-grid label:hover{background:var(--selected)}
.button.primary{background:var(--sun);color:var(--ink);border-color:transparent}
.button.primary:hover{box-shadow:inset 0 0 0 2px var(--ink)}
.button.primary span{font-size:17px;line-height:1}
footer{padding-block:14px;border-top:1px solid var(--line)}
.top,.flex,.quiet{justify-content:space-between}
.top{margin-bottom:14px;gap:16px}
.top>div:first-child{flex:1}
.identity{display:flex;align-items:center;flex-wrap:wrap;gap:3px 12px}
.identity h1{order:1}
.identity .origin{order:2}
.identity .meta{flex:0 0 100%;order:3}
.meta{margin-top:3px}
.identity .meta{margin:0}
.actions{gap:6px}
.tag,.badge{display:inline-flex;align-items:center;justify-content:center;font-size:11px;line-height:1.3;font-weight:700;border-radius:4px}
.tag{color:var(--muted);border:1px solid var(--edge);padding:2px 6px}
.tag.demo{color:var(--gold)}
.badge{color:var(--blue);border:1px solid currentColor;width:18px;height:18px;margin-inline-end:6px;vertical-align:1px}
.badge.b{color:var(--gold)}
.kicker{color:var(--muted);font-size:12px;font-weight:700}
.linkrow{margin-top:10px;flex-wrap:wrap}
.notice{padding:10px 12px;border:1px solid var(--coral);border-radius:var(--bm-radius);margin-bottom:12px}
.board{display:grid;align-items:start;grid-template-columns:minmax(0,1fr) clamp(340px,31vw,460px);gap:16px;margin-bottom:12px}
.board>.panel{margin:0}
.panel,.phases,.notable{border:1px solid var(--edge);border-radius:var(--bm-radius);margin:14px 0}
.head,.content,.box,.note,.expanded,.quiet{padding:12px 14px}
.head{border-bottom:1px solid var(--line)}
.head p,.box>p,.content>p{color:var(--muted)}
#metrics .head{display:flex;align-items:center;gap:16px;padding:10px 12px;justify-content:space-between}
#metrics .head p{font-size:12px;margin:0}
#metrics .head h2{flex-shrink:0}
.metric,.release{display:grid;align-items:center;gap:18px;padding:5px 12px;
 grid-template-columns:minmax(0,1.9fr) repeat(2,minmax(0,1.3fr)) minmax(0,1fr) minmax(0,.78fr)}
.metric{min-height:var(--bm-metric)}
.metric.single{grid-template-columns:1.75fr 1.05fr .75fr}
.separate .metric{grid-template-columns:1.75fr repeat(2,1.2fr)}
.fields,.metric.fields>span{font:700 12px/1.45 var(--display);color:var(--muted)}
.metric.fields,.release.fields,.head{background:var(--raised)}
.measurement{border-top:1px solid var(--line)}
.measurement summary:hover,.measurement[open] summary,.measurement:target summary,.release:not(.fields):hover{background:var(--selected)}
.measurement summary>span:first-child{display:flex;align-items:center;gap:8px}
.measurement summary>span:first-child::before{content:"";border-right:1.5px solid var(--muted);border-bottom:1.5px solid var(--muted);width:5px;height:5px;flex-shrink:0;transform:rotate(-45deg)}
.measurement[open] summary>span:first-child::before{transform:rotate(45deg)}
.group{padding:3px 12px;background:var(--raised);font-size:12px;font-weight:700;border-top:1px solid var(--line)}
.metric>span:not(:first-child),.release>:not(:first-child),.raw .line>b{text-align:right}
.left,.right{display:grid;grid-template-columns:minmax(0,1fr);align-items:center}
.left:has(.meter),.right:has(.meter),.release>[role=cell]:has(.meter){display:grid;grid-template-columns:minmax(0,.65fr) minmax(0,1fr);align-items:center;gap:7px}
.left .meter,.right .meter,.release .meter{width:100%;margin:0;order:-1}
.datum{overflow-wrap:normal}
.meter{display:block;height:var(--bm-bar);border-radius:2px;background:var(--bar)}
.meter i{display:block;border-radius:2px;background:var(--blue);height:100%}
.meter.next i{background:var(--gold)}
.meter.signed{position:relative}
.meter.signed::before{content:"";position:absolute;inset-block:-3px;left:50%;border-left:1px solid var(--text)}
.delta small{display:block;font:400 11px/1.25 var(--display);margin-top:2px}
.note,.release+.release,.line+.line,.expanded{border-top:1px solid var(--line)}
.note{padding:8px 12px}
.expanded{background:var(--raised)}
.raw{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px;margin-top:12px}
.raw>div:only-child{grid-column:1/-1}
.raw>div{border:1px solid var(--edge);padding:10px;border-radius:var(--bm-radius)}
.raw p{color:var(--muted);font-size:12px;margin-top:4px}
.raw .line{font-size:12px}
.line{justify-content:space-between;padding-block:8px;gap:14px;flex-wrap:wrap}
.line>div,.line>code{flex:1}
#studio .line>code{flex:0 0 54px}
.line>code+div{flex:1}
.phases{padding:0;margin:0;min-inline-size:0}
.phase-grid{display:grid;grid-template-columns:repeat(5,auto)}
.phase-grid label{min-height:var(--bm-stage);background:var(--raised);border-bottom:1px solid var(--line);font-size:12px;color:var(--muted);padding:4px 2px}
.phase-grid input:checked+label{color:var(--text);box-shadow:inset 0 -2px var(--gold);font-weight:700}
.scene{display:none;grid-column:1/-1;padding:12px}
#phase-download:checked~#panel-download,#phase-install:checked~#panel-install,
#phase-running:checked~#panel-running,#phase-closed:checked~#panel-closed,
#phase-uninstall:checked~#panel-uninstall{display:block}
.scene .flex{flex-wrap:wrap;row-gap:5px}
.change{display:flex;gap:8px;align-items:baseline;color:var(--muted);flex-wrap:wrap;font-size:12px}
.change b{color:var(--text)}
.readings{margin:8px 0}
.reading{border-block-start:1px solid var(--line);padding-block:7px}
.reading:last-child{border-block-end:1px solid var(--line)}
.observed{display:flex;align-items:center;justify-content:space-between;gap:8px}
.observed h3{line-height:1.35;font-size:13px}
.observed .version{color:var(--muted)}
.observed>div:first-child{flex:1}
.big,.empty{display:block;margin:4px 0 2px}
.big{font-size:23px}
.big span{font-size:15px}
.empty{font-size:15px;color:var(--muted)}
.sample{font-size:12px}
.sample span{display:inline-block}
.fish{width:33%;max-width:108px;flex-shrink:0}
.fish svg{display:block;width:100%;height:auto}
.facts{margin-top:7px;display:flex;gap:12px;justify-content:space-between}
.facts dt{color:var(--muted);font:11.5px/1.3 var(--display)}
.facts dd{color:var(--text);font-size:12px;margin-top:3px}
.notable{padding:10px 12px;margin:10px 0 0}
.notable a{display:inline-block;margin:3px 0 5px}
.notable .warning{margin-bottom:5px}
.chart-grid{display:grid;gap:14px;grid-template-columns:repeat(3,minmax(0,1fr));margin-bottom:6px}
.chart-grid figure{padding:6px 0 8px}
.chart-grid svg{width:100%;display:block;margin-top:8px}
#traces .linkrow{margin-top:5px}
table{width:100%;border-collapse:collapse;font-size:13px;font-variant-numeric:tabular-nums}
caption{font-weight:700;text-align:start;padding-block:6px}
th,td{text-align:start;padding:5px 8px;border-block-end:1px solid var(--line)}
tbody tr:hover{background:var(--selected)}
thead{color:var(--muted)}
.samples{border-top:1px solid var(--line)}
.samples>summary{color:var(--blue);font-weight:700;min-height:var(--bm-button);padding-block:7px}
.samples>summary::before{content:"+ "}
.samples[open]>summary::before{content:"− "}
.samples .hint{margin:8px 0}
.quiet{margin-top:15px;padding:22px 16px}
.quiet .linkrow{margin-top:0}
.box>dl dt{margin-top:14px;font-weight:700}
.box>dl dd{margin-top:3px}
.release{grid-template-columns:1.7fr repeat(4,1fr);padding-block:8px}
.release small{display:block;margin-top:2px}
.release .release-name{display:flex;gap:12px;flex-wrap:wrap;align-items:center}
.release div:first-child b{font:700 13px var(--display)}
.release-name a:last-child{font-family:var(--mono)}
.release-name a:first-child:not(:last-child){color:var(--text)}

.profile-list:has(.profile:target)>.profile:not(:target){display:none}
@media screen and (max-width:@compact@px){
 .board{gap:12px}
 .metric{gap:11px;padding-inline:9px}
 .metric>span:not(:first-child){font-size:12px}
 .actions .button{font-size:12px;padding:4px 8px}
 .top .origin .kicker{display:none}
 .left:has(.meter),.right:has(.meter),.release>[role=cell]:has(.meter){grid-template-columns:minmax(0,.52fr) minmax(0,1fr);gap:5px}
 .phase-grid label{font-size:11.5px}
 .scene{padding:11px}
}
"###;
const PAPER: &str = r###"
@page{
 size:landscape;
 margin:13mm;
 @bottom-left{content:"Bloatmark";color:var(--muted);font:9pt var(--display)}
 @bottom-right{content:counter(page) " / " counter(pages);color:var(--muted);font:9pt var(--mono)}
}
nav,footer,[download],.tools,.links,.actions,.linkrow,.button,.phase-grid label,.skip,.measurement summary>span:first-child::before{display:none!important}
main{width:100%;padding:0}
:root,body{background:var(--bg)}
body{font-size:10pt}
.print-only{display:inline}
.board{display:flex;flex-direction:column;align-items:stretch}
.board>.inspector{order:-1}
.phase-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px}
.phases,.panel{border:0}
.scene{display:block!important;grid-column:auto;break-inside:avoid;border:1px solid var(--line);padding:10px}
.top{margin:0 0 10px}
.readings{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));margin:6px 0;gap:10px}
.reading:only-child{grid-column:1/-1}
.reading{padding:6px 0}
.scene .facts{display:block;margin-top:6px}
.scene .big,.scene .empty{margin:3px 0}
.scene h3,.scene .version,.scene .facts dd{font-size:10pt}
.scene .facts dt,.scene .sample,.scene .hint{font-size:8.5pt}
.scene .facts>div{display:flex;justify-content:space-between;align-items:baseline;gap:8px}
.fish{max-width:90px;filter:grayscale(1) brightness(.66)}
.release a,.line a,.notable a{text-decoration:none;color:var(--text)}
h1,h2,h3,.head,.fields,.group{break-after:avoid}
.measurement,.notable,.line,.release,tr{break-inside:avoid}
.metric{min-height:23px;padding:3px 9px}
.meter{border:1px solid var(--control)}
.meter i{height:0;border-bottom:3px solid currentColor}
thead{display:table-header-group}
#studio{break-inside:avoid}
#metrics,#traces{break-before:page}
#method{break-inside:avoid}
"###;
