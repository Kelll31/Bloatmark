//! What to check: one package, optionally the version before it, and the
//! installer parameters. The files keep their names, because Windows
//! Installer refuses an update whose file has another name.
use super::expected::Expected;
use crate::{
    Error, Result,
    names::{fold, wide_part},
    portable,
    view::{self, Contents, Outcome, Package},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

pub const JOB_FILE: &str = "exam.json";
pub const MAX_PARAMETERS: usize = 32;
const MAX_NAME: usize = 40;
const MAX_PROPERTY: usize = 72;
const MAX_VALUE: usize = 1024;
const MAX_JOB: u64 = 256 * 1024;
const MAX_TEXT: usize = 1024;

/// These decide what the installer does, and the check decides that itself.
const RESERVED: [&str; 12] = [
    "ACTION",
    "ADVERTISE",
    "EXECUTEACTION",
    "MSIDISABLERMRESTART",
    "MSIRESTARTMANAGERCONTROL",
    "PATCH",
    "REBOOT",
    "REBOOTPROMPT",
    "REINSTALL",
    "REINSTALLMODE",
    "REMOVE",
    "TRANSFORMS",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Current,
    Previous,
}

impl Role {
    /// Both packages often have the same name.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Previous => "previous",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// Name of the file, which its copy keeps.
    pub file: String,
    pub bytes: u64,
    pub sha256: String,
    pub product_name: String,
    pub manufacturer: String,
    pub version: String,
    pub product_code: String,
    pub upgrade_code: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub schema_version: u32,
    pub name: String,
    pub current: Input,
    pub previous: Option<Input>,
    /// `NAME=value`, given to every installation.
    pub parameters: Vec<String>,
    /// End of the path of a program to start, when shortcuts are not enough.
    pub program: Option<String>,
}

pub struct Request<'a> {
    pub name: &'a str,
    pub current: &'a Path,
    pub previous: Option<&'a Path>,
    pub parameters: &'a [String],
    pub program: Option<&'a str>,
    /// Folder that receives the folder of this check.
    pub out: &'a Path,
}

fn invalid(text: impl Into<String>) -> Error {
    Error::Invalid(text.into())
}

fn plain(text: &str, limit: usize) -> bool {
    text.len() <= limit && !text.chars().any(char::is_control)
}

/// Also the name of the folder, so it has no dots and no separators.
pub fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_guid(code: &str) -> bool {
    let inner = code.strip_prefix('{').and_then(|c| c.strip_suffix('}'));
    inner.is_some_and(|c| c.len() == 36 && uuid::Uuid::parse_str(c).is_ok())
}

/// A public property and its value, without anything that could end the
/// quoted text on the command line of Windows Installer.
fn property(parameter: &str) -> Result<(&str, &str)> {
    let refuse = |why: &str| invalid(format!("installer parameter {parameter:?}: {why}"));
    let (name, value) = parameter
        .split_once('=')
        .ok_or_else(|| refuse("expected NAME=value"))?;
    let mut letters = name.bytes();
    let first = letters
        .next()
        .is_some_and(|b| b.is_ascii_uppercase() || b == b'_');
    let rest =
        letters.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.'));
    if !first || !rest || name.len() > MAX_PROPERTY {
        return Err(refuse("use the capital letters of a public property"));
    }
    if RESERVED.contains(&name) {
        return Err(refuse("the check sets this property itself"));
    }
    if !plain(value, MAX_VALUE) || value.contains('"') {
        return Err(refuse(
            "quotation marks and control characters are not supported",
        ));
    }
    Ok((name, value))
}

/// Separates parameters typed on one line, as for Windows Installer itself:
/// `A=1 B="two words"`.
pub fn split(line: &str) -> Result<Vec<String>> {
    let mut all = vec![];
    let (mut one, mut quoted) = (String::new(), false);
    let mut letters = line.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            // Two marks inside a quoted value stand for one of its own, and
            // the check of the parameter refuses it.
            '"' if quoted && letters.next_if_eq(&'"').is_some() => one.push(c),
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !one.is_empty() {
                    all.push(std::mem::take(&mut one));
                }
            }
            c => one.push(c),
        }
    }
    if quoted {
        return Err(invalid("a quotation mark is not closed"));
    }
    if !one.is_empty() {
        all.push(one);
    }
    for parameter in &all {
        property(parameter)?;
    }
    Ok(all)
}

impl Input {
    fn new(contents: &Contents) -> Result<Self> {
        let package = &contents.package;
        let own = |name| package.property_text(name).to_owned();
        let input = Self {
            file: package.name.clone(),
            bytes: package.bytes,
            sha256: package.sha256.clone(),
            product_name: own("ProductName"),
            manufacturer: own("Manufacturer"),
            version: own("ProductVersion"),
            product_code: own("ProductCode").to_uppercase(),
            upgrade_code: own("UpgradeCode").to_uppercase(),
        };
        input.validate()?;
        supported(package)?;
        Ok(input)
    }

    fn validate(&self) -> Result<()> {
        let texts = [
            &self.file,
            &self.product_name,
            &self.manufacturer,
            &self.version,
        ];
        let digest = self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !digest
            || self.bytes == 0
            || !valid_guid(&self.product_code)
            || !(self.upgrade_code.is_empty() || valid_guid(&self.upgrade_code))
            || self.version.is_empty()
            || texts.iter().any(|text| !plain(text, MAX_TEXT))
        {
            return Err(invalid("the package has no usable product code or version"));
        }
        if !wide_part(&self.file) {
            return Err(invalid("the file of the package needs an ordinary name"));
        }
        Ok(())
    }
}

/// The guest is an x64 Windows without a network, and it receives one file.
fn supported(package: &Package) -> Result<()> {
    if package.summary.platform.as_deref() == Some("Arm64") {
        return Err(invalid("the virtual machine cannot run ARM64 packages"));
    }
    if package.needs_files_beside_it() {
        return Err(invalid(
            "the package needs other files next to it, and the check copies only the MSI",
        ));
    }
    Ok(())
}

impl Job {
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1 {
            return Err(invalid("unknown version of the check description"));
        }
        if !valid_name(&self.name) {
            return Err(invalid(
                "name the check with up to 40 lowercase letters, digits and hyphens",
            ));
        }
        self.current.validate()?;
        if let Some(previous) = &self.previous {
            previous.validate()?;
            if previous.sha256 == self.current.sha256 {
                return Err(invalid("both packages are the same file"));
            }
        }
        if self.parameters.len() > MAX_PARAMETERS {
            return Err(invalid("too many installer parameters"));
        }
        let mut names = vec![];
        for parameter in &self.parameters {
            let (name, _) = property(parameter)?;
            if names.contains(&name) {
                return Err(invalid(format!("installer parameter {name} is repeated")));
            }
            names.push(name);
        }
        if let Some(program) = &self.program
            && (!plain(program, MAX_TEXT)
                || program.contains(['"', '/', ':'])
                || !program.to_ascii_lowercase().ends_with(".exe"))
        {
            return Err(invalid(
                "name an installed program, for example bin\\app.exe",
            ));
        }
        Ok(())
    }

    /// Ready for the command line of Windows Installer.
    pub fn arguments(&self) -> Result<Vec<String>> {
        let quoted = |parameter: &String| {
            let (name, value) = property(parameter)?;
            Ok(format!("{name}=\"{value}\""))
        };
        self.parameters.iter().map(quoted).collect()
    }

    pub fn input(&self, role: Role) -> Option<&Input> {
        match role {
            Role::Current => Some(&self.current),
            Role::Previous => self.previous.as_ref(),
        }
    }

    /// Where a package lies inside the folder of the check.
    pub fn package(&self, role: Role) -> Option<PathBuf> {
        let input = self.input(role)?;
        Some(Path::new(role.folder()).join(&input.file))
    }
}

/// A named program that the package does not have is a slip of the pen, and
/// the virtual machines would only tell after an hour.
fn known_program(program: &str, contents: &Contents) -> Result<()> {
    let files = Expected::new(contents, &[]).files;
    match files.iter().any(|file| ends_with(&file.listed, program)) {
        true => Ok(()),
        false => Err(invalid(format!(
            "the package has no file with this end of its path: {program}"
        ))),
    }
}

/// Whether a path ends with these whole parts.
pub(super) fn ends_with(path: &str, end: &str) -> bool {
    fold(path).ends_with(&format!("\\{}", fold(end)))
}

fn copy(from: &Path, to: &Path, expected: &Input) -> Result<()> {
    if let Some(folder) = to.parent() {
        portable::new_dir(folder)?;
    }
    let mut target = File::create_new(to)?;
    io::copy(&mut File::open(from)?, &mut target)?;
    target.sync_all()?;
    drop(target);
    verify(to, expected)
}

fn verify(path: &Path, expected: &Input) -> Result<()> {
    portable::check_path(path)?;
    let (bytes, sha256) = view::digest_file(path)?;
    if (bytes, sha256.as_str()) != (expected.bytes, expected.sha256.as_str()) {
        return Err(Error::Blocked(
            "the package changed while it was copied".into(),
        ));
    }
    Ok(())
}

/// Copies the packages into a new folder. Nothing is installed or unpacked.
pub fn prepare(request: &Request) -> Result<Job> {
    let current = view::open(request.current)?;
    let previous = request.previous.map(view::open).transpose()?;
    if let Some(previous) = &previous {
        let relation = view::compare(previous, &current).relation;
        if matches!(relation.outcome, Outcome::Identical | Outcome::SamePackage) {
            return Err(invalid("Windows takes both files for the same package"));
        }
    }
    let job = Job {
        schema_version: 1,
        name: request.name.into(),
        current: Input::new(&current)?,
        previous: previous.as_ref().map(Input::new).transpose()?,
        parameters: request.parameters.to_vec(),
        program: request.program.map(str::to_owned),
    };
    job.validate()?;
    if let Some(program) = request.program {
        known_program(program, &current)?;
    }
    portable::ensure_dir(request.out)?;
    let target = request.out.join(&job.name);
    if target.try_exists()? {
        return Err(invalid("a check with this name already exists"));
    }
    // A failed copy disappears with this folder.
    let draft = tempfile::Builder::new()
        .prefix(".exam-")
        .tempdir_in(request.out)?;
    let sources = [
        (Role::Current, Some(request.current)),
        (Role::Previous, request.previous),
    ];
    for (role, from) in sources {
        if let (Some(from), Some(input), Some(to)) = (from, job.input(role), job.package(role)) {
            copy(from, &draft.path().join(to), input)?;
        }
    }
    let text = serde_json::to_vec_pretty(&job)?;
    portable::write_new(&draft.path().join(JOB_FILE), &text)?;
    fs::rename(draft.path(), &target)?;
    // The folder has another name now, so there is nothing to remove.
    let _ = draft.keep();
    Ok(job)
}

/// Opens a prepared check and compares its packages with their digests.
pub fn load(dir: &Path) -> Result<Job> {
    let job: Job = serde_json::from_slice(&portable::read_local(&dir.join(JOB_FILE), MAX_JOB)?)?;
    job.validate()?;
    for role in [Role::Current, Role::Previous] {
        if let (Some(input), Some(file)) = (job.input(role), job.package(role)) {
            verify(&dir.join(file), input)?;
        }
    }
    Ok(job)
}
