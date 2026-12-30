//! A streaming index for large local snapshots. Path changes here are raw
//! candidates. The lab's evidence matcher performs identity-based attribution.
use super::{Connection, Error, Path, Result, params};
use serde::Serialize;

pub struct Entry {
    pub path: String,
    pub identity: String,
    pub allocated: Option<i64>,
    pub modified: i64,
}

pub struct SnapshotIndex(Connection);
#[derive(Default, Debug, Serialize, PartialEq, Eq)]
pub struct Candidates {
    pub added_paths: i64,
    pub removed_paths: i64,
    pub replaced: i64,
    pub modified: i64,
}

impl SnapshotIndex {
    pub fn create(path: &Path) -> Result<Self> {
        std::fs::File::create_new(path)?;
        let c = Connection::open(path)?;
        c.execute_batch(
            "PRAGMA cache_size=-16384; PRAGMA temp_store=FILE;
            CREATE TABLE entries(
            snap INTEGER NOT NULL,path TEXT NOT NULL,identity TEXT NOT NULL,
            allocated INTEGER CHECK(allocated>=0),modified INTEGER NOT NULL,
            PRIMARY KEY(snap,path)) STRICT, WITHOUT ROWID;
            CREATE INDEX file_identity ON entries(snap,identity);",
        )?;
        Ok(Self(c))
    }
    pub fn stream(&mut self, number: u8, entries: impl IntoIterator<Item = Entry>) -> Result<u64> {
        let tx = self.0.transaction()?;
        let mut count = 0;
        {
            let mut add = tx.prepare("INSERT INTO entries VALUES(?,?,?,?,?)")?;
            for e in entries {
                if e.identity.is_empty() || e.path.len() > 32767 || e.path.is_empty() {
                    return Err(Error::Integrity);
                }
                add.execute(params![number, e.path, e.identity, e.allocated, e.modified])?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }
    pub fn candidates(&self, a: u8, b: u8) -> Result<Candidates> {
        let (removed_paths,replaced,modified)=self.0.query_row(
            "SELECT count(*) FILTER(WHERE b.path IS NULL),
            count(*) FILTER(WHERE b.identity!=a.identity),
            count(*) FILTER(WHERE b.identity=a.identity AND (b.allocated IS NOT a.allocated OR b.modified!=a.modified))
            FROM entries a LEFT JOIN entries b ON b.snap=?2 AND b.path=a.path WHERE a.snap=?1",
            params![a,b],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?;
        let added_paths = self.0.query_row(
            "SELECT count(*) FROM entries b WHERE b.snap=?2 AND NOT EXISTS
            (SELECT 1 FROM entries a WHERE a.snap=?1 AND a.path=b.path)",
            params![a, b],
            |row| row.get(0),
        )?;
        Ok(Candidates {
            added_paths,
            removed_paths,
            replaced,
            modified,
        })
    }
}
