//! Embedded, data-only translations for all Bloatmark front ends.
use std::{fmt, str::FromStr};
include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

impl Lang {
    pub fn t(self, key: &str) -> &'static str {
        self.lookup(key)
            .or_else(|| Self::En.lookup(key))
            .unwrap_or("[missing]")
    }

    /// Interpolates only placeholders in the template. Values are never parsed.
    pub fn render(self, key: &str, values: &[(&str, &str)]) -> String {
        let mut tail = self.t(key);
        let mut out = String::with_capacity(tail.len());
        while let Some((text, rest)) = tail.split_once('{') {
            let (field, end) = rest.split_once('}').expect("validated message");
            out.push_str(text);
            out.push_str(
                values
                    .iter()
                    .find(|(k, _)| *k == field)
                    .map_or("[missing]", |(_, v)| *v),
            );
            tail = end;
        }
        out.push_str(tail);
        out
    }
    pub fn missing(self) -> impl Iterator<Item = &'static str> {
        KEYS.iter()
            .copied()
            .filter(move |k| self.lookup(k).is_none())
    }
}
impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}
impl FromStr for Lang {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let id = s.replace('_', "-");
        let exact = |code: &str| {
            Self::all()
                .iter()
                .copied()
                .find(|l| l.code().eq_ignore_ascii_case(code))
        };
        exact(&id)
            .or_else(|| {
                let (base, region) = id.split_once('-')?;
                if !region.split('-').all(|x| {
                    (2..=8).contains(&x.len()) && x.bytes().all(|c| c.is_ascii_alphanumeric())
                }) {
                    return None;
                }
                exact(base)
            })
            .ok_or_else(|| {
                format!(
                    "unknown language {s:?}, choose {}",
                    Self::all()
                        .iter()
                        .map(|l| l.code())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locales_are_complete() {
        assert!(!KEYS.is_empty());
        for &lang in Lang::all() {
            assert_eq!(
                lang.missing().collect::<Vec<_>>(),
                Vec::<&str>::new(),
                "{lang}"
            );
            assert_eq!(lang.code().parse(), Ok(lang));
        }
    }
    #[test]
    fn locale_subtags() {
        assert_eq!("rU_ru".parse(), Ok(Lang::Ru));
        assert_eq!("es-MX".parse(), Ok(Lang::Es));
        assert!("zz".parse::<Lang>().is_err());
        assert!("en-../".parse::<Lang>().is_err());
    }
    #[test]
    fn replacement_cannot_change_another_slot() {
        assert_eq!(
            Lang::En.render("crew_progress", &[("tier", "{count}"), ("count", "5")]),
            "Next level · {count}  /  PRs to go · 5"
        );
    }
}
