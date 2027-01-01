//! Reproduce the checked-in icons from the original artist-supplied SVG.
use resvg::{tiny_skia, usvg};
use std::fs;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/brand");
    let source = fs::read(dir.join("Bloatmark-512MB.svg"))?;
    let tree = usvg::Tree::from_data(&source, &usvg::Options::default())?;
    let icon_sizes = [16_u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut ico = vec![0, 0, 1, 0, icon_sizes.len() as u8, 0];
    let mut data = Vec::new();
    for size in icon_sizes.into_iter().chain([44, 50, 150, 512]) {
        let scale = size as f32 / tree.size().width();
        let mut pixels = tiny_skia::Pixmap::new(size, size).ok_or("pixmap dimensions")?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixels.as_mut(),
        );
        let png = pixels.encode_png()?;
        if size == 512 {
            // Rustyard looks for the app name or "icon" in the PNG filename.
            fs::write(dir.join("bloatmark-icon-512.png"), &png)?;
        } else if [44, 50, 128, 150].contains(&size) {
            fs::write(dir.join(format!("fugu-{size}.png")), &png)?;
        }
        if icon_sizes.contains(&size) {
            let offset = 6 + 16 * icon_sizes.len() + data.len();
            ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
            ico.extend((png.len() as u32).to_le_bytes());
            ico.extend((offset as u32).to_le_bytes());
            data.extend(png);
        }
    }
    ico.extend(data);
    fs::write(dir.join("Bloatmark.ico"), ico)?;
    Ok(())
}
