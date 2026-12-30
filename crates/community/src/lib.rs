//! Public recognition data. Never retain a PR body, contact information or commit messages.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Person {
    pub id: u64,
    pub login: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Merge {
    pub number: u64,
    pub merged_at: String,
    pub author: Person,
    pub labels: Vec<String>,
    pub files: Vec<String>,
    pub ideas: Vec<Person>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub schema_version: u32,
    pub repo: String,
    pub merges: Vec<Merge>,
}
pub mod awards;
pub mod github;
pub mod intake;
pub mod svg;
pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
pub mod site;
