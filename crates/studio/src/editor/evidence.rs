//! Snapshot evidence can explain a decision, but never authorizes a payload.
use super::model::Project;
use bloatmark_lab::{Change, Inspection};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::Path;
pub(super) struct Evidence {
    pub(super) report: Inspection,
    pub(super) layers: [Vec<Change>; 2],
    pub(super) phase: usize,
    pub(super) query: String,
    pub(super) ambiguous_only: bool,
    pub(super) category: Option<&'static str>,
    pub(super) operation: Option<&'static str>,
    ids: [HashMap<String, usize>; 2],
    pub(super) rows: Vec<usize>,
    pub(super) selected: Option<usize>,
}

impl Evidence {
    pub(super) fn load(path: &Path) -> Result<Self, String> {
        let (report, install, launch) =
            bloatmark_lab::inspect_layers(path).map_err(|e| e.to_string())?;
        let mut evidence = Self {
            report,
            layers: [install, launch],
            phase: 0,
            query: String::new(),
            ambiguous_only: false,
            category: None,
            operation: None,
            ids: Default::default(),
            rows: vec![],
            selected: None,
        };
        for layer in &mut evidence.layers {
            layer.sort_by_key(|e| {
                (
                    e.attribution != "ambiguous",
                    Reverse(e.after_bytes.max(e.before_bytes)),
                )
            });
        }
        evidence.index_ids();
        evidence.filter();
        Ok(evidence)
    }

    pub(super) fn index_ids(&mut self) {
        for (layer, ids) in self.layers.iter().zip(&mut self.ids) {
            *ids = layer
                .iter()
                .enumerate()
                .map(|(i, c)| (c.evidence_id.clone(), i))
                .collect();
        }
    }

    pub(super) fn draft(&self) -> Result<Project, String> {
        let plan = bloatmark_packaging::capture(&self.report, &self.layers[0], &self.layers[1])
            .map_err(|e| e.to_string())?;
        let mut project = Project::from_plan(plan, "snapshot-plan.json".into());
        project.index.sizes = (0..project.plan.entries.len())
            .map(|i| {
                self.linked(&project, i).and_then(|(phase, index)| {
                    let c = &self.layers[phase][index];
                    c.after_bytes.or(c.before_bytes)
                })
            })
            .collect();
        project.recheck();
        project.dirty = true;
        Ok(project)
    }

    /// A snapshot can be opened independently. Only link rows after checking
    /// the digest, project identity, operation, evidence identifier and path.
    pub(super) fn linked(&self, project: &Project, index: usize) -> Option<(usize, usize)> {
        let plan = &project.plan;
        if !project.captured()
            || plan.source_sha256 != self.report.evidence_sha256
            || plan.app_id != self.report.app_id
            || plan.version != self.report.version
            || plan.arch != self.report.arch
            || plan.scope != self.report.install_scope
        {
            return None;
        }
        let entry = plan.entries.get(index)?;
        let mut pieces = entry.evidence_id.splitn(3, '-');
        let phase = match pieces.next()? {
            "s01" => 0,
            "s12" => 1,
            _ => return None,
        };
        let operation = pieces.next()?;
        let id = pieces.next()?;
        let i = *self.ids[phase].get(id)?;
        let c = &self.layers[phase][i];
        (c.kind == operation
            && c.evidence_id == id
            && (entry.target == c.path
                || entry.target == format!("{}/observed-{}", c.category, id))
            && entry
                .source_ref
                .as_ref()
                .is_none_or(|d| Some(d) == c.sha256.as_ref()))
        .then_some((phase, i))
    }

    pub(super) fn reset_filter(&mut self) {
        self.category = None;
        self.operation = None;
        self.ambiguous_only = false;
        self.query.clear();
    }

    pub(super) fn select(&mut self, phase: usize, index: usize) {
        self.phase = phase;
        self.reset_filter();
        self.filter();
        self.selected = Some(index);
    }

    pub(super) fn filter(&mut self) {
        let query = self.query.to_lowercase();
        let terms: Vec<_> = query.split_whitespace().collect();
        self.rows.clear();
        for (i, c) in self.layers[self.phase].iter().enumerate() {
            if (self.ambiguous_only && c.attribution != "ambiguous")
                || self.category.is_some_and(|k| k != c.category)
                || self.operation.is_some_and(|k| k != c.kind)
            {
                continue;
            }
            if !terms.is_empty() {
                let key = format!(
                    "{} {} {} {} {} {} {} {}",
                    c.path,
                    c.category,
                    c.kind,
                    c.attribution,
                    c.evidence_id,
                    c.reason,
                    c.before_path.as_deref().unwrap_or(""),
                    c.sha256.as_deref().unwrap_or("")
                )
                .to_lowercase();
                if !terms.iter().all(|word| key.contains(*word)) {
                    continue;
                }
            }
            self.rows.push(i);
        }
        self.selected = self.rows.first().copied();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Dialog, Layer, Message, Page, State};
    use crate::ui::Ui;
    use bloatmark_i18n::Lang;
    use bloatmark_packaging::Decision;
    use std::path::PathBuf;
    fn sample() -> Evidence {
        let report = Inspection {
            schema_version: 1,
            kind: "local".into(),
            run_id: "test-experiment".into(),
            pair_id: "test".into(),
            role: "experiment".into(),
            app_id: "lab.cedar".into(),
            version: "1.0.0".into(),
            artifact_sha256: "1".repeat(64),
            evidence_sha256: "2".repeat(64),
            image_sha256: "3".repeat(64),
            os_build: "test-only".into(),
            arch: "x64".into(),
            lab_profile: "fixture".into(),
            host_profile: "fixture".into(),
            scenario_id: "cedar-normal-v1".into(),
            method_id: "lab-v1".into(),
            collector_version: env!("CARGO_PKG_VERSION").into(),
            install_scope: "machine".into(),
            channel: "offline-exe".into(),
            network: "offline".into(),
            login: "none".into(),
            started_utc: "2000-01-01T00:00:00Z".into(),
            status: "complete".into(),
            elapsed_ms: 1,
            phases: vec![],
            coverage: vec![],
            issues: vec![],
            metrics: Default::default(),
        };
        let observed = |id: &str, category: &str, file: &str, attribution: &str| Change {
            evidence_id: id.into(),
            kind: "create".into(),
            path: format!("{category}/{file}"),
            category: category.into(),
            attribution: attribution.into(),
            reason: "test".into(),
            before_path: None,
            before_bytes: None,
            after_bytes: Some(1024),
            sha256: Some("4".repeat(64)),
        };
        Evidence {
            report,
            layers: [
                vec![
                    observed("e-1", "app", "Cedar.exe", "corroborated"),
                    observed("e-2", "app", "unrelated.txt", "ambiguous"),
                ],
                vec![observed(
                    "e-3",
                    "profile",
                    "private-file.txt",
                    "corroborated",
                )],
            ],
            phase: 0,
            query: String::new(),
            ambiguous_only: true,
            category: None,
            operation: None,
            ids: Default::default(),
            rows: vec![],
            selected: None,
        }
    }

    #[test]

    fn linked_draft_preserves_both_phases_without_transferring_private_paths() {
        let mut evidence = sample();
        evidence.index_ids();
        evidence.filter();
        assert_eq!(evidence.rows, [1]);
        let mut app = State::new(bloatmark_packaging::Stores::chosen(PathBuf::new()));
        app.evidence = Some(Box::new(evidence));
        app.page = Page::Capture;
        app.project.dirty = true;
        let ui = Ui::new(1440., 900., Lang::Ru, true);
        let _ = app.view(ui, crate::Route::Studio);
        let _ = app.update(Message::Draft, ui);
        assert!(matches!(app.dialog, Some(Dialog::Draft)));
        let _ = app.update(Message::Confirm, ui);
        assert!(app.dirty() && app.project.captured());
        assert_eq!(app.project.plan.entries.len(), 3);
        let launch = app
            .project
            .plan
            .entries
            .iter()
            .find(|e| e.evidence_id.starts_with("s12-"))
            .unwrap();
        assert_eq!(launch.decision, Decision::Exclude);
        assert!(!launch.target.contains("private-file"));
        assert!(launch.source_ref.is_none());
        let index = app.project.index.by_id[&launch.evidence_id];
        let evidence = app.evidence.as_mut().unwrap();
        assert_eq!(evidence.linked(&app.project, index), Some((1, 0)));
        app.project.plan.source_sha256 = "9".repeat(64);
        assert_eq!(evidence.linked(&app.project, index), None);
        let _ = app.update(Message::Layer(Layer::Launch), ui);
        assert_eq!(app.project.index.visible, [index]);
        assert!(!app.project.build_allowed());
    }

    #[test]
    fn reject_invalid_input_and_optionally_verify_a_lab_fixture() {
        let tmp = tempfile::tempdir().unwrap();
        let broken = tmp.path().join("broken.json");
        std::fs::write(&broken, "{}").unwrap();
        assert!(Evidence::load(&broken).is_err());
        let Some(input) = std::env::var_os("BLOATMARK_TEST_EVIDENCE") else {
            return;
        };
        let file = std::path::PathBuf::from(input);
        let evidence = Evidence::load(&file).unwrap();
        let draft = evidence.draft().unwrap();
        eprintln!(
            "Inspected {} install and {} launch changes",
            evidence.layers[0].len(),
            evidence.layers[1].len()
        );
        assert!(draft.captured());
        assert_eq!(
            draft.plan.entries.len(),
            evidence.layers.iter().map(Vec::len).sum::<usize>()
        );
        assert!(!draft.build_allowed());
    }
}
