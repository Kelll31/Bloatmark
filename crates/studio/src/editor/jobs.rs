//! Native picker requests are explicit user actions. Object hashing, plan
//! validation, import and package generation run away from the render thread.
use super::{
    Dialog, Message, Page, Pick, Portable, Project, State, evidence::Evidence, model::ReusePreview,
};
use crate::{background, picker, ui::Ui};
use bloatmark_packaging::{
    self as packaging, Error, Import, Plan, Product, Rejected, Verification,
};
use iced::Task;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_BUILDS: usize = 999;
const MAX_ID: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Job {
    Open,
    Export,
    Source,
    Msi,
    Report,
    SaveReport,
    Evidence,
    Portable,
    Reuse,
    Store,
    Icon,
}

impl Job {
    pub(super) fn title(self, ui: Ui) -> &'static str {
        ui.t(match self {
            Self::Open | Self::Reuse => "editor_loading_plan",
            Self::Export => "studio_export_plan",
            Self::Source => "studio_writing_wix",
            Self::Msi => "studio_building_msi",
            Self::Report => "studio_reading_verification",
            Self::SaveReport => "studio_export_report",
            Self::Evidence => "studio_reading_snapshots",
            Self::Portable => "studio_hashing_files",
            Self::Store => "studio_local_object_store",
            Self::Icon => "editor_icon",
        })
    }
}

enum Output {
    Open(Box<Project>, PathBuf),
    Export(PathBuf),
    Source(String),
    Msi(String, Verification),
    Report(Verification),
    SaveReport,
    Evidence(Box<Evidence>),
    Portable(Box<Project>, PathBuf),
    Rejected(Vec<Rejected>),
    Icon(String),
    Reuse(Box<ReusePreview>),
    Store(PathBuf, Vec<Option<u64>>),
}

type ResultData = Result<Output, String>;

/// Iced messages are cloneable. Deliver each potentially large result once,
/// without copying or printing local paths, plan contents or user data.
#[derive(Clone)]
pub struct Delivery(Arc<Mutex<Option<ResultData>>>);

impl std::fmt::Debug for Delivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("editor response")
    }
}

/// Every build gets a folder of its own, so a repeated build never stops at
/// the previous result and never overwrites it.
pub(super) fn free_folder(parent: &Path, plan: &Plan, kind: &str) -> Result<PathBuf, String> {
    let stem = format!("{}-{}-{kind}", plan.app_id, plan.version);
    for n in 1..=MAX_BUILDS {
        let path = parent.join(match n {
            1 => stem.clone(),
            n => format!("{stem}-{n}"),
        });
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(path);
        }
    }
    Err(format!("{stem}-{MAX_BUILDS}"))
}

/// Suggested product id. It also names the folder in Program Files, so only
/// the characters accepted by the packaging grammar are kept.
pub(super) fn suggest_id(name: &str) -> String {
    let id: String = name
        .chars()
        .map(|c| match c.to_ascii_lowercase() {
            c if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') => c,
            _ => '-',
        })
        .collect();
    let id = id
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    id.trim_start_matches(|c: char| !c.is_ascii_lowercase())
        .chars()
        .take(MAX_ID)
        .collect::<String>()
        .trim_end_matches(['.', '-', '_'])
        .to_owned()
}

/// Saving a plan never replaces a file, even after the system dialog agrees.
const PLAN_EXISTS: &str = "plan_exists";

impl State {
    fn start(
        &mut self,
        job: Job,
        work: impl FnOnce() -> ResultData + Send + 'static,
    ) -> Task<Message> {
        if self.busy() {
            return Task::none();
        }
        self.running = Some(job);
        self.notice = None;
        self.dialog = None;
        Task::perform(
            async move {
                let result = background::run("studio-local-job", work).await;
                result.and_then(|output| output)
            },
            |result| Message::Finished(Delivery(Arc::new(Mutex::new(Some(result))))),
        )
    }

    pub(super) fn open(&mut self, path: PathBuf) -> Task<Message> {
        let stores = self.stores.clone();
        self.start(Job::Open, move || {
            let mut project = Project::load(&path)?;
            let store = stores.locate(&project.plan).to_owned();
            project.read_sizes(&store);
            Ok(Output::Open(Box::new(project), store))
        })
    }

    pub(super) fn choose_folder(&mut self, root: PathBuf) {
        let name = |root: &Path| {
            root.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let form = &mut self.portable;
        // Replace the suggestions of the last folder, never typed values.
        let last = form.root.as_deref().map(name).unwrap_or_default();
        if form.app_id.is_empty() || form.app_id == suggest_id(&last) {
            form.app_id = suggest_id(&name(&root));
        }
        if form.name.is_empty() || form.name == last {
            form.name = name(&root);
        }
        if form.version.is_empty() {
            form.version = "1.0.0".into();
        }
        form.root = Some(root);
        form.authorized = false;
    }

    pub(super) fn import_folder(&mut self) -> Task<Message> {
        let Some(root) = self.portable.root.clone() else {
            return Task::none();
        };
        let authorized = self.portable.authorized;
        if !authorized || (self.dirty() && !self.portable.discard_previous) {
            return Task::none();
        }
        let app_id = self.portable.app_id.trim().to_owned();
        let product = Product {
            name: self.portable.name.trim().to_owned(),
            publisher: self.portable.publisher.trim().to_owned(),
            ..Default::default()
        };
        let version = self.portable.version.trim().to_owned();
        let store = self
            .portable
            .store
            .clone()
            .unwrap_or_else(|| self.stores.main().to_owned());
        self.start(Job::Portable, move || {
            let plan = match packaging::import(&Import {
                root: &root,
                store: &store,
                app_id: &app_id,
                version: &version,
                product,
                authorized,
            }) {
                Ok(plan) => plan,
                Err(Error::Files(files)) => return Ok(Output::Rejected(files)),
                Err(e) => return Err(e.to_string()),
            };
            let mut project = Project::from_plan(plan, "portable.json".into());
            project.read_sizes(&store);
            project.dirty = true;
            Ok(Output::Portable(Box::new(project), store))
        })
    }

    pub(super) fn load_icon(&mut self, path: PathBuf) -> Task<Message> {
        let store = self.store.clone();
        self.start(Job::Icon, move || {
            packaging::store_icon(&store, &path)
                .map(Output::Icon)
                .map_err(|e| e.to_string())
        })
    }

    pub(super) fn export_plan(&mut self, path: PathBuf) -> Task<Message> {
        let plan = self.project.plan.clone();
        self.start(Job::Export, move || {
            if path.exists() {
                return Err(PLAN_EXISTS.into());
            }
            plan.save(&path).map_err(|e| e.to_string())?;
            Ok(Output::Export(path))
        })
    }

    /// The picker is not a security boundary. Recheck the plan before either
    /// output job and let packaging verify all file digests during generation.
    pub(super) fn generate(&mut self, parent: PathBuf, pick: Pick) -> Task<Message> {
        if self.busy() || !self.project.build_allowed() || !matches!(pick, Pick::Source | Pick::Msi)
        {
            return Task::none();
        }
        let plan = self.project.plan.clone();
        let store = self.store.clone();
        self.output = None;
        if pick == Pick::Source {
            return self.start(Job::Source, move || {
                let out = free_folder(&parent, &plan, "wix")?;
                let export =
                    packaging::export_wix(&plan, &store, &out).map_err(|e| e.to_string())?;
                Ok(Output::Source(format!(
                    "{}\nWiX {}  ·  {}  ·  {}",
                    out.display(),
                    export.wix_version,
                    export.project,
                    export.source
                )))
            });
        }
        self.verification = None;
        self.start(Job::Msi, move || {
            let out = free_folder(&parent, &plan, "msi")?;
            let result =
                packaging::build(&plan, &store, &out, "native").map_err(|e| e.to_string())?;
            Ok(Output::Msi(
                format!(
                    "{}\n{}  ·  {}\nSHA-256   {}\nICE  {}",
                    out.join(result.file).display(),
                    result.toolchain,
                    result.status,
                    result.sha256,
                    result.ice
                ),
                result.verification,
            ))
        })
    }

    pub(super) fn pick(&mut self, pick: Pick, ui: Ui) -> Task<Message> {
        if self.busy() {
            return Task::none();
        }
        let json = || rfd::FileDialog::new().add_filter("Bloatmark JSON", &["json"]);
        let folder = || picker::folder(rfd::FileDialog::new());
        match pick {
            Pick::Plan => {
                if let Some(path) = picker::file(json()) {
                    return self.load(path);
                }
            }
            Pick::Export => {
                let name = if self.is_demo() {
                    "Cedar-demo-plan.json"
                } else {
                    "plan-reviewed.json"
                };
                let dialog = json()
                    .set_title(ui.t("studio_export_dialog"))
                    .set_file_name(name);
                if let Some(path) = picker::save(dialog) {
                    return self.export_plan(path);
                }
            }
            Pick::Reuse => {
                if let Some(path) = picker::file(json()) {
                    let plan = self.project.plan.clone();
                    let actor = self.actor.clone();
                    return self.start(Job::Reuse, move || {
                        let previous = Plan::load(&path).map_err(|e| e.to_string())?;
                        let project = Project::from_plan(plan, PathBuf::new());
                        Ok(Output::Reuse(Box::new(project.preview(previous, &actor)?)))
                    });
                }
            }
            Pick::Evidence => {
                if let Some(path) = picker::file(json()) {
                    return self.start(Job::Evidence, move || {
                        Evidence::load(&path).map(|data| Output::Evidence(Box::new(data)))
                    });
                }
            }
            Pick::Store => {
                if let Some(path) = folder() {
                    if matches!(self.dialog, Some(Dialog::Portable)) {
                        self.portable.store = Some(path);
                    } else if self.project.plan.kind != "portable" {
                        self.store = path;
                        self.invalidate();
                    } else {
                        let plan = self.project.plan.clone();
                        return self.start(Job::Store, move || {
                            let mut project = Project::from_plan(plan, PathBuf::new());
                            project.read_sizes(&path);
                            Ok(Output::Store(path, project.index.sizes))
                        });
                    }
                }
            }
            Pick::Folder => {
                if let Some(path) = folder() {
                    self.choose_folder(path);
                }
            }
            Pick::Icon => {
                let icon = rfd::FileDialog::new().add_filter("ICO", &["ico"]);
                if self.project.plan.product.is_some()
                    && let Some(path) = picker::file(icon)
                {
                    return self.load_icon(path);
                }
            }
            Pick::Source | Pick::Msi => {
                if !self.project.build_allowed() {
                    self.page = Page::Build;
                    return Task::none();
                }
                let dialog = rfd::FileDialog::new().set_title(ui.t("studio_select_output_parent"));
                let Some(parent) = picker::folder(dialog) else {
                    return Task::none();
                };
                return self.generate(parent, pick);
            }
            Pick::Report => {
                if let Some(path) = folder() {
                    self.verification = None;
                    return self.start(Job::Report, move || {
                        packaging::verification(&path)
                            .map(Output::Report)
                            .map_err(|e| e.to_string())
                    });
                }
            }
            Pick::SaveReport => {
                if let Some(report) = self.verification.clone()
                    && let Some(path) = picker::save(json().set_file_name("verification-copy.json"))
                {
                    return self.start(Job::SaveReport, move || {
                        save_report(&report, &path).map_err(|e| e.to_string())?;
                        Ok(Output::SaveReport)
                    });
                }
            }
        }
        Task::none()
    }

    pub(super) fn finish(&mut self, delivery: Delivery, ui: Ui) {
        let Some(result) = delivery.0.lock().ok().and_then(|mut data| data.take()) else {
            return;
        };
        let Some(job) = self.running.take() else {
            return;
        };
        match result {
            Err(error) => {
                let reason = match error.as_str() {
                    "" => ui.t("studio_local_operation_interrupted"),
                    PLAN_EXISTS => ui.t("studio_export_exists"),
                    other => other,
                };
                self.error(format!("{} · {reason}", job.title(ui)));
            }
            Ok(Output::Open(project, store)) => {
                self.replace(*project, false);
                self.store = store;
            }
            Ok(Output::Export(path)) => {
                self.project.path = path;
                self.project.dirty = false;
                self.info(ui.t("studio_export_success"));
            }
            Ok(Output::Source(text)) => {
                self.output = Some(text);
                self.info(ui.t("studio_wix_project_exported"));
            }
            Ok(Output::Msi(text, report)) => {
                self.output = Some(text);
                self.verification = Some(report);
                self.info(ui.t("studio_msi_created"));
            }
            Ok(Output::Report(report)) => {
                self.verification = Some(report);
                self.page = Page::Checks;
            }
            Ok(Output::SaveReport) => self.info(ui.t("studio_verification_report_exported")),
            Ok(Output::Evidence(data)) => {
                self.evidence = Some(data);
                self.windows.observe(super::List::Evidence, 0., 0.);
                self.page = Page::Capture;
            }
            Ok(Output::Portable(project, store)) => {
                self.replace(*project, false);
                self.store = store;
                self.portable = Portable::default();
                self.info(ui.t("studio_plan_created"));
                let skipped = packaging::left_out(&self.project.plan);
                if !skipped.is_empty() {
                    self.windows.observe(super::List::Notes, 0., 0.);
                    self.dialog = Some(Dialog::Skipped(skipped));
                }
            }
            Ok(Output::Rejected(files)) => {
                self.windows.observe(super::List::Notes, 0., 0.);
                self.dialog = Some(Dialog::Rejected(files));
            }
            Ok(Output::Icon(digest)) => self.set_icon(Some(digest)),
            Ok(Output::Reuse(preview)) => {
                self.windows.observe(super::List::Reuse, 0., 0.);
                self.dialog = Some(Dialog::Reuse(preview));
            }
            Ok(Output::Store(path, sizes)) => {
                self.store = path;
                self.project.index.sizes = sizes;
                self.project.recheck();
                self.invalidate();
            }
        }
    }
}

pub(super) fn save_report(report: &packaging::Verification, path: &Path) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut tmp, report)?;
    tmp.write_all(b"\n")?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}
