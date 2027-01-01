//! Double-clickable desktop launcher for the portable distribution.
#![forbid(unsafe_code)]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use bloatmark_i18n::Lang;
use bloatmark_packaging::Stores;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage(lang: Lang) -> String {
    let choices = Lang::all()
        .iter()
        .map(|l| l.code())
        .collect::<Vec<_>>()
        .join("|");
    format!(
        "bloatmark-studio [--lang {choices}] [--store <{}>] [plan.json]",
        lang.t("studio_directory")
    )
}

#[derive(Debug)]
struct Options {
    plan: Option<PathBuf>,
    stores: Stores,
    lang: Lang,
}

impl Options {
    fn parse(
        root: &Path,
        args: impl Iterator<Item = OsString>,
        default: Lang,
    ) -> Result<Option<Self>, String> {
        let mut args = args;
        let mut path = None;
        let mut store = None;
        let mut lang: Option<Lang> = None;
        while let Some(arg) = args.next() {
            if arg == "--help" || arg == "-h" {
                return Ok(None);
            }
            if arg == "--lang" && lang.is_none() {
                lang = Some(
                    args.next()
                        .and_then(|v| v.to_str()?.parse::<Lang>().ok())
                        .ok_or_else(|| usage(default))?,
                );
            } else if arg == "--store" && store.is_none() {
                let value = args.next().ok_or_else(|| usage(lang.unwrap_or(default)))?;
                if value.is_empty() || value.to_string_lossy().starts_with('-') {
                    return Err(usage(lang.unwrap_or(default)));
                }
                store = Some(PathBuf::from(value));
            } else if path.is_none() && !arg.is_empty() && !arg.to_string_lossy().starts_with('-') {
                path = Some(PathBuf::from(arg));
            } else {
                return Err(usage(lang.unwrap_or(default)));
            }
        }
        Ok(Some(Self {
            plan: path,
            stores: Stores::resolve(store, root),
            lang: lang.unwrap_or(default),
        }))
    }
}

fn message(level: rfd::MessageLevel, text: &str) {
    rfd::MessageDialog::new()
        .set_title("Bloatmark Studio")
        .set_level(level)
        .set_description(text)
        .show();
}

fn main() -> ExitCode {
    let exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(e) => {
            message(rfd::MessageLevel::Error, &e.to_string());
            return ExitCode::FAILURE;
        }
    };
    let root = exe.parent().unwrap_or_else(|| Path::new("."));
    let preferred = bloatmark_studio::preferred_language();
    match Options::parse(root, std::env::args_os().skip(1), preferred) {
        Ok(Some(opts)) => {
            if let Err(e) =
                bloatmark_studio::open_standalone(opts.plan.as_deref(), opts.lang, opts.stores)
            {
                message(rfd::MessageLevel::Error, &e);
                return ExitCode::FAILURE;
            }
        }
        Ok(None) => message(rfd::MessageLevel::Info, &usage(preferred)),
        Err(error) => {
            message(rfd::MessageLevel::Warning, &error);
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn double_click_uses_embedded_review_without_reading_a_file() {
        let root = Path::new("Portable bundle");
        let defaults = Options::parse(root, std::iter::empty(), Lang::Ru)
            .unwrap()
            .unwrap();
        assert_eq!(defaults.plan, None);
        assert_eq!(defaults.stores, Stores::resolve(None, root));
        assert_eq!(defaults.lang, Lang::Ru);
    }
    #[test]
    fn options_accept_unicode_and_reject_bad_inputs() {
        let parse = |args: &[&str]| {
            Options::parse(Path::new("."), args.iter().map(OsString::from), Lang::En)
        };
        let custom = parse(&["Мой план.json", "--lang", "ru", "--store", "my objects"])
            .unwrap()
            .unwrap();
        assert_eq!(custom.lang, Lang::Ru);
        assert_eq!(parse(&["--lang", "es"]).unwrap().unwrap().lang, Lang::Es);
        assert_eq!(custom.plan.as_deref(), Some(Path::new("Мой план.json")));
        assert_eq!(custom.stores, Stores::chosen("my objects".into()));
        assert!(parse(&["--lang", "invalid!"]).is_err());
        assert!(parse(&["a.json", "b.json"]).is_err());
        assert!(parse(&["--store"]).is_err());
        assert!(parse(&["--lang", "ru", "--lang", "en"]).is_err());
        assert!(parse(&["--help"]).unwrap().is_none());
    }
}
