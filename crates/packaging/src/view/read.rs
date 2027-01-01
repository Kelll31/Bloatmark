//! The database as it is stored: tables, streams and summary. A package from
//! somebody else is untrusted input, so every size is bounded and a failure
//! inside the parser becomes an ordinary error.
use super::{container::Container, secrets::hide_secrets};
use msi::{PackageType, Select, Value as Raw};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use thiserror::Error;

/// Windows Installer databases end at 4 GiB.
const MAX_FILE: u64 = 4 * 1024 * 1024 * 1024;
/// Text of all cells together. One long string can be referenced by every
/// row, so the size of the file does not limit it.
const MAX_TEXT: usize = 64 * 1024 * 1024;
const MAX_CELLS: usize = 16_000_000;
/// Windows Installer allows no more in one table.
const MAX_COLUMNS: usize = 32;
const COMPOUND_FILE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

#[derive(Debug, Error)]
pub enum ReadError {
    #[error("cannot read the file: {0}")]
    Io(#[from] io::Error),
    #[error("not a Windows Installer package")]
    NotMsi,
    #[error("a patch (.msp) or transform (.mst) is not a package")]
    NotPackage,
    #[error("the package exceeds the limits of the viewer")]
    TooLarge,
    /// Windows Installer reads such a package, and this program does not.
    #[error("the package is not supported yet: {0}")]
    Unsupported(String),
    #[error("the package is damaged or uses an unsupported feature: {0}")]
    Damaged(String),
}

impl From<ReadError> for crate::Error {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::Io(e) => Self::Io(e),
            other => Self::Invalid(other.to_string()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Cell {
    Null,
    Int(i32),
    Text(Arc<str>),
    /// Never shown. Only a difference between two packages is reported.
    Secret(Arc<str>),
    /// Name of the stream that holds the bytes.
    Stream(Arc<str>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: Arc<str>,
    pub key: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    pub bytes: u64,
    pub sha256: Arc<str>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub title: Option<String>,
    pub subject: Option<String>,
    pub author: Option<String>,
    pub comments: Option<String>,
    pub creator: Option<String>,
    /// `Intel`, `x64`, `Arm64` or empty.
    pub platform: Option<String>,
    pub languages: Vec<u16>,
    pub package_code: Option<String>,
    /// Oldest Windows Installer that accepts the package.
    pub schema: Option<i32>,
    pub source: Option<i32>,
    /// Seconds since 1970.
    pub created: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// Name of the file without its folder.
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
    pub code_page: i32,
    pub signed: bool,
    pub summary: Summary,
    pub tables: BTreeMap<String, Table>,
    pub streams: BTreeMap<String, Stream>,
    /// Embedded databases, usually language transforms. They are not opened,
    /// and only their size and digest are known.
    pub storages: BTreeMap<String, Stream>,
}

/// One row with access by column name. Older schemas lack some columns, so a
/// missing column reads as an empty cell.
#[derive(Clone, Copy)]
pub(super) struct Row<'a> {
    table: &'a Table,
    cells: &'a [Cell],
}

impl<'a> Row<'a> {
    pub(super) fn cell(self, column: &str) -> &'a Cell {
        let at = self.table.columns.iter().position(|c| &*c.name == column);
        at.and_then(|i| self.cells.get(i)).unwrap_or(&Cell::Null)
    }
    pub(super) fn arc(self, column: &str) -> Option<&'a Arc<str>> {
        match self.cell(column) {
            Cell::Text(text) => Some(text),
            _ => None,
        }
    }
    pub(super) fn text(self, column: &str) -> &'a str {
        self.arc(column).map_or("", |text| text)
    }
    pub(super) fn int(self, column: &str) -> Option<i32> {
        match self.cell(column) {
            Cell::Int(n) => Some(*n),
            _ => None,
        }
    }
    pub(super) fn bits(self, column: &str) -> i32 {
        self.int(column).unwrap_or(0)
    }
}

impl Package {
    pub(super) fn rows(&self, table: &str) -> impl Iterator<Item = Row<'_>> {
        self.tables.get(table).into_iter().flat_map(|table| {
            table.rows.iter().map(move |cells| Row {
                table,
                cells: cells.as_slice(),
            })
        })
    }

    pub(super) fn property(&self, name: &str) -> Option<&Cell> {
        self.rows("Property")
            .find(|row| row.text("Property") == name)
            .map(|row| row.cell("Value"))
    }

    pub fn property_text(&self, name: &str) -> &str {
        match self.property(name) {
            Some(Cell::Text(text)) => text,
            _ => "",
        }
    }
}

impl Package {
    /// Two columns of a table, row by row.
    pub(crate) fn pairs<'a>(
        &'a self,
        table: &str,
        first: &'static str,
        second: &'static str,
    ) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.rows(table)
            .map(move |row| (row.text(first), row.text(second)))
    }

    /// Some files are not in the package but next to it.
    pub(crate) fn needs_files_beside_it(&self) -> bool {
        const UNCOMPRESSED: i32 = 0x2000;
        const COMPRESSED: i32 = 0x4000;
        // Bit 2 of the summary: the files are compressed unless they say no.
        let usual = self.summary.source.unwrap_or(0) & 2 != 0;
        let loose = self.rows("File").any(|row| {
            let attributes = row.bits("Attributes");
            attributes & UNCOMPRESSED != 0 || (!usual && attributes & COMPRESSED == 0)
        });
        let outside = self.rows("Media").any(|row| {
            let cabinet = row.text("Cabinet");
            !cabinet.is_empty() && !cabinet.starts_with('#')
        });
        loose || outside
    }
}

/// Size and SHA-256 of a file of any size.
pub(crate) fn digest_file(path: &Path) -> io::Result<(u64, String)> {
    digest(File::open(path)?)
}

/// Reads a package without changing it.
pub fn read(path: &Path) -> Result<Package, ReadError> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(ReadError::NotMsi);
    }
    if meta.len() > MAX_FILE {
        return Err(ReadError::TooLarge);
    }
    let mut magic = [0; COMPOUND_FILE.len()];
    match file.read_exact(&mut magic) {
        Ok(()) if magic == COMPOUND_FILE => {}
        Err(e) if e.kind() != io::ErrorKind::UnexpectedEof => return Err(e.into()),
        _ => return Err(ReadError::NotMsi),
    }
    file.seek(SeekFrom::Start(0))?;
    let (bytes, sha256) = digest(&mut file)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    // The parser unwraps some values of a damaged table catalog.
    let parsed = catch_unwind(AssertUnwindSafe(|| parse(&file)));
    let package = parsed.unwrap_or_else(|_| Err(damaged("unexpected table data")))?;
    Ok(Package {
        name,
        bytes,
        sha256,
        ..package
    })
}

pub(super) fn damaged(reason: impl ToString) -> ReadError {
    ReadError::Damaged(reason.to_string())
}

/// The parser refuses some packages that Windows Installer reads.
fn refused(error: io::Error) -> ReadError {
    let reason = error.to_string();
    let valid = ["rows is too large", "Unknown codepage"];
    match valid.iter().any(|text| reason.contains(text)) {
        true => ReadError::Unsupported(reason),
        false => ReadError::Damaged(reason),
    }
}

pub(super) fn digest(mut source: impl Read) -> io::Result<(u64, String)> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    let mut total = 0;
    loop {
        match source.read(&mut buffer)? {
            0 => break,
            n => {
                hash.update(&buffer[..n]);
                total += n as u64;
            }
        }
    }
    Ok((total, hex(hash)))
}

pub(super) fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn parse(file: &File) -> Result<Package, ReadError> {
    let mut container = Container::open(file)?;
    container.check()?;
    let mut db = msi::Package::open(file).map_err(refused)?;
    if db.package_type() != PackageType::Installer {
        return Err(ReadError::NotPackage);
    }
    let names: Vec<_> = db
        .tables()
        .map(|table| table.name().to_owned())
        .filter(|name| !matches!(name.as_str(), "_Tables" | "_Columns"))
        .collect();
    let mut texts = Texts::default();
    let mut tables = BTreeMap::new();
    for name in names {
        let table = table(&mut db, &name, &mut texts)?;
        tables.insert(name, table);
    }
    hide_secrets(&mut tables);
    let (streams, storages) =
        container.inside(file.metadata()?.len(), tables.keys().map(String::as_str))?;
    Ok(Package {
        name: String::new(),
        bytes: 0,
        sha256: String::new(),
        code_page: db.database_codepage().id(),
        signed: db.has_digital_signature(),
        summary: summary(db.summary_info()),
        tables,
        streams,
        storages,
    })
}

/// Repeated values share one allocation.
#[derive(Default)]
struct Texts {
    known: HashSet<Arc<str>>,
    bytes: usize,
    cells: usize,
}

impl Texts {
    fn take(&mut self, text: String) -> Result<Arc<str>, ReadError> {
        self.bytes += text.len();
        if self.bytes > MAX_TEXT {
            return Err(ReadError::TooLarge);
        }
        if let Some(known) = self.known.get(text.as_str()) {
            return Ok(known.clone());
        }
        let text: Arc<str> = text.into();
        self.known.insert(text.clone());
        Ok(text)
    }
}

fn table(db: &mut msi::Package<&File>, name: &str, texts: &mut Texts) -> Result<Table, ReadError> {
    // The parser copies a whole row at once.
    let width = db.get_table(name).map_or(0, |table| table.columns().len());
    if width > MAX_COLUMNS {
        return Err(damaged("a table has more than 32 columns"));
    }
    let rows = db
        .select_rows(Select::table(name))
        .map_err(|error| match refused(error) {
            ReadError::Unsupported(reason) => ReadError::Unsupported(format!("{name}: {reason}")),
            other => other,
        })?;
    let columns: Vec<_> = rows
        .columns()
        .iter()
        .map(|column| Column {
            name: column.name().into(),
            key: column.is_primary_key(),
        })
        .collect();
    texts.cells += columns.len().saturating_mul(rows.len());
    if texts.cells > MAX_CELLS {
        return Err(ReadError::TooLarge);
    }
    let mut table = Table {
        columns,
        rows: Vec::with_capacity(rows.len()),
    };
    for row in rows {
        // A stream is named after its table and the key of its row.
        let stream = || {
            let columns = table.columns.iter().enumerate();
            let keys = columns.filter(|(_, column)| column.key);
            keys.fold(name.to_owned(), |mut stream, (i, _)| {
                match &row[i] {
                    Raw::Str(text) => stream.extend([".", text]),
                    Raw::Int(n) => stream.extend([".", &n.to_string()]),
                    _ => {}
                }
                stream
            })
        };
        let cells = (0..table.columns.len()).map(|i| {
            Ok(match &row[i] {
                Raw::Null => Cell::Null,
                Raw::Int(n) => Cell::Int(*n),
                Raw::Str(text) => Cell::Text(texts.take(text.clone())?),
                Raw::Binary => Cell::Stream(texts.take(stream())?),
            })
        });
        let cells = cells.collect::<Result<_, ReadError>>()?;
        table.rows.push(cells);
    }
    Ok(table)
}

fn summary(info: &msi::SummaryInfo) -> Summary {
    let own = |text: Option<&str>| text.filter(|t| !t.is_empty()).map(str::to_owned);
    let seconds = |time: SystemTime| match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).ok(),
        Err(before) => i64::try_from(before.duration().as_secs()).ok().map(|n| -n),
    };
    Summary {
        title: own(info.title()),
        subject: own(info.subject()),
        author: own(info.author()),
        comments: own(info.comments()),
        creator: own(info.creating_application()),
        platform: own(info.arch()),
        languages: info.languages().iter().map(|&l| l.into()).collect(),
        package_code: info
            .uuid()
            .map(|code| format!("{{{}}}", code.to_string().to_uppercase())),
        schema: info.page_count(),
        source: info.word_count(),
        created: info.creation_time().and_then(seconds),
    }
}
