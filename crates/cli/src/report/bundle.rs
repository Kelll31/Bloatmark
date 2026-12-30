//! Generate all directions and languages from the same immutable input.
//! Site pages use the public DTO for every outward-facing identifier and date.
use super::{DEMO_PLAN, Lang, Result, Series, files, image_name, pack, pages, render, visual};
use bloatmark_core::{compare, projection::PublicSeries};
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
    pub demo: bool,
    /// Relative path to the root of a generated site, if part of a site.
    pub site: Option<&'a str>,
    pub reverse: bool,
    pub suggestion: Option<(&'a str, &'a str)>,
}

impl Report<'_> {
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
            // A standalone index comparison has no surrounding /v1/ tree.
            for record in self.a.into_iter().chain([self.b]).filter_map(|s| s.public) {
                files::json(&dir.join(format!("series/{}.json", record.id())), record)?;
            }
        }
        if self.demo {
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

pub fn write(dir: &Path, a: Option<&Series>, b: &Series, lang: Lang, demo: bool) -> Result<()> {
    Report {
        a: a.map(|data| Side { data, public: None }),
        b: Side {
            data: b,
            public: None,
        },
        demo,
        site: None,
        reverse: false,
        suggestion: None,
    }
    .write(dir, lang)
}

pub fn site_demo(dir: &Path, a: &Series, b: &Series, lang: Lang) -> Result<()> {
    files::write(&dir.join("v1.json"), bloatmark_core::DEMO_A)?;
    files::write(&dir.join("v2.json"), bloatmark_core::DEMO_B)?;
    Report {
        a: Some(Side {
            data: a,
            public: None,
        }),
        b: Side {
            data: b,
            public: None,
        },
        demo: true,
        site: Some("../"),
        reverse: false,
        suggestion: None,
    }
    .write(dir, lang)
}

pub fn public_comparison(
    dir: &Path,
    left: &PublicSeries,
    right: &PublicSeries,
    lang: Lang,
    site: bool,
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
        demo: false,
        site: site.then_some("../../../"),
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
        demo: false,
        site: Some("../../"),
        reverse: false,
        suggestion,
    }
    .write(dir, lang)
}
