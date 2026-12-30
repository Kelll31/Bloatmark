//! Translate presentation only. Command names, flags, JSON and error codes
//! remain stable regardless of the initial language.
use super::Cli;
#[cfg(feature = "gui")]
use super::{Command, IndexCmd};
use bloatmark_i18n::Lang;
use clap::{CommandFactory, FromArgMatches};
use std::ffi::OsString;

pub fn gui_or_default(cli: &Cli) -> Lang {
    #[cfg(not(feature = "gui"))]
    return cli.lang.unwrap_or_default();
    #[cfg(feature = "gui")]
    cli.lang.unwrap_or_else(|| {
        if matches!(
            cli.command,
            Command::Index(IndexCmd::Open { .. }) | Command::Studio(_)
        ) {
            bloatmark_studio::preferred_language()
        } else {
            Lang::default()
        }
    })
}

pub fn requested(args: &[OsString]) -> Lang {
    let mut args = args.iter().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        if arg == "--lang" {
            return args
                .next()
                .and_then(|v| v.to_str())
                .and_then(|s| s.parse().ok())
                .unwrap_or_default();
        }
        if let Some(value) = arg.to_str().and_then(|s| s.strip_prefix("--lang=")) {
            return value.parse().unwrap_or_default();
        }
    }
    Lang::default()
}
fn localize(command: clap::Command, lang: Lang, prefix: &str) -> clap::Command {
    let title = if prefix == "cli" { "cli_title" } else { prefix };
    command
        .about(lang.t(title))
        .subcommand_help_heading(lang.t("cli_commands"))
        .mut_args(|arg| {
            let id = arg.get_id().as_str();
            let key = format!("cli_arg_{id}");
            if id == "lang" {
                let codes = Lang::all()
                    .iter()
                    .map(|l| l.code())
                    .collect::<Vec<_>>()
                    .join(", ");
                arg.help(format!("{} ({codes})", lang.t(&key)))
            } else if let Some(help) = lang.lookup(&key) {
                arg.help(help)
            } else {
                arg
            }
        })
        .mut_subcommands(|sub| {
            let name = format!("{prefix}_{}", sub.get_name().replace('-', "_"));
            localize(sub, lang, &name)
        })
}
pub fn parse(args: Vec<OsString>, lang: Lang) -> Result<Cli, clap::Error> {
    let mut parsed = localize(Cli::command(), lang, "cli").try_get_matches_from(args)?;
    Cli::from_arg_matches_mut(&mut parsed)
}
pub fn message(e: &clap::Error, lang: Lang) -> String {
    // clap owns the generated help/version arguments and section labels.
    let mut text = e.to_string();
    for (from, to) in [
        (
            "Print this message or the help of the given subcommand(s)",
            "cli_help_about",
        ),
        ("Print help", "cli_help"),
        ("Print version", "cli_version"),
        ("Usage:", "cli_usage"),
        ("Options:", "cli_options"),
        ("Arguments:", "cli_arguments"),
        ("default:", "cli_default"),
        ("possible values:", "cli_possible"),
    ] {
        if let Some(stem) = from.strip_suffix(':') {
            text = text.replace(&format!("{stem}:"), &format!("{}:", lang.t(to)));
        } else {
            text = text.replace(from, lang.t(to));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    fn walk(cmd: &mut clap::Command, lang: Lang) {
        assert!(
            !cmd.render_long_help().to_string().contains("[missing]"),
            "{lang} {}",
            cmd.get_name()
        );
        for sub in cmd.get_subcommands_mut() {
            walk(sub, lang);
        }
    }
    #[test]
    fn every_command_has_help_in_each_locale() {
        for &l in Lang::all() {
            let mut cmd = localize(Cli::command(), l, "cli");
            cmd.build();
            walk(&mut cmd, l);
        }
    }
}
