//! Second opinion: every cell as Windows Installer itself reads it. The
//! packages are opened read-only and never installed.
use super::{Cell, Package, read};
use crate::windows::{Handle, check};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS},
    System::ApplicationInstallationAndServicing::*,
};

/// Longer streams are compared by their size.
const HASHED: u64 = 8 * 1024 * 1024;

fn text(row: &Handle, field: u32) -> crate::Result<String> {
    let mut data = vec![0u16; 256];
    loop {
        let mut len = data.len() as u32;
        // SAFETY: the record is live and len is the capacity of the buffer.
        let code = unsafe { MsiRecordGetStringW(row.0, field, data.as_mut_ptr(), &mut len) };
        if code == ERROR_MORE_DATA {
            data = vec![0; len as usize + 1];
            continue;
        }
        check(code, "read text")?;
        let text = String::from_utf16_lossy(&data[..len as usize]);
        return Ok(text.trim_end_matches('\0').to_owned());
    }
}

fn stream(row: &Handle, field: u32) -> crate::Result<(u64, String)> {
    // SAFETY: the record is live.
    let size = u64::from(unsafe { MsiRecordDataSize(row.0, field) });
    let mut hash = Sha256::new();
    let mut left = if size <= HASHED { size } else { 0 };
    let mut data = vec![0u8; 1 << 16];
    while left > 0 {
        let mut len = data.len() as u32;
        // SAFETY: the record is live and len is the capacity of the buffer.
        let code = unsafe { MsiRecordReadStream(row.0, field, data.as_mut_ptr(), &mut len) };
        check(code, "read stream")?;
        if len == 0 {
            break;
        }
        hash.update(&data[..len as usize]);
        left = left.saturating_sub(u64::from(len));
    }
    let digest = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((size, digest))
}

fn described(bytes: u64, digest: &str) -> String {
    match bytes {
        0 => "0".into(),
        n if n <= HASHED => format!("{n} {digest}"),
        n => n.to_string(),
    }
}

fn ours(package: &Package, cell: &Cell) -> String {
    match cell {
        Cell::Null => String::new(),
        Cell::Int(n) => n.to_string(),
        Cell::Text(text) | Cell::Secret(text) => text.to_string(),
        Cell::Stream(name) => match package.streams.get(&**name) {
            Some(found) => described(found.bytes, &found.sha256),
            None => "0".into(),
        },
    }
}

fn theirs(row: &Handle, field: u32, cell: Option<&Cell>) -> crate::Result<String> {
    if !matches!(cell, Some(Cell::Stream(_))) {
        return text(row, field);
    }
    let (bytes, digest) = stream(row, field)?;
    Ok(described(bytes, &digest))
}

/// Number of compared cells, and the places where the two readers disagree.
pub(super) fn disagreements(path: &Path) -> crate::Result<(usize, Vec<String>)> {
    let package = read(path)?;
    let db = Handle::open(path, false)?;
    let mut cells = 0;
    let mut wrong = vec![];
    for (name, table) in &package.tables {
        // Column types repeat in every row, so the first one describes them.
        let sample = table.rows.first();
        let view = db.view(&format!("SELECT * FROM `{name}`"), None)?;
        let mut expected = vec![];
        loop {
            let mut row = 0;
            // SAFETY: the live view writes one newly owned record per call.
            let code = unsafe { MsiViewFetch(view.0, &mut row) };
            if code == ERROR_NO_MORE_ITEMS {
                break;
            }
            check(code, "fetch row")?;
            let row = Handle(row);
            let fields = 0..table.columns.len();
            let row = fields.map(|i| theirs(&row, i as u32 + 1, sample.map(|cells| &cells[i])));
            expected.push(row.collect::<crate::Result<Vec<_>>>()?);
        }
        let row = |row: &Vec<Cell>| row.iter().map(|cell| ours(&package, cell)).collect();
        let mut actual: Vec<Vec<String>> = table.rows.iter().map(row).collect();
        expected.sort();
        actual.sort();
        cells += actual.len() * table.columns.len();
        if actual != expected {
            let different = actual.iter().zip(&expected).filter(|(a, b)| a != b);
            wrong.push(format!(
                "{name}: {} and {} rows, {} different",
                actual.len(),
                expected.len(),
                different.count()
            ));
        }
    }
    Ok((cells, wrong))
}

fn collect(folder: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, found);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("msi"))
        {
            found.push(path);
        }
    }
}

/// `BLOATMARK_MSI_DIRS` lists folders with packages, separated by `;`. The
/// output names no package, because the list tells what is installed here.
#[test]
#[ignore = "needs a folder with real packages in BLOATMARK_MSI_DIRS"]
fn real_packages_read_as_windows_installer_reads_them() {
    let folders = std::env::var("BLOATMARK_MSI_DIRS").expect("BLOATMARK_MSI_DIRS");
    let mut paths = vec![];
    for folder in folders.split(';') {
        collect(Path::new(folder), &mut paths);
    }
    assert!(!paths.is_empty(), "no packages in the folders");
    let next = AtomicUsize::new(0);
    let total = AtomicUsize::new(0);
    let failed = Mutex::new(vec![]);
    let check = |i: usize, path: &PathBuf| {
        let wrong = match disagreements(path) {
            Ok((cells, wrong)) => {
                total.fetch_add(cells, Ordering::Relaxed);
                wrong
            }
            Err(e) => vec![e.to_string()],
        };
        let wrong = wrong.into_iter().map(|text| format!("#{i} {text}"));
        failed.lock().expect("lock").extend(wrong);
    };
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = paths.get(i) else { break };
                    check(i, path);
                }
            });
        }
    });
    let failed = failed.lock().expect("lock").clone();
    println!(
        "{} packages, {} cells",
        paths.len(),
        total.load(Ordering::Relaxed)
    );
    assert!(
        failed.is_empty(),
        "{} differences: {failed:#?}",
        failed.len()
    );
}
