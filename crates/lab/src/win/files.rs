//! File observations come from an open handle. Directory handles are kept
//! open without delete sharing for the full descent. No directory reparse
//! point is followed. A file with an alternate stream is marked incomplete.
use super::{cedar::Paths, registry};
use crate::{Entry, Result, Snapshot, SnapshotProvider, hex, incomplete, timestamp};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::*;

pub(super) fn capacity(path: &Path) -> io::Result<(u64, u64)> {
    let path = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let (mut available, mut total, mut free) = (0, 0, 0);
    // SAFETY: NUL-terminated input and three exclusive output words live for
    // this call. Caller quota and total free bytes are intentionally distinct.
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut available, &mut total, &mut free) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((available, total.saturating_sub(free)))
}

fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

// Restrict each class to its exact SDK output type. File owns the handle,
// and all outputs are correctly aligned, initialized, fixed-size buffers.
macro_rules! info {
    ($file:expr,$class:ident,$ty:ty) => {{
        let mut out = <$ty>::default();
        // SAFETY: the class/type pair comes from a fixed call below. No
        // variable-length structure uses this macro. Errors are propagated.
        if unsafe {
            GetFileInformationByHandleEx(
                $file.as_raw_handle(),
                $class,
                std::ptr::addr_of_mut!(out).cast(),
                size_of::<$ty>() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        out
    }};
}

fn basic(file: &File) -> io::Result<FILE_BASIC_INFO> {
    Ok(info!(file, FileBasicInfo, FILE_BASIC_INFO))
}

fn has_alternate_stream(file: &File) -> io::Result<bool> {
    let mut buffer = vec![0u64; 8192];
    // SAFETY: the output is 8-byte aligned and 64 KiB long. Only the first
    // fixed 32-bit NextEntryOffset is needed to detect a second stream.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStreamInfo,
            buffer.as_mut_ptr().cast(),
            (buffer.len() * size_of::<u64>()) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(buffer[0] as u32 != 0)
}

fn hash(source: &File) -> io::Result<String> {
    let mut source = source.take(256 * 1024 * 1024 + 1);
    let mut hash = Sha256::new();
    let mut block = vec![0; 64 * 1024];
    loop {
        let n = source.read(&mut block)?;
        if n == 0 {
            break;
        }
        hash.update(&block[..n]);
    }
    if source.limit() == 0 {
        return Err(io::Error::other("file digest limit exceeded"));
    }
    Ok(hex(&hash.finalize()))
}

pub(super) fn file_hash(path: &Path) -> Result<String> {
    let file = open(path)?;
    if basic(&file)?.FileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0
    {
        return Err(incomplete("expected a local regular file"));
    }
    Ok(hash(&file)?)
}

fn entry(
    file: &File,
    metadata: FILE_BASIC_INFO,
    category: &str,
    relative: &str,
) -> io::Result<Entry> {
    let id = info!(file, FileIdInfo, FILE_ID_INFO);
    let standard = info!(file, FileStandardInfo, FILE_STANDARD_INFO);
    let mut flags = Vec::new();
    let sparse = metadata.FileAttributes & FILE_ATTRIBUTE_SPARSE_FILE != 0;
    let compressed = metadata.FileAttributes & FILE_ATTRIBUTE_COMPRESSED != 0;
    if sparse {
        flags.push("sparse".into());
    }
    if compressed {
        flags.push("compressed".into());
    }
    if standard.NumberOfLinks > 1 {
        flags.push(format!("links_{}", standard.NumberOfLinks));
    }
    if has_alternate_stream(file)? {
        flags.push("alternate_stream".into());
    }
    let bytes = if sparse || compressed {
        info!(file, FileCompressionInfo, FILE_COMPRESSION_INFO).CompressedFileSize
    } else {
        standard.AllocationSize
    };
    if bytes < 0 || standard.EndOfFile < 0 {
        return Err(io::Error::other("negative allocation"));
    }
    let sha256 = if standard.EndOfFile <= 256 * 1024 * 1024 {
        Some(hash(file)?)
    } else {
        flags.push("hash_limit".into());
        None
    };
    let end = basic(file)?;
    if metadata.LastWriteTime != end.LastWriteTime || metadata.ChangeTime != end.ChangeTime {
        return Err(io::Error::other("object changed during observation"));
    }
    Ok(Entry {
        category: category.into(),
        path: format!("{category}/{relative}"),
        identity: format!(
            "{:016x}-{}-{:016x}",
            id.VolumeSerialNumber,
            hex(&id.FileId.Identifier),
            metadata.CreationTime
        ),
        logical_bytes: Some(standard.EndOfFile as u64),
        allocated_bytes: Some(bytes as u64),
        modified_100ns: metadata.LastWriteTime.try_into().ok(),
        sha256,
        flags,
    })
}

fn issue(snapshot: &mut Snapshot, code: &str) {
    if !snapshot.issues.iter().any(|s| s == code) {
        snapshot.issues.push(code.into());
    }
}

fn visit(
    path: &Path,
    category: &str,
    relative: &str,
    snapshot: &mut Snapshot,
    depth: u8,
    remaining: &mut usize,
) {
    let mut walk = || -> io::Result<()> {
        if depth > 64 || *remaining == 0 {
            issue(snapshot, "object_or_depth_limit");
            return Ok(());
        }
        *remaining -= 1;
        let file = match open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound && depth == 0 => return Ok(()),
            Err(e) => return Err(e),
        };
        let metadata = basic(&file)?;
        if metadata.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            issue(snapshot, "reparse_point_not_followed");
            return Ok(());
        }
        if metadata.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            for child in path.read_dir()? {
                if *remaining == 0 {
                    issue(snapshot, "object_or_depth_limit");
                    break;
                }
                let child = child?;
                let name = child
                    .file_name()
                    .into_string()
                    .map_err(|_| io::Error::other("invalid UTF-16 filename"))?;
                let relative = if relative.is_empty() {
                    name
                } else {
                    format!("{relative}/{name}")
                };
                visit(
                    &child.path(),
                    category,
                    &relative,
                    snapshot,
                    depth + 1,
                    remaining,
                );
            }
        } else {
            let item = entry(&file, metadata, category, relative)?;
            if item.flags.iter().any(|s| s == "alternate_stream") {
                issue(snapshot, "alternate_stream_not_counted");
            }
            snapshot.entries.push(item);
        }
        Ok(())
    };
    if let Err(error) = walk() {
        issue(
            snapshot,
            match error.kind() {
                io::ErrorKind::PermissionDenied => "access_denied",
                io::ErrorKind::NotFound => "object_disappeared",
                _ => "file_observation_failed",
            },
        );
    }
}

impl SnapshotProvider for Paths {
    fn snapshot(&self, number: u8) -> Result<Snapshot> {
        let mut snapshot = Snapshot {
            number,
            utc: timestamp(),
            entries: Vec::new(),
            issues: Vec::new(),
            used_volume_bytes: capacity(&self.app)
                .or_else(|_| capacity(Path::new(r"C:\")))
                .ok()
                .map(|(_, used)| used),
        };
        let mut remaining = 8000;
        for (root, category, relative) in [
            (&self.app, "app", ""),
            (&self.profile, "profile", ""),
            (&self.shortcut, "shortcut", "Bloatmark Cedar.lnk"),
            (&self.startup, "startup", "Bloatmark Cedar Helper.lnk"),
        ] {
            if super::cedar::guard_path(root).is_err() {
                issue(&mut snapshot, "unsafe_root");
                continue;
            }
            visit(root, category, relative, &mut snapshot, 0, &mut remaining);
        }
        match registry::product_entries() {
            Ok(entries) => snapshot.entries.extend(entries),
            Err(_) => issue(&mut snapshot, "registry_read_failed"),
        }
        snapshot.entries.sort_by(|l, r| l.path.cmp(&r.path));
        snapshot.check()?;
        if snapshot.has_unresolved_links() {
            issue(&mut snapshot, "hard_link_outside_roots_or_unstable");
        }
        Ok(snapshot)
    }
}

/// Keep this read-only handle live until process creation finishes. Denying
/// write and delete sharing pins the checked file identity across launch.
pub(super) fn hold_approved(path: &Path, expected: &str) -> Result<File> {
    super::cedar::guard_path(path)?;
    let handle = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if basic(&handle)?.FileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)
        != 0
        || hash(&handle)? != expected
    {
        return Err(incomplete("source digest mismatch at launch"));
    }
    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn capture(path: &Path, n: u8) -> Snapshot {
        let mut s = Snapshot {
            number: n,
            utc: timestamp(),
            entries: Vec::new(),
            issues: Vec::new(),
            used_volume_bytes: None,
        };
        visit(path, "app", "", &mut s, 0, &mut 40);
        s
    }
    #[test]
    fn win32_allocation_links_unicode_and_renames() {
        let root = tempfile::tempdir_in(crate::test_target()).unwrap();
        let file = root.path().join("Пример β.txt");
        fs::write(&file, vec![1u8; 12345]).unwrap();
        let a = capture(root.path(), 0);
        let alternate = root.path().join("second");
        if let Err(error) = fs::hard_link(&file, &alternate) {
            if error.kind() == io::ErrorKind::PermissionDenied {
                eprintln!(
                    "SKIP hard-link creation denied by test sandbox. Re-run on an unrestricted NTFS target."
                );
                fs::rename(&file, root.path().join("renamed")).unwrap();
                let b = capture(root.path(), 1);
                assert_eq!(crate::diff(&a, &b).unwrap()[0].kind, "rename");
                return;
            }
            panic!("hard-link creation failed: {error}");
        }
        let b = capture(root.path(), 1);
        assert!(a.issues.is_empty() && b.issues.is_empty(), "{a:?} {b:?}");
        assert_eq!(a.entries.len(), 1);
        assert_eq!(b.entries.len(), 2);
        assert_eq!(a.entries[0].logical_bytes, Some(12345));
        assert_eq!(
            a.allocated(&["app"]).unwrap(),
            b.allocated(&["app"]).unwrap()
        );
        assert_eq!(
            a.entries[0].sha256.as_ref(),
            Some(&file_hash(&file).unwrap())
        );
        fs::rename(alternate, root.path().join("renamed")).unwrap();
        let c = capture(root.path(), 2);
        assert!(
            crate::diff(&b, &c)
                .unwrap()
                .iter()
                .any(|change| change.kind == "rename")
        );
        let outside = tempfile::tempdir_in(crate::test_target()).unwrap();
        fs::hard_link(&file, outside.path().join("unobserved")).unwrap();
        let d = capture(root.path(), 3);
        assert!(d.has_unresolved_links());
        assert!(d.allocated(&["app"]).is_err());
        assert!(
            crate::diff(&c, &d)
                .unwrap()
                .iter()
                .all(|change| change.attribution == "ambiguous")
        );
        assert!(capacity(root.path()).unwrap().0 > 0);
    }
    #[test]
    fn inaccessible_file_is_never_zero() {
        let root = tempfile::tempdir_in(crate::test_target()).unwrap();
        let path = root.path().join("locked");
        let _lock = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(path)
            .unwrap();
        let s = capture(root.path(), 0);
        assert!(!s.issues.is_empty());
        assert!(s.allocated(&["app"]).is_err());
    }
    #[test]
    fn win32_sparse_file_is_not_counted_as_full_length() {
        use windows_sys::Win32::System::{IO::DeviceIoControl, Ioctl::FSCTL_SET_SPARSE};
        let root = tempfile::tempdir_in(crate::test_target()).unwrap();
        let file = File::create_new(root.path().join("sparse.bin")).unwrap();
        let mut returned = 0;
        // SAFETY: local test file only. With no input data, FSCTL_SET_SPARSE
        // marks the file sparse. The output count is live until completion.
        let result = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_SET_SPARSE,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(result, 0, "{}", io::Error::last_os_error());
        file.set_len(4 * 1024 * 1024).unwrap();
        drop(file);
        let s = capture(root.path(), 0);
        assert!(s.issues.is_empty(), "{s:?}");
        assert_eq!(s.entries[0].logical_bytes, Some(4 * 1024 * 1024));
        assert!(s.entries[0].flags.iter().any(|f| f == "sparse"));
        assert!(s.allocated(&["app"]).unwrap() < 4 * 1024 * 1024);
    }

    #[test]
    fn win32_junction_does_not_escape_root() {
        use windows_sys::Win32::{
            Foundation::GENERIC_WRITE,
            System::{IO::DeviceIoControl, Ioctl::FSCTL_SET_REPARSE_POINT},
        };
        let dir = tempfile::tempdir_in(crate::test_target()).unwrap();
        let source = dir.path().join("source");
        let target = dir.path().join("not_part_of_snapshot");
        let link = source.join("junction");
        fs::create_dir_all(&link).unwrap();
        fs::create_dir(&target).unwrap();
        fs::write(target.join("outside"), b"must never be observed").unwrap();
        let resolved = target.canonicalize().unwrap();
        let conventional = resolved.to_str().unwrap().trim_start_matches(r"\\?\");
        let substitute = format!(r"\??\{conventional}")
            .encode_utf16()
            .collect::<Vec<_>>();
        let print = conventional.encode_utf16().collect::<Vec<_>>();
        let sub_bytes = (substitute.len() * 2) as u16;
        let print_bytes = (print.len() * 2) as u16;
        // REPARSE_DATA_BUFFER for IO_REPARSE_TAG_MOUNT_POINT. Both paths
        // resolve to a temporary directory owned by this test, never a user path.
        let mut buffer = 0xa0000003u32.to_le_bytes().to_vec();
        for word in [
            sub_bytes + print_bytes + 12,
            0,
            0,
            sub_bytes,
            sub_bytes + 2,
            print_bytes,
        ] {
            buffer.extend_from_slice(&word.to_le_bytes());
        }
        for word in substitute.into_iter().chain([0]).chain(print).chain([0]) {
            buffer.extend_from_slice(&word.to_le_bytes());
        }
        let file = OpenOptions::new()
            .access_mode(GENERIC_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(&link)
            .unwrap();
        let mut returned = 0;
        // SAFETY: initialized reparse data and a synchronous output counter.
        // DeviceIoControl targets only the newly created empty test directory.
        let rc = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                buffer.as_ptr().cast(),
                buffer.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if rc == 0 && io::Error::last_os_error().kind() == io::ErrorKind::PermissionDenied {
            eprintln!(
                "SKIP junction creation denied by test sandbox. Re-run on an unrestricted NTFS target."
            );
            return;
        }
        assert_ne!(rc, 0, "{}", io::Error::last_os_error());
        drop(file);
        let s = capture(&source, 0);
        fs::remove_dir(&link).unwrap();
        assert!(
            s.entries.is_empty() && s.issues.iter().any(|f| f == "reparse_point_not_followed"),
            "{s:?}"
        );
        assert_eq!(
            fs::read(target.join("outside")).unwrap(),
            b"must never be observed"
        );
    }
    #[test]
    fn ntfs_alternate_stream_marks_coverage() {
        let root = tempfile::tempdir_in(crate::test_target()).unwrap();
        fs::write(root.path().join("file"), b"plain").unwrap();
        fs::write(root.path().join("file:extra"), b"secondary").unwrap();
        let s = capture(root.path(), 0);
        assert!(
            s.issues.iter().any(|x| x == "alternate_stream_not_counted"),
            "{s:?}"
        );
    }
}
