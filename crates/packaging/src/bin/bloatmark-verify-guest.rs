//! Fixed, offline Cedar and Bloatmark verification stages. No install or payload operation
//! is possible unless the dedicated verification guest enrollment is valid.
#[cfg(windows)]
use bloatmark_packaging::folder::Trial;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [stage] => bloatmark_packaging::run_verification_stage(stage.to_str().unwrap_or_default()),
        [name, stage] if name == "bloatmark" => {
            bloatmark_packaging::run_bloatmark_verification_stage(
                stage.to_str().unwrap_or_default(),
            )
        }
        [name, stage] if name == "alpha-install" => {
            bloatmark_packaging::run_alpha_install_stage(stage.to_str().unwrap_or_default())
        }
        [name, stage] if name == "alpha-upgrade" => {
            bloatmark_packaging::run_alpha_upgrade_stage(stage.to_str().unwrap_or_default())
        }
        [name, stage] if name == "release-upgrade" => {
            bloatmark_packaging::run_release_upgrade_stage(stage.to_str().unwrap_or_default())
        }
        [name, stage] if name == "release-next" => {
            bloatmark_packaging::run_release_next_stage(stage.to_str().unwrap_or_default())
        }
        [name, stage]
            if name
                .to_str()
                .is_some_and(|name| Trial::find(name).is_some()) =>
        {
            bloatmark_packaging::run_folder_stage(
                name.to_str().unwrap_or_default(),
                stage.to_str().unwrap_or_default(),
            )
        }
        _ => {
            eprintln!(
                "Usage: bloatmark-verify-guest [bloatmark|alpha-install|alpha-upgrade|release-upgrade|release-next|folder-cyrillic|folder-mixed] install|launch|upgrade|relaunch|uninstall|residue"
            );
            return 2.into();
        }
    };
    match result {
        Ok(report) => {
            println!(
                "{}",
                serde_json::to_string(&report).expect("serializable result")
            );
            if matches!(report.status.as_str(), "failed" | "reboot_required") {
                7.into()
            } else {
                0.into()
            }
        }
        Err(error) => {
            eprintln!("{error}");
            error.exit_code().into()
        }
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("A dedicated Windows verification guest is required.");
    3.into()
}
