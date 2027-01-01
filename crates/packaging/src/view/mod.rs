//! Reads any Windows Installer package and explains what it would do. The
//! package is only read: nothing in it is unpacked, executed or installed.
mod actions;
mod codes;
mod compare;
mod condition;
mod container;
mod contents;
mod document;
mod files;
mod folders;
mod formatted;
mod paths;
mod product;
mod read;
mod registry;
mod relation;
mod secrets;
mod sectors;
mod services;
mod treatment;
mod upgrade;

#[cfg(all(test, windows))]
mod oracle;
#[cfg(test)]
pub(crate) mod tests;

pub use codes::{FACTS, KINDS, VALUES};
pub use compare::{Change, Comparison, Counts, Pair, State, TableDiff, changes, compare, pairs};
pub use contents::{
    Contents, Fact, Item, Label, STORAGES, STREAMS, Section, SectionId, Source, Value, open,
};
pub(crate) use folders::tidy;
pub(crate) use paths::directories;
pub(crate) use read::digest_file;
pub use read::{Cell, Column, Package, ReadError, Stream, Summary, Table, read};
pub use relation::{Note, Outcome, Relation};
