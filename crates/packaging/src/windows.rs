//! Windows Installer database access only. No installation sessions are opened.
use crate::native::Summary;
use crate::{Error, Inspection, Result, portable, project::Project};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows_sys::Win32::System::ApplicationInstallationAndServicing::*;

const PID_SUBJECT: u32 = 3;
const PID_AUTHOR: u32 = 4;

fn utf16(s: impl AsRef<OsStr>) -> Result<Vec<u16>> {
    let mut buffer: Vec<_> = s.as_ref().encode_wide().collect();
    if buffer.contains(&0) {
        return Err(Error::Invalid("NUL in MSI data".into()));
    }
    buffer.push(0);
    Ok(buffer)
}

pub(crate) fn check(code: u32, what: &str) -> Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(Error::Verification(format!(
            "{what} returned Windows Installer code {code}"
        )))
    }
}

// Handles are created, used and dropped synchronously on the calling thread.
// Database access and query failures become typed errors with raw MSI status.
pub(crate) struct Handle(pub(crate) MSIHANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the nonzero handle and is never cloned.
        unsafe {
            MsiCloseHandle(self.0);
        }
    }
}

impl Handle {
    pub(crate) fn open(path: &Path, change: bool) -> Result<Self> {
        let path = utf16(std::path::absolute(path)?)?;
        let mut handle = 0;
        let mode = if change {
            MSIDBOPEN_TRANSACT
        } else {
            MSIDBOPEN_READONLY
        };
        // SAFETY: path is a NUL-terminated buffer valid for the call. mode
        // is the MSI sentinel, and handle is an initialized output slot.
        check(
            unsafe { MsiOpenDatabaseW(path.as_ptr(), mode, &mut handle) },
            "open database",
        )?;
        Ok(Self(handle))
    }

    fn record(size: u32) -> Result<Self> {
        // SAFETY: size is the number of fields. A zero return owns no handle.
        let record = unsafe { MsiCreateRecord(size) };
        if record == 0 {
            return Err(Error::Verification("cannot allocate MSI record".into()));
        }
        Ok(Self(record))
    }

    fn set(&self, field: u32, s: &str) -> Result<()> {
        let s = utf16(s)?;
        // SAFETY: MSI copies the pointed-to value into this live record.
        check(
            unsafe { MsiRecordSetStringW(self.0, field, s.as_ptr()) },
            "bind record",
        )
    }

    pub(crate) fn view(&self, query: &str, param: Option<&Handle>) -> Result<Self> {
        let query = utf16(query)?;
        let mut view = 0;
        // SAFETY: query is constant application SQL (values are bound below).
        // The database and output slot remain alive through this call.
        check(
            unsafe { MsiDatabaseOpenViewW(self.0, query.as_ptr(), &mut view) },
            "open view",
        )?;
        let view = Self(view);
        // SAFETY: optional record is borrowed through execution. MSI accepts
        // zero when the SQL has no parameters. Closing the handle closes the view.
        check(
            unsafe { MsiViewExecute(view.0, param.map_or(0, |p| p.0)) },
            "execute view",
        )?;
        Ok(view)
    }

    fn property(&self, name: &str) -> Result<String> {
        let param = Self::record(1)?;
        param.set(1, name)?;
        let view = self.view(
            "SELECT `Value` FROM `Property` WHERE `Property` = ?",
            Some(&param),
        )?;
        let mut row = 0;
        // SAFETY: the live view is positioned once and owns no fetched row.
        check(unsafe { MsiViewFetch(view.0, &mut row) }, "fetch property")?;
        Self(row).text(1)
    }

    fn text(&self, field: u32) -> Result<String> {
        let mut data = [0u16; 1024];
        let mut len = data.len() as u32;
        // SAFETY: self is a live record. len is the UTF-16 capacity including
        // NUL. ERROR_MORE_DATA is rejected before slicing, and only short
        // names and identity fields are read.
        check(
            unsafe { MsiRecordGetStringW(self.0, field, data.as_mut_ptr(), &mut len) },
            "read text",
        )?;
        // For multi-byte code pages the reported length counts bytes, and the
        // unused tail is zero. No stored text contains a zero character.
        String::from_utf16(&data[..len as usize])
            .map(|text| text.trim_end_matches('\0').to_owned())
            .map_err(|_| Error::Verification("invalid UTF-16 text".into()))
    }

    /// Text property of the summary shown by Explorer.
    fn summary(&self, property: u32) -> Result<String> {
        let mut summary = 0;
        // SAFETY: self is a live read-only database. The path is not used and
        // zero updates request read access. The output slot is initialized.
        check(
            unsafe { MsiGetSummaryInformationW(self.0, std::ptr::null(), 0, &mut summary) },
            "open summary",
        )?;
        let summary = Self(summary);
        let mut data = [0u16; 1024];
        let mut len = data.len() as u32;
        let (mut kind, mut number) = (0, 0);
        let mut time = Default::default();
        // SAFETY: every output slot is initialized and outlives the call. len
        // is the UTF-16 capacity including NUL, and overflow is an error.
        check(
            unsafe {
                MsiSummaryInfoGetPropertyW(
                    summary.0,
                    property,
                    &mut kind,
                    &mut number,
                    &mut time,
                    data.as_mut_ptr(),
                    &mut len,
                )
            },
            "read summary",
        )?;
        Ok(String::from_utf16_lossy(&data[..len as usize]))
    }

    /// First column of every row, mapped to the second one.
    fn pairs(&self, query: &str) -> Result<BTreeMap<String, String>> {
        let view = self.view(query, None)?;
        let mut found = BTreeMap::new();
        loop {
            let mut row = 0;
            // SAFETY: the live view writes one newly owned record per call and
            // reports the end of its rows with a separate status.
            let code = unsafe { MsiViewFetch(view.0, &mut row) };
            if code == ERROR_NO_MORE_ITEMS {
                return Ok(found);
            }
            check(code, "fetch row")?;
            let row = Self(row);
            found.insert(row.text(1)?, row.text(2)?);
        }
    }

    fn assign(&self, property: &str, value: &str) -> Result<()> {
        let row = Self::record(2)?;
        row.set(1, property)?;
        row.set(2, value)?;
        let view = self.view("SELECT * FROM `Property`", None)?;
        // SAFETY: the view and two-column record are alive. Only the private
        // working copy is transacted. No SQL or commands come from the payload.
        check(
            unsafe { MsiViewModify(view.0, MSIMODIFY_ASSIGN, row.0) },
            "assign property",
        )?;
        drop(view);
        // SAFETY: self is an open transaction on the disposable database.
        check(unsafe { MsiDatabaseCommit(self.0) }, "commit working copy")
    }
}

/// Compare long names as Windows decodes them. A wrong code page would show
/// here as replaced letters before anything is installed.
fn check_names<'a>(
    db: &Handle,
    query: &str,
    expected: impl Iterator<Item = (&'a str, &'a str)>,
) -> Result<()> {
    let actual = db.pairs(query)?;
    for (id, name) in expected {
        let found = actual.get(id).and_then(|text| text.split('|').next_back());
        if found != Some(name) {
            return Err(Error::Verification(format!(
                "Windows Installer reads another name for {name}"
            )));
        }
    }
    Ok(())
}

/// The native backend writes its own summary, WiX follows other rules.
pub(crate) fn check_summary(path: &Path, project: &Project) -> Result<()> {
    let db = Handle::open(path, false)?;
    let expected = Summary::of(project);
    for (property, expected) in [
        (PID_SUBJECT, &expected.subject),
        (PID_AUTHOR, &expected.author),
    ] {
        if db.summary(property)? != *expected {
            return Err(Error::Verification(
                "Windows Installer disagrees on the package summary".into(),
            ));
        }
    }
    Ok(())
}

pub(crate) fn cross_check(path: &Path, info: &Inspection, project: &Project) -> Result<()> {
    let db = Handle::open(path, false)?;
    let mut identity = vec![
        ("ProductCode", info.product_code.as_str()),
        ("ProductVersion", &info.version),
        ("UpgradeCode", &info.upgrade_code),
        ("ProductName", project.display_name()),
        ("Manufacturer", project.manufacturer()),
    ];
    identity.extend(project.web_links());
    for (name, expected) in identity {
        if db.property(name)? != expected {
            return Err(Error::Verification(format!(
                "Windows Installer disagrees on {name}"
            )));
        }
    }
    check_names(
        &db,
        "SELECT `File`, `FileName` FROM `File`",
        project.files.iter().map(|f| (&*f.id, &*f.name)),
    )?;
    check_names(
        &db,
        "SELECT `Directory`, `DefaultDir` FROM `Directory`",
        project.directories.iter().map(|d| (&*d.id, &*d.name)),
    )?;
    let links = project.links();
    if !links.is_empty() {
        check_names(
            &db,
            "SELECT `Shortcut`, `Name` FROM `Shortcut`",
            links.iter().map(|link| (&*link.id, link.name)),
        )?;
        // Arguments are plain text and may contain the separator of names.
        let actual = db.pairs("SELECT `Shortcut`, `Arguments` FROM `Shortcut`")?;
        for link in &links {
            if actual.get(&link.id).map_or("", |text| text) != link.arguments {
                return Err(Error::Verification(format!(
                    "Windows Installer reads other arguments for {}",
                    link.name
                )));
            }
        }
    }
    check_icon(&db, project)
}

fn check_icon(db: &Handle, project: &Project) -> Result<()> {
    if let Some(expected) = project.product_icon() {
        let name = project.icon_name();
        if db.property("ARPPRODUCTICON")? != name {
            return Err(Error::Verification(
                "Windows Installer disagrees on the product icon".into(),
            ));
        }
        let param = Handle::record(1)?;
        param.set(1, name)?;
        let view = db.view("SELECT `Data` FROM `Icon` WHERE `Name` = ?", Some(&param))?;
        let mut row = 0;
        // SAFETY: the live read-only view writes one newly owned record handle.
        check(
            unsafe { MsiViewFetch(view.0, &mut row) },
            "fetch product icon",
        )?;
        let row = Handle(row);
        let mut bytes = vec![0u8; expected.len() + 1];
        let mut size = bytes.len() as u32;
        // SAFETY: the live row has one binary column. The buffer is writable
        // up to size bytes, with one extra byte to detect an oversized stream.
        check(
            unsafe { MsiRecordReadStream(row.0, 1, bytes.as_mut_ptr(), &mut size) },
            "read product icon",
        )?;
        if bytes.get(..size as usize) != Some(expected) {
            return Err(Error::Verification(
                "Windows Installer read a different icon".into(),
            ));
        }
    }
    Ok(())
}

pub(crate) fn mst(data: &[u8], out: &Path, property: &str, value: &str) -> Result<Vec<u8>> {
    let temp = tempfile::tempdir_in(out)?;
    let base = temp.path().join("base.msi");
    let changed = temp.path().join("changed.msi");
    let trial = temp.path().join("trial.msi");
    let file = temp.path().join("change.mst");
    let path = utf16(std::path::absolute(&file)?)?;
    for p in [&base, &changed, &trial] {
        portable::write_new(p, data)?;
    }
    Handle::open(&changed, true)?.assign(property, value)?;
    {
        let updated = Handle::open(&changed, false)?;
        let reference = Handle::open(&base, false)?;
        // SAFETY: both read-only MSI handles and the absolute UTF-16 path are
        // live. The first DB includes the delta. Both reserved arguments are 0.
        check(
            unsafe { MsiDatabaseGenerateTransformW(updated.0, reference.0, path.as_ptr(), 0, 0) },
            "generate transform",
        )?;
        let validation = MSITRANSFORM_VALIDATE_PRODUCT
            | MSITRANSFORM_VALIDATE_LANGUAGE
            | MSITRANSFORM_VALIDATE_PLATFORM
            | MSITRANSFORM_VALIDATE_UPDATEVERSION
            | MSITRANSFORM_VALIDATE_NEWEQUALBASEVERSION;
        // SAFETY: same ownership as generation. Suppress no application errors.
        check(
            unsafe {
                MsiCreateTransformSummaryInfoW(updated.0, reference.0, path.as_ptr(), 0, validation)
            },
            "write transform summary",
        )?;
    }
    {
        let db = Handle::open(&trial, true)?;
        // SAFETY: apply only to a third disposable byte copy, never the input.
        // Dropping db rolls back the transaction after the read-back.
        check(
            unsafe { MsiDatabaseApplyTransformW(db.0, path.as_ptr(), 0) },
            "apply test transform",
        )?;
        if db.property(property)? != value {
            return Err(Error::Verification(
                "transform did not reproduce the selected property".into(),
            ));
        }
    }
    portable::read_local(&file, 4 * 1024 * 1024)
}
