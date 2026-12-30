#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    std::process::exit(bloatmark_lab::cedar_main("1.1.0"));
}
