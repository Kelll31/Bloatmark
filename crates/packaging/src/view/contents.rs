//! What a package does, as lists of plain facts. Texts for people are codes
//! here and are translated by the program that shows them.
use super::{
    actions,
    codes::{FACTS, KINDS, VALUES},
    files,
    paths::Paths,
    product,
    read::{Cell, Package, ReadError, Stream, Table, read},
    registry, services, upgrade,
};
use serde::{Serialize, Serializer};
use std::{collections::BTreeMap, path::Path, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SectionId {
    Product,
    Files,
    Registry,
    Services,
    Shortcuts,
    Actions,
    Upgrade,
    Properties,
}

impl SectionId {
    pub const ALL: [Self; 8] = [
        Self::Product,
        Self::Files,
        Self::Registry,
        Self::Services,
        Self::Shortcuts,
        Self::Actions,
        Self::Upgrade,
        Self::Properties,
    ];
    pub fn code(self) -> &'static str {
        match self {
            Self::Product => "product",
            Self::Files => "files",
            Self::Registry => "registry",
            Self::Services => "services",
            Self::Shortcuts => "shortcuts",
            Self::Actions => "actions",
            Self::Upgrade => "upgrade",
            Self::Properties => "properties",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Label {
    Code(&'static str),
    /// Taken from the package, for example a column name.
    Name(Arc<str>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Value {
    Text(Arc<str>),
    Code(&'static str),
    Codes(Vec<&'static str>),
    Bytes(u64),
    /// Seconds since 1970.
    Time(i64),
    Secret(Arc<str>),
}

impl Value {
    /// Every code has a translation.
    fn known(&self) -> bool {
        match self {
            Self::Code(code) => VALUES.contains(code),
            Self::Codes(codes) => codes.iter().all(|code| VALUES.contains(code)),
            _ => true,
        }
    }
}

impl Serialize for Label {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Code(code) => out.serialize_str(code),
            Self::Name(name) => out.serialize_str(name),
        }
    }
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Text(text) => out.serialize_str(text),
            Self::Code(code) => out.serialize_str(code),
            Self::Codes(codes) => codes.serialize(out),
            Self::Bytes(n) => out.serialize_u64(*n),
            Self::Time(n) => out.serialize_i64(*n),
            Self::Secret(_) => out.serialize_str("***"),
        }
    }
}

impl From<&Arc<str>> for Value {
    fn from(text: &Arc<str>) -> Self {
        Self::Text(text.clone())
    }
}
impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}
impl From<String> for Value {
    fn from(text: String) -> Self {
        Self::Text(text.into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Fact {
    pub label: Label,
    pub value: Value,
}

impl Label {
    /// Empty for a name that comes from the package.
    pub fn code(&self) -> &str {
        match self {
            Self::Code(code) => code,
            Self::Name(_) => "",
        }
    }
}

/// The row this item was read from, to find it in another MSI editor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    #[serde(serialize_with = "plain")]
    pub table: Arc<str>,
    pub key: String,
}

fn plain<S: Serializer>(text: &Arc<str>, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(text)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    /// Same text in two packages means the same thing on the computer.
    #[serde(skip)]
    pub identity: String,
    /// Second way to recognise an item whose identity contains a version.
    #[serde(skip)]
    pub alias: Option<String>,
    /// What happens to it: `install`, `remove`, `start` and so on.
    pub kind: &'static str,
    pub title: Value,
    pub facts: Vec<Fact>,
    pub source: Source,
}

impl Item {
    pub(super) fn new(
        kind: &'static str,
        identity: impl Into<String>,
        title: impl Into<Value>,
        (table, key): (&str, &str),
    ) -> Self {
        let title = title.into();
        debug_assert!(KINDS.contains(&kind), "{kind}");
        debug_assert!(title.known(), "{title:?}");
        Self {
            identity: identity.into(),
            alias: None,
            kind,
            title,
            facts: vec![],
            source: Source {
                table: table.into(),
                key: key.into(),
            },
        }
    }

    /// Length of all its texts, also of those that other items share.
    pub(super) fn length(&self) -> usize {
        let text = |value: &Value| match value {
            Value::Text(text) => text.len(),
            _ => 0,
        };
        let facts = self.facts.iter().map(|fact| text(&fact.value));
        let own = self.identity.len() + self.alias.as_ref().map_or(0, String::len);
        own + text(&self.title) + self.source.key.len() + facts.sum::<usize>()
    }

    pub(super) fn fact(mut self, label: &'static str, value: impl Into<Value>) -> Self {
        let value = value.into();
        debug_assert!(FACTS.contains(&label), "{label}");
        debug_assert!(value.known(), "{value:?}");
        let empty = match &value {
            Value::Text(text) => text.is_empty(),
            Value::Codes(codes) => codes.is_empty(),
            _ => false,
        };
        if !empty {
            let label = Label::Code(label);
            self.facts.push(Fact { label, value });
        }
        self
    }

    pub(super) fn maybe(self, label: &'static str, value: Option<impl Into<Value>>) -> Self {
        match value {
            Some(value) => self.fact(label, value),
            None => self,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Section {
    pub id: SectionId,
    pub items: Vec<Item>,
}

/// Keys of one table together. Every row holds its key several times.
const MAX_KEYS: usize = 32 * 1024 * 1024;

/// Lists outside the database, shown next to its tables.
pub const STREAMS: &str = "_Streams";
pub const STORAGES: &str = "_Storages";

/// A package together with its explanation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contents {
    pub package: Package,
    pub sections: Vec<Section>,
}

/// Tables outside the sections that also change the computer. They are
/// counted in the overview, and their rows can be read as they are.
const OTHER_CHANGES: [&str; 48] = [
    "AppId",
    "BindImage",
    "Certificate",
    "Class",
    "Complus",
    "CreateFolder",
    "Environment",
    "Extension",
    "FileShare",
    "Font",
    "HelpFile",
    "IIsWebSite",
    "IniFile",
    "IsolatedComponent",
    "LockPermissions",
    "MIME",
    "MsiAssembly",
    "MsiDriverPackages",
    "MsiLockPermissionsEx",
    "MsiServiceConfig",
    "MsiServiceConfigFailureActions",
    "MsiShortcutProperty",
    "ODBCDataSource",
    "ODBCDriver",
    "ODBCTranslator",
    "PerformanceCategory",
    "ProgId",
    "RemoveIniFile",
    "SecureObjects",
    "SelfReg",
    "ServiceConfig",
    "SqlScript",
    "SqlString",
    "TypeLib",
    "User",
    "Verb",
    "Wix4FirewallException",
    "Wix4ServiceConfig",
    "Wix4User",
    "Wix4XmlConfig",
    "Wix4XmlFile",
    "Wix5FirewallException",
    "WixCloseApplication",
    "WixFirewallException",
    "WixInternetShortcut",
    "XmlConfig",
    "XmlFile",
    "WixRemoveFolderEx",
];

impl Contents {
    /// Fails when the texts of a crafted package would not fit into memory.
    pub fn new(package: Package) -> Result<Self, ReadError> {
        let paths = Paths::new(&package).ok_or(ReadError::TooLarge)?;
        let mut sections: Vec<_> = SectionId::ALL
            .map(|id| Section {
                id,
                items: match id {
                    SectionId::Product => product::items(&package),
                    SectionId::Files => files::items(&package, &paths),
                    SectionId::Registry => registry::items(&package, &paths),
                    SectionId::Services => services::items(&package, &paths),
                    SectionId::Shortcuts => files::shortcuts(&package, &paths),
                    SectionId::Actions => actions::items(&package, &paths),
                    SectionId::Upgrade => upgrade::items(&package, &paths),
                    SectionId::Properties => product::properties(&package, &paths),
                },
            })
            .into();
        if paths.exceeded() || package.tables.values().any(|t| keys(t) > MAX_KEYS) {
            return Err(ReadError::TooLarge);
        }
        for section in &mut sections {
            // These two keep the order in which things happen or are named.
            if !matches!(section.id, SectionId::Product | SectionId::Actions) {
                section.items.sort_by(|a, b| a.identity.cmp(&b.identity));
            }
        }
        Ok(Self { package, sections })
    }

    pub fn section(&self, id: SectionId) -> &[Item] {
        self.sections
            .iter()
            .find(|section| section.id == id)
            .map_or(&[], |section| &section.items)
    }

    /// Names and sizes of everything that can be read with `table`.
    pub fn tables(&self) -> Vec<(String, usize)> {
        let package = &self.package;
        let rows = |(name, table): (&String, &Table)| (name.clone(), table.rows.len());
        let mut tables: Vec<_> = package.tables.iter().map(rows).collect();
        let lists = [
            (STREAMS, package.streams.len()),
            (STORAGES, package.storages.len()),
        ];
        let filled = lists.into_iter().filter(|(_, rows)| *rows > 0);
        tables.extend(filled.map(|(name, rows)| (name.to_owned(), rows)));
        tables
    }

    /// Rows of one table, exactly as stored.
    pub fn table(&self, name: &str) -> Vec<Item> {
        match name {
            STREAMS => return streams(STREAMS, &self.package.streams),
            STORAGES => return streams(STORAGES, &self.package.storages),
            _ => {}
        }
        self.package
            .tables
            .get(name)
            .map(|table| raw(&self.package, name, table))
            .unwrap_or_default()
    }

    /// Tables without a section of their own that change the computer.
    pub fn other_changes(&self) -> Vec<(&'static str, usize)> {
        OTHER_CHANGES
            .into_iter()
            .filter_map(|name| Some((name, self.package.tables.get(name)?.rows.len())))
            .filter(|(_, rows)| *rows > 0)
            .collect()
    }
}

/// Reads a package and explains it.
pub fn open(path: &Path) -> Result<Contents, ReadError> {
    read(path).and_then(Contents::new)
}

fn streams(table: &str, streams: &BTreeMap<String, Stream>) -> Vec<Item> {
    let item = |(name, stream): (&String, &Stream)| {
        Item::new("row", name, name.as_str(), (table, name))
            .fact("size", Value::Bytes(stream.bytes))
            .fact("sha256", &stream.sha256)
    };
    streams.iter().map(item).collect()
}

fn shown(package: &Package, cell: &Cell) -> Value {
    match cell {
        Cell::Null => Value::Code("empty"),
        Cell::Int(n) => n.to_string().into(),
        Cell::Text(text) => text.into(),
        Cell::Secret(text) => Value::Secret(text.clone()),
        Cell::Stream(name) => match package.streams.get(&**name) {
            Some(stream) => format!("SHA-256 {}, {} B", stream.sha256, stream.bytes).into(),
            None => Value::Code("no_data"),
        },
    }
}

/// Length of the keys that the rows of a table repeat.
fn keys(table: &Table) -> usize {
    let columns = || table.columns.iter();
    let length = |cells: &Vec<Cell>| {
        let keys = columns().zip(cells).filter(|(column, _)| column.key);
        let keys = keys.map(|(_, cell)| match cell {
            Cell::Text(text) => text.len(),
            _ => 0,
        });
        keys.sum::<usize>()
    };
    table.rows.iter().map(length).sum()
}

fn raw(package: &Package, name: &str, table: &Table) -> Vec<Item> {
    let shared: Arc<str> = name.into();
    let row = |cells: &Vec<Cell>| {
        let mut key = String::new();
        let mut facts = vec![];
        for (column, cell) in table.columns.iter().zip(cells) {
            if column.key {
                if !key.is_empty() {
                    key.push_str(" · ");
                }
                match cell {
                    Cell::Int(n) => key.push_str(&n.to_string()),
                    Cell::Text(text) => key.push_str(text),
                    _ => key.push('—'),
                }
            }
            facts.push(Fact {
                label: Label::Name(column.name.clone()),
                value: shown(package, cell),
            });
        }
        Item {
            identity: key.clone(),
            alias: None,
            kind: "row",
            title: key.as_str().into(),
            facts,
            source: Source {
                table: shared.clone(),
                key,
            },
        }
    };
    table.rows.iter().map(row).collect()
}
