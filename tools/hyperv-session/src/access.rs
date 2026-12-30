//! Short-lived GUI access for the single, local BmReader in this disposable
//! session. No account, token, privilege, registry or file security changes.
use crate::{
    files::Inputs,
    guard::{Identity, last, reader_sid, wide},
    protocol::{Marker, Result, Role},
    rights::{Dacl, Entry},
};
use windows_sys::Win32::{
    Foundation::HANDLE,
    Security::{
        DACL_SECURITY_INFORMATION, GetUserObjectSecurity, IsValidSecurityDescriptor,
        SetUserObjectSecurity,
    },
    Storage::FileSystem::{READ_CONTROL, WRITE_DAC},
    System::StationsAndDesktops::*,
    UI::WindowsAndMessaging::{
        WINSTA_ACCESSGLOBALATOMS, WINSTA_ENUMDESKTOPS, WINSTA_READATTRIBUTES,
    },
};

// Only the rights needed by this GUI workload. Reading and writing a DACL
// belongs exclusively to the operator's non-inheritable management handles.
const STATION_RIGHTS: u32 =
    (WINSTA_READATTRIBUTES | WINSTA_ACCESSGLOBALATOMS | WINSTA_ENUMDESKTOPS) as u32;
const DESKTOP_RIGHTS: u32 = DESKTOP_CREATEWINDOW
    | DESKTOP_CREATEMENU
    | DESKTOP_ENUMERATE
    | DESKTOP_READOBJECTS
    | DESKTOP_WRITEOBJECTS;

enum UserObject {
    Station(HANDLE),
    Desktop(HANDLE),
}

impl UserObject {
    fn station() -> Result<Self> {
        // SAFETY: OpenWindowStationW only sees this verified console session.
        // Fixed UTF-16 name, no handle inheritance, no switch or creation.
        let raw =
            unsafe { OpenWindowStationW(wide("WinSta0").as_ptr(), 0, READ_CONTROL | WRITE_DAC) };
        if raw.is_null() {
            return Err(last("open WinSta0 for temporary reader access"));
        }
        Ok(Self::Station(raw))
    }

    fn desktop() -> Result<Self> {
        // SAFETY: OpenDesktopW is confined to the current station. READ_CONTROL
        // and WRITE_DAC also require both desktop object rights on this handle.
        let raw = unsafe {
            OpenDesktopW(
                wide("Default").as_ptr(),
                0,
                0,
                READ_CONTROL | WRITE_DAC | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
            )
        };
        if raw.is_null() {
            return Err(last("open Default for temporary reader access"));
        }
        Ok(Self::Desktop(raw))
    }

    fn raw(&self) -> HANDLE {
        match self {
            Self::Station(h) | Self::Desktop(h) => *h,
        }
    }
}

impl Drop for UserObject {
    fn drop(&mut self) {
        // SAFETY: each handle came from the corresponding Open function.
        // No borrowed process station or thread desktop handle is closed.
        unsafe {
            match self {
                Self::Station(h) => {
                    CloseWindowStation(*h);
                }
                Self::Desktop(h) => {
                    CloseDesktop(*h);
                }
            }
        }
    }
}

trait ObjectAcl {
    fn read(&self) -> Result<Dacl>;
    fn write(&self, dacl: &Dacl) -> Result<()>;
}

impl ObjectAcl for UserObject {
    fn read(&self) -> Result<Dacl> {
        // An ACL has a 16-bit byte length. This also accommodates the
        // relative descriptor header and DWORD padding.
        let mut words = vec![0u32; (u16::MAX as usize + 20).div_ceil(4)];
        let mut bytes = 0;
        // SAFETY: a live user-object handle and a DWORD-aligned buffer of
        // the stated byte length. Request only the discretionary ACL.
        if unsafe {
            GetUserObjectSecurity(
                self.raw(),
                &DACL_SECURITY_INFORMATION,
                words.as_mut_ptr().cast(),
                size_of_val(words.as_slice()) as u32,
                &mut bytes,
            )
        } == 0
        {
            return Err(last("read interactive DACL"));
        }
        let count = (bytes as usize).div_ceil(4);
        let data = words.get(..count).ok_or("truncated interactive DACL")?;
        Dacl::parse(data)
    }

    fn write(&self, dacl: &Dacl) -> Result<()> {
        let mut words = dacl.encode()?;
        let descriptor = words.as_mut_ptr().cast();
        // SAFETY: a bounded, DWORD-aligned self-relative descriptor, holding
        // the same ordered ACEs except the one exact allow entry. No owner,
        // group, system ACL or other object is specified.
        unsafe {
            if IsValidSecurityDescriptor(descriptor) == 0 {
                return Err("invalid temporary interactive descriptor".into());
            }
            if SetUserObjectSecurity(self.raw(), &DACL_SECURITY_INFORMATION, descriptor) == 0 {
                return Err(last("apply interactive DACL"));
            }
        }
        Ok(())
    }
}

struct Lease<T: ObjectAcl> {
    object: T,
    added: Option<Entry>,
}

impl<T: ObjectAcl> Lease<T> {
    fn new(object: T) -> Self {
        Self {
            object,
            added: None,
        }
    }

    fn change(&self, before: &Dacl, after: &Dacl) -> Result<()> {
        // Re-read just before committing. Never write a stale saved snapshot.
        if &self.object.read()? != before {
            return Err("interactive ACL changed while planning".into());
        }
        self.object.write(after)
    }

    fn grant(&mut self, sid: &[u32], rights: u32) -> Result<()> {
        let before = self.object.read()?;
        let mut after = before.clone();
        if let Some(entry) = after.grant(sid, rights)? {
            self.change(&before, &after)?;
            self.added = Some(entry);
            if self.object.read()? != after {
                return Err("reader grant verification failed".into());
            }
        }
        Ok(())
    }

    fn release(&mut self) -> Result<()> {
        let Some(entry) = self.added.as_ref() else {
            return Ok(());
        };
        let before = self.object.read()?;
        let mut after = before.clone();
        if after.remove(entry)? {
            self.change(&before, &after)?;
            // Never remove a second identical ACE even if another writer
            // has added one. The write already consumed our single entry.
            self.added = None;
            if self.object.read()? != after {
                return Err("reader removal verification failed".into());
            }
        } else {
            self.added = None;
        }
        Ok(())
    }
}

impl<T: ObjectAcl> Drop for Lease<T> {
    fn drop(&mut self) {
        // Also runs when unwinding or when a transient error prevented the
        // explicit cleanup. Any explicit cleanup failure still fails the run.
        let _ = self.release();
    }
}

fn scoped(
    station: impl ObjectAcl,
    desktop: impl ObjectAcl,
    sid: &[u32],
    operation: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let mut station = Lease::new(station);
    let mut desktop = Lease::new(desktop);
    let result = station
        .grant(sid, STATION_RIGHTS)
        .and_then(|_| desktop.grant(sid, DESKTOP_RIGHTS))
        .and_then(|_| operation());
    let mut errors = Vec::new();
    // Both releases run even if a grant, the logon, or the first release fails.
    if let Err(e) = desktop.release() {
        errors.push(format!("Default cleanup failed: {e}"));
    }
    if let Err(e) = station.release() {
        errors.push(format!("WinSta0 cleanup failed: {e}"));
    }
    if errors.is_empty() {
        result.map_err(|e| format!("{e} (temporary GUI access released)"))
    } else {
        if let Err(e) = result {
            errors.insert(0, e);
        }
        Err(errors.join(" / "))
    }
}

/// Only the closure inside the checked grant may start a reader process.
pub struct ReaderAccess(String);

impl ReaderAccess {
    pub fn sid(&self) -> Result<&str> {
        if reader_sid()?.1 != self.0 {
            return Err("local reader SID changed".into());
        }
        Ok(&self.0)
    }
}

pub fn with_reader(
    identity: &Identity,
    marker: &Marker,
    inputs: &Inputs,
    operation: impl FnOnce(&ReaderAccess) -> Result<()>,
) -> Result<()> {
    if identity.role != Role::Operator {
        return Err("reader access requires BmOperator".into());
    }
    identity.check(marker)?;
    inputs.check_agent(marker)?;
    let (binary, text) = reader_sid()?;
    // Obtain both handles before either DACL is touched. The permissions
    // are scoped to this verified WinSta0/Default only, with no inheritance.
    let station = UserObject::station()?;
    let desktop = UserObject::desktop()?;
    scoped(station, desktop, &binary, || operation(&ReaderAccess(text)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    // No OS handles. Model a DACL containing one pre-existing allow entry
    // and inject errors at specific writes of the same production lease.
    const SID: &[u32] = &[0x0000_0201, 0x0500_0000, 21, 1001];
    fn original() -> Dacl {
        Dacl::parse(&[
            0x8004_0001,
            0,
            0,
            0,
            20,
            0x001c_0002,
            1,
            0x0014_0000,
            1,
            0x0000_0101,
            0x0500_0000,
            18,
        ])
        .unwrap()
    }

    struct Memory {
        acl: RefCell<Dacl>,
        writes: Cell<u32>,
        fail_on: u32,
    }

    impl Memory {
        fn new(fail_on: u32) -> Self {
            Self {
                acl: RefCell::new(original()),
                writes: Cell::new(0),
                fail_on,
            }
        }
        fn restored(&self) -> bool {
            *self.acl.borrow() == original()
        }
    }

    impl ObjectAcl for &Memory {
        fn read(&self) -> Result<Dacl> {
            Ok(self.acl.borrow().clone())
        }
        fn write(&self, dacl: &Dacl) -> Result<()> {
            let count = self.writes.get() + 1;
            self.writes.set(count);
            if self.fail_on == count {
                return Err("simulated ACL failure".into());
            }
            *self.acl.borrow_mut() = Dacl::parse(&dacl.encode()?)?;
            Ok(())
        }
    }

    #[test]
    fn exact_scope_has_no_acl_hook_clipboard_or_switch_permissions() {
        assert_eq!(STATION_RIGHTS, 0x23);
        assert_eq!(DESKTOP_RIGHTS, 0xc7);
        assert_eq!(
            (STATION_RIGHTS | DESKTOP_RIGHTS) & (READ_CONTROL | WRITE_DAC),
            0
        );
        assert_eq!(
            DESKTOP_RIGHTS
                & (DESKTOP_SWITCHDESKTOP
                    | DESKTOP_HOOKCONTROL
                    | DESKTOP_JOURNALRECORD
                    | DESKTOP_JOURNALPLAYBACK),
            0
        );
    }

    #[test]
    fn both_objects_restored_on_success_and_guest_error() {
        for failed in [false, true] {
            let (station, desktop) = (Memory::new(0), Memory::new(0));
            let result = scoped(&station, &desktop, SID, || {
                assert!(!station.restored() && !desktop.restored());
                if failed {
                    Err("simulated logon failure".into())
                } else {
                    Ok(())
                }
            });
            assert_eq!(result.is_err(), failed);
            assert!(station.restored() && desktop.restored());
            assert_eq!((station.writes.get(), desktop.writes.get()), (2, 2));
        }
    }

    #[test]
    fn partial_grant_rolls_back_without_logon() {
        let (station, desktop) = (Memory::new(0), Memory::new(1));
        let result = scoped(&station, &desktop, SID, || panic!("logon must not start"));
        assert!(result.is_err());
        assert!(station.restored() && desktop.restored());
        assert_eq!((station.writes.get(), desktop.writes.get()), (2, 1));
    }

    #[test]
    fn failed_release_blocks_success_and_drop_retries_only_pending_entry() {
        let (station, desktop) = (Memory::new(0), Memory::new(2));
        assert!(
            scoped(&station, &desktop, SID, || Ok(()))
                .unwrap_err()
                .contains("Default cleanup")
        );
        assert!(station.restored() && desktop.restored());
        assert_eq!((station.writes.get(), desktop.writes.get()), (2, 3));
    }

    #[test]
    fn preexisting_reader_permissions_never_written_or_revoked() {
        let (station, desktop) = (Memory::new(0), Memory::new(0));
        station.acl.borrow_mut().grant(SID, STATION_RIGHTS).unwrap();
        desktop.acl.borrow_mut().grant(SID, DESKTOP_RIGHTS).unwrap();
        scoped(&station, &desktop, SID, || Ok(())).unwrap();
        assert_eq!((station.writes.get(), desktop.writes.get()), (0, 0));
        assert!(!station.restored() && !desktop.restored());
    }

    #[test]
    fn unwind_restores_both_objects() {
        let (station, desktop) = (Memory::new(0), Memory::new(0));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scoped(&station, &desktop, SID, || panic!("synthetic unwind"))
        }));
        assert!(result.is_err());
        assert!(station.restored() && desktop.restored());
    }
}
