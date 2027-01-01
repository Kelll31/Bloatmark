mod args;
mod catalog;
mod evidence;
mod files;
mod help;
mod packaging;
mod report;

use args::*;
use bloatmark_core::{self as corelib, Budget, DEMO_A, DEMO_B, DEMO_PLAN, Kind, Series, compare};
use bloatmark_i18n::Lang;
use bloatmark_lab as lab;
use bloatmark_packaging as pack;
use bloatmark_storage::{self as storage, ArtifactStore, Objects, Store};

use serde::Serialize;
use serde_json::{Value, json};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

type Result<T> = std::result::Result<T, Failure>;
#[derive(Debug)]
struct Failure {
    code: u8,
    message: String,
    guest: Option<Value>,
}

impl Failure {
    fn new(code: u8, message: impl ToString) -> Self {
        Self {
            code,
            message: message.to_string(),
            guest: None,
        }
    }
    fn input(m: impl ToString) -> Self {
        Self::new(2, m)
    }
    fn incomplete(m: impl ToString) -> Self {
        Self::new(4, m)
    }
}
impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Self::new(1, e)
    }
}
impl From<serde_json::Error> for Failure {
    fn from(e: serde_json::Error) -> Self {
        Self::input(e)
    }
}
impl From<corelib::Error> for Failure {
    fn from(e: corelib::Error) -> Self {
        Self::input(e)
    }
}
impl From<lab::LabError> for Failure {
    fn from(e: lab::LabError) -> Self {
        let mut problem = Self::new(e.code(), &e);
        if let lab::LabError::Guest {
            phase,
            reason,
            guest_code,
            installer_exit_code,
        } = e
        {
            problem.guest = Some(
                json!({"phase":phase,"reason":reason,"guest_code":guest_code,"installer_exit_code":installer_exit_code}),
            );
        }
        problem
    }
}
impl From<pack::Error> for Failure {
    fn from(e: pack::Error) -> Self {
        Self::new(e.exit_code(), e)
    }
}
impl From<storage::Error> for Failure {
    fn from(e: storage::Error) -> Self {
        let code = match e {
            storage::Error::Integrity => 4,
            storage::Error::Io(_) | storage::Error::Db(_) => 1,
            _ => 2,
        };
        Self::new(code, e)
    }
}

struct Response {
    value: Value,
    code: u8,
    text: Option<String>,
}
impl Response {
    fn document(v: impl Serialize) -> Result<Self> {
        Self::status(0, v)
    }
    fn status(code: u8, v: impl Serialize) -> Result<Self> {
        let mut value = serde_json::to_value(v)?;
        if let Some(map) = value.as_object_mut() {
            map.entry("schema_version").or_insert(json!(1));
        } else {
            value = json!({"schema_version":1,"items":value})
        }
        Ok(Self {
            value,
            code,
            text: None,
        })
    }
    fn text(mut self, s: impl Into<String>) -> Self {
        self.text = Some(s.into());
        self
    }
}

/// The bundled study is exported for reading. It is not an input format.
fn is_study(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes).is_ok_and(|v| v["method_id"] == corelib::pilot::METHOD)
}

struct Settings {
    db: Option<PathBuf>,
    stores: pack::Stores,
    lang: Lang,
}
impl Settings {
    fn database(&self, kind: Kind) -> PathBuf {
        self.db.clone().unwrap_or_else(|| match kind {
            Kind::Local => PathBuf::from(".bloatmark/local.sqlite"),
            Kind::Synthetic => PathBuf::from(".bloatmark/demo.sqlite"),
        })
    }
    fn vault(&self) -> Objects {
        let db = self.database(Kind::Local);
        Objects(db.with_extension("evidence"))
    }
    fn open(&self, kind: Kind) -> Result<Store> {
        let path = self.database(kind);
        files::ensure_parent(&path)?;
        Ok(Store::open(&path, kind)?)
    }
    fn read_db(&self, kind: Kind) -> Result<Store> {
        let db = self.database(kind);
        if !db.is_file() {
            return Err(Failure::input(
                "database missing, specify --db or import first",
            ));
        }
        Ok(Store::read(&db, kind)?)
    }
    fn by_id(&self, id: &str) -> Result<Series> {
        let kind = if id.starts_with("synthetic-") {
            Kind::Synthetic
        } else if id.starts_with("local-") {
            Kind::Local
        } else {
            return Err(Failure::input("invalid series ID"));
        };
        let s = self.read_db(kind)?.get(id)?;
        if kind == Kind::Local {
            let vault = self.vault();
            for ev in s.runs.iter().filter_map(|t| t.evidence.as_ref()) {
                vault.read(&ev.experiment_sha256)?;
                vault.read(&ev.control_sha256)?;
            }
        }
        Ok(s)
    }
    fn resolve(&self, s: &str) -> Result<Series> {
        let path = Path::new(s);
        if !path.is_file() {
            if s.starts_with("synthetic-") || s.starts_with("local-") {
                return self.by_id(s);
            }
            let reason = self.lang.t("cli_not_found");
            return Err(Failure::input(format!("{reason}: {s}")));
        }
        let bytes = files::read(path, 2 << 20)?;
        if is_study(&bytes) {
            let reason = self.lang.t("cli_display_only");
            return Err(Failure::input(format!("{s}: {reason}")));
        }
        Ok(Series::parse_demo(&bytes)?)
    }
    fn series_plan(&self, id: &str) -> Result<pack::Plan> {
        let s = self.by_id(id)?;
        if s.kind == Kind::Local {
            let trial = s
                .runs
                .iter()
                .find(|r| r.status == corelib::Status::Complete && r.evidence.is_some())
                .ok_or_else(|| Failure::new(6, "no complete experiment to review"))?;
            let proof = trial.evidence.as_ref().expect("checked evidence");
            let path = self.vault().0.join(&proof.experiment_sha256);
            let (info, install, launch) = lab::inspect_layers(&path)?;
            if info.evidence_sha256 != proof.experiment_sha256
                || info.artifact_sha256 != s.artifact_sha256
                || info.status != "complete"
                || info.app_id != s.app_id
                || info.version != s.version
                || info.arch != s.environment.arch
                || info.install_scope != s.environment.install_scope
            {
                return Err(Failure::incomplete(
                    "experiment does not match stored series",
                ));
            }
            return Ok(pack::capture(&info, &install, &launch)?);
        }
        let data = self.read_db(s.kind)?.plan(id).map_err(|_| {
            Failure::new(
                6,
                "no plan for this series. A measurement is not a package payload",
            )
        })?;
        let p = pack::Plan::parse(&data)?;
        bind(&s, &p)?;
        Ok(p)
    }
}

fn bind(series: &Series, plan: &pack::Plan) -> Result<()> {
    if plan.source_sha256 != series.artifact_sha256
        || plan.app_id != series.app_id
        || plan.version != series.version
        || plan.arch != series.environment.arch
        || plan.scope != series.environment.install_scope
        || plan.kind != series.kind.key()
    {
        return Err(Failure::new(6, "plan does not match the measured artifact"));
    }
    Ok(())
}

fn demo(out: &Path, lang: Lang) -> Result<Response> {
    let pair = corelib::pilot::seven_zip()
        .ok_or_else(|| Failure::incomplete(lang.t("report_pilot_unavailable")))?;
    files::output(out, |dir| report::pilot_comparison(dir, pair, lang, false))?;
    let [a, b] = pair;
    let report = out.join("index.html");
    let response = json!({
        "kind": "pilot",
        "report_only": true,
        "method_id": corelib::pilot::METHOD,
        "series": [a.id(), b.id()],
        "report": report,
        "comparison": out.join("comparison.json"),
    });
    Ok(Response::document(response)?.text(format!(
        "7-Zip {} → {} · {}\n{}\n{}",
        a.version,
        b.version,
        lang.t("report_pilot_tag"),
        lang.t("report_pilot_summary"),
        report.display()
    )))
}

fn cedar_fixture(out: &Path, lang: Lang) -> Result<Response> {
    let a = Series::parse_demo(DEMO_A)?;
    let b = Series::parse_demo(DEMO_B)?;
    let p = pack::Plan::parse(DEMO_PLAN)?;
    bind(&b, &p)?;
    let lint = p.lint();
    let ids = files::output(out, |dir| {
        let db = dir.join("demo.sqlite");
        let ids = {
            let mut store = Store::open(&db, Kind::Synthetic)?;
            let ids = store.import(&[a, b])?;
            store.save_plan(&ids[1], DEMO_PLAN)?;
            ids
        };
        // Prove the report can be rebuilt after the database is closed.
        let store = Store::read(&db, Kind::Synthetic)?;
        let a = store.get(&ids[0])?;
        let b = store.get(&ids[1])?;
        files::write(&dir.join("v1.json"), DEMO_A)?;
        files::write(&dir.join("v2.json"), DEMO_B)?;
        files::write(&dir.join("plan.json"), store.plan(&ids[1])?)?;
        files::json(&dir.join("lint.json"), &lint)?;
        report::write(dir, Some(&a), &b, lang, true)?;
        Ok(ids)
    })?;
    Ok(Response::document(json!({"kind":"synthetic","series":ids,"report":out.join("index.html"),"database":out.join("demo.sqlite"),"plan":lint}))?
        .text(format!("DEMO · {}\nSQLite · {}\nStudio · bloatmark studio open \"{}\"\n{} → {}",out.join("index.html").display(),out.join("demo.sqlite").display(),out.join("plan.json").display(),ids[0],ids[1])))
}

fn execute(cli: Cli) -> Result<Response> {
    let lang = help::gui_or_default(&cli);
    let settings = Settings {
        db: cli.db,
        stores: pack::Stores::resolve(cli.store, Path::new("")),
        lang,
    };
    match cli.command {
        Command::Languages => {
            let languages: Vec<_> = Lang::all()
                .iter()
                .map(|&l| json!({"code":l.code(),"name":l.native()}))
                .collect();
            let display = Lang::all()
                .iter()
                .map(|l| format!("{} · {}", l.code(), l.native()))
                .collect::<Vec<_>>()
                .join("\n");
            Ok(Response::document(json!({"languages":languages}))?.text(display))
        }
        Command::Doctor => {
            let mut v = serde_json::to_value(lab::doctor())?;
            let in_path = |name: &str| {
                std::env::var_os("PATH").is_some_and(|paths| {
                    std::env::split_paths(&paths).any(|p| p.join(name).is_file())
                })
            };
            v["tools"] = json!({"native_msi":true,"wix_on_path":in_path("wix.exe"),"makeappx_on_path":in_path("makeappx.exe"),"studio":true,"sqlite":true});
            v["version"] = json!(env!("CARGO_PKG_VERSION"));
            Response::document(v)
        }
        Command::Demo { out, fixture } => match fixture {
            None => demo(&out, lang),
            Some(DemoFixture::Cedar) => cedar_fixture(&out, lang),
        },
        Command::Compare {
            base,
            candidate,
            out,
        } => {
            let (a, b) = (settings.resolve(&base)?, settings.resolve(&candidate)?);
            let c = compare(&a, &b);
            if let Some(dir) = out {
                files::output(&dir, |path| report::write(path, Some(&a), &b, lang, false))?
            }
            Ok(Response::status(if c.complete { 0 } else { 4 }, &c)?
                .text(report::summary(&c, lang)))
        }
        Command::Report { series, base, out } => {
            let b = settings.resolve(&series)?;
            let a = base.map(|s| settings.resolve(&s)).transpose()?;
            files::output(&out, |dir| report::write(dir, a.as_ref(), &b, lang, false))?;
            let code = if a.as_ref().is_some_and(|a| !compare(a, &b).complete)
                || b.environment.method_id != "lab-v1"
            {
                4
            } else {
                0
            };
            Response::status(
                code,
                json!({"report":out.join("index.html"),"kind":b.kind,"series_id":b.id()}),
            )
        }
        Command::Series(cmd) => match cmd {
            SeriesCmd::Import { files: inputs } => {
                if inputs.len() > 128 {
                    return Err(Failure::input("too many series files"));
                }
                let series = inputs
                    .iter()
                    .map(|p| Ok(Series::parse_demo(&files::read(p, 2 << 20)?)?))
                    .collect::<Result<Vec<_>>>()?;
                let ids = settings.open(Kind::Synthetic)?.import(&series)?;
                Response::document(json!({"kind":"synthetic","series":ids}))
            }
            SeriesCmd::List { synthetic } => {
                let kind = if synthetic {
                    Kind::Synthetic
                } else {
                    Kind::Local
                };
                Response::document(json!({"kind":kind,"series":settings.read_db(kind)?.list()?}))
            }
            SeriesCmd::Show { id } => Response::document(settings.by_id(&id)?),
        },
        Command::Budget(BudgetCmd::Check {
            base,
            candidate,
            rules,
        }) => {
            let c = compare(&settings.resolve(&base)?, &settings.resolve(&candidate)?);
            if !c.compatible {
                return Response::status(4, c);
            }
            let data = files::read(&rules, 64 << 10)?;
            let rules = Budget::parse(
                std::str::from_utf8(&data).map_err(|_| Failure::input("expected UTF-8 TOML"))?,
            )?;
            let result = rules.check(&c)?;
            Response::status(
                if result.passed { 0 } else { 5 },
                json!({"kind":c.kind,"passed":result.passed,"findings":result.findings,"base_id":c.base_id,"candidate_id":c.candidate_id}),
            )
        }
        Command::Plan(cmd) => packaging::plan(cmd, &settings),
        Command::Package(cmd) => packaging::package(cmd, &settings),
        #[cfg(not(feature = "gui"))]
        Command::Studio(_) => Err(Failure::new(3, lang.t("puff_no_gui"))),
        #[cfg(feature = "gui")]
        Command::Studio(StudioCmd::Open { plan, series }) => {
            let temp;
            let path = match (plan, series) {
                (Some(p), _) => Some(p),
                (_, Some(id)) => {
                    temp = tempfile::tempdir()?;
                    let p = temp.path().join("plan.json");
                    settings.series_plan(&id)?.save(&p)?;
                    Some(p)
                }
                _ => None,
            };
            bloatmark_studio::open_standalone(path.as_deref(), lang, settings.stores.clone())
                .map_err(|s| Failure::new(3, s))?;
            Response::document(json!({"status":"closed"}))
        }
        Command::Lab(cmd) => match cmd {
            #[cfg(feature = "gui")]
            LabCmd::SelfProfile {
                screen,
                seconds,
                motion,
                gpu,
                out,
            } => {
                let metrics = files::output(&out, |dir| {
                    let result =
                        bloatmark_studio::profile::measure(lang, &screen, seconds, motion, gpu)
                            .map_err(|e| Failure::new(3, e))?;
                    files::json(&dir.join("self-profile.json"), &result.data)?;
                    files::write(&dir.join("frame.png"), &result.png)?;
                    Ok(result.data)
                })?;
                Response::document(metrics)
            }
            #[cfg(not(feature = "gui"))]
            LabCmd::SelfProfile { .. } => Err(Failure::new(3, lang.t("puff_no_gui"))),
            LabCmd::Validate { profile } => Response::document(lab::validate(&profile)?),
            LabCmd::Plan(q) => Response::document(lab::plan(&q.recipe, &q.lab, q.repeat)?),
            LabCmd::Run { request: q, out } => {
                let result = lab::run(&q.recipe, &q.lab, q.repeat, &out)?;
                Response::status(
                    if result.complete == result.attempted {
                        0
                    } else {
                        4
                    },
                    result,
                )
            }
            LabCmd::Inspect { evidence } => Response::document(lab::inspect(&evidence)?),
            LabCmd::Diff {
                evidence,
                before,
                after,
            } => Response::document(
                json!({"kind":"local","before":before,"after":after,"changes":lab::changes(&evidence,before,after)?}),
            ),
            LabCmd::Import { files } => {
                let series = evidence::ingest(&files, &settings.vault())?;
                let ids = settings.open(Kind::Local)?.import(&[series])?;
                Response::document(json!({"kind":"local","series":ids}))
            }
        },
        Command::Public(PublicCmd::Export { series, out }) => {
            let records = series
                .iter()
                .map(|id| settings.by_id(id))
                .collect::<Result<Vec<_>>>()?;
            catalog::export(&records, &out)
        }
        Command::Index(cmd) => catalog::run(cmd, lang),
    }
}

fn print(value: &Value, pretty: bool) -> std::io::Result<()> {
    let mut out = BufWriter::new(std::io::stdout().lock());
    pack::write_visible_json(&mut out, value, pretty)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().collect::<Vec<_>>();
    if args.len() == 1 {
        #[cfg(all(windows, feature = "gui"))]
        if bloatmark_studio::detach_private_console() {
            let lang = bloatmark_studio::preferred_language();
            return match catalog::run(IndexCmd::Open { index: None }, lang) {
                Ok(_) => ExitCode::SUCCESS,
                Err(e) => {
                    bloatmark_studio::startup_error(&e.message);
                    ExitCode::from(e.code)
                }
            };
        }
        #[cfg(feature = "gui")]
        args.extend(["index".into(), "open".into()]);
        #[cfg(not(feature = "gui"))]
        args.push("--help".into());
    }
    let language = help::requested(&args);
    let parsed = help::parse(args, language);
    let cli = match parsed {
        Ok(c) => c,
        Err(e) if !e.use_stderr() => {
            print!("{}", help::message(&e, language));
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            if std::env::args_os().any(|a| a == "--json") {
                println!(
                    "{}",
                    json!({"schema_version":1,"exit_code":2,"error":"invalid arguments. See bloatmark --help"})
                );
            } else {
                eprintln!(
                    "{}\n{}",
                    language.t("cli_invalid"),
                    help::message(&e, language)
                );
            }
            return ExitCode::from(2);
        }
    };
    let wants_json = cli.json;
    let code = match execute(cli) {
        Ok(response) => {
            let printed = match (wants_json, response.text) {
                (false, Some(text)) => {
                    println!("{text}");
                    Ok(())
                }
                (json, _) => print(&response.value, !json),
            };
            match printed {
                Ok(()) => response.code,
                Err(e) => {
                    eprintln!("Bloatmark · {}\n{e}", language.t("cli_error_1"));
                    1
                }
            }
        }
        Err(e) => {
            if wants_json {
                println!(
                    "{}",
                    json!({"schema_version":1,"exit_code":e.code,"error":e.message,"guest":e.guest})
                )
            } else {
                eprintln!(
                    "Bloatmark · {}\n{}",
                    language.t(&format!("cli_error_{}", e.code)),
                    e.message.replace(char::is_control, " ")
                )
            }
            e.code
        }
    };
    ExitCode::from(code)
}
