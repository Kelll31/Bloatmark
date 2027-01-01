//! Reports that people keep: one HTML file without scripts or network.
pub mod exam;
pub mod labels;
pub mod msi;
mod page;
pub mod style;

/// Text inside an element or a quoted attribute.
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
