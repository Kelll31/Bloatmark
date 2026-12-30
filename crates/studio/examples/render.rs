use bloatmark_studio::preview::{self, Frame};
use std::path::PathBuf;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !(7..=8).contains(&args.len()) {
        return Err("render <out.png> <screen> <language> <dark|light> <physical-width> <physical-height> <scale> [variant]".into());
    }
    let path = PathBuf::from(&args[0]);
    let frame = Frame {
        route: preview::route(&args[1])?,
        lang: args[2].parse()?,
        dark: match args[3].as_str() {
            "dark" => true,
            "light" => false,
            _ => return Err("expected dark or light".into()),
        },
        width: args[4].parse()?,
        height: args[5].parse()?,
        scale: args[6].parse()?,
        variant: args.get(7).map_or("", String::as_str),
    };
    let image = preview::render(&frame)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    image.save_with_format(&path, image::ImageFormat::Png)?;
    println!(
        "{}  {} × {}  {}x",
        path.display(),
        frame.width,
        frame.height,
        frame.scale
    );
    Ok(())
}
