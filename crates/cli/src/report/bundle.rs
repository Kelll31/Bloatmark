//! Generate all directions and languages from the same immutable input.
//! Site pages use the public DTO for every outward-facing identifier and date.
use super::{DEMO_PLAN, Lang, Result, Series, files, image_name, pack, pages, render, visual};
use bloatmark_core::{compare, pilot, projection::PublicSeries};
use std::path::Path;

/// Fonts are optional for a detached HTML file. Emit the approved faces and
/// their original license texts once for the whole report or website.
pub fn fonts(dir: &Path) -> Result<()> {
    macro_rules! copy_fonts {
        ($($name:literal),+) => {
            $(files::write(&dir.join("fonts").join($name),
                include_bytes!(concat!("../../../../assets/fonts/", $name)))?;)+
        }
    }
    copy_fonts!(
        "DMMono_400Regular.ttf",
        "Inter_400Regular.ttf",
        "Inter_700Bold.ttf",
        "dm-mono-OFL.txt",
        "inter-OFL.txt"
    );
    let faces = include_str!("../../../../assets/fonts/fonts.css")
        .lines()
        .filter(|s| s.contains("Inter_") || s.contains("DMMono_"))
        .collect::<Vec<_>>()
        .join("\n");
    files::write(&dir.join("fonts/fonts.css"), faces)?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct Side<'a> {
    pub data: &'a Series,
    pub public: Option<&'a PublicSeries>,
}

impl Side<'_> {
    pub fn date(&self) -> Option<&str> {
        if let Some(record) = self.public {
            return record.date.as_deref();
        }
        self.data
            .runs
            .iter()
            .filter_map(|r| r.evidence.as_ref()?.started_utc.get(..10))
            .max()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Report<'a> {
    pub a: Option<Side<'a>>,
    pub b: Side<'a>,
    /// Only the explicit Cedar exercise has a synthetic packaging plan.
    pub fixture: bool,
    /// Relative path to the root of a generated site, if part of a site.
    pub site: Option<&'a str>,
    pub reverse: bool,
    pub suggestion: Option<(&'a str, &'a str)>,
}

impl Report<'_> {
    pub fn is_pilot(&self) -> bool {
        self.b.public.is_some_and(pilot::is_pilot)
    }

    pub fn top(&self) -> &'static str {
        if self.reverse { "../" } else { "" }
    }

    pub fn root(&self) -> String {
        format!("{}{}", self.top(), self.site.unwrap_or_default())
    }

    pub fn dates(&self) -> [Option<&str>; 2] {
        [self.a.as_ref().and_then(Side::date), self.b.date()]
    }

    fn direction(&self, dir: &Path, default: Lang) -> Result<()> {
        let comparison = self.a.map(|a| {
            let mut result = compare(a.data, self.b.data);
            if let (Some(x), Some(y)) = (a.public, self.b.public) {
                result.base_id = x.id();
                result.candidate_id = y.id();
            }
            result
        });
        if let Some(c) = &comparison {
            files::json(&dir.join("comparison.json"), c)?;
        } else if self.b.public.is_none() {
            files::json(&dir.join("series.json"), self.b.data)?;
        }
        for (name, _, lang) in pages(default) {
            if let (Some(a), Some(c)) = (self.a, &comparison) {
                files::write(
                    &dir.join(image_name("comparison", default, lang)),
                    visual::card(a.data, self.b.data, c, lang, self.dates()),
                )?;
            }
            if self.a.is_some() || self.b.public.is_none() {
                files::write(
                    &dir.join(image_name("badge", default, lang)),
                    visual::badge(self.b.data, lang),
                )?;
            }
            files::write(
                &dir.join(name),
                render(self, comparison.as_ref(), lang, default),
            )?;
        }
        Ok(())
    }

    fn write(&self, dir: &Path, default: Lang) -> Result<()> {
        if let Some(a) = self.a {
            let same = match (a.public, self.b.public) {
                (Some(left), Some(right)) => left.id() == right.id(),
                _ => a.data.id() == self.b.data.id(),
            };
            if same {
                return Err(crate::Failure::input(default.t("report_web_same")));
            }
        }
        if self.site.is_none() {
            fonts(dir)?;
        }
        if self.site.is_none() && !self.is_pilot() {
            // A standalone index comparison has no surrounding /v1/ tree.
            for record in self.a.into_iter().chain([self.b]).filter_map(|s| s.public) {
                files::json(&dir.join(format!("series/{}.json", record.id())), record)?;
            }
        }
        if self.fixture {
            for decision in [pack::Decision::Include, pack::Decision::Exclude] {
                let mut plan = pack::Plan::parse(DEMO_PLAN)?;
                plan.decide(
                    "f03",
                    decision,
                    "demo-template",
                    "Automatically generated demo preview",
                )?;
                plan.save(&dir.join(format!("plan-{decision}.json")))?;
            }
        }
        self.direction(dir, default)?;
        if let Some(a) = self.a {
            Self {
                a: Some(self.b),
                b: a,
                reverse: true,
                ..*self
            }
            .direction(&dir.join("reverse"), default)?;
        }
        Ok(())
    }
}

pub fn write(dir: &Path, a: Option<&Series>, b: &Series, lang: Lang, fixture: bool) -> Result<()> {
    Report {
        a: a.map(|data| Side { data, public: None }),
        b: Side {
            data: b,
            public: None,
        },
        fixture,
        site: None,
        reverse: false,
        suggestion: None,
    }
    .write(dir, lang)
}

/// Use the same embedded records for the standalone and catalog examples.
/// Only the redacted projections go on disk. They are outside the lab-v1
/// index and are never imported into either of the local databases.
pub fn pilot_comparison(
    dir: &Path,
    records: &[PublicSeries; 2],
    lang: Lang,
    site: bool,
) -> Result<()> {
    // Both records and their order must match before we create any files.
    // The reverse direction links back to these same v1/v2 projections.
    if pilot::seven_zip() != Some(records) {
        return Err(crate::Failure::incomplete(
            lang.t("report_pilot_unavailable"),
        ));
    }
    let [a, b] = records;
    files::json(&dir.join("v1.json"), a)?;
    files::json(&dir.join("v2.json"), b)?;
    projected_pair(dir, a, b, lang, site.then_some("../"))
}

pub fn public_comparison(
    dir: &Path,
    left: &PublicSeries,
    right: &PublicSeries,
    lang: Lang,
    site: bool,
) -> Result<()> {
    projected_pair(dir, left, right, lang, site.then_some("../../../"))
}

fn projected_pair(
    dir: &Path,
    left: &PublicSeries,
    right: &PublicSeries,
    lang: Lang,
    site: Option<&str>,
) -> Result<()> {
    Report {
        a: Some(Side {
            data: &left.view(),
            public: Some(left),
        }),
        b: Side {
            data: &right.view(),
            public: Some(right),
        },
        fixture: false,
        site,
        reverse: false,
        suggestion: None,
    }
    .write(dir, lang)
}

pub fn public_report(
    dir: &Path,
    record: &PublicSeries,
    lang: Lang,
    suggestion: Option<(&str, &str)>,
) -> Result<()> {
    Report {
        a: None,
        b: Side {
            data: &record.view(),
            public: Some(record),
        },
        fixture: false,
        site: Some("../../"),
        reverse: false,
        suggestion,
    }
    .write(dir, lang)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bloatmark_core::projection::{Catalog, Publisher};

    #[test]
    fn pilot_export_rejects_relabelled_examples_before_writing() {
        let records = [bloatmark_core::DEMO_A, bloatmark_core::DEMO_B].map(|data| {
            let mut record = Catalog.project(&Series::parse_demo(data).unwrap()).unwrap();
            record.app_id = pilot::APP_ID.to_owned();
            record.method_id = pilot::METHOD.to_owned();
            record
        });
        let out = tempfile::tempdir().unwrap();
        for site in [false, true] {
            let failure = pilot_comparison(out.path(), &records, Lang::En, site).unwrap_err();
            assert_eq!(failure.code, 4);
            assert_eq!(out.path().read_dir().unwrap().count(), 0);
        }
    }
}
