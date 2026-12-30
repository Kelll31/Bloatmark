//! Windows administration uses in-box Hyper-V, Storage and DISM tools.
//! The caller supplies a closed set of operations. No user-specified commands
//! or guest data are evaluated. Secrets travel on a private anonymous pipe.
use crate::{Result, ensure};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SYSTEM: &str = r"C:\Windows\System32";
const PRELUDE: &str = r#"
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$WarningPreference='SilentlyContinue'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$env:COMPUTERNAME=[Environment]::MachineName
"#;

pub(crate) fn path_text(path: &Path) -> Result<&str> {
    let v = path.to_str().ok_or("non-UTF8 path")?;
    ensure(!v.contains(['\n', '\r', '\0']), "invalid path")?;
    Ok(v)
}
pub(crate) fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}
pub(crate) fn q(path: &Path) -> Result<String> {
    Ok(quote(path_text(path)?))
}
pub(crate) fn win(exe: &str) -> Command {
    let mut c = Command::new(Path::new(SYSTEM).join(exe));
    c.current_dir(SYSTEM)
        .env(
            "PATH",
            r"C:\Windows\System32;C:\Windows;C:\Windows\System32\WindowsPowerShell\v1.0",
        )
        .env(
            "PSModulePath",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\Modules",
        );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}
pub(crate) fn native(exe: &str, args: &[&str]) -> Result<()> {
    let output = win(exe).args(args).output()?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout);
        let tail = text.lines().rev().take(6).collect::<Vec<_>>();
        return Err(format!(
            "{exe} returned {}. {tail:?}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}
pub(crate) fn cmd(script: &str) -> Result<String> {
    powershell(script, None, Duration::from_secs(240))
}
pub(crate) fn powershell(script: &str, input: Option<&str>, limit: Duration) -> Result<String> {
    let mut child = win(r"WindowsPowerShell\v1.0\powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("{PRELUDE}\n{script}"))
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(line) = input {
        writeln!(child.stdin.take().ok_or("missing secret pipe")?, "{line}")?;
    }
    // Drain both streams as operations complete, including large DISM errors.
    let read = |mut pipe: Box<dyn std::io::Read + Send>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).map(|_| bytes)
        })
    };
    let stdout = read(Box::new(child.stdout.take().ok_or("stdout unavailable")?));
    let stderr = read(Box::new(child.stderr.take().ok_or("stderr unavailable")?));
    let start = Instant::now();
    let status = loop {
        if let Some(code) = child.try_wait()? {
            break code;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Windows administration command timed out".into());
        }
        thread::sleep(Duration::from_millis(100));
    };
    let out = stdout.join().map_err(|_| "stdout panic")??;
    let err = stderr.join().map_err(|_| "stderr panic")??;
    if !status.success() {
        if input.is_some() {
            return Err("PowerShell Direct unavailable".into());
        }
        return Err(format!(
            "Windows operation failed ({status}): {}",
            String::from_utf8_lossy(&err)
        )
        .into());
    }
    Ok(String::from_utf8(out)?.trim().to_owned())
}
pub(crate) fn full_access(path: &Path, public_read: bool, directory: bool) -> Result<()> {
    let mut args = vec![path_text(path)?, "/inheritance:r", "/grant:r"];
    if directory {
        args.extend(["*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F"]);
        if public_read {
            args.push("*S-1-5-32-545:(OI)(CI)RX")
        }
    } else {
        args.extend(["*S-1-5-18:F", "*S-1-5-32-544:F"]);
        if public_read {
            args.push("*S-1-5-32-545:RX")
        }
    }
    native("icacls.exe", &args)
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(windows)]
    fn inbox_powershell_accepts_private_pipe_and_hyperv_cmdlets() {
        let reply = super::powershell(
            r#"
$line=[Console]::In.ReadLine()
if ($line -cne 'local-fixture-!') { throw 'pipe mismatch' }
$null=Get-Command New-VM,Get-VHD,Set-VMVideo,New-Partition,Format-Volume,Get-WindowsImage
$cmd=Get-Command Invoke-Command
if (!$cmd.Parameters.ContainsKey('VMId')){throw 'PS Direct unavailable'}
$echo="check $line"
$echo
"#,
            Some("local-fixture-!"),
            std::time::Duration::from_secs(30),
        )
        .unwrap();
        assert_eq!(reply, "check local-fixture-!");
    }
    #[test]
    fn paths_are_literal_powershell_strings() {
        assert_eq!(super::quote(r"C:\lab's $logs"), r"'C:\lab''s $logs'");
    }
}
