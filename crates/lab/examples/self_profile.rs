//! Standalone cost of the same observer used by the desktop application.
//! Fixed foreground binary, no shell or process target, JSON on stdout.
use bloatmark_lab::self_profile::Profiler;
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let origin = Instant::now();
    let mut args = std::env::args().skip(1);
    let usage = "self_profile [--seconds 1..60]";
    let seconds = match args.next().as_deref() {
        None => 3,
        Some("--help" | "-h") => {
            println!("{usage}");
            return Ok(());
        }
        Some("--seconds") => args.next().ok_or(usage)?.parse::<u64>()?,
        _ => return Err(usage.into()),
    };
    if args.next().is_some() || !(1..=60).contains(&seconds) {
        return Err(usage.into());
    }
    let mut profiler = Profiler::start_at(origin)?;
    let baseline = Instant::now();
    for index in 1..=seconds {
        std::thread::sleep(
            (baseline + Duration::from_secs(index)).saturating_duration_since(Instant::now()),
        );
        profiler.sample()?;
    }
    let report = profiler.finish()?;
    serde_json::to_writer_pretty(std::io::stdout().lock(), &report)?;
    println!();
    Ok(())
}
