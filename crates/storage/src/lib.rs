//! The demo database and the evidence database have incompatible provenance.
//! Each batch and each schema change commits as a unit.
use bloatmark_core::{Kind, Metric, Series, digest, valid_sha};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub mod snapshot;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("data: {0}")]
    Contract(#[from] bloatmark_core::Error),
    #[error("serialization: {0}")]
    Json(#[from] serde_json::Error),
    #[error("filesystem: {0}")]
    Io(#[from] io::Error),
    #[error("identifier conflict, transaction rolled back")]
    Conflict,
    #[error("database provenance mismatch or unknown schema")]
    Provenance,
    #[error("series not found")]
    NotFound,
    #[error("artifact or observation integrity check failed")]
    Integrity,
}

type Result<T> = std::result::Result<T, Error>;
pub struct Store {
    conn: Connection,
    kind: Kind,
}

const SCHEMA: &str = r#"
CREATE TABLE identity(kind TEXT PRIMARY KEY CHECK(kind IN('synthetic','local'))) STRICT;
CREATE TABLE series(
  id TEXT PRIMARY KEY, kind TEXT NOT NULL REFERENCES identity(kind), app_id TEXT NOT NULL,
  version TEXT NOT NULL, sha256 TEXT NOT NULL, profile TEXT NOT NULL, document BLOB NOT NULL,
  imported_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;
CREATE INDEX product_release ON series(app_id,version);
CREATE INDEX artifact ON series(sha256);
CREATE INDEX profile ON series(profile);
CREATE TABLE participants(id TEXT PRIMARY KEY, series_id TEXT NOT NULL REFERENCES series(id)) STRICT;
CREATE TABLE trials(
  run_id TEXT PRIMARY KEY REFERENCES participants(id), baseline_id TEXT NOT NULL UNIQUE REFERENCES participants(id),
  series_id TEXT NOT NULL REFERENCES series(id), ordinal INTEGER NOT NULL, status TEXT NOT NULL,
  started_utc TEXT, elapsed_ms INTEGER, experiment_sha256 TEXT UNIQUE, control_sha256 TEXT UNIQUE,
  UNIQUE(series_id,ordinal)
) STRICT;
CREATE TABLE observations(
  run_id TEXT NOT NULL REFERENCES trials(run_id), phase TEXT NOT NULL, metric TEXT NOT NULL,
  unit TEXT NOT NULL, value INTEGER, missing_reason TEXT,
  PRIMARY KEY(run_id,phase,metric), CHECK((value IS NULL) = (missing_reason IS NOT NULL))
) STRICT;
CREATE TABLE plans(
  series_id TEXT NOT NULL REFERENCES series(id), sha256 TEXT NOT NULL, document BLOB NOT NULL,
  PRIMARY KEY(series_id,sha256)
) STRICT;
PRAGMA user_version=1;
"#;

#[derive(Debug, Serialize)]
pub struct Summary {
    pub id: String,
    pub app_id: String,
    pub version: String,
    pub artifact_sha256: String,
    pub imported_utc: String,
    pub trials: i64,
}

impl Store {
    pub fn open(path: &Path, kind: Kind) -> Result<Self> {
        Self::init(Connection::open(path)?, kind, true)
    }
    pub fn read(path: &Path, kind: Kind) -> Result<Self> {
        Self::init(
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
            kind,
            false,
        )
    }
    pub fn memory(kind: Kind) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, kind, true)
    }
    fn init(mut conn: Connection, kind: Kind, create: bool) -> Result<Self> {
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        match version {
            0 if create => {
                let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                if tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
                    r.get::<_, i64>(0)
                })? != 0
                {
                    return Err(Error::Provenance);
                }
                tx.execute_batch(SCHEMA)?;
                tx.execute("INSERT INTO identity VALUES(?)", [kind.key()])?;
                tx.commit()?;
            }
            1 => {}
            _ => return Err(Error::Provenance),
        }
        let stored: String = conn.query_row("SELECT kind FROM identity", [], |r| r.get(0))?;
        if stored != kind.key() {
            return Err(Error::Provenance);
        }
        Ok(Self { conn, kind })
    }
    pub fn import(&mut self, series: &[Series]) -> Result<Vec<String>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut ids = Vec::new();
        for s in series {
            s.validate()?;
            if self.kind != s.kind {
                return Err(Error::Provenance);
            }
            let id = s.id();
            ids.push(id.clone());
            let document = serde_json::to_vec(s)?;
            if let Some(old) = tx
                .query_row("SELECT document FROM series WHERE id=?", [&id], |r| {
                    r.get::<_, Vec<u8>>(0)
                })
                .optional()?
            {
                if old != document {
                    return Err(Error::Conflict);
                }
                continue;
            }
            let profile = digest(&serde_json::to_vec(&(&s.environment, &s.context))?);
            tx.execute("INSERT INTO series(id,kind,app_id,version,sha256,profile,document) VALUES(?,?,?,?,?,?,?)",
                params![id,s.kind.key(),s.app_id,s.version,s.artifact_sha256,profile,document])?;
            let mut add = tx.prepare_cached("INSERT INTO observations VALUES(?,?,?,?,?,?)")?;
            for (i, t) in s.runs.iter().enumerate() {
                for key in [&t.run_id, &t.baseline_id] {
                    if tx.execute(
                        "INSERT OR IGNORE INTO participants VALUES(?,?)",
                        params![key, id],
                    )? != 1
                    {
                        return Err(Error::Conflict);
                    }
                }
                let ev = t.evidence.as_ref();
                if tx.execute(
                    "INSERT OR IGNORE INTO trials VALUES(?,?,?,?,?,?,?,?,?)",
                    params![
                        t.run_id,
                        t.baseline_id,
                        id,
                        i as i64,
                        t.status.key(),
                        ev.map(|x| &x.started_utc),
                        ev.map(|x| x.elapsed_ms as i64),
                        ev.map(|x| &x.experiment_sha256),
                        ev.map(|x| &x.control_sha256)
                    ],
                )? != 1
                {
                    return Err(Error::Conflict);
                }
                for (metric, value) in &t.metrics {
                    let missing = value
                        .is_none()
                        .then(|| t.issues.first().map_or("not_measured", String::as_str));
                    add.execute(params![
                        t.run_id,
                        label(metric.phase())?,
                        metric.key(),
                        label(metric.unit())?,
                        value,
                        missing
                    ])?;
                }
            }
        }
        tx.commit()?;
        Ok(ids)
    }
    pub fn get(&self, id: &str) -> Result<Series> {
        let data: Vec<u8> = self
            .conn
            .query_row(
                "SELECT document FROM series WHERE id=? AND kind=?",
                params![id, self.kind.key()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        let s: Series = serde_json::from_slice(&data)?;
        s.validate()?;
        if s.id() != id || s.kind != self.kind {
            return Err(Error::Integrity);
        }
        let mut stmt = self
            .conn
            .prepare_cached("SELECT metric,value,unit,phase FROM observations WHERE run_id=?")?;
        for t in &s.runs {
            let check:i64=self.conn.query_row("SELECT count(*) FROM trials WHERE run_id=? AND baseline_id=? AND series_id=? AND status=?",params![t.run_id,t.baseline_id,id,t.status.key()],|r|r.get(0))?;
            if check != 1 {
                return Err(Error::Integrity);
            }
            let mut rows = stmt.query([&t.run_id])?;
            let mut seen = std::collections::BTreeSet::new();
            while let Some(row) = rows.next()? {
                let name: String = row.get(0)?;
                let k = Metric::ALL
                    .into_iter()
                    .find(|k| k.key() == name)
                    .ok_or(Error::Integrity)?;
                if !seen.insert(k)
                    || t.metrics.get(&k) != Some(&row.get::<_, Option<i64>>(1)?)
                    || label(k.unit())? != row.get::<_, String>(2)?
                    || label(k.phase())? != row.get::<_, String>(3)?
                {
                    return Err(Error::Integrity);
                }
            }
            if seen.len() != t.metrics.len() {
                return Err(Error::Integrity);
            }
        }
        Ok(s)
    }
    pub fn list(&self) -> Result<Vec<Summary>> {
        let mut stmt=self.conn.prepare("SELECT id,app_id,version,sha256,imported_utc,count(*) FROM series JOIN trials ON id=series_id GROUP BY id ORDER BY series.rowid")?;
        let values = stmt.query_map([], |r| {
            Ok(Summary {
                id: r.get(0)?,
                app_id: r.get(1)?,
                version: r.get(2)?,
                artifact_sha256: r.get(3)?,
                imported_utc: r.get(4)?,
                trials: r.get(5)?,
            })
        })?;
        Ok(values.collect::<std::result::Result<_, _>>()?)
    }
    pub fn save_plan(&self, id: &str, data: &[u8]) -> Result<String> {
        self.get(id)?;
        let hash = digest(data);
        self.conn.execute(
            "INSERT OR IGNORE INTO plans VALUES(?,?,?)",
            params![id, hash, data],
        )?;
        Ok(hash)
    }
    pub fn plan(&self, id: &str) -> Result<Vec<u8>> {
        let (hash, data): (String, Vec<u8>) = self
            .conn
            .query_row(
                "SELECT sha256,document FROM plans WHERE series_id=? ORDER BY rowid DESC LIMIT 1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        if hash != digest(&data) {
            return Err(Error::Integrity);
        }
        Ok(data)
    }
}
fn label(v: impl Serialize) -> Result<String> {
    Ok(serde_json::to_string(&v)?.trim_matches('"').into())
}

/// Immutable, content-addressed raw evidence. The storage root is local and is
/// never included in public output.
pub trait ArtifactStore {
    fn put(&self, sha256: &str, bytes: &[u8]) -> Result<()>;
    fn read(&self, sha256: &str) -> Result<Vec<u8>>;
}
pub struct Objects(pub PathBuf);
const LIMIT: u64 = 128 << 20;
impl Objects {
    fn path(&self, hash: &str) -> Result<PathBuf> {
        if !valid_sha(hash) {
            return Err(Error::Integrity);
        }
        let path = self.0.join(hash);
        for p in path.ancestors().filter(|x| !x.as_os_str().is_empty()) {
            match fs::symlink_metadata(p) {
                Ok(meta) => {
                    if meta.is_symlink() {
                        return Err(Error::Integrity);
                    }
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        if meta.file_attributes() & 0x400 != 0 {
                            return Err(Error::Integrity);
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(path)
    }
}
impl ArtifactStore for Objects {
    fn put(&self, hash: &str, bytes: &[u8]) -> Result<()> {
        if bytes.len() as u64 > LIMIT || digest(bytes) != hash {
            return Err(Error::Integrity);
        }
        let path = self.path(hash)?;
        fs::create_dir_all(&self.0)?;
        match fs::File::create_new(path) {
            Ok(mut f) => {
                f.write_all(bytes)?;
                f.sync_all()?
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                self.read(hash)?;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }
    fn read(&self, hash: &str) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        fs::File::open(self.path(hash)?)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT || digest(&bytes) != hash {
            return Err(Error::Integrity);
        }
        Ok(bytes)
    }
}
