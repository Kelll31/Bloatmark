//! Real SQLite I/O with generated paths. No host files are scanned.
use bloatmark_storage::snapshot::{Candidates, Entry, SnapshotIndex};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("scale.db");
    let count = 1_000_000;
    let mut index = SnapshotIndex::create(&path)?;
    let start = Instant::now();
    for snap in 0..=1 {
        let n = index.stream(
            snap,
            (0..count).map(|i| Entry {
                path: format!("app/local/{i:08}.dat"),
                identity: format!("vol-00:{i:016x}"),
                allocated: Some(4096),
                modified: if i % 10 == 0 { snap.into() } else { 0 },
            }),
        )?;
        assert_eq!(n, count);
    }
    let import_ms = start.elapsed().as_millis();
    let t = Instant::now();
    let result = index.candidates(0, 1)?;
    let compare_ms = t.elapsed().as_millis();
    assert_eq!(
        result,
        Candidates {
            modified: 100_000,
            ..Default::default()
        }
    );
    println!(
        "{}",
        serde_json::json!({"entries_per_snapshot":count,"import_ms":import_ms,"compare_ms":compare_ms,"result":result,"db_bytes":path.metadata()?.len()})
    );
    Ok(())
}
