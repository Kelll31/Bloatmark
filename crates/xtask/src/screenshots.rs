use crate::{Result, digest, root};
use bloatmark_i18n::Lang;
use bloatmark_studio::{
    preview::{self, Frame},
    ui::Ui,
};
use clap::{Args, ValueEnum};
use image::RgbaImage;
use serde_json::json;
use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Theme {
    Dark,
    Light,
    Both,
}
#[derive(Args)]
pub(super) struct Request {
    #[arg(long)]
    list: bool,
    #[arg(long, conflicts_with = "scenario")]
    screen: Option<String>,
    /// An individual screen, screen.variant or all five primary screens.
    #[arg(long)]
    scenario: Option<String>,
    #[arg(long)]
    theme: Option<Theme>,
    #[arg(long)]
    locale: Option<Lang>,
    #[arg(long)]
    width: Option<u32>,
    #[arg(long)]
    height: Option<u32>,
    #[arg(long)]
    scale: Option<f32>,
    #[arg(long)]
    matrix: bool,
    /// Compare to a previous run. A mismatch fails without updating the baseline.
    #[arg(long)]
    reference: Option<PathBuf>,
    #[arg(long)]
    out: Option<PathBuf>,
    #[arg(long)]
    json: bool,
}
const MAIN: [&str; 6] = ["index", "report", "compare", "lab", "studio", "msi"];
const EXTRA: [&str; 7] = [
    "components",
    "settings",
    "methodology",
    "history",
    "diagnostics",
    "contribute",
    "about",
];
const VARIANTS: [&str; 36] = [
    "index.pilot",
    "report.pilot",
    "compare.pilot",
    "index.cedar",
    "report.cedar",
    "compare.cedar",
    "compare.details",
    "index.menu",
    "index.languages",
    "studio.discard",
    "studio.busy",
    "index.empty",
    "index.search",
    "index.no-results",
    "report.closed",
    "report.install",
    "report.uninstall",
    "report.cpu",
    "report.download",
    "report.details",
    "compare.reversed",
    "lab.blocked",
    "lab.running",
    "lab.cancelled",
    "lab.done",
    "studio.review",
    "studio.inspector",
    "studio.export",
    "studio.history",
    "studio.capture",
    "studio.build",
    "studio.checks",
    "studio.portable",
    "studio.product",
    "studio.rejected",
    "studio.skipped",
];
fn check_image(image: &RgbaImage, frame: &Frame<'_>) -> Result {
    let (w, h) = image.dimensions();
    let scale = frame.effective_scale();
    let top = (Ui::header_height(w as f32 / scale) * scale) as u32;
    if top >= h {
        return Err("no visible content below the header".into());
    }
    let bg = if frame.dark {
        [16, 18, 22, 255]
    } else {
        [255, 255, 255, 255]
    };
    let mut surface = 0;
    let mut content = 0;
    let mut logo = 0;
    for (_, y, p) in image.enumerate_pixels() {
        if p.0 == bg {
            surface += 1;
        } else if y >= top {
            content += 1;
        } else if p.0 == [255, 207, 71, 255] {
            logo += 1;
        }
    }
    let modal = frame.variant == "details"
        || matches!(
            frame.variant,
            "export"
                | "inspector"
                | "portable"
                | "product"
                | "rejected"
                | "skipped"
                | "build"
                | "checks"
                | "capture"
                | "menu"
                | "languages"
                | "busy"
                | "discard"
        );
    if !modal && (surface < w * h / 20 || logo < 10 || content < 100) {
        return Err(format!(
            "invalid colors or incomplete frame: background {surface}, logo {logo}, body {content}"
        )
        .into());
    }
    if content < 100 {
        return Err("no usable controls were rendered".into());
    }
    Ok(())
}
fn changed_pixels(reference: &Path, image: &RgbaImage) -> Result<usize> {
    let baseline = image::open(reference)?.into_rgba8();
    if baseline.dimensions() != image.dimensions() {
        return Err("reference dimensions differ".into());
    }
    Ok(baseline
        .pixels()
        .zip(image.pixels())
        .filter(|(a, b)| a != b)
        .count())
}
fn cases(value: &str) -> Result<Vec<&'static str>> {
    let list = match value {
        "all" => MAIN.to_vec(),
        "extra" => EXTRA.to_vec(),
        "variants" => VARIANTS.to_vec(),
        _ => vec![
            MAIN.into_iter()
                .chain(EXTRA)
                .chain(VARIANTS)
                .find(|s| *s == value)
                .ok_or("unknown scenario, see --list")?,
        ],
    };
    Ok(list)
}
fn dimensions(args: &Request) -> Result<Vec<(u32, u32, f32)>> {
    if args.matrix && (args.width.is_some() || args.height.is_some() || args.scale.is_some()) {
        return Err("--matrix and explicit dimensions are mutually exclusive".into());
    }
    let dimensions = if args.matrix {
        [(1440, 900), (1366, 768), (1920, 1080), (2560, 1440)]
            .into_iter()
            .flat_map(|(w, h)| [1., 1.25, 1.5, 2.].into_iter().map(move |d| (w, h, d)))
            .collect()
    } else {
        vec![(
            args.width.unwrap_or(1440),
            args.height.unwrap_or(900),
            args.scale.unwrap_or(1.0),
        )]
    };
    Ok(dimensions)
}
pub(super) fn generate(args: Request) -> Result {
    if args.list {
        if args.json {
            println!(
                "{}",
                json!({"screens":MAIN,"other":EXTRA,"variants":VARIANTS.as_slice()})
            );
        } else {
            for row in MAIN.into_iter().chain(EXTRA).chain(VARIANTS) {
                println!("{row}");
            }
        }
        return Ok(());
    }
    let views = cases(
        args.screen
            .as_deref()
            .or(args.scenario.as_deref())
            .unwrap_or("all"),
    )?;
    let sizes = dimensions(&args)?;
    let themes: &[bool] = match args.theme {
        Some(Theme::Both) => &[true, false],
        Some(Theme::Light) => &[false],
        None if args.matrix => &[true, false],
        _ => &[true],
    };
    let locales = match args.locale {
        Some(l) => vec![l],
        None if args.matrix => Lang::all().to_vec(),
        None => vec![Lang::En],
    };
    let out = args.out.unwrap_or_else(|| {
        root().join("target/gui-preview").join(format!(
            "{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        ))
    });
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(&out)?;
    let mut gallery = String::from(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=1060"><title>Bloatmark · Desktop</title>
<style>body{min-width:1060px;max-width:1980px;margin:18px auto;padding:0 24px;box-sizing:border-box;background:#101216;color:#e9edf3;font:13px/1.5 'Segoe UI',sans-serif}main{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:18px}img{width:100%;height:auto;display:block;border:1px solid #3c434e;border-radius:4px}a{color:#7db9ff;text-decoration:none}a:focus img,a:hover img{outline:2px solid #ffcf47}h1{font-size:22px;margin:0}p{color:#9ba6b4;margin:6px 0 16px}code{color:#ffcf47}figure{margin:0}figcaption{margin-top:5px;font:12px Consolas,monospace}</style>
<h1>Bloatmark · Desktop</h1><p>7-Zip pilot and separate training examples · Native Iced widgets · tiny-skia · animations paused · <a href="frames.json">JSON</a></p><main>"#,
    );
    let mut records = vec![];
    let mut failed = 0usize;
    for scene in views {
        let (screen, variant) = scene.split_once('.').unwrap_or((scene, ""));
        for &lang in &locales {
            for &dark in themes {
                for &(width, height, scale) in &sizes {
                    let frame = Frame {
                        route: preview::route(screen)?,
                        lang,
                        dark,
                        width,
                        height,
                        scale,
                        variant,
                    };
                    let now = Instant::now();
                    let img = preview::render(&frame)?;
                    let millis = now.elapsed().as_secs_f64() * 1000.;
                    let tone = if dark { "dark" } else { "light" };
                    let file = format!(
                        "{scene}-{lang}-{tone}-{width}x{height}-{}pct.png",
                        (scale * 100.).round() as u16
                    );
                    let path = out.join(&file);
                    let mut error = check_image(&img, &frame).err().map(|e| e.to_string());
                    let diff = if let Some(reference) = args.reference.as_ref() {
                        match changed_pixels(&reference.join(&file), &img) {
                            Ok(pixels) => {
                                if pixels > 0 {
                                    error = Some(format!("{pixels} changed pixels"));
                                }
                                Some(pixels)
                            }
                            Err(e) => {
                                error = Some(e.to_string());
                                None
                            }
                        }
                    } else {
                        None
                    };
                    img.save(&path)?;
                    records.push(json!({"file":file,"screen":screen,"variant":variant,"locale":lang.code(),"theme":tone,
                        "physical_px":[width,height],"scale":scale,"effective_scale":frame.effective_scale(),"logical_px":[width as f32/frame.effective_scale(),height as f32/frame.effective_scale()],
                        "render_ms":millis,"pixels_changed":diff,"rgba_sha256":digest(img.as_raw()),"error":error}));
                    let status = if error.is_none() {
                        ""
                    } else {
                        failed += 1;
                        " · CHECK"
                    };
                    writeln!(
                        gallery,
                        r#"<figure><a href="{file}"><img width="{width}" height="{height}" loading="lazy" src="{file}" alt="{scene} {lang} {tone}"><figcaption>{scene} · {lang} · {tone} · {width} × {height} · {scale}×<code>{status}</code></figcaption></a></figure>"#
                    )?;
                    if !args.json && records.len().is_multiple_of(25) {
                        eprintln!("{} frames", records.len());
                    }
                }
            }
        }
    }
    gallery.push_str("</main></html>");
    let report = json!({"schema_version":1,"renderer":"iced-0.14/tiny-skia","data":"bundled-preview","frozen":true,"platform":std::env::consts::OS,
        "architecture":std::env::consts::ARCH,"count":records.len(),"failed":failed,"frames":records});
    fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&report)?)?;
    fs::write(out.join("index.html"), gallery)?;
    if args.json {
        println!("{report}");
    } else {
        println!(
            "{} frames, {failed} failed · {}",
            records.len(),
            out.display()
        );
    }
    if failed > 0 {
        return Err("frame checks failed. See frames.json".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_known_scenarios_can_form_output_names() {
        assert_eq!(super::cases("all").unwrap().len(), 6);
        assert!(super::cases("index/../dir").is_err());
    }
}
