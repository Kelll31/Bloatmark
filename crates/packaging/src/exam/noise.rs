//! Places that Windows itself changes all the time. Every path here is
//! folded to small letters. What is counted as noise stays in the report.

/// Checked first: programs put things here although Windows owns the folder.
const NEVER: [&str; 12] = [
    r"\start menu\",
    r"\desktop\",
    r"\currentversion\uninstall\",
    r"\currentversion\run\",
    r"\currentversion\run → ",
    r"\currentversion\runonce\",
    r"\currentversion\runonce → ",
    r"\currentversion\app paths\",
    r"\currentversion\explorer\shelliconoverlayidentifiers\",
    r"\currentversion\shell extensions\approved → ",
    r"\firewallpolicy\firewallrules → ",
    r"\windows nt\currentversion\fonts → ",
];

const FOLDERS: [&str; 34] = [
    r"c:\$",
    r"c:\config.msi\",
    r"c:\perflogs\",
    r"c:\programdata\microsoft\",
    r"c:\programdata\packages\",
    r"c:\programdata\usoprivate\",
    r"c:\programdata\usoshared\",
    r"c:\recovery\",
    r"c:\system volume information\",
    r"c:\program files\windowsapps\",
    r"c:\windows\appcompat\",
    r"c:\windows\assembly\nativeimages",
    r"c:\windows\cbstemp\",
    r"c:\windows\debug\",
    r"c:\windows\inf\",
    r"c:\windows\installer\",
    r"c:\windows\logs\",
    r"c:\windows\microsoft.net\",
    r"c:\windows\panther\",
    r"c:\windows\prefetch\",
    r"c:\windows\security\",
    r"c:\windows\servicing\",
    r"c:\windows\serviceprofiles\",
    r"c:\windows\servicestate\",
    r"c:\windows\softwaredistribution\",
    r"c:\windows\systemtemp\",
    r"c:\windows\temp\",
    r"c:\windows\winsxs\",
    r"c:\windows\system32\catroot",
    r"c:\windows\system32\config\",
    r"c:\windows\system32\logfiles\",
    r"c:\windows\system32\spp\",
    r"c:\windows\system32\sru\",
    r"c:\windows\system32\winevt\",
];

const MORE_FOLDERS: [&str; 7] = [
    r"c:\windows\system32\driverstore\",
    r"c:\windows\system32\sleepstudy\",
    r"c:\windows\system32\tasks\microsoft\",
    r"c:\windows\system32\wbem\",
    r"c:\windows\system32\wdi\",
    r"c:\windows\bootstat.dat",
    r"c:\windows\windowsupdate.log",
];

/// Inside the home folder.
const PROFILE: [&str; 12] = [
    r"\appdata\local\connecteddevicesplatform\",
    r"\appdata\local\d3dscache\",
    r"\appdata\local\iconcache.db",
    r"\appdata\local\microsoft\",
    r"\appdata\local\packages\",
    r"\appdata\local\publishers\",
    r"\appdata\local\temp\",
    r"\appdata\locallow\microsoft\",
    r"\appdata\roaming\microsoft\",
    r"\ntuser.",
    r"\onedrive\",
    r"\searches\",
];

const KEYS: [&str; 15] = [
    r"hklm\software\microsoft\",
    r"hklm\software\wow6432node\microsoft\",
    r"hklm\software\classes\installer\",
    r"hklm\software\classes\local settings\",
    r"hklm\software\classes\appx",
    r"hklm\software\classes\activatableclasses\",
    r"hklm\software\classes\extensions\contractid\",
    r"hkcu\software\classes\local settings\",
    r"hkcu\software\classes\appx",
    r"hkcu\software\classes\activatableclasses\",
    r"hkcu\software\classes\extensions\contractid\",
    r"hkcu\software\microsoft\",
    r"hkcu\appevents\",
    r"hkcu\control panel\",
    r"hkcu\volatile environment\",
];

const SERVICES: &str = r"hklm\system\currentcontrolset\services\";

/// Places of programs that are never taken for noise.
pub(super) fn never(path: &str) -> bool {
    NEVER.iter().any(|part| path.contains(part))
}

pub(super) fn windows(path: &str, profile: &str) -> bool {
    if never(path) {
        return false;
    }
    // NGEN can create the directories during setup. Keep any contents
    // visible for review even if the package did not declare them.
    if matches!(
        path,
        r"c:\windows\assembly\temp\" | r"c:\windows\assembly\tmp\"
    ) {
        return true;
    }
    // Values are written after the key without its separator.
    let value = path.replacen(super::changes::VALUE, "\\", 1);
    let starts = |list: &[&str]| list.iter().any(|start| value.starts_with(start));
    let home = path.strip_prefix(profile);
    starts(&FOLDERS)
        || starts(&MORE_FOLDERS)
        || starts(&KEYS)
        || home.is_some_and(|rest| PROFILE.iter().any(|start| rest.starts_with(start)))
        || (path.starts_with(SERVICES) && !service(path))
}

/// A registered service itself. Running services write below their own keys.
pub(super) fn service(path: &str) -> bool {
    let Some(name) = path.strip_prefix(SERVICES) else {
        return false;
    };
    let Some(name) = name.strip_suffix('\\') else {
        return false;
    };
    !name.contains('\\') && !name.contains(super::changes::VALUE)
}

/// The service that this one could be a copy of, made for one sign-in.
pub(super) fn original(path: &str) -> Option<String> {
    let (name, number) = path.strip_suffix('\\')?.rsplit_once('_')?;
    let number = (4..=8).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_hexdigit());
    (service(path) && number).then(|| format!("{name}\\"))
}

/// Things in the user profile that are more than saved settings: they start
/// by themselves, are offered to the user or can be run.
pub(super) fn active(path: &str) -> bool {
    if path.starts_with("hk") {
        let offered = NEVER.iter().filter(|part| part.contains("version\\"));
        return path.starts_with(r"hkcu\software\classes\")
            || offered.into_iter().any(|part| path.contains(part));
    }
    let places = [r"\start menu\", r"\desktop\"];
    let programs = [
        ".exe", ".dll", ".sys", ".ocx", ".com", ".bat", ".cmd", ".ps1",
    ];
    places.iter().any(|part| path.contains(part)) || programs.iter().any(|end| path.ends_with(end))
}

pub(super) fn task(path: &str) -> bool {
    path.starts_with(r"c:\windows\system32\tasks\")
}

pub(super) fn environment(path: &str) -> bool {
    path.starts_with(r"hklm\system\currentcontrolset\control\session manager\environment → ")
        || path.starts_with("hkcu\\environment → ")
}

/// Windows changes its own files and settings constantly. A changed or
/// missing one is worth a look only in these places.
pub(super) fn matters(path: &str) -> bool {
    let program = [".exe", ".dll", ".sys", ".ocx", ".drv", ".cpl"]
        .iter()
        .any(|end| path.ends_with(end));
    let programs = [r"c:\program files\", r"c:\program files (x86)\"]
        .iter()
        .any(|start| path.starts_with(start));
    let system = path.starts_with(r"c:\windows\") && program;
    let linked = path.contains(r"\start menu\") && path.ends_with(".lnk");
    let settings = [
        r"hklm\software\classes\",
        r"hkcu\software\classes\",
        r"hklm\system\currentcontrolset\services\",
    ];
    let registered = settings.iter().any(|start| path.starts_with(start));
    let started = path.contains(r"\currentversion\run → ");
    programs || system || linked || registered || started
}

/// Folders and keys that many programs write to. A change of Windows in one
/// of them does not make the whole place noise.
pub(super) fn shared(place: &str) -> bool {
    const SHARED: [&str; 24] = [
        r"c:\program files",
        r"c:\program files\common files",
        r"c:\program files (x86)",
        r"c:\program files (x86)\common files",
        r"c:\programdata",
        r"c:\windows",
        r"c:\windows\fonts",
        r"c:\windows\system32",
        r"c:\windows\system32\drivers",
        r"c:\windows\system32\tasks",
        r"c:\windows\syswow64",
        r"hklm\software",
        r"hklm\software\classes",
        r"hklm\software\classes\clsid",
        r"hklm\software\classes\wow6432node",
        r"hklm\software\classes\wow6432node\clsid",
        r"hklm\software\microsoft\windows\currentversion",
        r"hklm\software\wow6432node",
        r"hklm\system\currentcontrolset\services",
        r"hkcu\software",
        r"hkcu\software\classes",
        r"hkcu\software\classes\clsid",
        r"hkcu\software\microsoft\windows\currentversion",
        r"hklm\system\currentcontrolset\control\session manager\environment",
    ];
    const ENDS: [&str; 8] = [
        r"\appdata",
        r"\appdata\local",
        r"\appdata\locallow",
        r"\appdata\roaming",
        r"\desktop",
        r"\documents",
        r"\start menu",
        r"\start menu\programs",
    ];
    place.matches('\\').count() < 2
        || SHARED.contains(&place)
        || ENDS.iter().any(|end| place.ends_with(end))
        || NEVER
            .iter()
            .any(|part| format!("{place}\\").contains(part.trim_end_matches(" → ")))
        || (place.starts_with(r"c:\users\") && place.matches('\\').count() == 2)
}
