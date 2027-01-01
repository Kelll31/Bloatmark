//! Everything on the system disk and in the parts of the registry that
//! programs use. Nothing is opened for writing.
use super::super::changes::{Survey, VALUE};
use crate::{Error, Result};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    os::windows::fs::MetadataExt,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS},
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY,
        REG_OPTION_OPEN_LINK, RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW,
    },
};

const MAX_ENTRIES: usize = 6_000_000;
const MAX_DEPTH: usize = 128;
const MAX_VALUE_NAME: usize = 16_384;
const MAX_KEY_NAME: usize = 256;
const MAX_DATA: usize = 64 * 1024 * 1024;

/// The lab itself and files that Windows keeps open.
const SKIPPED: [&str; 6] = [
    r"C:\ProgramData\BloatmarkLab",
    r"C:\pagefile.sys",
    r"C:\swapfile.sys",
    r"C:\hiberfil.sys",
    r"C:\DumpStack.log",
    r"C:\DumpStack.log.tmp",
];

/// A link is listed but not followed, so linked keys have their own line.
const KEYS: [(HKEY, &str, &str); 5] = [
    (HKEY_LOCAL_MACHINE, "HKLM", "SOFTWARE"),
    (
        HKEY_LOCAL_MACHINE,
        "HKLM",
        r"SYSTEM\CurrentControlSet\Services",
    ),
    (
        HKEY_LOCAL_MACHINE,
        "HKLM",
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
    ),
    (HKEY_CURRENT_USER, "HKCU", ""),
    (HKEY_CURRENT_USER, "HKCU", r"Software\Classes"),
];

fn stamp(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn add(survey: &mut Survey, path: String, stamp: u64) -> Result<()> {
    if survey.entries.len() >= MAX_ENTRIES {
        return Err(Error::Blocked("the computer has too many entries".into()));
    }
    survey.entries.insert(path, stamp);
    Ok(())
}

fn files(survey: &mut Survey) -> Result<()> {
    let mut folders = vec![PathBuf::from(r"C:\")];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            survey.unreadable += 1;
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                survey.unreadable += 1;
                continue;
            };
            let path = entry.path();
            let text = path.to_string_lossy().into_owned();
            if SKIPPED.iter().any(|skip| skip.eq_ignore_ascii_case(&text)) {
                continue;
            }
            // Comes with the listing, so the file itself is not opened.
            let Ok(data) = entry.metadata() else {
                survey.unreadable += 1;
                continue;
            };
            let link = data.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
            if data.is_dir() && !link {
                add(survey, format!("{text}\\"), 0)?;
                folders.push(path);
            } else {
                let stamp = stamp((data.len(), data.last_write_time()));
                add(survey, text, stamp)?;
            }
        }
    }
    Ok(())
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from RegOpenKeyExW and is closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

fn wide(text: &[u16]) -> Vec<u16> {
    text.iter().copied().chain([0]).collect()
}

impl Key {
    fn open(parent: HKEY, name: &[u16], options: u32) -> Option<Self> {
        let mut key = null_mut();
        // SAFETY: the name ends with a zero and outlives the call, and the
        // handle that it returns goes into the owner above.
        let status = unsafe {
            RegOpenKeyExW(
                parent,
                wide(name).as_ptr(),
                options,
                KEY_READ | KEY_WOW64_64KEY,
                &mut key,
            )
        };
        (status == 0).then_some(Self(key))
    }

    /// Names of the keys inside, or `None` when the list broke off.
    fn children(&self) -> Option<Vec<Vec<u16>>> {
        let mut names = vec![];
        for index in 0.. {
            let mut name = [0u16; MAX_KEY_NAME];
            let mut length = name.len() as u32;
            // SAFETY: the buffer has the length that is passed with it.
            let status = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    name.as_mut_ptr(),
                    &mut length,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            match status {
                0 => names.push(name[..length as usize].to_vec()),
                ERROR_NO_MORE_ITEMS => break,
                _ => return None,
            }
        }
        Some(names)
    }

    /// Names and stamps of the values, or `None` when the list broke off.
    fn values(&self, data: &mut Vec<u8>) -> Option<Vec<(String, u64)>> {
        let mut found = vec![];
        let mut index = 0;
        loop {
            let mut name = vec![0u16; MAX_VALUE_NAME];
            let mut length = name.len() as u32;
            let mut size = data.len() as u32;
            let mut kind = 0;
            // SAFETY: both buffers have the lengths that are passed with
            // them, in characters for the name and in bytes for the data.
            let status = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    name.as_mut_ptr(),
                    &mut length,
                    null(),
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut size,
                )
            };
            match status {
                0 => {
                    let name = String::from_utf16_lossy(&name[..length as usize]);
                    found.push((name, stamp((kind, &data[..size as usize]))));
                    index += 1;
                }
                ERROR_MORE_DATA if size as usize > data.len() && size as usize <= MAX_DATA => {
                    data.resize(size as usize, 0);
                }
                ERROR_NO_MORE_ITEMS => return Some(found),
                _ => return None,
            }
        }
    }
}

fn registry(survey: &mut Survey, root: (HKEY, &str, &str)) -> Result<()> {
    let (hive, short, start) = root;
    let name: Vec<u16> = start.encode_utf16().collect();
    let Some(key) = Key::open(hive, &name, 0) else {
        survey.unreadable += 1;
        return Ok(());
    };
    let path = match start {
        "" => short.to_owned(),
        _ => format!(r"{short}\{start}"),
    };
    let mut data = vec![0u8; 64 * 1024];
    let mut open = vec![(key, path, 0)];
    while let Some((key, path, depth)) = open.pop() {
        add(survey, format!("{path}\\"), 0)?;
        match key.values(&mut data) {
            None => survey.unreadable += 1,
            Some(values) => {
                for (name, stamp) in values {
                    let name = if name.is_empty() { "@" } else { &name };
                    add(survey, format!("{path}{VALUE}{name}"), stamp)?;
                }
            }
        }
        let Some(children) = key.children().filter(|_| depth < MAX_DEPTH) else {
            survey.unreadable += 1;
            continue;
        };
        for child in children {
            let path = format!(r"{path}\{}", String::from_utf16_lossy(&child));
            match Key::open(key.0, &child, REG_OPTION_OPEN_LINK) {
                Some(key) => open.push((key, path, depth + 1)),
                // Protected by Windows. It still shows that the key exists.
                None => {
                    survey.unreadable += 1;
                    add(survey, format!("{path}\\"), 0)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn take() -> Result<Survey> {
    let mut survey = Survey::default();
    files(&mut survey)?;
    for root in KEYS {
        registry(&mut survey, root)?;
    }
    Ok(survey)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registry_branch_is_listed_with_its_values() {
        let mut survey = Survey::default();
        let root = (
            HKEY_LOCAL_MACHINE,
            "HKLM",
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        );
        registry(&mut survey, root).unwrap();
        let key = r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
        assert!(survey.entries.contains_key(&format!("{key}\\")));
        let path = format!("{key}{VALUE}path");
        let found = survey
            .entries
            .keys()
            .any(|k| k.to_lowercase() == path.to_lowercase());
        assert!(found);
    }

    /// Only reads. Two looks in a row show how much changes on its own.
    #[test]
    #[ignore = "reads the whole system disk"]
    fn the_whole_computer_is_surveyed_in_reasonable_time() {
        let start = std::time::Instant::now();
        let first = take().unwrap();
        let seconds = start.elapsed().as_secs();
        let keys = first.entries.keys().filter(|k| k.starts_with("HK")).count();
        let files = first.entries.len() - keys;
        let changed = super::super::super::diff(&first, &take().unwrap()).len();
        println!(
            "{files} files, {keys} registry entries, {} unreadable, {seconds} s, {changed} changed",
            first.unreadable
        );
        assert!(files > 1000 && keys > 1000);
    }
}
