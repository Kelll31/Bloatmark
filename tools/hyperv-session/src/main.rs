//! One-shot, offline guest session. No command-line surface and no host mode.
#[cfg(windows)]
mod access;
#[cfg(windows)]
mod channels;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod guard;
#[cfg(any(windows, test))]
mod protocol;
#[cfg(windows)]
mod rights;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod verification;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    if std::env::args_os().count() != 1 {
        eprintln!("This disposable-guest runner accepts no arguments.");
        return 2.into();
    }
    match session::run() {
        Ok(()) => 0.into(),
        Err(reason) => {
            eprintln!("Verification session refused or failed: {reason}");
            3.into()
        }
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("Only an enrolled Windows x64 Hyper-V verification guest is supported.");
    3.into()
}
