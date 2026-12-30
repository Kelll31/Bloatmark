//! Generate a standalone, script-free SVG. Never overwrite an existing file.
use std::fs::File;
use std::io::{self, Write};

fn main() -> io::Result<()> {
    let data = bloatmark_puff::demo_svg();
    let mut args = std::env::args_os().skip(1);
    let path = args.next();
    if args.next().is_some() {
        return Err(io::Error::other("usage: fugu [new-file.svg]"));
    }
    if let Some(path) = path {
        let mut file = File::create_new(path)?;
        file.write_all(data.as_bytes())?;
        file.sync_all()
    } else {
        io::stdout().lock().write_all(data.as_bytes())
    }
}
