//! Starts an installed program the way a person does, and closes it again.
//!
//! The check itself runs as an administrator. Explorer starts programs with
//! the ordinary rights of the signed-in user, so it is asked to do that.
use super::super::report::{Note, NoteCode};
use crate::{Error, Result, names::fold};
use std::{
    collections::HashSet,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::Command,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, INVALID_HANDLE_VALUE, LPARAM, RECT, WAIT_OBJECT_0},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{
            GetExitCodeProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
            WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible, PostMessageW, WM_CLOSE,
    },
};
use windows_sys::core::BOOL;

const WINDOW_LIMIT: Duration = Duration::from_secs(60);
/// A program can start another one and leave.
const SUCCESSOR: Duration = Duration::from_secs(5);
/// A program that fails right after its window appeared is caught here.
const SETTLE: Duration = Duration::from_secs(5);
const CLOSE_LIMIT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(50);
/// Windows gives this class to message boxes and other dialogs.
const DIALOG: &str = "#32770";

/// A console program ends with this when its window is closed.
const CONSOLE_CLOSED: u32 = 0xC000_013A;

/// Errors of Windows such as access violations, a breakpoint, and the codes
/// of unhandled exceptions in .NET and C++. Other codes belong to the
/// program, and -1 is a usual one.
fn fault(code: u32) -> bool {
    code != CONSOLE_CLOSED
        && matches!(
            code,
            0xC000_0000..=0xCFFF_FFFF | 0x8000_0003 | 0xE043_4352 | 0xE06D_7363
        )
}

struct Process {
    pid: u32,
    handle: OwnedHandle,
    elevated: bool,
}

impl Process {
    /// Opens a process of one of these programs.
    fn open(pid: u32, programs: &HashSet<String>) -> Option<Self> {
        let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        let mut path = vec![0u16; 32_768];
        let mut length = path.len() as u32;
        // SAFETY: the handle goes into an owner that closes it, and the
        // buffer has the length that is passed with it.
        let handle = unsafe {
            let raw = OpenProcess(rights, 0, pid);
            if raw.is_null() {
                return None;
            }
            let handle = OwnedHandle::from_raw_handle(raw);
            let named = QueryFullProcessImageNameW(
                handle.as_raw_handle(),
                0,
                path.as_mut_ptr(),
                &mut length,
            );
            if named == 0 {
                return None;
            }
            handle
        };
        let path = fold(&String::from_utf16_lossy(&path[..length as usize]));
        programs.contains(&path).then(|| Self {
            pid,
            elevated: elevated(&handle),
            handle,
        })
    }

    fn exit_code(&self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: the handle is open and allows both questions.
        unsafe {
            let ended = WaitForSingleObject(self.handle.as_raw_handle(), 0) == WAIT_OBJECT_0;
            (ended && GetExitCodeProcess(self.handle.as_raw_handle(), &mut code) != 0)
                .then_some(code)
        }
    }

    fn running(&self) -> bool {
        // SAFETY: the handle is open and allows waiting.
        unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) != WAIT_OBJECT_0 }
    }
}

fn elevated(process: &OwnedHandle) -> bool {
    let mut raw = std::ptr::null_mut();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut written = 0;
    // SAFETY: the token goes into an owner that closes it, and the output is
    // one structure with its exact size.
    unsafe {
        if OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut raw) == 0 {
            return false;
        }
        let token = OwnedHandle::from_raw_handle(raw);
        let known = GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            std::ptr::from_mut(&mut elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut written,
        );
        known != 0 && elevation.TokenIsElevated != 0
    }
}

fn process_ids() -> Result<Vec<u32>> {
    let mut ids = vec![];
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: the snapshot goes into an owner that closes it, and the entry
    // carries its own size as Windows requires.
    unsafe {
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw == INVALID_HANDLE_VALUE {
            return Err(Error::Io(std::io::Error::last_os_error()));
        }
        let snapshot = OwnedHandle::from_raw_handle(raw);
        let mut more = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while more != 0 {
            ids.push(entry.th32ProcessID);
            more = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
    }
    Ok(ids)
}

/// Services have a session of their own, and nobody opens or closes them
/// like a program.
fn on_desktop(pid: u32) -> bool {
    let session = |pid| {
        let mut session = 0;
        // SAFETY: the output is one local number.
        let known = unsafe { ProcessIdToSessionId(pid, &mut session) };
        (known != 0).then_some(session)
    };
    session(pid).is_some() && session(pid) == session(std::process::id())
}

struct Window {
    handle: HWND,
    pid: u32,
    title: String,
    dialog: bool,
}

unsafe extern "system" fn collect(handle: HWND, list: LPARAM) -> BOOL {
    let mut pid = 0;
    let mut area = RECT::default();
    let mut title = [0u16; 256];
    let mut class = [0u16; 32];
    // SAFETY: `windows` passes its own list and waits for the enumeration.
    // All outputs are local and have the sizes that are passed with them.
    unsafe {
        if IsWindowVisible(handle) != 0
            && GetWindowRect(handle, &mut area) != 0
            && area.right > area.left
            && area.bottom > area.top
        {
            GetWindowThreadProcessId(handle, &mut pid);
            let length = GetWindowTextW(handle, title.as_mut_ptr(), title.len() as i32);
            let length = usize::try_from(length).unwrap_or(0);
            let named = GetClassNameW(handle, class.as_mut_ptr(), class.len() as i32);
            let named = usize::try_from(named).unwrap_or(0);
            (*(list as *mut Vec<Window>)).push(Window {
                handle,
                pid,
                title: String::from_utf16_lossy(&title[..length]),
                dialog: String::from_utf16_lossy(&class[..named]) == DIALOG,
            });
        }
    }
    1
}

/// Visible windows of these processes.
fn windows(processes: &[Process]) -> Vec<Window> {
    let mut all: Vec<Window> = vec![];
    // SAFETY: the list outlives the enumeration, which ends before it returns.
    unsafe { EnumWindows(Some(collect), std::ptr::from_mut(&mut all) as LPARAM) };
    all.retain(|window| processes.iter().any(|one| one.pid == window.pid));
    all
}

/// A started program with everything that it started from the same package.
pub(super) struct Running {
    programs: HashSet<String>,
    /// Without a window since before the start. One of them can show its
    /// window when the program is opened again.
    earlier: Vec<Process>,
    processes: Vec<Process>,
    /// What is being started, for the notes.
    name: String,
}

impl Running {
    fn new(name: &str, programs: &HashSet<String>) -> Self {
        Self {
            programs: programs.clone(),
            earlier: vec![],
            processes: vec![],
            name: name.to_owned(),
        }
    }

    fn all(&self) -> impl Iterator<Item = &Process> {
        self.earlier.iter().chain(&self.processes)
    }

    /// Processes of the package that are not known yet.
    fn fresh(&self) -> Result<Vec<Process>> {
        let known: HashSet<_> = self.all().map(|process| process.pid).collect();
        let new = process_ids()?.into_iter();
        let new = new.filter(|pid| !known.contains(pid) && on_desktop(*pid));
        Ok(new
            .filter_map(|pid| Process::open(pid, &self.programs))
            .collect())
    }

    fn refresh(&mut self) -> Result<()> {
        let fresh = self.fresh()?;
        self.processes.extend(fresh);
        self.adopt();
        Ok(())
    }

    /// Everything that runs without a window by now was not started here, so
    /// it is neither closed nor waited for.
    pub fn set_apart(&mut self) -> Result<()> {
        let fresh = self.fresh()?;
        self.earlier.extend(fresh);
        self.adopt();
        Ok(())
    }

    /// Takes over the processes that have shown a window.
    fn adopt(&mut self) {
        let shown: HashSet<_> = windows(&self.earlier).iter().map(|one| one.pid).collect();
        let shown = self
            .earlier
            .extract_if(.., |process| shown.contains(&process.pid));
        self.processes.extend(shown);
    }

    /// An error of one process counts even when others go on.
    fn crashed(&self) -> Option<Note> {
        let mut codes = self.all().filter_map(Process::exit_code);
        let code = codes.find(|code| fault(*code))?;
        let item = format!("{} (0x{code:08X})", self.name);
        Some(Note::new(NoteCode::Crashed, [item]))
    }

    fn alive(&self) -> bool {
        self.processes.iter().any(Process::running)
    }

    /// Why all processes ended.
    fn ended(&self) -> Note {
        let codes = self.processes.iter().filter_map(Process::exit_code);
        let codes: Vec<_> = codes.collect();
        let code = codes.iter().find(|code| **code != 0).unwrap_or(&0);
        if *code == 0 && self.earlier.iter().any(Process::running) {
            return Note::new(NoteCode::AlreadyRunning, [self.name.as_str()]);
        }
        let item = format!("{} ({})", self.name, code.cast_signed());
        Note::new(NoteCode::ExitedEarly, [item])
    }

    /// A dialog can be an error message, so a person has to look at it.
    /// `None` when no window is left.
    fn shown(&self) -> Option<Note> {
        let now = windows(&self.processes);
        let dialog = now.iter().find(|window| window.dialog);
        let code = match dialog.is_some() {
            true => NoteCode::DialogShown,
            false => NoteCode::WindowShown,
        };
        let window = dialog.or(now.first())?;
        let item = format!("{} — {}", self.name, window.title);
        Some(Note::new(code, [item]))
    }

    fn until_window(&mut self) -> Result<Note> {
        let start = Instant::now();
        let mut ended: Option<Instant> = None;
        let mut appeared = false;
        while start.elapsed() < WINDOW_LIMIT {
            self.refresh()?;
            if !windows(&self.processes).is_empty() {
                appeared = true;
                thread::sleep(SETTLE);
                self.refresh()?;
                // A picture shown during the start can be gone by now, and
                // the window of the program follows.
                if self.crashed().is_none()
                    && let Some(note) = self.shown()
                {
                    return Ok(note);
                }
            }
            if let Some(note) = self.crashed() {
                return Ok(note);
            }
            if self.processes.is_empty() || self.alive() {
                ended = None;
            } else if ended.get_or_insert_with(Instant::now).elapsed() >= SUCCESSOR {
                return Ok(self.ended());
            }
            thread::sleep(POLL);
        }
        let code = match self.processes.is_empty() {
            // A second copy can be gone before anyone sees it.
            true if self.earlier.iter().any(Process::running) => NoteCode::AlreadyRunning,
            true => NoteCode::NotStarted,
            false if appeared => NoteCode::WindowGone,
            false => NoteCode::NoWindow,
        };
        Ok(Note::new(code, [self.name.as_str()]))
    }

    /// Closes the windows, and ends what does not react. Tells about an
    /// error that came after the start.
    pub fn close(mut self) -> Result<Option<Note>> {
        let start = Instant::now();
        let mut asked = HashSet::new();
        while start.elapsed() < CLOSE_LIMIT {
            self.refresh()?;
            if !self.alive() {
                return Ok(self.crashed());
            }
            for window in windows(&self.processes) {
                if asked.insert(window.handle as usize) {
                    // SAFETY: a message without data to a window that may
                    // already be gone, which Windows reports as an error.
                    unsafe { PostMessageW(window.handle, WM_CLOSE, 0, 0) };
                }
            }
            thread::sleep(POLL);
        }
        let crashed = self.crashed();
        for process in self.processes.iter().filter(|p| p.running()) {
            // SAFETY: the handle belongs to a program of the package under
            // test, opened with the right to end it.
            unsafe { TerminateProcess(process.handle.as_raw_handle(), 1) };
        }
        let stopped = || Note::new(NoteCode::HadToStop, [self.name.as_str()]);
        Ok(Some(crashed.unwrap_or_else(stopped)))
    }

    pub fn still_open(&self) -> bool {
        self.alive()
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Opens a shortcut or a program and waits for its window. `programs` are
/// the folded paths of all programs of the package.
pub(super) fn start(path: &str, programs: &HashSet<String>) -> Result<(Running, Vec<Note>)> {
    let mut notes = vec![];
    let mut running = Running::new(path, programs);
    running.set_apart()?;
    if !running.processes.is_empty() {
        // The installer opened it, and its window is not the one to wait for.
        notes.extend(running.close()?);
        running = Running::new(path, programs);
        running.set_apart()?;
    }
    // Explorer passes the path to the running desktop and leaves. Its exit
    // code says nothing about the program.
    Command::new(r"C:\Windows\explorer.exe")
        .raw_arg(format!("\"{path}\""))
        .spawn()?;
    notes.push(running.until_window()?);
    if running.processes.iter().any(|process| process.elevated) {
        notes.push(Note::new(NoteCode::RanElevated, [path]));
    }
    Ok((running, notes))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_errors_of_windows_count_as_a_crash() {
        for code in [0xC000_0005, 0xC000_0409, 0xE043_4352, 0xE06D_7363] {
            assert!(super::fault(code), "{code:X}");
        }
        for code in [
            0,
            1,
            super::CONSOLE_CLOSED,
            u32::MAX,
            0xFFFF_FFFE,
            0x8000_4005,
        ] {
            assert!(!super::fault(code), "{code:X}");
        }
    }
}
