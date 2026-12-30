use bloatmark_core::{DEMO_A, DEMO_B, DEMO_PLAN, Kind, Series, digest};
use bloatmark_storage::{ArtifactStore, Error, Objects, Store, snapshot::*};
use rusqlite::Connection;
use tempfile::tempdir;

#[test]
fn idempotent_import_roundtrip_and_tamper_detection() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("demo.sqlite");
    let pair = [
        Series::parse_demo(DEMO_A).unwrap(),
        Series::parse_demo(DEMO_B).unwrap(),
    ];
    {
        let mut store = Store::open(&path, Kind::Synthetic).unwrap();
        let ids = store.import(&pair).unwrap();
        assert_eq!(ids, store.import(&pair).unwrap());
        store.save_plan(&ids[1], DEMO_PLAN).unwrap();
        assert_eq!(store.list().unwrap().len(), 2);
    }
    assert!(matches!(
        Store::open(&path, Kind::Local),
        Err(Error::Provenance)
    ));
    let store = Store::read(&path, Kind::Synthetic).unwrap();
    assert_eq!(store.plan(&pair[1].id()).unwrap(), DEMO_PLAN);
    for s in &pair {
        assert_eq!(store.get(&s.id()).unwrap().id(), s.id());
    }
    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM observations", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        66
    );
    db.execute("UPDATE observations SET value=1", []).unwrap();
    assert!(matches!(store.get(&pair[0].id()), Err(Error::Integrity)));
}

#[test]
fn batch_conflict_rolls_back_both_series_and_preserves_original() {
    let mut store = Store::memory(Kind::Synthetic).unwrap();
    let a = Series::parse_demo(DEMO_A).unwrap();
    let b = Series::parse_demo(DEMO_B).unwrap();
    store.import(std::slice::from_ref(&a)).unwrap();
    let mut conflict = a.clone();
    conflict.version = "2.0.0".into();
    assert!(matches!(store.import(&[b, conflict]), Err(Error::Conflict)));
    assert_eq!(store.list().unwrap().len(), 1);
    assert_eq!(store.get(&a.id()).unwrap().version, "1.0.0");
}

#[test]
fn migrations_refuse_unknown_or_nonempty_database() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("old.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute("CREATE TABLE private(value TEXT)", []).unwrap();
    for version in [0, 72] {
        db.pragma_update(None, "user_version", version).unwrap();
        assert!(matches!(
            Store::open(&path, Kind::Local),
            Err(Error::Provenance)
        ));
        assert_eq!(
            db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}

#[test]
fn artifact_objects_rehash_on_each_read() {
    let dir = tempdir().unwrap();
    let objects = Objects(dir.path().to_owned());
    let hash = digest(b"abc");
    assert!(objects.put(&hash, b"xyz").is_err());
    objects.put(&hash, b"abc").unwrap();
    objects.put(&hash, b"abc").unwrap();
    assert_eq!(objects.read(&hash).unwrap(), b"abc");
    std::fs::write(dir.path().join(&hash), b"bad").unwrap();
    assert!(objects.read(&hash).is_err());
    assert!(objects.read("../secret").is_err());
}

#[test]
fn path_candidates_cover_replacement_and_known_vs_missing_allocation() {
    let dir = tempdir().unwrap();
    let mut db = SnapshotIndex::create(&dir.path().join("scan.sqlite")).unwrap();
    let entry = |path: &str, id: &str, allocated| Entry {
        path: path.into(),
        identity: id.into(),
        allocated,
        modified: 0,
    };
    db.stream(
        0,
        [
            entry("a", "00", Some(1)),
            entry("b", "01", Some(0)),
            entry("c", "02", None),
        ],
    )
    .unwrap();
    db.stream(
        1,
        [
            entry("a", "11", Some(1)),
            entry("b", "01", None),
            entry("d", "02", None),
        ],
    )
    .unwrap();
    assert_eq!(
        db.candidates(0, 1).unwrap(),
        Candidates {
            added_paths: 1,
            removed_paths: 1,
            modified: 1,
            replaced: 1
        }
    );
}

#[test]
fn reference_sql_remains_separate() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../../../tests/vectors/v1/contracts/demo.sql"))
        .unwrap();
    for (i, s) in [DEMO_A, DEMO_B].into_iter().enumerate() {
        let s = Series::parse_demo(s).unwrap();
        db.execute(
            "INSERT INTO series VALUES(?,?,?,?,?,?)",
            rusqlite::params![
                i as i64,
                s.app_id,
                s.version,
                s.artifact_sha256,
                serde_json::to_string(&s.environment).unwrap(),
                s.kind.key()
            ],
        )
        .unwrap();
        for r in s.runs {
            db.execute(
                "INSERT INTO trial VALUES(?,?,?,?)",
                rusqlite::params![r.run_id, i as i64, r.baseline_id, r.status.key()],
            )
            .unwrap();
            for (k, v) in r.metrics {
                db.execute(
                    "INSERT INTO observation VALUES(?,?,?)",
                    rusqlite::params![r.run_id, k.key(), v],
                )
                .unwrap();
            }
        }
    }
    assert_eq!(
        db.query_row("SELECT count(*) FROM eligible WHERE n=3", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        22
    );
    assert!(db.execute("UPDATE series SET kind='verified'", []).is_err());
}
