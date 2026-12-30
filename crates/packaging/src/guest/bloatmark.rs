//! Fixed workload for the two Bloatmark lab packages. The CLI writes the
//! project as the standard user. The verifier never fabricates a saved plan.
use super::{Result, fail, portable, wait_for};
use crate::{Decision, Plan};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_CLOSE, WM_NULL,
};

const ORIGINAL: &[u8] = include_bytes!("../../../../tests/vectors/v1/examples/plan.json");
const ACTOR: &str = "verification";
const NOTE: &str = "Skip optional settings";
const SAVED: &str = "reviewed.json";
const DIGEST: &str = "reviewed.sha256";

fn profile() -> Result<PathBuf> {
    let path = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| fail("a local standard-user profile is required"))?
        .join("Bloatmark.Verification");
    portable::check_path(&path)?;
    Ok(path)
}

fn approved_copy(data: &[u8]) -> Result<()> {
    let actual = Plan::parse(data)?;
    let mut expected = Plan::parse(ORIGINAL)?;
    expected.decide("f03", Decision::Exclude, ACTOR, NOTE)?;
    let [decision] = actual.history.as_slice() else {
        return Err(fail("expected one recorded operator decision"));
    };
    // Only the validated UTC clock value is allowed to vary.
    expected.history[0].utc.clone_from(&decision.utc);
    if expected != actual || actual.lint().build_allowed {
        return Err(fail(
            "installed CLI did not save the requested synthetic plan",
        ));
    }
    Ok(())
}

pub(super) fn check_project(reports: &Path) -> Result<()> {
    let data = portable::read_local(&profile()?.join(SAVED), 128 << 10)?;
    approved_copy(&data)?;
    if portable::read_local(&reports.join(DIGEST), 64)? != portable::digest(&data).as_bytes() {
        return Err(fail("the saved plan changed after installation"));
    }
    Ok(())
}

fn command(exe: &Path, work: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(work)
        .args(["--lang", "en"])
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    cmd
}

fn cli(cmd: &mut Command, operation: &str) -> Result<()> {
    let mut child = cmd.spawn()?;
    let code = wait_for(&mut child, Duration::from_secs(120))?;
    if code != 0 {
        return Err(fail(&format!(
            "Bloatmark {operation} exited with code {code}"
        )));
    }
    Ok(())
}

struct Window {
    pid: u32,
    handle: HWND,
}

unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> i32 {
    // SAFETY: EnumWindows is synchronous. The owner supplies a unique
    // mutable Window for the duration of enumeration. No handle is retained
    // outside the normal launch/close sequence.
    let window = unsafe { &mut *(data as *mut Window) };
    let mut pid = 0;
    let mut title = [0u16; 128];
    let mut bounds = RECT::default();
    // SAFETY: hwnd is a borrowed top-level window and all outputs are writable.
    // Only the freshly launched child's visible Index can be selected.
    unsafe {
        if GetWindowThreadProcessId(hwnd, &mut pid) != 0
            && pid == window.pid
            && IsWindowVisible(hwnd) != 0
            && GetClientRect(hwnd, &mut bounds) != 0
            && bounds.right > bounds.left
            && bounds.bottom > bounds.top
        {
            let count = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
            if count > 0
                && title[..count as usize]
                    .iter()
                    .copied()
                    .eq("Bloatmark · Index".encode_utf16())
            {
                window.handle = hwnd;
                return 0;
            }
        }
    }
    1
}

fn index(child: &mut Child) -> Result<()> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Err(fail(&format!(
                "Index exited before it became visible ({status})"
            )));
        }
        if start.elapsed() >= Duration::from_secs(120) {
            return Err(fail("no responsive Bloatmark Index on the active desktop"));
        }
        let mut window = Window {
            pid: child.id(),
            handle: std::ptr::null_mut(),
        };
        // SAFETY: this synchronous call borrows window until it returns.
        unsafe { EnumWindows(Some(find), (&mut window as *mut Window) as LPARAM) };
        let hwnd = window.handle;
        if !hwnd.is_null() {
            let mut answer = 0usize;
            let mut pid = 0;
            // Keep the new window open through event-loop startup and only
            // request close if the same visible process still owns it.
            std::thread::sleep(Duration::from_millis(750));
            // SAFETY: WM_NULL has no pointers or state changes. A bounded
            // response and a second PID read precede the ordinary WM_CLOSE.
            let ready = unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid) != 0
                    && pid == child.id()
                    && IsWindowVisible(hwnd) != 0
                    && SendMessageTimeoutW(hwnd, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 3000, &mut answer)
                        != 0
                    && GetWindowThreadProcessId(hwnd, &mut pid) != 0
                    && pid == child.id()
            };
            if ready {
                // SAFETY: only the verified top-level window receives the
                // standard close request. Normal exit is verified separately.
                if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } == 0
                    || wait_for(child, Duration::from_secs(30))? != 0
                {
                    return Err(fail("Bloatmark Index failed to close normally"));
                }
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(super) fn launch(exe: &Path, first: bool, reports: &Path) -> Result<()> {
    let work = profile()?;
    if first {
        portable::new_dir(&work)?;
    } else {
        check_project(reports)?;
    }

    let demo = work.join(if first { "baseline" } else { "candidate" });
    cli(
        command(exe, &work).args(["demo", "--out"]).arg(&demo),
        "demo",
    )?;
    let plan = demo.join("plan.json");
    if Plan::load(&plan)? != Plan::parse(ORIGINAL)?
        || !portable::read_local(&demo.join("index.html"), 2 << 20)?.starts_with(b"<!doctype html>")
        || !portable::read_local(&demo.join("demo.sqlite"), 8 << 20)?
            .starts_with(b"SQLite format 3\0")
    {
        return Err(fail("installed CLI did not generate the expected demo"));
    }
    if first {
        let saved = work.join(SAVED);
        cli(
            command(exe, &work)
                .args(["plan", "decide"])
                .arg(&plan)
                .args(["f03", "exclude", "--actor", ACTOR, "--note", NOTE, "--out"])
                .arg(&saved),
            "plan decide",
        )?;
        let data = portable::read_local(&saved, 128 << 10)?;
        approved_copy(&data)?;
        portable::write_new(&reports.join(DIGEST), portable::digest(&data).as_bytes())?;
    } else {
        // Read the original plan with the upgraded CLI. Synthetic plans
        // intentionally return 6 from lint, and must remain unbuildable.
        let mut child = command(exe, &work)
            .args(["plan", "lint"])
            .arg(work.join(SAVED))
            .spawn()?;
        if wait_for(&mut child, Duration::from_secs(30))? != 6 {
            return Err(fail(
                "upgraded CLI did not recognize the synthetic-only project",
            ));
        }
    }
    let mut child = command(exe, &work).args(["index", "open"]).spawn()?;
    index(&mut child)?;
    check_project(reports)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_saved_copy_with_the_exact_recorded_decision_passes() {
        assert!(approved_copy(ORIGINAL).is_err());
        let mut p = Plan::parse(ORIGINAL).unwrap();
        p.decide("f03", Decision::Exclude, ACTOR, NOTE).unwrap();
        approved_copy(&serde_json::to_vec(&p).unwrap()).unwrap();
        p.history[0].actor = "somebody-else".into();
        assert!(approved_copy(&serde_json::to_vec(&p).unwrap()).is_err());
    }
}
