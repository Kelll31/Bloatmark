//! Plays a script on the real pages without a window, see `bloatmark_studio::dev`.
use crate::Result;
use bloatmark_i18n::Lang;
use bloatmark_studio::{
    dev::{Session, Step},
    preview::{self, Frame},
};
use clap::Args;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

const MAX_NAME: usize = 64;

#[derive(Args)]
pub(super) struct Request {
    /// JSON with a list of steps. Relative paths in it start at its folder.
    script: PathBuf,
    /// New folder for pictures, the report and the private store.
    #[arg(long)]
    out: PathBuf,
    /// Save a picture after every step.
    #[arg(long)]
    every: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Script {
    screen: String,
    locale: String,
    light: bool,
    width: u32,
    height: u32,
    scale: f32,
    steps: Vec<Step>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            screen: "studio".into(),
            locale: "en".into(),
            light: false,
            width: 1440,
            height: 900,
            scale: 1.,
            steps: vec![],
        }
    }
}

/// Names become file names, so nothing in them may leave the folder.
fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn read(path: &Path) -> Result<Script> {
    let script: Script = serde_json::from_slice(&fs::read(path)?)?;
    if script.steps.is_empty() {
        return Err("the script has no steps".into());
    }
    for step in &script.steps {
        if let Step::Shot(name) = step
            && !valid_name(name)
        {
            return Err(format!("\"{name}\" cannot name a picture").into());
        }
    }
    Ok(script)
}

fn picture(session: &mut Session, out: &Path, name: &str) -> Result<Value> {
    let file = format!("{name}.png");
    session.shot()?.save(out.join(&file))?;
    Ok(json!({"file": file, "visible": session.visible()}))
}

fn play(session: &mut Session, script: &Script, out: &Path, every: bool) -> Result<Vec<Value>> {
    let mut records = vec![];
    for (i, step) in script.steps.iter().enumerate() {
        let number = i + 1;
        let now = Instant::now();
        let error = session.step(step).err();
        let millis = now.elapsed().as_secs_f64() * 1000.;
        let name = match step {
            _ if error.is_some() => Some(format!("{number:02}-failed")),
            Step::Shot(name) => Some(format!("{number:02}-{name}")),
            _ if every => Some(format!("{number:02}")),
            _ => None,
        };
        let shot = name.map(|name| picture(session, out, &name)).transpose()?;
        let failed = error.is_some();
        records.push(json!({"step":number,"action":step,"ms":millis,"error":error,"shot":shot}));
        if failed {
            break;
        }
    }
    Ok(records)
}

pub(super) fn run(args: &Request) -> Result {
    let script = read(&args.script)?;
    if let Some(parent) = args.out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(&args.out)?;
    let out = std::path::absolute(&args.out)?;
    let base = std::path::absolute(&args.script)?;
    let base = base.parent().ok_or("the script has no folder")?;
    let frame = Frame {
        route: preview::route(&script.screen)?,
        lang: script
            .locale
            .parse::<Lang>()
            .map_err(|_| "unknown locale")?,
        dark: !script.light,
        width: script.width,
        height: script.height,
        scale: script.scale,
        variant: "",
    };
    let mut session = Session::new(&frame, out.join("store"), base)?;
    let steps = play(&mut session, &script, &out, args.every)?;
    let failure = steps
        .last()
        .and_then(|s| s["error"].as_str())
        .map(|e| format!("step {} · {e}", steps.len()))
        .or_else(|| session.finish().err());
    let report = json!({"schema_version":1,"renderer":"iced-0.14/tiny-skia","window":false,
        "planned":script.steps.len(),"played":steps.len(),"failure":failure,"steps":steps});
    fs::write(out.join("run.json"), serde_json::to_vec_pretty(&report)?)?;
    println!(
        "{} of {} steps · {}",
        steps.len(),
        script.steps.len(),
        out.display()
    );
    failure.map_or(Ok(()), |reason| Err(reason.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, text: &str) -> PathBuf {
        let path = folder.join("script.json");
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn only_plain_names_can_name_a_picture() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["../up", "a/b", "", "c:x", "имя"] {
            let text = json!({"steps":[{"shot":name}]}).to_string();
            assert!(read(&write(tmp.path(), &text)).is_err(), "{name}");
        }
        assert!(read(&write(tmp.path(), r#"{"steps":[]}"#)).is_err());
        assert!(read(&write(tmp.path(), r#"{"steps":[{"shot":"a"}],"x":1}"#)).is_err());
    }

    #[test]
    fn a_failed_step_ends_the_run_with_a_picture_and_a_report() {
        let tmp = tempfile::tempdir().unwrap();
        let script = write(
            tmp.path(),
            r#"{"steps":[{"shot":"start"},{"click":"No such control"},{"shot":"never"}]}"#,
        );
        let out = tmp.path().join("run");
        let request = Request {
            script,
            out: out.clone(),
            every: false,
        };
        let error = run(&request).unwrap_err().to_string();
        assert!(error.starts_with("step 2"), "{error}");
        assert!(out.join("01-start.png").is_file() && out.join("02-failed.png").is_file());
        let report: Value =
            serde_json::from_slice(&fs::read(out.join("run.json")).unwrap()).unwrap();
        assert_eq!(
            (&report["planned"], &report["played"]),
            (&json!(3), &json!(2))
        );
        assert!(run(&request).is_err(), "an existing folder is never reused");
    }
}
