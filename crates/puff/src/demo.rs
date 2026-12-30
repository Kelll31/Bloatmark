use crate::{VIEW_BOX, geometry};
use std::fmt::Write;

const FRAMES: usize = 96;

/// The eight-second cover demonstration. A single discrete SVG transform
/// selects one of 96 independently drawn silhouettes. Renderers without
/// motion support, reduced-motion users and print see the 512 MiB shape.
pub fn demo_svg() -> String {
    let mut out = String::with_capacity(210_000);
    write!(out, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{VIEW_BOX}" width="460" height="380" role="img" aria-label="Bloatmark · demo">
<style>@media screen and (prefers-reduced-motion:no-preference){{.still{{display:none}}.moving{{display:inline}}}}</style>
<defs><clipPath id="window"><rect x="-230" y="-190" width="460" height="380"/></clipPath></defs>
<g class="still">"##).unwrap();
    geometry::draw(&mut out, 0.5, 0.0);
    out.push_str(r#"</g>
<g class="moving" display="none" clip-path="url(#window)">
<g transform="translate(0 -9120)">
<animateTransform attributeName="transform" type="translate" dur="8s" calcMode="discrete" repeatCount="indefinite" values=""#);
    for index in 0..FRAMES {
        if index != 0 {
            out.push(';');
        }
        write!(out, "0 {}", -(index as i32) * 380).unwrap();
    }
    out.push_str("\"/>\n");
    for index in 0..FRAMES {
        let angle = std::f64::consts::TAU * index as f64 / FRAMES as f64;
        let t = (1.0 - angle.cos()) * 0.5;
        write!(out, r#"<g transform="translate(0 {})">"#, index * 380).unwrap();
        geometry::draw(&mut out, t, 0.0);
        out.push_str("</g>\n");
    }
    out.push_str("</g></g></svg>\n");
    out
}
