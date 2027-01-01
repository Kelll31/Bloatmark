//! All developer commands are local and never publish or install artifacts.
mod dev;
mod kit;
mod portable;
mod screenshots;

use clap::{Parser, Subcommand};
use std::error::Error;
use std::path::{Path, PathBuf};
type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Action,
}
#[derive(Subcommand)]
enum Action {
    /// Check the supplied Puff kit without executing its scripts.
    Kit { path: PathBuf },
    /// Render the same native Iced tree as the application, using tiny-skia.
    GuiPreview(screenshots::Request),
    /// Play a script of clicks and typing on the real pages and save pictures.
    Dev(dev::Request),
    /// Build and re-read a local Windows ZIP without a guest or an installer.
    Bundle {
        #[arg(long)]
        bin_dir: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Check file identity and local links after unpacking a portable bundle.
    Verify { directory: PathBuf },
    /// Archive tracked and unignored sources after checking the inventory.
    Source {
        #[arg(long)]
        out: PathBuf,
    },
    /// Bundle the Windows reader, source and checksums for manual release.
    Dist {
        #[arg(long)]
        bin_dir: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
}
fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}
fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut result = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(&mut result, "{byte:02x}").expect("writing into a String");
    }
    result
}
fn main() -> Result {
    match Cli::parse().command {
        Action::Kit { path } => kit::check(&path),
        Action::GuiPreview(args) => screenshots::generate(args),
        Action::Dev(args) => dev::run(&args),
        Action::Bundle { bin_dir, out } => portable::build(&bin_dir, &out),
        Action::Verify { directory } => portable::verify(&directory),
        Action::Source { out } => portable::source(&out),
        Action::Dist { bin_dir, out } => portable::dist(&bin_dir, &out),
    }
}
