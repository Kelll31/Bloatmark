//! Explicit desktop preferences. No project paths, activity or user information.
use bloatmark_i18n::Lang;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_CODE_BYTES: u64 = 64;

#[cfg(not(test))]
fn location() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    dir.is_absolute()
        .then(|| dir.join("Bloatmark").join("language.txt"))
}

// Headless pointer tests switch languages. They must never access the user's settings.
#[cfg(test)]
fn location() -> Option<PathBuf> {
    None
}

fn read_code(path: &Path) -> Option<Lang> {
    let metadata = path.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_CODE_BYTES {
        return None;
    }
    let mut code = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_CODE_BYTES + 1)
        .read_to_string(&mut code)
        .ok()?;
    if code.len() as u64 > MAX_CODE_BYTES {
        return None;
    }
    code.trim().parse().ok()
}

#[cfg(windows)]
fn default_language() -> Lang {
    let mut buffer = [0u16; 85];
    // SAFETY: this API receives the live writable slice and its full length.
    // The returned character count includes the terminating NUL.
    let len = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buffer) };
    usize::try_from(len)
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|end| buffer.get(..end))
        .and_then(|s| String::from_utf16(s).ok())
        .and_then(|tag| tag.parse().ok())
        .unwrap_or_default()
}
#[cfg(not(windows))]
fn default_language() -> Lang {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find_map(|tag| tag.split('.').next()?.parse().ok())
        .unwrap_or_default()
}

/// Resolve the last language chosen in a graphical window. An explicit
/// command-line language takes precedence, without modifying this preference.
pub fn preferred_language() -> Lang {
    location()
        .as_deref()
        .and_then(read_code)
        .unwrap_or_else(default_language)
}

fn save_choice(path: &Path, previous: Lang, selected: Lang) -> io::Result<()> {
    if selected == previous {
        return Ok(());
    }
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(selected.code().as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub(super) fn remember(previous: Lang, selected: Lang) -> Result<(), String> {
    if previous != selected
        && let Some(path) = location()
    {
        save_choice(&path, previous, selected)
            .map_err(|_| selected.t("studio_language_unsaved").to_owned())?;
    }
    Ok(())
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Appearance {
    #[default]
    System,
    Dark,
    Light,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub theme: Appearance,
    pub reduced: bool,
}
pub(crate) fn load() -> Options {
    fn read(path: &Path) -> Option<Options> {
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() > 1024 {
            return None;
        }
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }
    location()
        .and_then(|path| read(&path.with_file_name("appearance.json")))
        .unwrap_or_default()
}
pub(crate) fn save(options: Options) -> io::Result<()> {
    let Some(file) = location().map(|p| p.with_file_name("appearance.json")) else {
        return Ok(());
    };
    let dir = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, &options)?;
    tmp.as_file().sync_all()?;
    tmp.persist(file).map_err(|e| e.error)?;
    Ok(())
}
#[cfg(windows)]
pub(crate) fn system_reduced() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut enabled = 1i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one Win32 BOOL. The stack
    // slot is live and exclusively borrowed until the synchronous call returns.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    result.is_ok() && enabled == 0
}
#[cfg(not(windows))]
pub(crate) fn system_reduced() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_manual_change_writes_one_language_code() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Bloatmark/language.txt");
        assert_eq!(read_code(&path), None);
        save_choice(&path, Lang::Ru, Lang::Ru).unwrap();
        assert!(!path.parent().unwrap().exists());
        save_choice(&path, Lang::Ru, Lang::Es).unwrap();
        assert_eq!(read_code(&path), Some(Lang::Es));
        assert_eq!(std::fs::read(&path).unwrap(), b"es");
        save_choice(&path, Lang::Es, Lang::Ru).unwrap();
        assert_eq!(read_code(&path), Some(Lang::Ru));
        assert_eq!(std::fs::read(&path).unwrap(), b"ru");
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
        assert!(location().is_none());
    }
    #[test]
    fn invalid_or_oversized_settings_fall_back_without_repair_writes() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("language.txt");
        for bad in [
            "missing",
            "ru\nen",
            "es\0",
            "en..................................................................",
        ] {
            std::fs::write(&path, bad).unwrap();
            assert!(read_code(&path).is_none());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
        }
        assert_eq!(preferred_language(), default_language());
    }
}
