//! Use the interactive desktop inherited by the secondary logon service.
//! Never change desktop permissions, attach to another session or persist
//! display settings. These functions are reached only inside a verified VM.
use crate::{
    guard::{last, string},
    protocol::Result,
};
use windows_sys::Win32::{
    Foundation::HANDLE,
    Globalization::GetUserDefaultLocaleName,
    Graphics::Gdi::*,
    System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

fn name(handle: HANDLE) -> Result<String> {
    let mut buffer = [0u16; 128];
    let mut n = 0;
    // SAFETY: this is a borrowed desktop or station handle, with a writable
    // output buffer sized in bytes and live for the complete query.
    if handle.is_null()
        || unsafe {
            GetUserObjectInformationW(
                handle,
                UOI_NAME,
                buffer.as_mut_ptr().cast(),
                size_of_val(&buffer) as u32,
                &mut n,
            )
        } == 0
    {
        return Err(last("inspect interactive desktop"));
    }
    string(&buffer)
}

#[derive(Clone, Copy)]
pub struct Screen {
    width: i32,
    height: i32,
    dpi: u32,
}

impl Screen {
    pub fn sized(self) -> bool {
        (self.width, self.height) == (1920, 1080)
    }

    pub fn describe(self) -> String {
        format!(
            "WinSta0/Default en-US {}x{} at {} DPI",
            self.width, self.height, self.dpi
        )
    }
}

pub fn inspect() -> Result<Screen> {
    // SAFETY: process station and thread desktop are borrowed, the input
    // desktop is opened read/create-window only and always closed here.
    unsafe {
        if !name(GetProcessWindowStation())?.eq_ignore_ascii_case("WinSta0")
            || !name(GetThreadDesktop(GetCurrentThreadId()))?.eq_ignore_ascii_case("Default")
        {
            return Err("caller is outside WinSta0/Default".into());
        }
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS | DESKTOP_CREATEWINDOW);
        if desktop.is_null() {
            return Err(last("open interactive input desktop"));
        }
        let input = name(desktop);
        CloseDesktop(desktop);
        if !input?.eq_ignore_ascii_case("Default") {
            return Err("interactive input desktop is not active".into());
        }
        let mut locale = [0u16; 85];
        if GetUserDefaultLocaleName(locale.as_mut_ptr(), locale.len() as i32) == 0 {
            return Err(last("read account locale"));
        }
        if string(&locale)? != "en-US" {
            return Err("expected en-US account locale".into());
        }
        let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if previous.is_null() {
            return Err(last("inspect display DPI"));
        }
        let monitors = GetSystemMetrics(SM_CMONITORS);
        let screen = Screen {
            width: GetSystemMetrics(SM_CXSCREEN),
            height: GetSystemMetrics(SM_CYSCREEN),
            dpi: GetDpiForSystem(),
        };
        SetThreadDpiAwarenessContext(previous);
        if monitors != 1 || screen.width <= 0 || screen.height <= 0 || screen.dpi != 96 {
            return Err(format!(
                "expected one 96 DPI console, found {monitors} displays, {}",
                screen.describe()
            ));
        }
        Ok(screen)
    }
}

pub fn ready() -> Result<()> {
    let screen = inspect()?;
    if screen.sized() {
        Ok(())
    } else {
        Err(format!("expected 1920x1080, found {}", screen.describe()))
    }
}

pub fn temporary_mode() -> Result<()> {
    let mut found = false;
    for index in 0..4096 {
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        // SAFETY: null selects the only active display, no driver data is
        // requested, and the SDK structure includes its correct size.
        if unsafe { EnumDisplaySettingsW(std::ptr::null(), index, &mut mode) } == 0 {
            break;
        }
        if mode.dmPelsWidth == 1920 && mode.dmPelsHeight == 1080 && mode.dmBitsPerPel == 32 {
            found = true;
            break;
        }
    }
    if !found {
        return Err("1920x1080x32 mode not yet advertised".into());
    }
    let mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        dmFields: DM_PELSWIDTH | DM_PELSHEIGHT,
        dmPelsWidth: 1920,
        dmPelsHeight: 1080,
        ..Default::default()
    };
    // SAFETY: test the single supported size, then request a temporary
    // switch. No CDS_UPDATEREGISTRY, saved profile or fallback resolution.
    for flags in [CDS_TEST, 0] {
        let code = unsafe { ChangeDisplaySettingsW(&mode, flags) };
        if code != DISP_CHANGE_SUCCESSFUL {
            return Err(format!(
                "temporary video mode rejected (flags={flags}, code={code})"
            ));
        }
    }
    Ok(())
}
