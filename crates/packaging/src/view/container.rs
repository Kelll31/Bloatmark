//! The file around the database. Its limits are checked before the database
//! is opened, because the parser copies texts without counting them.
use super::{
    read::{ReadError, Stream, damaged, digest, hex},
    sectors,
};
use msi::CodePage;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_SUMMARY: u64 = 64 * 1024;
/// Texts of the whole database together. The largest of 351 real packages
/// has 2 MiB, and its longest text 170 KiB.
const MAX_STRINGS: u64 = 64 * 1024 * 1024;
/// The parser copies all texts of a row at once.
const MAX_STRING: u64 = 2 * 1024 * 1024;
/// Every entry takes memory in the parser, even an empty one.
const MAX_ENTRIES: usize = 2 * 1024 * 1024;
/// Cells of one table of the catalog.
const MAX_TABLE: u64 = 64 * 1024 * 1024;
/// Texts that the parser copies while it reads the catalog.
const MAX_CATALOG: u64 = 64 * 1024 * 1024;
/// Embedded storages inside each other. A transform has one level.
const MAX_NESTED: usize = 16;
const MAX_NAMES: usize = 64 * 1024 * 1024;

const SUMMARY: &str = "\u{5}SummaryInformation";
/// Streams that belong to the format and not to the author.
const SERVICE: [&str; 4] = [
    "\u{5}DigitalSignature",
    "\u{5}MsiDigitalSignatureEx",
    SUMMARY,
    "\u{5}DocumentSummaryInformation",
];
const TABLE_PREFIX: char = '\u{4840}';
const DIGITS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._";
/// Tables of the format itself. They always exist.
const SYSTEM: [&str; 4] = ["_StringPool", "_StringData", "_Tables", "_Columns"];

/// How a column of the catalog is stored.
#[derive(Clone, Copy)]
enum Stored {
    /// A reference to a text, and the bytes that one of its characters takes
    /// after it has been copied. Zero when it is only read.
    Text(u64),
    Number(usize),
}

/// A list of values becomes one text for every value, however short.
const LIST: u64 = 1 + size_of::<String>() as u64;

/// Tables that the parser reads whole when it opens a package.
const CATALOG: [(&str, &[Stored]); 2] = [
    (
        "_Columns",
        &[
            Stored::Text(1),
            Stored::Number(2),
            Stored::Text(1),
            Stored::Number(2),
        ],
    ),
    (
        "_Validation",
        &[
            Stored::Text(1),
            Stored::Text(1),
            Stored::Text(0),
            Stored::Number(4),
            Stored::Number(4),
            Stored::Text(1),
            Stored::Number(2),
            Stored::Text(0),
            Stored::Text(LIST),
            Stored::Text(0),
        ],
    ),
];

pub(super) struct Container<'a>(cfb::CompoundFile<&'a File>);

/// Streams are named after two characters at once, and tables have a prefix.
fn unpacked(stored: &str) -> (String, bool) {
    let digit = |n: u32| char::from(DIGITS[(n & 0x3F) as usize]);
    let rest = stored.strip_prefix(TABLE_PREFIX);
    let mut name = String::new();
    for c in rest.unwrap_or(stored).chars() {
        match u32::from(c) {
            n @ 0x3800..0x4800 => name.extend([digit(n - 0x3800), digit((n - 0x3800) >> 6)]),
            n @ 0x4800..0x4840 => name.push(digit(n - 0x4800)),
            _ => name.push(c),
        }
    }
    (name, rest.is_some())
}

/// The name under which the database looks for a table.
fn packed(table: &str) -> String {
    let digit = |c: char| DIGITS.iter().position(|d| char::from(*d) == c);
    let own = |n: usize| u32::try_from(n).ok().and_then(char::from_u32);
    let mut name = String::from(TABLE_PREFIX);
    let mut chars = table.chars().peekable();
    while let Some(c) = chars.next() {
        let Some(first) = digit(c) else {
            name.push(c);
            continue;
        };
        let second = chars.peek().and_then(|c| digit(*c));
        name.extend(match second {
            Some(second) => {
                chars.next();
                own(0x3800 + (second << 6) + first)
            }
            None => own(0x4800 + first),
        });
    }
    name
}

/// Lengths of all texts of the database.
struct Pool {
    lengths: Vec<u64>,
    /// Bytes of a reference to a text.
    width: usize,
}

impl Pool {
    fn new(bytes: &[u8]) -> Result<Self, ReadError> {
        if bytes.len() / 4 > MAX_ENTRIES {
            return Err(ReadError::TooLarge);
        }
        let mut words = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|four| u32::from_le_bytes(*four));
        // The highest bit tells how wide the references are.
        let first = words.next().unwrap_or(0);
        let page = first & 0x7FFF_FFFF;
        let known = i32::try_from(page).ok().and_then(CodePage::from_id);
        if known.is_none() {
            return Err(ReadError::Unsupported(format!("code page {page}")));
        }
        let mut lengths = vec![];
        while let Some(word) = words.next() {
            // Length and number of uses. A long text has its length apart.
            let length = match (word & 0xFFFF, word >> 16) {
                (0, 1..) => words.next().unwrap_or(0),
                (length, _) => length,
            };
            lengths.push(length.into());
        }
        let width = if first == page { 2 } else { 3 };
        Ok(Self { lengths, width })
    }

    /// Bytes of the texts that a table makes the parser copy. The cells of
    /// one column follow each other.
    fn copied(&self, table: &[u8], columns: &[Stored]) -> u64 {
        let width = |column: &Stored| match column {
            Stored::Text(_) => self.width,
            Stored::Number(width) => *width,
        };
        let rows = table.len() / columns.iter().map(width).sum::<usize>();
        let mut rest = table;
        let mut total: u64 = 0;
        for column in columns {
            let (cells, after) = rest.split_at(rows * width(column));
            rest = after;
            if let Stored::Text(weight @ 1..) = column {
                let lengths = cells.chunks(self.width).map(|cell| self.length(cell));
                total = total.saturating_add(lengths.sum::<u64>().saturating_mul(*weight));
            }
        }
        total
    }

    fn length(&self, reference: &[u8]) -> u64 {
        let bytes = reference.iter().rev();
        let number = bytes.fold(0, |n, byte| n << 8 | usize::from(*byte));
        let index = number.checked_sub(1);
        index
            .and_then(|i| self.lengths.get(i))
            .copied()
            .unwrap_or(0)
    }
}

/// The parser reserves the length that a text of the summary claims before it
/// reads the text, and several properties can claim the same bytes.
fn check_summary(bytes: &[u8]) -> Result<(), ReadError> {
    const SECTION_AT: usize = 44;
    const TEXT: u32 = 30;
    let at = |place: usize| {
        let four = bytes.get(place..place.checked_add(4)?)?;
        Some(u32::from_le_bytes(four.try_into().ok()?) as usize)
    };
    let section = at(SECTION_AT).unwrap_or(bytes.len());
    let properties = section.saturating_add(8);
    let count = at(section.saturating_add(4)).unwrap_or(0);
    let mut claimed: usize = 0;
    // The parser itself refuses a list or a value that is cut off.
    for i in 0..count.min(bytes.len()) {
        let Some(offset) = at(properties.saturating_add(i * 8 + 4)) else {
            break;
        };
        let place = section.saturating_add(offset);
        if at(place) == Some(TEXT as usize) {
            claimed = claimed.saturating_add(at(place.saturating_add(4)).unwrap_or(0));
        }
    }
    match claimed > bytes.len() {
        true => Err(damaged("texts of the summary are longer than the summary")),
        false => Ok(()),
    }
}

/// Gives every stream a name of its own.
#[derive(Default)]
struct Names {
    streams: BTreeMap<String, Stream>,
    repeated: HashMap<String, usize>,
}

impl Names {
    fn put(&mut self, name: String, stream: Stream) {
        let mut own = name.clone();
        while self.streams.contains_key(&own) {
            let n = self.repeated.entry(name.clone()).or_insert(1);
            *n += 1;
            own = format!("{name} ({n})");
        }
        self.streams.insert(own, stream);
    }
}

/// Streams of a damaged file can share their bytes, so that a small file
/// would be read for hours. All of them together never exceed the file.
struct Budget(u64);

impl Budget {
    fn stream(&mut self, source: impl Read) -> Result<Stream, ReadError> {
        let limited = source.take(self.0.saturating_add(1));
        let (bytes, sha256) = digest(limited).map_err(damaged)?;
        let left = self.0.checked_sub(bytes);
        self.0 = left.ok_or_else(|| damaged("streams overlap"))?;
        let sha256 = sha256.into();
        Ok(Stream { bytes, sha256 })
    }
}

/// Streams by their names, and embedded storages by theirs.
type Inside = (BTreeMap<String, Stream>, BTreeMap<String, Stream>);

impl<'a> Container<'a> {
    pub(super) fn open(file: &'a File) -> Result<Self, ReadError> {
        sectors::check(file)?;
        cfb::CompoundFile::open(file).map(Self).map_err(damaged)
    }

    /// Refuses files that would take much more memory than their own size.
    /// Every stream is looked up by the name that the parser uses, because
    /// another one can only look like it.
    pub(super) fn check(&mut self) -> Result<(), ReadError> {
        if let Some(bytes) = self.bytes(SUMMARY, MAX_SUMMARY)? {
            check_summary(&bytes)?;
        }
        self.bytes(&packed("_StringData"), MAX_STRINGS)?;
        let pool = self.bytes(&packed("_StringPool"), MAX_STRINGS)?;
        let Some(pool) = pool.map(|bytes| Pool::new(&bytes)).transpose()? else {
            return Ok(());
        };
        if pool.lengths.iter().any(|length| *length > MAX_STRING) {
            return Err(ReadError::TooLarge);
        }
        let mut copied = 0;
        for (table, columns) in CATALOG {
            let Some(bytes) = self.bytes(&packed(table), MAX_TABLE)? else {
                continue;
            };
            copied += pool.copied(&bytes, columns);
        }
        match copied > MAX_CATALOG {
            true => Err(ReadError::TooLarge),
            false => Ok(()),
        }
    }

    /// Bytes of a stream that has to fit into a limit.
    fn bytes(&mut self, name: &str, limit: u64) -> Result<Option<Vec<u8>>, ReadError> {
        if !self.0.is_stream(name) {
            return Ok(None);
        }
        let mut source = self.0.open_stream(name).map_err(damaged)?;
        if source.len() > limit {
            return Err(ReadError::TooLarge);
        }
        let mut bytes = vec![];
        source.read_to_end(&mut bytes).map_err(damaged)?;
        Ok(Some(bytes))
    }

    /// Everything outside the tables with these names.
    pub(super) fn inside<'t>(
        &mut self,
        size: u64,
        tables: impl Iterator<Item = &'t str>,
    ) -> Result<Inside, ReadError> {
        let tables: HashSet<_> = tables.chain(SYSTEM).map(packed).collect();
        let mut budget = Budget(size);
        let (mut streams, mut storages) = (vec![], vec![]);
        for entry in self.0.read_root_storage() {
            let place = entry.path().to_owned();
            if entry.is_storage() {
                storages.push((entry.name().to_owned(), place));
            } else if !SERVICE.contains(&entry.name()) {
                let (name, table) = unpacked(entry.name());
                if !table {
                    // Another program can store a stream under a plain name.
                    streams.push((name == entry.name(), name, place));
                } else if !tables.contains(entry.name()) {
                    // No table of the database reads it.
                    streams.push((true, format!("!{name}"), place));
                }
            }
        }
        // The database itself reads only packed names, so they come first.
        streams.sort();
        let mut found = Names::default();
        for (_, name, place) in streams {
            let source = self.0.open_stream(&place).map_err(damaged)?;
            let stream = budget.stream(source)?;
            found.put(name, stream);
        }
        let storages = storages
            .into_iter()
            .map(|(name, root)| Ok((name, self.storage(&root, &mut budget)?)))
            .collect::<Result<_, ReadError>>()?;
        Ok((found.streams, storages))
    }

    /// Everything stored inside an embedded database, as one digest.
    fn storage(&mut self, root: &Path, budget: &mut Budget) -> Result<Stream, ReadError> {
        let mut hash = Sha256::new();
        let mut bytes = 0;
        for path in self.nested(root)? {
            let source = self.0.open_stream(&path).map_err(damaged)?;
            let found = budget.stream(source)?;
            bytes += found.bytes;
            let own = path.strip_prefix(root).unwrap_or(&path).to_string_lossy();
            hash.update((own.len() as u64).to_le_bytes());
            hash.update(own.as_bytes());
            hash.update(found.sha256.as_bytes());
        }
        let sha256 = hex(hash).into();
        Ok(Stream { bytes, sha256 })
    }

    /// Paths of all streams of a storage. Each level repeats the names above
    /// it, so the search ends at the first entry that is too deep.
    fn nested(&self, root: &Path) -> Result<Vec<PathBuf>, ReadError> {
        let limit = root.components().count() + MAX_NESTED;
        let mut paths = vec![];
        let mut length = 0;
        for entry in self.0.walk_storage(root).map_err(damaged)? {
            let path = entry.path();
            length += path.as_os_str().len();
            if path.components().count() > limit || length > MAX_NAMES {
                return Err(ReadError::TooLarge);
            }
            if entry.is_stream() {
                paths.push(path.to_owned());
            }
        }
        paths.sort();
        Ok(paths)
    }
}
