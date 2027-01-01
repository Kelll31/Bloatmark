//! What a package says about itself, as far as the check compares it with
//! the computer.
use super::fixed::{Fixed, fill};
use crate::{
    names::fold,
    view::{Contents, Fact, Item, SectionId, Value},
};
use std::collections::{HashMap, HashSet};

/// A file of the package. Its folder can still be in brackets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Packed {
    pub path: String,
    /// The path as the package shows it, without the installer parameters.
    pub listed: String,
    pub size: u64,
    pub component: String,
    /// Features that install it.
    pub features: Vec<String>,
    pub conditional: bool,
    pub permanent: bool,
    /// Goes to the assembly cache of Windows instead of its own folder.
    pub cached: bool,
    /// An action of the package can choose another folder.
    pub movable: bool,
}

/// A shortcut of the package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Link {
    pub path: String,
    pub target: String,
    pub component: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Expected {
    pub files: Vec<Packed>,
    /// Shortcuts to the programs of the package itself.
    pub links: Vec<Link>,
    /// Shortcuts to other programs, or to something unknown.
    pub foreign: Vec<Link>,
    /// Path and whether it is meant to stay.
    pub registry: Vec<(String, bool)>,
    /// Registry entries with parts that only the installation knows.
    pub unclear: Vec<String>,
}

/// Paths that belong to the package, folded.
#[derive(Clone, Debug, Default)]
pub struct Own {
    paths: HashMap<String, bool>,
}

impl Own {
    pub(super) fn add(&mut self, path: &str, permanent: bool) {
        let kept = self.paths.entry(fold(path)).or_insert(permanent);
        *kept |= permanent;
    }

    /// Whether the package leaves this path behind on purpose, or `None`
    /// for a path that it does not name.
    pub(super) fn owns(&self, folded: &str) -> Option<bool> {
        self.paths.get(folded).copied()
    }
}

/// Folders of a 64-bit Windows with the home folder of the signed-in user.
pub(super) struct Folders {
    known: Vec<(&'static str, String)>,
}

impl Folders {
    pub fn new(profile: &str, machine: bool) -> Self {
        let home = |rest: &str| format!("{profile}{rest}");
        let shared = r"C:\ProgramData\Microsoft\Windows\Start Menu".to_owned();
        let menu = match machine {
            true => shared,
            false => home(r"\AppData\Roaming\Microsoft\Windows\Start Menu"),
        };
        let templates = match machine {
            true => r"C:\ProgramData\Microsoft\Windows\Templates".to_owned(),
            false => home(r"\AppData\Roaming\Microsoft\Windows\Templates"),
        };
        let personal = |name: &str| home(&format!(r"\AppData\Roaming\Microsoft\Windows\{name}"));
        let desktop = match machine {
            true => r"C:\Users\Public\Desktop".to_owned(),
            false => home(r"\Desktop"),
        };
        let fixed = |path: &str| path.to_owned();
        Self {
            known: vec![
                ("ProgramFiles64Folder", fixed(r"C:\Program Files")),
                ("ProgramFilesFolder", fixed(r"C:\Program Files (x86)")),
                (
                    "CommonFiles64Folder",
                    fixed(r"C:\Program Files\Common Files"),
                ),
                (
                    "CommonFilesFolder",
                    fixed(r"C:\Program Files (x86)\Common Files"),
                ),
                ("CommonAppDataFolder", fixed(r"C:\ProgramData")),
                ("WindowsFolder", fixed(r"C:\Windows")),
                ("System64Folder", fixed(r"C:\Windows\System32")),
                ("SystemFolder", fixed(r"C:\Windows\SysWOW64")),
                ("FontsFolder", fixed(r"C:\Windows\Fonts")),
                ("WindowsVolume", fixed("C:")),
                ("AppDataFolder", home(r"\AppData\Roaming")),
                ("LocalAppDataFolder", home(r"\AppData\Local")),
                ("TempFolder", home(r"\AppData\Local\Temp")),
                ("PersonalFolder", home(r"\Documents")),
                ("MyPicturesFolder", home(r"\Pictures")),
                ("FavoritesFolder", home(r"\Favorites")),
                ("SendToFolder", personal("SendTo")),
                ("RecentFolder", personal("Recent")),
                ("NetHoodFolder", personal("Network Shortcuts")),
                ("PrintHoodFolder", personal("Printer Shortcuts")),
                ("TemplateFolder", templates),
                ("ProgramMenuFolder", format!(r"{menu}\Programs")),
                ("StartupFolder", format!(r"{menu}\Programs\Startup")),
                (
                    "AdminToolsFolder",
                    format!(r"{menu}\Programs\Administrative Tools"),
                ),
                ("StartMenuFolder", menu),
                ("DesktopFolder", desktop),
            ],
        }
    }

    /// The path without brackets, or `None` when only Windows Installer
    /// knows where it leads.
    pub fn resolve(&self, path: &str) -> Option<String> {
        let Some(rest) = path.strip_prefix('[') else {
            return (!path.contains('[')).then(|| path.to_owned());
        };
        let (name, rest) = rest.split_once(']')?;
        let (_, folder) = self.known.iter().find(|(known, _)| *known == name)?;
        (!rest.contains('[')).then(|| format!("{folder}{rest}"))
    }

    /// A text with the real folders in it, or `None` when something else in
    /// brackets remains.
    pub fn fill(&self, text: &str) -> Option<String> {
        let folder = |name: &str| {
            let mut known = self.known.iter();
            known.find(|(known, _)| *known == name)
        };
        let filled = fill(text, |name| folder(name).map(|(_, path)| path.as_str()));
        (!filled.contains('[')).then_some(filled)
    }
}

fn text(value: &Value) -> &str {
    match value {
        Value::Text(text) => text,
        _ => "",
    }
}

fn fact<'a>(item: &'a Item, label: &str) -> Option<&'a Value> {
    let found = |fact: &&Fact| fact.label.code() == label;
    item.facts.iter().find(found).map(|fact| &fact.value)
}

fn named<'a>(item: &'a Item, label: &str) -> &'a str {
    fact(item, label).map_or("", text)
}

fn permanent(item: &Item) -> bool {
    matches!(fact(item, "component_rules"), Some(Value::Codes(rules)) if rules.contains(&"permanent"))
}

/// Features by the file that they install.
fn features(contents: &Contents) -> HashMap<&str, Vec<String>> {
    let package = &contents.package;
    let mut by_component: HashMap<&str, Vec<String>> = HashMap::new();
    for (component, feature) in package.pairs("FeatureComponents", "Component_", "Feature_") {
        let features = by_component.entry(component).or_default();
        features.push(feature.to_owned());
    }
    let files = package.pairs("File", "File", "Component_");
    files
        .map(|(file, component)| {
            (
                file,
                by_component.get(component).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

/// Codes of components that Windows keeps in its assembly cache. A private
/// assembly names the program that it belongs to.
fn cached(contents: &Contents) -> HashSet<&str> {
    let package = &contents.package;
    let shared: HashSet<_> = package
        .pairs("MsiAssembly", "Component_", "File_Application")
        .filter(|(_, application)| application.is_empty())
        .map(|(component, _)| component)
        .collect();
    let codes = package.pairs("Component", "Component", "ComponentId");
    let codes = codes.filter(|(id, code)| shared.contains(id) && !code.is_empty());
    codes.map(|(_, code)| code).collect()
}

/// Keys of the services that the package installs.
fn services(contents: &Contents, fixed: &Fixed) -> Vec<(String, bool)> {
    let all = contents.section(SectionId::Services).iter();
    let own = all.filter(|item| item.kind == "install");
    own.map(|item| {
        let name = fixed.text(text(&item.title));
        let key = format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{name}\");
        (key, permanent(item))
    })
    .collect()
}

/// Registry entries that the package writes, as it names them.
fn written(contents: &Contents, fixed: &Fixed) -> Vec<(String, bool)> {
    let all = contents.section(SectionId::Registry).iter();
    let own = all.filter(|item| !matches!(item.kind, "remove" | "remove_key"));
    own.map(|item| {
        let title = fixed.text(text(&item.title));
        let key = item.kind != "install";
        let path = if key { format!("{title}\\") } else { title };
        (path, permanent(item))
    })
    .collect()
}

/// Where Windows keeps the keys that packages name in another way.
fn registry_paths(title: &str) -> Vec<String> {
    const MACHINE: &str = r"HKLM\SOFTWARE\";
    let lower = fold(title);
    let (rest, roots): (&str, &[&str]) = if lower.starts_with(r"hkcr\") {
        let roots = &[
            r"HKLM\SOFTWARE\Classes\",
            r"HKLM\SOFTWARE\Classes\WOW6432Node\",
            r"HKCU\Software\Classes\",
        ];
        (&title[5..], roots)
    } else if lower.starts_with(r"hklm/hkcu\software\") {
        let roots = &[MACHINE, r"HKLM\SOFTWARE\WOW6432Node\", r"HKCU\Software\"];
        (&title[19..], roots)
    } else if lower.starts_with(r"hklm\software\") {
        (&title[14..], &[MACHINE, r"HKLM\SOFTWARE\WOW6432Node\"])
    } else {
        (title, &[""])
    };
    roots.iter().map(|root| format!("{root}{rest}")).collect()
}

impl Expected {
    /// `parameters` are given to the installer as `NAME=value`.
    pub fn new(contents: &Contents, parameters: &[String]) -> Self {
        let fixed = Fixed::new(contents, parameters);
        let features = features(contents);
        let cached = cached(contents);
        let files = contents.section(SectionId::Files).iter();
        let files = files.filter(|item| item.kind == "install");
        let packed = |item: &Item| Packed {
            path: fixed.path(text(&item.title)),
            listed: text(&item.title).to_owned(),
            size: match fact(item, "size") {
                Some(Value::Bytes(size)) => *size,
                _ => 0,
            },
            component: named(item, "component_code").to_owned(),
            features: features
                .get(item.source.key.as_str())
                .cloned()
                .unwrap_or_default(),
            conditional: fact(item, "condition").is_some(),
            permanent: permanent(item),
            cached: cached.contains(named(item, "component_code")),
            movable: fact(item, "moved_by").is_some(),
        };
        let files: Vec<_> = files.map(packed).collect();
        let (links, foreign) = links(contents, &files, &fixed);
        // Which folders are known does not depend on the user.
        let folders = Folders::new("", true);
        let entries = written(contents, &fixed).into_iter();
        let entries = entries.chain(services(contents, &fixed));
        let (clear, unclear): (Vec<_>, Vec<_>) =
            entries.partition(|(path, _)| folders.fill(path).is_some());
        let places = clear.into_iter().flat_map(|(path, stays)| {
            let paths = registry_paths(&path).into_iter();
            paths.map(move |path| (path, stays))
        });
        Self {
            registry: places.collect(),
            unclear: unclear.into_iter().map(|(path, _)| path).collect(),
            files,
            links,
            foreign,
        }
    }
}

/// Shortcuts to the programs of the package itself, and the other ones that
/// start something. A shortcut that removes the program leads to Windows
/// Installer and must never be opened, and documents are no programs.
fn links(contents: &Contents, files: &[Packed], fixed: &Fixed) -> (Vec<Link>, Vec<Link>) {
    let programs: HashSet<_> = files
        .iter()
        .map(|file| fold(&file.path))
        .filter(|path| path.ends_with(".exe"))
        .collect();
    let link = |item: &Item| Link {
        path: format!("{}.lnk", fixed.path(text(&item.title))),
        target: fixed.path(named(item, "target").trim_matches('"')),
        component: named(item, "component_code").to_owned(),
    };
    let starts = |link: &Link| {
        let target = fold(&link.target);
        let removes = ["msiexec.exe", "msiexec"].iter();
        let removes = removes.into_iter().any(|end| target.ends_with(end));
        // A property alone can stand for anything.
        let kinds = [".exe", ".com", ".bat", ".cmd", "]"];
        !removes && kinds.iter().any(|end| target.ends_with(end))
    };
    let shortcuts = contents.section(SectionId::Shortcuts).iter();
    let shortcuts = shortcuts.map(link).filter(starts);
    shortcuts.partition(|link| programs.contains(&fold(&link.target)))
}
