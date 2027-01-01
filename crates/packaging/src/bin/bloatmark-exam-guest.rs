//! Checks one prepared package in a disposable guest. It takes no arguments
//! and refuses to install anything without the enrollment of the lab.
#[cfg(windows)]
fn main() -> std::process::ExitCode {
    if std::env::args_os().count() != 1 {
        eprintln!("This program works only in a prepared virtual machine and takes no arguments.");
        return 2.into();
    }
    match bloatmark_packaging::exam::run_exam() {
        Ok(()) => 0.into(),
        Err(error) => {
            eprintln!("{error}");
            error.exit_code().into()
        }
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("A dedicated Windows virtual machine is required.");
    3.into()
}
