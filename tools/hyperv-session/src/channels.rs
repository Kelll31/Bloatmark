//! Eight single-use events carry no data, credentials, paths or commands.
//! Their names include the enrolled VM and the PID from the logon API.
//! The sole reader SID receives either wait or signal permission, never both.
use crate::{
    access::ReaderAccess,
    files::{ROOT, RUNNER, consume_credential},
    guard::{Identity, console, last, wide},
    protocol::{Marker, Result, Role},
};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, SECURITY_ATTRIBUTES},
    Storage::FileSystem::SYNCHRONIZE,
    System::Threading::*,
};

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Signal {
    Ready,
    Launch,
    Launched,
    Relaunch,
    Relaunched,
    Residue,
    Finished,
    Cancel,
}

const SIGNALS: [Signal; 8] = [
    Signal::Ready,
    Signal::Launch,
    Signal::Launched,
    Signal::Relaunch,
    Signal::Relaunched,
    Signal::Residue,
    Signal::Finished,
    Signal::Cancel,
];

pub const PAIRS: [(Signal, Signal); 3] = [
    (Signal::Launch, Signal::Launched),
    (Signal::Relaunch, Signal::Relaunched),
    (Signal::Residue, Signal::Finished),
];

impl Signal {
    fn reader_access(self) -> u32 {
        match self {
            Self::Ready | Self::Launched | Self::Relaunched | Self::Finished => EVENT_MODIFY_STATE,
            Self::Launch | Self::Relaunch | Self::Residue | Self::Cancel => SYNCHRONIZE,
        }
    }

    fn name(self, marker: &Marker, pid: u32) -> Vec<u16> {
        wide(&format!(
            r"Local\BloatmarkLab-{}-{pid}-{}",
            marker.vm_id, self as usize
        ))
    }
}

fn new_event(name: &[u16], reader: &str, access: u32) -> Result<OwnedHandle> {
    // A medium-integrity standard user may only signal its own replies.
    // These are private new events. No ACL on any existing object is changed.
    let sddl = wide(&format!(
        "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x{access:08x};;;{reader})S:(ML;;NW;;;ME)"
    ));
    let mut descriptor = null_mut();
    // SAFETY: the SID is the system-encoded local account. The security
    // descriptor is live until CreateEventW copies it and is then released.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
            return Err(last("build private signal descriptor"));
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        SetLastError(0);
        let raw = CreateEventW(&attributes, 1, 0, name.as_ptr());
        let code = GetLastError();
        LocalFree(descriptor);
        if raw.is_null() {
            return Err(format!("create private event (Win32 {code})"));
        }
        let event = OwnedHandle::from_raw_handle(raw);
        if code == ERROR_ALREADY_EXISTS {
            return Err("existing session event, refusing replay".into());
        }
        Ok(event)
    }
}

pub struct Events(Vec<OwnedHandle>);

impl Events {
    fn create(marker: &Marker, pid: u32, sid: &str) -> Result<Self> {
        SIGNALS
            .into_iter()
            .map(|event| new_event(&event.name(marker, pid), sid, event.reader_access()))
            .collect::<Result<_>>()
            .map(Self)
    }

    pub fn open(marker: &Marker) -> Result<Self> {
        SIGNALS
            .into_iter()
            .map(|event| {
                let name = event.name(marker, std::process::id());
                // SAFETY: a local NUL-terminated name; request one direction only.
                unsafe {
                    let raw = OpenEventW(event.reader_access(), 0, name.as_ptr());
                    if raw.is_null() {
                        Err(last("open operator signal"))
                    } else {
                        Ok(OwnedHandle::from_raw_handle(raw))
                    }
                }
            })
            .collect::<Result<_>>()
            .map(Self)
    }

    fn get(&self, signal: Signal) -> HANDLE {
        self.0[signal as usize].as_raw_handle()
    }

    pub fn send(&self, signal: Signal) -> Result<()> {
        // SAFETY: handles are held until the whole protocol terminates.
        if unsafe { SetEvent(self.get(signal)) } == 0 {
            return Err(last("send session signal"));
        }
        Ok(())
    }

    pub fn requested(&self, signal: Signal) -> Result<bool> {
        let handles = [self.get(Signal::Cancel), self.get(signal)];
        // SAFETY: valid borrowed event handles in priority order, cancellation first.
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 250) } {
            WAIT_OBJECT_0 => Err("operator ended the verification session".into()),
            1 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(last("wait for stage authorization")),
        }
    }
}

pub struct Worker {
    process: OwnedHandle,
    pub pid: u32,
    pub events: Events,
}

impl Worker {
    pub fn start(identity: &Identity, marker: &Marker, access: &ReaderAccess) -> Result<Self> {
        if identity.role != Role::Operator {
            return Err("only BmOperator may start a reader".into());
        }
        let sid = access.sid()?;
        let exe = wide(RUNNER);
        let mut command = wide(&format!("\"{RUNNER}\""));
        let username = wide(Role::Reader.name());
        let domain = wide(".");
        let root = wide(ROOT);
        // Inherit precisely the checked WinSta0/Default. The temporary
        // account-specific access is already in place before logon.
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut result = PROCESS_INFORMATION::default();
        let credential = consume_credential()?;
        // SAFETY: each UTF-16 argument is NUL-terminated. lpCommandLine is
        // writable. LOGON_WITH_PROFILE and a null environment request the
        // local reader's environment. No handles or password are passed on.
        let ok = unsafe {
            CreateProcessWithLogonW(
                username.as_ptr(),
                domain.as_ptr(),
                credential.as_ptr(),
                LOGON_WITH_PROFILE,
                exe.as_ptr(),
                command.as_mut_ptr(),
                CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                null(),
                root.as_ptr(),
                &startup,
                &mut result,
            )
        };
        let error = if ok == 0 {
            Some(last("start interactive standard reader"))
        } else {
            None
        };
        drop(credential);
        if let Some(reason) = error {
            return Err(reason);
        }
        // SAFETY: both owned handles are returned by a successful logon.
        let process = unsafe {
            drop(OwnedHandle::from_raw_handle(result.hThread));
            OwnedHandle::from_raw_handle(result.hProcess)
        };
        let pid = result.dwProcessId;
        if console(pid)? != identity.session {
            return Err("reader opened a different session".into());
        }
        let events = Events::create(marker, pid, sid)?;
        Ok(Self {
            process,
            pid,
            events,
        })
    }

    pub fn exit(&self, millis: u32) -> Result<Option<u32>> {
        // SAFETY: live child handle. Read the exit status only after it signals.
        unsafe {
            match WaitForSingleObject(self.process.as_raw_handle(), millis) {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 => {
                    let mut status = 0;
                    if GetExitCodeProcess(self.process.as_raw_handle(), &mut status) == 0 {
                        return Err(last("read worker exit"));
                    }
                    Ok(Some(status))
                }
                _ => Err(last("wait for reader exit")),
            }
        }
    }

    pub fn replied(&self, signal: Signal) -> Result<bool> {
        let handles = [self.events.get(signal), self.process.as_raw_handle()];
        // SAFETY: if both handles signal at residue, observe the reply first
        // and check the successful worker exit separately before publication.
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 250) } {
            WAIT_OBJECT_0 => Ok(true),
            1 => Err(format!(
                "reader exited before replying (status {:?}), see reports/reader.jsonl",
                self.exit(0)?
            )),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(last("wait for standard reader")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_way_medium_integrity_signals() {
        for (start, done) in PAIRS {
            assert_eq!(start.reader_access(), SYNCHRONIZE);
            assert_eq!(done.reader_access(), EVENT_MODIFY_STATE);
        }
        assert_eq!(Signal::Cancel.reader_access(), SYNCHRONIZE);
        assert_eq!(Signal::Ready.reader_access(), EVENT_MODIFY_STATE);
        for (i, event) in SIGNALS.iter().enumerate() {
            assert_eq!(*event as usize, i);
        }
    }
}
