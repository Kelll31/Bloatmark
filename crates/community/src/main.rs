//! Maintainer tools. No command pushes a branch or posts a comment.
mod branch;
use bloatmark_community::{awards, github, intake, site};
use bloatmark_i18n::{KEYS, Lang};
use clap::{Parser, Subcommand};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(version, about = "Bloatmark · contributor checks and profile badges")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}
#[derive(Subcommand)]
enum Action {
    /// Build a multilingual example from fictional data. Offline.
    Preview {
        #[arg(long, default_value = "out/community")]
        out: PathBuf,
    },
    /// Read public merged PRs through gh. Write local files only.
    Collect {
        #[arg(long)]
        repo: String,
        #[arg(long)]
        out: PathBuf,
        /// Reviewed list of GitHub user IDs who asked to be omitted.
        #[arg(long, default_value = "community/hidden.json")]
        hidden: PathBuf,
        /// CI only. Write an isolated commit ID to the Actions output, without a push.
        #[arg(long)]
        prepare_branch: bool,
    },
    /// Render static level and category SVGs for documentation.
    Levels {
        #[arg(long)]
        out: PathBuf,
    },
    /// List language coverage and every missing key.
    Translations,
    /// Create a commented translation starter. Each key keeps its source file.
    Kit {
        #[arg(long)]
        code: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "out/locales")]
        root: PathBuf,
    },
    /// Inspect changed Git objects from a trusted checkout. Never execute PR code.
    Screen {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        base: String,
        #[arg(long)]
        head: String,
        #[arg(long)]
        merge_base: bool,
    },
}

fn produce(out: &Path, write: impl FnOnce(&Path) -> io::Result<()>) -> Result<(), String> {
    let error = |e: io::Error| e.to_string();
    if out.try_exists().map_err(error)? {
        return Err("choose a new output directory".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(error)?;
    let dir = tempfile::Builder::new()
        .prefix("bloatmark-")
        .tempdir_in(parent)
        .map_err(error)?;
    write(dir.path()).map_err(error)?;
    if out.try_exists().map_err(error)? {
        return Err("output changed during generation".into());
    }
    fs::rename(dir.path(), out).map_err(error)?;
    let _ = dir.keep();
    Ok(())
}
fn run() -> Result<(), String> {
    match Cli::parse().command {
        Action::Kit { code, name, root } => {
            if code.len() > 32
                || !code.split('-').all(|s| {
                    (2..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphabetic())
                })
                || ["con", "aux", "prn", "nul"].contains(&code.to_ascii_lowercase().as_str())
                || Lang::all()
                    .iter()
                    .any(|l| l.code().eq_ignore_ascii_case(&code))
                || name.trim().is_empty()
                || name.len() > 96
                || name.contains(['<', '>', '&', '"'])
                || name.chars().any(char::is_control)
            {
                return Err("choose a new language code and a native display name".into());
            }
            let out = root.join(code);
            produce(&out, |dir| {
                let mut groups = std::collections::BTreeMap::new();
                for &(key, file) in bloatmark_i18n::SOURCES {
                    let text = serde_json::to_string(Lang::En.t(key))?;
                    groups
                        .entry(file)
                        .or_insert_with(String::new)
                        .push_str(&format!("# {key} = {text}\n"));
                }
                for (file, rows) in groups {
                    fs::write(dir.join(format!("{file}.toml")), rows)?;
                }
                fs::write(
                    dir.join("language.toml"),
                    format!("name = {}\n", serde_json::to_string(&name)?),
                )
            })?;
            println!("{} · uncomment and translate the keys", out.display());
        }
        Action::Screen {
            base,
            head,
            root,
            merge_base,
        } => {
            let base = if merge_base {
                intake::merge_base(&root, &base, &head)?
            } else {
                base
            };
            let paths = intake::screen(&root, &base, &head)?;
            println!("Checked {} changed files.", paths.len());
        }
        Action::Translations => {
            let mut failed = false;
            for &l in Lang::all() {
                let missing = l.missing().collect::<Vec<_>>();
                let count = KEYS.len() - missing.len();
                println!("{l} · {} · {count}/{}", l.native(), KEYS.len());
                for k in missing {
                    eprintln!("{l} · missing {k}");
                    failed = true;
                }
            }
            if failed {
                return Err("complete all marked messages".into());
            }
        }
        Action::Levels { out } => produce(&out, site::levels)?,
        Action::Collect {
            repo,
            out,
            hidden,
            prepare_branch,
        } => {
            if out.try_exists().map_err(|e| e.to_string())? {
                return Err("choose a new output directory".into());
            }
            let exclude: BTreeSet<u64> =
                serde_json::from_slice(&fs::read(hidden).map_err(|_| "could not read exclusions")?)
                    .map_err(|_| "invalid exclusions")?;
            if exclude.contains(&0) {
                return Err("invalid exclusion".into());
            }
            let book = awards::roster(&github::collect(&repo)?, &exclude)?;
            produce(&out, |dir| site::export(dir, &book, false))?;
            if prepare_branch {
                branch::for_actions(&out, &repo)?;
            }
            println!(
                "{} profiles · {} · files only",
                book.profiles.len(),
                out.display()
            );
        }
        Action::Preview { out } => {
            let book = awards::roster(&awards::sample(), &BTreeSet::new())?;
            produce(&out, |dir| site::export(dir, &book, true))?;
            println!("DEMO · {}", out.join("index.html").display());
        }
    }
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Bloatmark · {e}");
            ExitCode::from(2)
        }
    }
}
