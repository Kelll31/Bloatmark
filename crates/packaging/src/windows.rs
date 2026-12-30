//! Windows Installer database access only. No installation sessions are opened.
use crate::{Error, Inspection, Result, portable};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::System::ApplicationInstallationAndServicing::*;

fn utf16(s: impl AsRef<OsStr>) -> Result<Vec<u16>> {
    let mut buffer: Vec<_> = s.as_ref().encode_wide().collect();
    if buffer.contains(&0) {
        return Err(Error::Invalid("NUL in MSI data".into()));
    }
    buffer.push(0);
    Ok(buffer)
}

fn check(code: u32, what: &str) -> Result<()> {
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
struct Handle(MSIHANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the nonzero handle and is never cloned.
        unsafe {
            MsiCloseHandle(self.0);
        }
    }
}

impl Handle {
    fn open(path: &Path, change: bool) -> Result<Self> {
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

    fn view(&self, query: &str, param: Option<&Handle>) -> Result<Self> {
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
        let row = Self(row);
        let mut data = [0u16; 1024];
        let mut len = data.len() as u32;
        // SAFETY: len is the UTF-16 capacity including NUL. ERROR_MORE_DATA
        // is rejected before slicing. Only short identity fields are read.
        check(
            unsafe { MsiRecordGetStringW(row.0, 1, data.as_mut_ptr(), &mut len) },
            "read property",
        )?;
        String::from_utf16(&data[..len as usize])
            .map_err(|_| Error::Verification("invalid UTF-16 property".into()))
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

pub(crate) fn cross_check(path: &Path, info: &Inspection, icon: Option<&[u8]>) -> Result<()> {
    let db = Handle::open(path, false)?;
    for (name, expected) in [
        ("ProductCode", &info.product_code),
        ("ProductVersion", &info.version),
        ("UpgradeCode", &info.upgrade_code),
    ] {
        if db.property(name)? != *expected {
            return Err(Error::Verification(format!(
                "Windows Installer disagrees on {name}"
            )));
        }
    }
    if let Some(expected) = icon {
        if db.property("ARPPRODUCTICON")? != "Bloatmark.ico" {
            return Err(Error::Verification(
                "Windows Installer disagrees on the product icon".into(),
            ));
        }
        let view = db.view(
            "SELECT `Data` FROM `Icon` WHERE `Name` = 'Bloatmark.ico'",
            None,
        )?;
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
