//! Windows shell calls run on a private STA. The only elevated operation is
//! the reviewed, fixed controller selected with the two explicit UI actions.
use crate::control::{Issue, Result};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0},
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
    },
    UI::{
        Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL},
    },
};
fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
struct Apartment;
impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: this is a dedicated launcher worker thread.
        let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
        if hr < 0 {
            return Err(Issue::Windows(format!("COM {hr:#x}")));
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balanced with a successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() }
    }
}
fn execute(info: &mut SHELLEXECUTEINFOW) -> Result<()> {
    let _sta = Apartment::enter()?;
    // SAFETY: caller keeps all UTF-16 buffers alive for this synchronous call.
    if unsafe { ShellExecuteExW(info) } == 0 {
        // SAFETY: immediate read of the error on the same thread.
        let code = unsafe { GetLastError() };
        if code == ERROR_CANCELLED {
            return Err(Issue::Cancelled);
        }
        return Err(Issue::Windows(
            std::io::Error::from_raw_os_error(code as i32).to_string(),
        ));
    }
    Ok(())
}
pub fn open(path: &Path) -> Result<()> {
    let p = wide(path);
    let verb = wide("open");
    execute(&mut SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: p.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    })
}
pub fn elevate(exe: &Path, repo: &Path, args: &str, started: impl FnOnce()) -> Result<u32> {
    let file = wide(exe);
    let directory = wide(repo);
    let params = wide(args);
    let verb = wide("runas");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpDirectory: directory.as_ptr(),
        lpParameters: params.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    execute(&mut info)?;
    if info.hProcess.is_null() {
        return Err(Issue::Windows("No controller handle".into()));
    }
    // SAFETY: SEE_MASK_NOCLOSEPROCESS transfers the returned handle to us.
    let handle = unsafe { OwnedHandle::from_raw_handle(info.hProcess) };
    started();
    let mut exit = 0;
    // SAFETY: an owned handle is live until both operations finish.
    unsafe {
        if WaitForSingleObject(handle.as_raw_handle(), INFINITE) != WAIT_OBJECT_0
            || GetExitCodeProcess(handle.as_raw_handle(), &mut exit) == 0
        {
            return Err(Issue::Windows(std::io::Error::last_os_error().to_string()));
        }
    }
    Ok(exit)
}
