//! Two self-installing native fixtures. The interactive, disposable guest
//! check is shared by the installer, portable executable and MSI smoke tests.
use super::{guest_guard, registry, wide};
use crate::{LabError, Result, config::Purpose, incomplete, invalid, require_guest, unavailable};
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_Startup, IShellLinkW, KF_FLAG_DEFAULT,
    SHGetKnownFolderPath, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface};
use windows_sys::Win32::Foundation::{
    ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::COLOR_WINDOW;
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "Bloatmark.Cedar.Window";
const SAVE: i32 = 1001;
const PROJECT: &[u8] = b"Cedar project\r\n";

fn known_folder(id: &GUID) -> Result<PathBuf> {
    // SAFETY: the shell returns a task-allocator buffer. Copy UTF-16 while
    // valid and release before propagating even a conversion failure.
    let path = unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)
            .map_err(|_| unavailable("known folder unavailable"))?;
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        path
    }
    .map_err(|_| invalid("invalid known folder name"))?;
    let path = PathBuf::from(path);
    guard_path(&path)?;
    Ok(path)
}

pub(super) fn guard_path(path: &Path) -> Result<()> {
    use std::path::{Component, Prefix};
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(b'C'|b'c')))
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(unavailable("lab paths must be local and absolute on C:"));
    }
    for ancestor in path.ancestors() {
        match ancestor.symlink_metadata() {
            Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Err(incomplete("refusing a redirected Cedar root"));
            }
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err.into()),
            _ => (),
        }
    }
    Ok(())
}

pub(super) struct Paths {
    pub app: PathBuf,
    pub profile: PathBuf,
    pub shortcut: PathBuf,
    pub startup: PathBuf,
    pub state: PathBuf,
}
impl Paths {
    pub fn new() -> Result<Self> {
        let local = known_folder(&FOLDERID_LocalAppData)?;
        let paths = Self {
            app: local.join(r"Programs\Bloatmark.Cedar"),
            profile: local.join("Bloatmark.Cedar"),
            shortcut: known_folder(&FOLDERID_Programs)?.join("Bloatmark Cedar.lnk"),
            startup: known_folder(&FOLDERID_Startup)?.join("Bloatmark Cedar Helper.lnk"),
            state: local.join("BloatmarkLab"),
        };
        for path in [
            &paths.app,
            &paths.profile,
            &paths.shortcut,
            &paths.startup,
            &paths.state,
        ] {
            guard_path(path)?;
        }
        Ok(paths)
    }
    pub fn exe(&self) -> PathBuf {
        self.app.join("Cedar.exe")
    }
    pub fn project(&self) -> PathBuf {
        self.profile.join("project.txt")
    }
}

fn shortcut(path: &Path, exe: &Path, helper: bool) -> Result<()> {
    if path.try_exists()? {
        return Err(incomplete("Cedar shortcut already exists"));
    }
    let path = HSTRING::from(path.as_os_str());
    let exe = HSTRING::from(exe.as_os_str());
    // Isolate shell-link creation in a single-threaded apartment. All COM
    // interfaces drop before CoUninitialize. No script or shell is invoked.
    std::thread::spawn(move || {
        // SAFETY: this new thread has no apartment yet. All strings stay
        // live until the synchronous COM methods return.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|_| unavailable("shell link COM unavailable"))?;
            let result = (|| -> windows::core::Result<()> {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                link.SetPath(&exe)?;
                if helper {
                    link.SetArguments(&HSTRING::from("--helper"))?;
                }
                let persist: IPersistFile = link.cast()?;
                persist.Save(&path, true)
            })();
            CoUninitialize();
            result.map_err(|_| incomplete("Cedar shortcut creation failed"))
        }
    })
    .join()
    .map_err(|_| incomplete("shortcut worker failed"))?
}

fn allocate_file(path: &Path, mebibytes: usize) -> Result<()> {
    let mut file = File::create_new(path)?;
    let block = vec![0x5a; 64 * 1024];
    for _ in 0..mebibytes * 16 {
        file.write_all(&block)?;
    }
    file.sync_all()?;
    Ok(())
}

fn install(version: &str) -> Result<()> {
    let paths = Paths::new()?;
    if paths.app.try_exists()?
        || paths.profile.try_exists()?
        || paths.shortcut.try_exists()?
        || paths.startup.try_exists()?
        || !registry::product_entries()?.is_empty()
    {
        return Err(incomplete("expected clean Cedar roots"));
    }
    fs::create_dir_all(paths.app.parent().unwrap())?;
    fs::create_dir(&paths.app)?;
    let mut source = File::open(std::env::current_exe()?)?;
    let mut target = File::create_new(paths.exe())?;
    io::copy(&mut source, &mut target)?;
    target.sync_all()?;
    drop(target);
    registry::create_version(version)?;
    shortcut(&paths.shortcut, &paths.exe(), false)?;
    if version == "1.1.0" {
        allocate_file(&paths.app.join("cache.bin"), 16)?;
        allocate_file(&paths.app.join("leftover.bin"), 3)?;
        shortcut(&paths.startup, &paths.exe(), true)?;
    }
    Ok(())
}

fn uninstall(version: &str) -> Result<()> {
    let paths = Paths::new()?;
    let source = std::env::current_exe()?;
    if !paths.exe().is_file()
        || super::files::file_hash(&source)? != super::files::file_hash(&paths.exe())?
    {
        return Err(incomplete("Cedar application digest changed"));
    }
    registry::remove_version(version)?;
    if version == "1.1.0" {
        fs::remove_file(&paths.startup)?;
        fs::remove_file(paths.app.join("cache.bin"))?;
    }
    fs::remove_file(&paths.shortcut)?;
    fs::remove_file(paths.exe())?;
    if version == "1.0.0" {
        fs::remove_dir(&paths.app)?;
    }
    // Leave the user project, and the intentional 1.1 residue, intact.
    Ok(())
}

// Only the no-argument window uses these process exit codes. The installer
// and helper keep the lab's existing result codes. GUI processes do not
// always inherit stderr, so a stage must be identifiable from the code alone.
#[derive(Clone, Copy, Debug)]
#[repr(i32)]
enum Stage {
    Guest = 10,
    LocalAppData = 11,
    Profile = 12,
    CreateDirectory = 13,
    Preferences = 14,
    Memory = 15,
    Module = 16,
    RegisterClass = 17,
    Window = 18,
    Label = 19,
    SaveButton = 20,
    MessageLoop = 21,
    SaveProject = 22, // Diagnostic only. Saving does not close the window.
}

type WindowResult<T> = std::result::Result<T, (Stage, LabError)>;

impl Stage {
    fn check<T>(self, result: Result<T>) -> WindowResult<T> {
        result.map_err(|err| (self, err))
    }

    fn win32(self) -> (Self, LabError) {
        (self, io::Error::last_os_error().into())
    }

    fn report(self, err: &LabError, mut out: impl Write) {
        // Never format the source error. It may contain a private path.
        let os = match err {
            LabError::Io(err) => err.raw_os_error(),
            _ => None,
        };
        let _ = writeln!(
            out,
            "Cedar stage={self:?} code={} lab={} win32={os:?}",
            self as i32,
            err.code()
        );
    }
}

// A secondary logon can have an interactive desktop and a loaded profile
// without per-user Start Menu folders. Only the installer needs those.
fn window_profile() -> WindowResult<PathBuf> {
    let local = Stage::LocalAppData.check(known_folder(&FOLDERID_LocalAppData))?;
    let profile = Stage::Profile.check(profile_path(
        &local,
        std::env::var_os("LOCALAPPDATA").as_deref(),
    ))?;
    Stage::Profile.check(guard_path(&profile))?;
    Ok(profile)
}

fn profile_path(local: &Path, environment: Option<&std::ffi::OsStr>) -> Result<PathBuf> {
    if !environment.is_some_and(|path| path.eq_ignore_ascii_case(local.as_os_str())) {
        return Err(unavailable(
            "LocalAppData does not match the current profile",
        ));
    }
    Ok(local.join("Bloatmark.Cedar"))
}

fn create_default(file: &Path, contents: &[u8]) -> Result<()> {
    guard_path(file)?;
    match File::create_new(file) {
        Ok(mut out) => {
            out.write_all(contents)?;
            out.sync_all()?;
        }
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => (),
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

fn write_profile_file(name: &str, contents: &[u8], stage: Stage) -> WindowResult<()> {
    let profile = window_profile()?;
    fs::create_dir_all(&profile).map_err(|err| (Stage::CreateDirectory, err.into()))?;
    stage.check(create_default(&profile.join(name), contents))
}

fn title(version: &str, helper: bool) -> String {
    format!(
        "Bloatmark Cedar{} {version}",
        if helper { " Helper" } else { "" }
    )
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: dispatched on the owning UI thread. All handles are borrowed.
    // The callback never retains a pointer across dispatches.
    unsafe {
        match msg {
            WM_COMMAND if wparam & 0xffff == SAVE as usize => {
                match write_profile_file("project.txt", PROJECT, Stage::SaveProject) {
                    Ok(()) => {
                        SetWindowTextW(GetDlgItem(hwnd, SAVE), wide("Project saved").as_ptr());
                    }
                    Err((stage, err)) => stage.report(&err, io::stderr().lock()),
                }
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn window(version: &str, helper: bool) -> WindowResult<()> {
    if !helper {
        write_profile_file(
            "preferences.ini",
            b"[Editor]\r\nWrap=1\r\n",
            Stage::Preferences,
        )?;
    }
    let mib = if helper {
        4
    } else if version == "1.1.0" {
        72
    } else {
        48
    };
    let len = mib * 1024 * 1024;
    let mut memory = Vec::<u8>::new();
    memory
        .try_reserve_exact(len)
        .map_err(|_| (Stage::Memory, unavailable("Cedar memory unavailable")))?;
    memory.resize(len, 0);
    for offset in (0..memory.len()).step_by(4096) {
        memory[offset] = 0xa5;
    }
    std::hint::black_box(&memory);
    let class = wide(CLASS);
    let title = wide(&title(version, helper));
    // SAFETY: class and title stay alive for the message loop. The borrowed
    // module/cursor and system-color brush do not need to be destroyed.
    // Closing the top-level window destroys the child controls.
    unsafe {
        let instance = GetModuleHandleW(null());
        if instance.is_null() {
            return Err(Stage::Module.win32());
        }
        let registration = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_WINDOW as usize + 1) as _,
            ..Default::default()
        };
        if RegisterClassW(&registration) == 0 {
            return Err(Stage::RegisterClass.win32());
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            440,
            185,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err(Stage::Window.win32());
        }
        let caption = if helper {
            "Cedar helper opened at sign-in."
        } else {
            "Cedar    /    Local test document"
        };
        let label = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide(caption).as_ptr(),
            WS_VISIBLE | WS_CHILD,
            24,
            26,
            375,
            28,
            hwnd,
            null_mut(),
            instance,
            null(),
        );
        if label.is_null() {
            return Err(Stage::Label.win32());
        }
        if !helper {
            let button = CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide("Save test project").as_ptr(),
                WS_VISIBLE | WS_CHILD | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                24,
                72,
                200,
                40,
                hwnd,
                SAVE as usize as _,
                instance,
                null(),
            );
            if button.is_null() {
                return Err(Stage::SaveButton.win32());
            }
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
        let mut msg = MSG::default();
        loop {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result < 0 {
                return Err(Stage::MessageLoop.win32());
            }
            if result == 0 {
                break;
            }
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    std::hint::black_box(&memory);
    Ok(())
}

fn find(version: &str, helper: bool) -> Option<(u32, HWND)> {
    if !matches!(version, "1.0.0" | "1.1.0") {
        return None;
    }
    let mut pid = 0;
    // SAFETY: all handles are borrowed. Check class, exact title, visibility
    // and PID so unrelated foreground windows are never used as readiness.
    unsafe {
        let hwnd = FindWindowW(wide(CLASS).as_ptr(), wide(&title(version, helper)).as_ptr());
        if hwnd.is_null()
            || IsWindowVisible(hwnd) == 0
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
        {
            return None;
        }
        Some((pid, hwnd))
    }
}
fn button(pid: u32, version: &str) -> Option<HWND> {
    let (actual, hwnd) = find(version, false)?;
    if pid != actual {
        return None;
    }
    // SAFETY: GetDlgItem returns a borrowed child. Missing/disabled controls
    // are not readiness evidence.
    unsafe {
        let button = GetDlgItem(hwnd, SAVE);
        (!button.is_null() && IsWindowVisible(button) != 0 && IsWindowEnabled(button) != 0)
            .then_some(button)
    }
}
pub fn cedar_ready(pid: u32, version: &str) -> bool {
    button(pid, version).is_some()
}
fn project_pending(err: &LabError) -> bool {
    matches!(err, LabError::Io(err) if err.kind() == io::ErrorKind::NotFound
    || err.raw_os_error().is_some_and(|code| {
        matches!(code as u32, ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    }))
}

pub fn cedar_save(pid: u32, version: &str) -> Result<PathBuf> {
    require_guest()?;
    let file = window_profile()
        .map_err(|(_, err)| err)?
        .join("project.txt");
    guard_path(&file)?;
    let control =
        button(pid, version).ok_or_else(|| incomplete("Cedar Save button is not ready"))?;
    let mut result = 0;
    // SAFETY: one fixed control message without caller pointers. The button
    // calls sync_all on the UI thread, so allow a bounded slow flush even
    // when the thread has not pumped messages for several seconds.
    if unsafe {
        SendMessageTimeoutW(
            control,
            BM_CLICK,
            0,
            0,
            SMTO_ERRORONEXIT,
            45_000,
            &mut result,
        )
    } == 0
    {
        return Err(incomplete("Cedar Save failed or timed out"));
    }
    // Never click twice. Retry only transient access errors, never a
    // changed or redirected project, and re-check the path before each read.
    let start = Instant::now();
    loop {
        guard_path(&file)?;
        match crate::bytes(&file, 4096) {
            Ok(bytes) if bytes == PROJECT => return Ok(file),
            Ok(_) => return Err(incomplete("project contents changed")),
            Err(err) if project_pending(&err) => {
                if start.elapsed() >= Duration::from_secs(15) {
                    return Err(incomplete("Cedar project read timed out"));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(err) => return Err(err),
        }
    }
}

fn request_close(hwnd: HWND) -> Result<()> {
    // SAFETY: borrowed, PID-matched Cedar window. Post a normal WM_CLOSE,
    // leaving close handling to its own UI thread.
    if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
pub fn cedar_close(pid: u32, version: &str) -> Result<()> {
    require_guest()?;
    let (_, hwnd) = find(version, false)
        .filter(|(actual, _)| *actual == pid)
        .ok_or_else(|| incomplete("Cedar window is no longer available"))?;
    request_close(hwnd)
}

pub(super) fn close_helper(version: &str) -> Result<bool> {
    if let Some((_, hwnd)) = find(version, true) {
        request_close(hwnd)?;
        let start = Instant::now();
        while find(version, true).is_some() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        if find(version, true).is_some() {
            return Err(incomplete("helper did not close"));
        }
        Ok(true)
    } else {
        Ok(false)
    }
}

fn run(version: &str) -> Result<i32> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.is_empty() {
        let launched = Stage::Guest
            .check(require_guest())
            .and_then(|()| window(version, false));
        if let Err((stage, err)) = launched {
            stage.report(&err, io::stderr().lock());
            return Ok(stage as i32);
        }
        return Ok(0);
    }
    let guest = guest_guard(Some(Purpose::Measurement))?;
    let expected = if version == "1.1.0" {
        guest.marker.cedar_v2_sha256
    } else {
        guest.marker.cedar_v1_sha256
    };
    if expected.as_deref() != Some(&super::files::file_hash(&std::env::current_exe()?)?) {
        return Err(unavailable("unapproved Cedar executable"));
    }
    if args.len() != 1 {
        return Err(invalid("unexpected Cedar arguments"));
    }
    match args[0].to_str() {
        Some("--install") => install(version)?,
        Some("--request-reboot") => {
            install(version)?;
            return Ok(3010);
        }
        Some("--reject") => return Ok(42),
        Some("--uninstall") => uninstall(version)?,
        Some("--helper") if version == "1.1.0" => window(version, true).map_err(|(_, err)| err)?,
        _ => return Err(invalid("unsupported Cedar action")),
    }
    Ok(0)
}

pub fn cedar_main(version: &str) -> i32 {
    run(version).unwrap_or_else(|err| i32::from(err.code()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn only_a_matching_local_profile_is_used() {
        let local = Path::new(r"C:\Fixture\Local");
        let matches = OsStr::new(r"c:\fixture\LOCAL");
        assert_eq!(
            profile_path(local, Some(matches)).unwrap(),
            local.join("Bloatmark.Cedar")
        );
        assert!(profile_path(local, None).is_err());
        assert!(profile_path(local, Some(OsStr::new(r"C:\Different"))).is_err());
    }

    #[test]
    fn early_exit_does_not_log_private_error_text() {
        let mut output = Vec::new();
        Stage::Profile.report(&unavailable("private path"), &mut output);
        assert_eq!(output, b"Cedar stage=Profile code=12 lab=3 win32=None\n");
    }

    #[test]
    fn only_missing_or_locked_project_is_retryable() {
        for code in [2, 3, 32, 33] {
            assert!(project_pending(&io::Error::from_raw_os_error(code).into()));
        }
        assert!(!project_pending(&io::Error::from_raw_os_error(5).into()));
        assert!(!project_pending(&invalid("not a file")));
    }
}
