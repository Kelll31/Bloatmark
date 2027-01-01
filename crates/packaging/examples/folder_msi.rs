//! Build the two folder trials for the offline verification guests. The
//! arguments are two versions of the portable Bloatmark executable, the later
//! one second. Never install either package here.
use bloatmark_packaging::folder::TRIALS;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [first, second, out] = args.as_slice() else {
        return Err(
            "Usage: folder_msi <bloatmark.exe> <later bloatmark.exe> <unused-output-directory>"
                .into(),
        );
    };
    std::fs::create_dir(out)?;
    for trial in &TRIALS {
        for (version, program) in trial.versions().into_iter().zip([first, second]) {
            let dir = out.join(trial.name()).join(version);
            let built = trial.build(version, program, &dir)?;
            let info = &built.inspection;
            println!(
                "{} · {} · {} files · {} · database {} · ICE {}",
                info.product_name,
                info.version,
                info.file_count,
                built.sha256,
                built.database_api,
                built.ice
            );
        }
    }
    Ok(())
}
