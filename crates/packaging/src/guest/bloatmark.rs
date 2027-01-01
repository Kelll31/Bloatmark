//! Fixed workload for the Bloatmark lab and alpha packages. The CLI writes the
//! project as the standard user. The verifier never fabricates a saved plan.
use super::{Package, Result, STUDIO_EXE, fail, portable, wait_for};
use crate::{Decision, Plan};
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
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

#[derive(Clone, Copy)]
enum Screen {
    Index,
    Studio,
}

impl Screen {
    fn title(self) -> &'static str {
        match self {
            Self::Index => "Bloatmark · Index",
            Self::Studio => "Bloatmark · Studio",
        }
    }

    fn matches(self, title: &[u16]) -> bool {
        title.iter().copied().eq(self.title().encode_utf16())
    }
}

struct Window {
    pid: u32,
    handle: HWND,
    screen: Screen,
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
    // Only the freshly launched child's intended visible screen can be selected.
    unsafe {
        if GetWindowThreadProcessId(hwnd, &mut pid) != 0
            && pid == window.pid
            && IsWindowVisible(hwnd) != 0
            && GetClientRect(hwnd, &mut bounds) != 0
            && bounds.right > bounds.left
            && bounds.bottom > bounds.top
        {
            let count = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
            if count > 0 && window.screen.matches(&title[..count as usize]) {
                window.handle = hwnd;
                return 0;
            }
        }
    }
    1
}

fn desktop(child: &mut Child, screen: Screen) -> Result<()> {
    let title = screen.title();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Err(fail(&format!(
                "{title} exited before it became visible ({status})"
            )));
        }
        if start.elapsed() >= Duration::from_secs(120) {
            return Err(fail(&format!(
                "no responsive {title} on the active desktop"
            )));
        }
        let mut window = Window {
            pid: child.id(),
            handle: std::ptr::null_mut(),
            screen,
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
                    return Err(fail(&format!("{title} failed to close normally")));
                }
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn pin_exe(path: &Path, approved: &str) -> Result<File> {
    portable::check_path(path)?;
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if portable::digest(&portable::read_local(path, portable::MAX_TOTAL)?) != approved {
        return Err(fail("installed executable changed before launch"));
    }
    Ok(file)
}

fn verify_study(demo: &Path) -> Result<()> {
    let [a, b] = bloatmark_core::pilot::seven_zip()
        .ok_or_else(|| fail("the guest has no verified 7-Zip data"))?;
    for (name, side) in [("v1.json", a), ("v2.json", b)] {
        if portable::read_local(&demo.join(name), 128 << 10)? != serde_json::to_vec_pretty(side)? {
            return Err(fail("unexpected version or measurement in the 7-Zip study"));
        }
    }
    if !portable::read_local(&demo.join("index.html"), 2 << 20)?.starts_with(b"<!doctype html>")
        || demo.join("demo.sqlite").try_exists()?
        || demo.join("plan.json").try_exists()?
    {
        return Err(fail("expected a standalone 7-Zip report"));
    }
    Ok(())
}

pub(super) fn launch(package: &Package, first: bool, reports: &Path) -> Result<()> {
    let exe = &package.fixture.exe();
    // For the full release, pin both reviewed images from the digest check
    // through the last UI exit. No path or command comes from the job.
    let _pins = match package.contents.release() {
        Some(release) => Some((
            pin_exe(exe, release.exe_sha256())?,
            pin_exe(Path::new(STUDIO_EXE), release.studio_sha256())?,
        )),
        None => None,
    };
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
    // Alpha 1 and the earlier lab CLIs only have the original demo, which
    // includes a plan. Newer CLIs keep packaging practice separate from the
    // measured pair, and `verify_study` refuses a plan next to it. A package
    // with a single executable does not say which generation it is.
    let original = match package.contents.release() {
        Some(release) => release.original_demo(),
        None => demo.join("plan.json").try_exists()?,
    };
    let demo = if !original {
        verify_study(&demo)?;
        let training = work.join(if first {
            "baseline-training"
        } else {
            "candidate-training"
        });
        cli(
            command(exe, &work)
                .args(["demo", "--fixture", "cedar", "--out"])
                .arg(&training),
            "packaging fixture",
        )?;
        training
    } else {
        demo
    };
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
    desktop(&mut child, Screen::Index)?;
    if package.fixture.desktop() {
        check_project(reports)?;
        let mut studio = command(Path::new(STUDIO_EXE), &work)
            .arg(work.join(SAVED))
            .spawn()?;
        desktop(&mut studio, Screen::Studio)?;
    }
    check_project(reports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn study_and_packaging_training_use_separate_outputs() {
        let dir = tempfile::tempdir().unwrap();
        let demo = dir.path();
        let [a, b] = bloatmark_core::pilot::seven_zip().expect("verified embedded pair");
        let row = |name: &str, side| {
            std::fs::write(demo.join(name), serde_json::to_vec_pretty(side).unwrap()).unwrap();
        };
        std::fs::write(demo.join("index.html"), "<!doctype html>").unwrap();
        row("v1.json", a);
        row("v2.json", a);
        assert!(verify_study(demo).is_err());
        row("v2.json", b);
        verify_study(demo).unwrap();
        std::fs::write(demo.join("plan.json"), ORIGINAL).unwrap();
        assert!(verify_study(demo).is_err());
    }

    #[test]
    fn only_the_requested_application_window_counts() {
        for (title, index, studio) in [
            ("Bloatmark · Index", true, false),
            ("Bloatmark · Studio", false, true),
            ("Bloatmark Studio", false, false),
            ("Bloatmark · Studio - error", false, false),
            ("Bloatmark · Home", false, false),
            ("", false, false),
        ] {
            let utf16: Vec<_> = title.encode_utf16().collect();
            assert_eq!(Screen::Index.matches(&utf16), index);
            assert_eq!(Screen::Studio.matches(&utf16), studio);
        }
    }

    #[test]
    fn approved_image_cannot_be_modified_during_launch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.bin");
        let original = b"reviewed fixture";
        std::fs::write(&path, original).unwrap();
        let digest = portable::digest(original);
        let lock = pin_exe(&path, &digest).unwrap();
        assert!(File::options().write(true).open(&path).is_err());
        drop(lock);
        std::fs::write(&path, b"other fixture").unwrap();
        assert!(pin_exe(&path, &digest).is_err());
    }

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
