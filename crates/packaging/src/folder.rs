//! Two applications made from ordinary folders, for the offline verification
//! guests. The program is the real Bloatmark executable. Its folder, product
//! data and shortcuts were named for this trial: one set fits a single-byte
//! code page, the other needs UTF-8. Never install either package here.
use crate::{
    Build, Decision, Entry, Error, Import, Inspection, Plan, Product, Result, Shortcut, artifact,
    native, portable, product, project,
};
use std::collections::BTreeMap;
use std::path::Path;

const ICON: &[u8] = include_bytes!("../../../assets/brand/Bloatmark.ico");
const ACTOR: &str = "verification";

#[derive(Debug, PartialEq, Eq)]
struct Document {
    path: &'static str,
    text: &'static str,
    /// Whether the baseline and the candidate contain it.
    versions: [bool; 2],
}

const fn document(path: &'static str, text: &'static str, versions: [bool; 2]) -> Document {
    Document {
        path,
        text,
        versions,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Trial {
    name: &'static str,
    app_id: &'static str,
    product: &'static str,
    publisher: &'static str,
    program: &'static str,
    /// Start menu name and arguments. Both start the same program.
    links: [(&'static str, &'static str); 2],
    documents: [Document; 4],
    /// No single-byte code page keeps all of these texts.
    utf8: bool,
}

/// One application per guest: a Russian folder and one with mixed scripts.
pub static TRIALS: [Trial; 2] = [
    Trial {
        name: "folder-cyrillic",
        app_id: "local.folder-cyrillic",
        product: "Учёт программ — проверка",
        publisher: "Лаборатория «Bloatmark»",
        program: "Учёт программ (x64)+.exe",
        links: [
            ("Учёт программ", ""),
            ("Учёт программ (каталог)", "index open"),
        ],
        documents: [
            document("Документы/Начало работы.md", "Начало работы\n", [true; 2]),
            document(
                "Документы/Справка & примеры/Отчёт [1].txt",
                "Пример отчёта\n",
                [true; 2],
            ),
            document(
                "Документы/Старый список.txt",
                "Только в первой версии\n",
                [true, false],
            ),
            document(
                "Документы/Что нового.txt",
                "Только во второй версии\n",
                [false, true],
            ),
        ],
        utf8: false,
    },
    Trial {
        name: "folder-mixed",
        app_id: "local.folder-mixed",
        product: "Редактор 日本語 ñ",
        publisher: "Лаборатория 日本",
        program: "Редактор 日本語 (x64)+.exe",
        links: [
            ("Редактор 日本語", ""),
            ("Catálogo ñ 日本語 (Ω)", "index open"),
        ],
        documents: [
            document("Español/Guía rápida.md", "Guía rápida\n", [true; 2]),
            document("日本語/使い方 'q' & 100%.txt", "使い方\n", [true; 2]),
            document("Ελλάδα/παλιό.txt", "παλιό\n", [true, false]),
            document("Ελλάδα/νέο.txt", "νέο\n", [false, true]),
        ],
        utf8: true,
    },
];

const VERSIONS: [&str; 2] = ["1.0.0", "1.1.0"];

fn fail(reason: &str) -> Error {
    Error::Verification(reason.into())
}

impl Trial {
    pub fn find(name: &str) -> Option<&'static Self> {
        TRIALS.iter().find(|trial| trial.name == name)
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Folder below `C:\Program Files`.
    pub fn directory(&self) -> &'static str {
        self.app_id
    }

    pub fn product_name(&self) -> &'static str {
        self.product
    }

    /// Whether the package database is stored in UTF-8.
    pub fn is_utf8(&self) -> bool {
        self.utf8
    }

    pub fn program(&self) -> &'static str {
        self.program
    }

    pub fn links(&self) -> [(&'static str, &'static str); 2] {
        self.links
    }

    pub fn versions(&self) -> [&'static str; 2] {
        VERSIONS
    }

    pub(crate) fn product(&self) -> Product {
        Product {
            name: self.product.into(),
            publisher: self.publisher.into(),
            website: "https://example.org/about?a=1&b=2".into(),
            support: "https://example.org/help".into(),
            icon: Some(portable::digest(ICON)),
        }
    }

    fn shortcuts(&self) -> Vec<Shortcut> {
        self.links
            .iter()
            .map(|(name, arguments)| Shortcut {
                name: (*name).into(),
                target: format!("app/{}", self.program),
                arguments: (*arguments).into(),
            })
            .collect()
    }

    fn documents(&self, version: &str) -> Result<impl Iterator<Item = &Document>> {
        let index = VERSIONS
            .iter()
            .position(|known| *known == version)
            .ok_or_else(|| fail("unknown folder trial version"))?;
        Ok(self.documents.iter().filter(move |d| d.versions[index]))
    }

    /// Installed relative paths and digests of one version.
    pub(crate) fn files(&self, version: &str, program: &str) -> Result<BTreeMap<String, String>> {
        Ok(self
            .documents(version)?
            .map(|d| (d.path.to_owned(), portable::digest(d.text.as_bytes())))
            .chain([(self.program.to_owned(), program.to_owned())])
            .collect())
    }

    /// The approved plan, written down without reading the folder or the MSI.
    fn expected(&self, version: &str, program: &str) -> Result<Plan> {
        let entries = self
            .files(version, program)?
            .into_iter()
            .map(|(path, digest)| Entry {
                evidence_id: String::new(),
                kind: "file".into(),
                decision: Decision::Include,
                reason: "pending".into(),
                source_ref: Some(digest),
                target: format!("app/{path}"),
            })
            .collect();
        Ok(Plan {
            product: Some(self.product()),
            shortcuts: self.shortcuts(),
            entries,
            ..portable::shell(self.app_id, version, 2)
        })
    }

    /// Compare the whole package with the fixed description of this trial.
    /// Only the program digest comes from the operator's approval.
    pub(crate) fn preflight(
        &self,
        data: Vec<u8>,
        version: &str,
        program: &str,
    ) -> Result<Inspection> {
        let plan = self.expected(version, program)?;
        native::preflight_cabinet(data, portable::MAX_TOTAL, |members| {
            if members.len() != plan.entries.len() {
                return Err(fail("unexpected number of files in the folder package"));
            }
            let mut objects: BTreeMap<_, _> = members
                .into_values()
                .map(|bytes| (portable::digest(&bytes), bytes))
                .collect();
            objects.insert(portable::digest(ICON), ICON.to_vec());
            project::Project::from_plan(&plan, |digest| {
                objects
                    .get(digest)
                    .cloned()
                    .ok_or_else(|| fail("the package lacks an approved file"))
            })
        })
    }

    /// Read-only host check of a built trial package.
    pub fn check(&self, msi: &Path, version: &str, program: &str) -> Result<Inspection> {
        self.preflight(
            portable::read_local(msi, native::MAX_MSI)?,
            version,
            program,
        )
    }

    fn write_folder(&self, version: &str, program: &[u8], root: &Path) -> Result<()> {
        let files = self
            .documents(version)?
            .map(|d| (d.path, d.text.as_bytes()))
            .chain([(self.program, program)]);
        for (path, bytes) in files {
            let path = root.join(path);
            if let Some(parent) = path.parent() {
                portable::ensure_dir(parent)?;
            }
            portable::write_new(&path, bytes)?;
        }
        Ok(())
    }

    /// Create the folder and take the path of an operator: import, include
    /// everything, name the shortcuts, choose the icon, build.
    pub fn build(&self, version: &str, program: &Path, out: &Path) -> Result<Build> {
        let bytes = portable::read_local(program, portable::MAX_TOTAL)?;
        portable::new_dir(out)?;
        let (input, store) = (out.join("input"), out.join("objects"));
        self.write_folder(version, &bytes, &input)?;
        let icon = out.join("product.ico");
        portable::write_new(&icon, ICON)?;
        let product = Product {
            icon: Some(product::store_icon(&store, &icon)?),
            ..self.product()
        };
        let mut plan = portable::import(&Import {
            root: &input,
            store: &store,
            app_id: self.app_id,
            version,
            product,
            authorized: true,
        })?;
        let files: Vec<_> = plan
            .entries
            .iter()
            .filter(|entry| entry.kind == "file")
            .map(|entry| entry.evidence_id.clone())
            .collect();
        plan.decide_batch(&files, Decision::Include, ACTOR, "")?;
        plan.shortcuts = self.shortcuts();
        portable::write_new(&out.join("plan.json"), &serde_json::to_vec_pretty(&plan)?)?;
        let built = artifact::build(&plan, &store, &out.join("build"), "native")?;
        self.check(
            &out.join("build/package.msi"),
            version,
            &portable::digest(&bytes),
        )?;
        Ok(built)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &[u8] = b"harmless first program";
    const SECOND: &[u8] = b"harmless second program";

    fn built(trial: &Trial, version: &str, program: &[u8], root: &Path) -> Vec<u8> {
        let exe = root.join(format!("{version}.bin"));
        std::fs::write(&exe, program).unwrap();
        let out = root.join(version);
        trial.build(version, &exe, &out).unwrap();
        std::fs::read(out.join("build/package.msi")).unwrap()
    }

    #[test]
    fn a_folder_build_matches_its_independent_description() {
        for trial in &TRIALS {
            let dir = tempfile::tempdir().unwrap();
            let [first, second] = trial.versions();
            let base = built(trial, first, FIRST, dir.path());
            let next = built(trial, second, SECOND, dir.path());
            let (one, two) = (portable::digest(FIRST), portable::digest(SECOND));
            let a = trial.preflight(base.clone(), first, &one).unwrap();
            let b = trial.preflight(next, second, &two).unwrap();
            assert_eq!(a.upgrade_code, b.upgrade_code);
            assert_ne!(a.product_code, b.product_code);
            assert_eq!(a.product_name, trial.product_name());
            assert_eq!((a.file_count, a.component_count), (4, 4));
            assert!(trial.preflight(base.clone(), second, &one).is_err());
            assert!(trial.preflight(base.clone(), first, &two).is_err());
            assert!(trial.preflight(base.clone(), "1.2.0", &one).is_err());
            for other in TRIALS.iter().filter(|t| t.name != trial.name) {
                assert!(other.preflight(base.clone(), first, &one).is_err());
            }
        }
    }

    #[test]
    fn the_two_trials_cover_a_single_byte_page_and_utf8() {
        let page = |trial: &Trial| {
            let plan = trial.expected("1.0.0", &portable::digest(FIRST)).unwrap();
            let project = project::Project::from_plan(&plan, |digest| {
                Ok(if digest == portable::digest(ICON) {
                    ICON.to_vec()
                } else {
                    Vec::new()
                })
            });
            native::code_page(&project.unwrap()).id()
        };
        assert_eq!(TRIALS.each_ref().map(page), [1251, 65001]);
        assert_eq!(TRIALS.each_ref().map(Trial::is_utf8), [false, true]);
    }

    #[test]
    fn versions_add_and_remove_a_file() {
        for trial in &TRIALS {
            let [a, b] = trial
                .versions()
                .map(|v| trial.files(v, &"a".repeat(64)).unwrap());
            assert_eq!((a.len(), b.len()), (4, 4));
            assert_eq!(a.keys().filter(|path| !b.contains_key(*path)).count(), 1);
            assert_eq!(Trial::find(trial.name()), Some(trial));
        }
        assert!(Trial::find("folder").is_none());
    }
}
