//! All paths are constants or fixed stage names. Open existing input files
//! without following a reparse point and deny mutation until the stage ends.
use crate::protocol::{Job, Kind, Marker, Result, Role, credential};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions, symlink_metadata};
use std::io::{self, Read, Write};
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, LocalFree},
    Security::{
        self as sec,
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
    },
    Storage::FileSystem::*,
};
use zeroize::Zeroizing;

pub const ROOT: &str = r"C:\ProgramData\BloatmarkLab";
pub const RUNNER: &str = r"C:\ProgramData\BloatmarkLab\bloatmark-lab-session.exe";
pub const AGENT: &str = r"C:\ProgramData\BloatmarkLab\bloatmark-verify-guest.exe";
pub const VERIFY: &str = r"C:\ProgramData\BloatmarkLab\verification";
pub const LOGS: &str = r"C:\ProgramData\BloatmarkLab\verification\logs";
pub const REPORTS: &str = r"C:\ProgramData\BloatmarkLab\verification\reports";
const SECRET: &str = r"C:\ProgramData\BloatmarkLab\reader.txt";

pub fn output(role: Role) -> &'static Path {
    Path::new(match role {
        Role::Operator => LOGS,
        Role::Reader => REPORTS,
    })
}

pub fn io_error(label: &str) -> impl FnOnce(io::Error) -> String + '_ {
    move |err| format!("{label} ({err})")
}

pub fn directory(path: &Path) -> Result<()> {
    for parent in path.ancestors() {
        let meta = symlink_metadata(parent).map_err(io_error("cannot inspect local directory"))?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("untrusted directory component".into());
        }
    }
    Ok(())
}

pub fn absent(path: &Path) -> Result<()> {
    match symlink_metadata(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(format!("expected unused guest path {}", path.display())),
    }
}

fn regular(file: &File) -> Result<()> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live file handle and local buffer outlive the Win32 call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || info.nNumberOfLinks != 1
    {
        return Err("expected a single regular guest file".into());
    }
    Ok(())
}

fn private(file: &File, inherited_ok: bool) -> Result<()> {
    let mut descriptor = null_mut();
    let mut acl = null_mut();
    // SAFETY: GetSecurityInfo returns a local allocation and an interior ACL.
    // Read only ordinary allow entries in that allocation before LocalFree.
    let trusted = unsafe {
        let code = GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            sec::DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor,
        );
        if code != 0 {
            return Err(format!("private ACL unavailable (Win32 {code})"));
        }
        let mut admin = false;
        let mut system = false;
        let allowed = !acl.is_null()
            && sec::IsValidAcl(acl) != 0
            && (*acl).AceCount == 2
            && (0..2).all(|i| {
                let mut raw = null_mut();
                if sec::GetAce(acl, i, &mut raw) == 0 || raw.is_null() {
                    return false;
                }
                let header = &*raw.cast::<sec::ACE_HEADER>();
                if header.AceType != 0
                    || usize::from(header.AceSize) < size_of::<sec::ACCESS_ALLOWED_ACE>()
                    || (!inherited_ok && u32::from(header.AceFlags) & sec::INHERITED_ACE != 0)
                    || u32::from(header.AceFlags) & sec::INHERIT_ONLY_ACE != 0
                {
                    return false;
                }
                let ace = raw.cast::<sec::ACCESS_ALLOWED_ACE>();
                let sid = std::ptr::addr_of_mut!((*ace).SidStart).cast();
                if (*ace).Mask & FILE_ALL_ACCESS != FILE_ALL_ACCESS || sec::IsValidSid(sid) == 0 {
                    return false;
                }
                if sec::IsWellKnownSid(sid, sec::WinBuiltinAdministratorsSid) != 0 {
                    admin = true;
                } else if sec::IsWellKnownSid(sid, sec::WinLocalSystemSid) != 0 {
                    system = true;
                } else {
                    return false;
                }
                true
            });
        LocalFree(descriptor);
        allowed && admin && system
    };
    if !trusted {
        return Err("expected private SYSTEM and Administrators full-control ACL".into());
    }
    Ok(())
}

pub fn private_logs() -> Result<()> {
    directory(Path::new(LOGS))?;
    let dir = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(LOGS)
        .map_err(io_error("open private logs"))?;
    private(&dir, false)
}

pub fn create(path: &Path) -> Result<File> {
    let parent = path.parent().ok_or("missing output directory")?;
    directory(parent)?;
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(io_error("cannot create fresh session output"))?;
    regular(&file)?;
    if parent == Path::new(LOGS) {
        private(&file, true)?;
    }
    Ok(file)
}

pub fn commit_summary(json: &[u8]) -> Result<()> {
    private_logs()?;
    let dir = Path::new(LOGS);
    let from = dir.join("session.pending");
    let to = dir.join("session.json");
    absent(&to)?;
    let mut file = create(&from)?;
    file.write_all(json)
        .and_then(|_| file.sync_all())
        .map_err(io_error("flush summary"))?;
    drop(file);
    let from = crate::guard::wide(from.to_str().ok_or("invalid summary path")?);
    let to = crate::guard::wide(to.to_str().ok_or("invalid summary path")?);
    // SAFETY: owned NUL-terminated constant paths. No replacement flag.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(crate::guard::last("commit session summary"));
    }
    Ok(())
}

pub struct Pin(File);

impl Pin {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        directory(path.parent().ok_or("invalid file root")?)?;
        let file = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|e| format!("open {} ({e})", path.display()))?;
        regular(&file)?;
        Ok(Self(file))
    }

    pub fn bytes(&self, max: u64) -> Result<Vec<u8>> {
        let mut bytes = vec![];
        (&self.0)
            .take(max + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error("read pinned file"))?;
        if bytes.len() as u64 > max {
            return Err("guest file exceeds size limit".into());
        }
        Ok(bytes)
    }

    fn verify(&self, digest: &str, max: u64) -> Result<()> {
        use std::io::Seek;
        let mut input = &self.0;
        input.rewind().map_err(io_error("rewind input"))?;
        let mut h = Sha256::new();
        let mut buffer = [0; 65536];
        let mut size = 0u64;
        loop {
            let n = input
                .read(&mut buffer)
                .map_err(io_error("hash guest input"))?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if size > max {
                return Err("guest artifact exceeds size limit".into());
            }
            h.update(&buffer[..n]);
        }
        use std::fmt::Write as _;
        let mut actual = String::with_capacity(64);
        for b in h.finalize() {
            write!(&mut actual, "{b:02x}").expect("writing to a String");
        }
        if size == 0 || actual != digest {
            return Err("guest input differs from approved SHA-256".into());
        }
        Ok(())
    }
}

pub struct Enrollment {
    pub marker: Marker,
    _marker_file: Pin,
    _runner: Pin,
}

impl Enrollment {
    pub fn open() -> Result<Self> {
        let actual = std::env::current_exe().map_err(io_error("locate session executable"))?;
        if !actual
            .to_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(RUNNER))
        {
            return Err("runner requires its fixed guest installation path".into());
        }
        let file = Pin::open(Path::new(ROOT).join("guest.toml"))?;
        let marker = Marker::parse(&file.bytes(65536)?)?;
        Ok(Self {
            marker,
            _marker_file: file,
            _runner: Pin::open(RUNNER)?,
        })
    }
}

pub struct Inputs {
    pub job: Job,
    pub kind: Kind,
    agent: Pin,
    _pins: Vec<Pin>,
}

impl Inputs {
    pub fn open(marker: &Marker) -> Result<Self> {
        let kind_pin = Pin::open(Path::new(ROOT).join("kind.txt"))?;
        let kind = Kind::read(&kind_pin.bytes(32)?)?;
        let dir = Path::new(VERIFY);
        let job_pin = Pin::open(dir.join("job.json"))?;
        let job = Job::parse(kind, &job_pin.bytes(4096)?)?;
        let mut pins = vec![kind_pin, job_pin];
        for (name, hash) in [
            ("baseline.msi", &job.baseline_sha256),
            ("candidate.msi", &job.candidate_sha256),
        ] {
            let pin = Pin::open(dir.join(name))?;
            pin.verify(hash, 1024 * 1024 * 1024)
                .map_err(|e| format!("{name}: {e}"))?;
            pins.push(pin);
        }
        let result = Self {
            job,
            kind,
            agent: Pin::open(AGENT)?,
            _pins: pins,
        };
        result.check_agent(marker)?;
        Ok(result)
    }

    pub fn check_agent(&self, marker: &Marker) -> Result<()> {
        self.agent
            .verify(&marker.agent_sha256, 256 * 1024 * 1024)
            .map_err(|e| format!("verifier: {e}"))
    }
}

/// Read into fixed-size, wiped buffers. Do not copy the password into a
/// String, log, process command, environment variable, or IPC object.
pub fn consume_credential() -> Result<Zeroizing<[u16; 46]>> {
    directory(Path::new(ROOT))?;
    let mut file = OpenOptions::new()
        .access_mode(GENERIC_READ | DELETE)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(SECRET)
        .map_err(io_error("cannot acquire private credential"))?;
    regular(&file)?;
    private(&file, false)?;
    let size = file
        .metadata()
        .map_err(io_error("inspect credential"))?
        .len();
    if size > 47 {
        return Err("invalid one-use reader credential size".into());
    }
    let mut bytes = Zeroizing::new([0u8; 47]);
    let raw = &mut bytes[..size as usize];
    file.read_exact(raw)
        .map_err(io_error("read one-use credential"))?;
    let line = credential(raw)?;
    let mut utf16 = Zeroizing::new([0u16; 46]);
    for (out, b) in utf16.iter_mut().zip(line) {
        *out = u16::from(*b);
    }
    // SAFETY: delete only this validated, exclusively open guest file via
    // its original handle. The protected buffer is consumed exactly once.
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            std::ptr::from_ref(&info).cast(),
            size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(crate::guard::last("dispose of one-use reader credential"));
    }
    drop(file);
    absent(Path::new(SECRET))?;
    Ok(utf16)
}

pub fn report_path(name: &str) -> PathBuf {
    Path::new(REPORTS).join(name)
}
