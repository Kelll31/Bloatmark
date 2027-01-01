//! Build using the Rust MSI/CAB libraries. Re-open the serialized database
//! and cabinet before reporting success. This never installs the package.
#[cfg(windows)]
mod file_version;
#[cfg(any(not(windows), test))]
mod pe;
mod schema;
mod summary;
mod verify;
mod version;

use crate::{Error, Result, portable, project::Project};
use msi::{CodePage, LanguageId, Package, PackageType, Select, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use uuid::Uuid;

pub(crate) use summary::Summary;
pub(crate) use verify::{verify_bytes, verify_wix_bytes};
use verify::{verify_database, verify_native_compression};

/// Numeric version from the PE resource of one program, as Windows reads it.
pub(crate) fn file_version(bytes: &[u8]) -> Result<Option<String>> {
    #[cfg(windows)]
    let info = file_version::read(bytes)?;
    #[cfg(not(windows))]
    let info = pe::read(bytes)?;
    Ok(info.map(|(version, _)| version))
}

type Db = Package<Cursor<Vec<u8>>>;
pub(crate) const MAX_MSI: u64 = 384 * 1024 * 1024;
fn guid(code: &str) -> Value {
    Value::Str(format!("{{{code}}}"))
}
fn mismatch(reason: &str) -> Error {
    Error::Verification(reason.into())
}

/// Single-byte pages in order of preference. Windows Installer reports exact
/// text lengths only for these.
const CODE_PAGES: [CodePage; 8] = [
    CodePage::Windows1252,
    CodePage::Windows1251,
    CodePage::Windows1250,
    CodePage::Windows1253,
    CodePage::Windows1254,
    CodePage::Windows1255,
    CodePage::Windows1256,
    CodePage::Windows1257,
];

/// First page that keeps every text of the package, UTF-8 for mixed scripts.
pub(crate) fn code_page(project: &Project) -> CodePage {
    let texts = project.texts();
    CODE_PAGES
        .into_iter()
        .find(|page| texts.iter().all(|text| keeps(*page, text)))
        .unwrap_or(CodePage::Utf8)
}

/// The encoder silently writes a question mark for anything a page lacks.
fn keeps(page: CodePage, text: &str) -> bool {
    page.decode(&page.encode(text)) == text
}

pub(crate) fn assemble(project: &Project) -> Result<Vec<u8>> {
    let versions = version::columns(project, None)?;
    let mut cabinet = cab::CabinetBuilder::new();
    // cab::read_file decompresses from the beginning of a folder. An
    // independent block chain per file keeps read-back linear. Version 1
    // plans keep their single chain, so their packages do not change.
    let group = if project.release.is_some() || project.details.is_some() {
        1
    } else {
        project.files.len().max(1)
    };
    for members in project.files.chunks(group) {
        let folder = cabinet.add_folder(cab::CompressionType::MsZip);
        for f in members {
            folder.add_file(&f.id);
        }
    }
    let mut writer = cabinet.build(Cursor::new(Vec::new()))?;
    for f in &project.files {
        let mut dest = writer
            .next_file()?
            .ok_or_else(|| mismatch("missing cabinet member"))?;
        if dest.file_name() != f.id {
            return Err(mismatch("cabinet order mismatch"));
        }
        dest.write_all(&f.bytes)?;
    }
    let bytes = writer.finish()?.into_inner();

    let mut db = Package::create(PackageType::Installer, Cursor::new(Vec::new()))?;
    db.set_database_codepage(code_page(project));
    let texts = Summary::of(project);
    texts.reserve(&mut db);
    let summary = db.summary_info_mut();
    summary.set_arch("x64");
    summary.set_languages(&[LanguageId::from_id(1033)]);
    summary.set_creating_application(concat!("Bloatmark ", env!("CARGO_PKG_VERSION")));
    summary.set_uuid(Uuid::new_v4()); // one package code for this physical MSI
    summary.set_page_count(500);
    summary.set_word_count(2); // long names, compressed media, machine context
    summary.set_doc_security(2);
    summary.set_creation_time_to_now();
    schema::write(&mut db, project, &versions)?;
    db.write_stream("payload.cab")?.write_all(&bytes)?;
    if let Some(icon) = project.product_icon() {
        db.write_stream(&format!("Icon.{}", project.icon_name()))?
            .write_all(icon)?;
    }
    db.flush()?;
    texts.fill(db.into_inner()?.into_inner())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Inspection {
    pub schema_version: u32,
    pub sha256: String,
    pub product_name: String,
    pub manufacturer: String,
    pub version: String,
    pub arch: String,
    pub product_code: String,
    pub package_code: String,
    pub upgrade_code: String,
    pub tables: Vec<String>,
    pub file_count: usize,
    pub component_count: usize,
    pub custom_actions: usize,
    pub embedded_signature_present: bool,
    pub warnings: Vec<String>,
}

fn require_columns(db: &Db, table: &str, columns: &[&str]) -> Result<()> {
    if !db
        .get_table(table)
        .is_some_and(|t| columns.iter().all(|c| t.has_column(c)))
    {
        return Err(mismatch(&format!("missing table or column in {table}")));
    }
    Ok(())
}

fn count(db: &mut Db, table: &str) -> Result<usize> {
    if !db.has_table(table) {
        return Ok(0);
    }
    Ok(db.select_rows(Select::table(table))?.count())
}

fn scan(db: &mut Db, sha256: String) -> Result<Inspection> {
    if db.package_type() != PackageType::Installer {
        return Err(Error::Invalid("expected an MSI installer database".into()));
    }
    let tables = db.tables().map(|t| t.name().to_owned()).collect();
    let mut props = BTreeMap::new();
    require_columns(db, "Property", &["Property", "Value"])?;
    for row in db.select_rows(Select::table("Property"))? {
        let Some(key) = row["Property"].as_str() else {
            continue;
        };
        if matches!(
            key,
            "Manufacturer" | "ProductVersion" | "ProductCode" | "ProductName" | "UpgradeCode"
        ) {
            let value = row["Value"]
                .as_str()
                .ok_or_else(|| mismatch("invalid property type"))?;
            if value.len() > 512 || value.chars().any(char::is_control) {
                return Err(mismatch("invalid product metadata"));
            }
            props.insert(key.to_owned(), value.to_owned());
        }
    }
    let mut warnings = vec![];
    for key in [
        "Manufacturer",
        "ProductName",
        "ProductVersion",
        "ProductCode",
        "UpgradeCode",
    ] {
        if !props.contains_key(key) {
            warnings.push(format!("missing {key}"));
        }
    }
    let custom_actions = count(db, "CustomAction")?;
    if custom_actions != 0 {
        warnings.push("Contains custom actions. Review in an isolated guest".into());
    }
    for table in [
        "Directory",
        "Feature",
        "Component",
        "InstallExecuteSequence",
        "Upgrade",
    ] {
        if !db.has_table(table) {
            warnings.push(format!("missing {table} table"));
        }
    }
    Ok(Inspection {
        schema_version: 1,
        sha256,
        product_name: props.remove("ProductName").unwrap_or_default(),
        manufacturer: props.remove("Manufacturer").unwrap_or_default(),
        version: props.remove("ProductVersion").unwrap_or_default(),
        arch: db.summary_info().arch().unwrap_or_default().into(),
        product_code: props.remove("ProductCode").unwrap_or_default(),
        package_code: db
            .summary_info()
            .uuid()
            .map(|uuid| uuid.braced().to_string().to_uppercase())
            .unwrap_or_default(),
        upgrade_code: props.remove("UpgradeCode").unwrap_or_default(),
        file_count: count(db, "File")?,
        component_count: count(db, "Component")?,
        custom_actions,
        tables,
        warnings,
        embedded_signature_present: db.has_digital_signature(),
    })
}

/// Reads the MSI relational database only. No package is run or registered.
/// The presence of signature data is not a signature verification result.
pub fn inspect(path: &Path) -> Result<Inspection> {
    let data = portable::read_local(path, MAX_MSI)?;
    inspect_bytes(data)
}

pub(crate) fn inspect_bytes(data: Vec<u8>) -> Result<Inspection> {
    let sha256 = portable::digest(&data);
    let mut db = Package::open(Cursor::new(data))
        .map_err(|_| Error::Invalid("invalid MSI database".into()))?;
    scan(&mut db, sha256)
}

/// Prove that the incoming job describes exactly the small Cedar layout.
/// Comparing the full standard tables guards against extra actions, altered
/// destinations and unexpected properties before the guest can start MSI.
pub(crate) fn preflight_cedar(data: Vec<u8>, version: &str, approved: &str) -> Result<Inspection> {
    preflight_fixture(data, version, approved, 16 << 20, Project::expected_cedar)
}

pub(crate) fn preflight_bloatmark(
    data: Vec<u8>,
    version: &str,
    approved: &str,
) -> Result<Inspection> {
    preflight_fixture(
        data,
        version,
        approved,
        128 << 20,
        Project::expected_bloatmark,
    )
}

fn preflight_fixture(
    data: Vec<u8>,
    version: &str,
    approved: &str,
    limit: u64,
    fixture: fn(&str, &str, Vec<u8>) -> Result<Project>,
) -> Result<Inspection> {
    preflight_cabinet(data, limit, |members| {
        let mut payloads = members.into_values();
        let (Some(payload), None) = (payloads.next(), payloads.next()) else {
            return Err(mismatch("expected a single approved executable"));
        };
        fixture(version, approved, payload)
    })
}

/// Rebuild the expected project from the cabinet members, keyed by their File
/// identifiers, and compare every installation table with the package.
pub(crate) fn preflight_cabinet(
    data: Vec<u8>,
    limit: u64,
    expected: impl FnOnce(BTreeMap<String, Vec<u8>>) -> Result<Project>,
) -> Result<Inspection> {
    let sha256 = portable::digest(&data);
    let mut actual = Package::open(Cursor::new(data))?;
    let summary = actual.summary_info();
    if summary.word_count() != Some(2)
        || summary.page_count() != Some(500)
        || summary.languages() != [LanguageId::from_id(1033)]
    {
        return Err(mismatch("unexpected installer media or language"));
    }
    let mut compressed = Vec::new();
    actual
        .read_stream("payload.cab")?
        .take(limit + 1)
        .read_to_end(&mut compressed)?;
    if compressed.len() as u64 > limit {
        return Err(mismatch("oversized verification cabinet"));
    }
    let mut cabinet = cab::Cabinet::new(Cursor::new(compressed))?;
    let members: Vec<_> = cabinet
        .folder_entries()
        .flat_map(|f| f.file_entries())
        .map(|f| f.name().to_owned())
        .collect();
    let mut remaining = limit;
    let mut payloads = BTreeMap::new();
    for member in members {
        let mut payload = Vec::new();
        cabinet
            .read_file(&member)?
            .take(remaining + 1)
            .read_to_end(&mut payload)?;
        remaining = remaining
            .checked_sub(payload.len() as u64)
            .ok_or_else(|| mismatch("oversized verification payload"))?;
        if payloads.insert(member, payload).is_some() {
            return Err(mismatch("repeated verification file"));
        }
    }
    preflight_tables(actual, sha256, &expected(payloads)?)
}

fn preflight_tables(mut actual: Db, sha256: String, expected: &Project) -> Result<Inspection> {
    let mut streams = vec!["payload.cab"];
    let icon = format!("Icon.{}", expected.icon_name());
    if expected.product_icon().is_some() {
        streams.insert(0, icon.as_str());
    }
    let mut present: Vec<_> = actual.streams().collect();
    present.sort_unstable();
    if present != streams {
        return Err(mismatch("unexpected verification streams"));
    }
    let mut reference = Package::create(PackageType::Installer, Cursor::new(Vec::new()))?;
    let versions = version::columns(expected, Some(&sha256))?;
    schema::write(&mut reference, expected, &versions)?;
    let table_names = |db: &Db| {
        db.tables()
            .map(|t| t.name().to_owned())
            .collect::<BTreeSet<_>>()
    };
    let tables = table_names(&reference);
    if table_names(&actual) != tables {
        return Err(mismatch(
            "the package contains unexpected installation tables",
        ));
    }
    let contents = |db: &mut Db, table: &str| -> Result<Vec<Vec<Value>>> {
        let mut rows: Vec<Vec<_>> = db
            .select_rows(Select::table(table))?
            .map(|r| (0..r.len()).map(|i| r[i].clone()).collect())
            .collect();
        rows.sort();
        Ok(rows)
    };
    for table in tables {
        if expected.release.is_some() {
            let columns = |db: &Db| {
                db.get_table(&table)
                    .unwrap()
                    .columns()
                    .iter()
                    .map(|column| {
                        (
                            column.name().to_owned(),
                            column.coltype(),
                            column.is_primary_key(),
                            column.is_nullable(),
                            column.is_localizable(),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            if columns(&reference) != columns(&actual) {
                return Err(mismatch(&format!("release column mismatch in {table}")));
            }
        }
        if contents(&mut reference, &table)? != contents(&mut actual, &table)? {
            return Err(mismatch(&format!("fixture policy mismatch in {table}")));
        }
    }
    verify_native_compression(&mut actual, &versions)?;
    verify_database(actual, sha256, expected, &versions)
}

/// Check the exact native Cedar database and embedded fixture digest on the
/// host without starting an installer. Guest checks run again before each phase.
pub fn check_cedar_artifact(
    path: &Path,
    version: &str,
    executable_sha256: &str,
) -> Result<Inspection> {
    preflight_cedar(
        portable::read_local(path, MAX_MSI)?,
        version,
        executable_sha256,
    )
}

/// Read-only host check against the two pinned Bloatmark lab layouts.
pub fn check_bloatmark_artifact(
    path: &Path,
    version: &str,
    executable_sha256: &str,
) -> Result<Inspection> {
    preflight_bloatmark(
        portable::read_local(path, MAX_MSI)?,
        version,
        executable_sha256,
    )
}

#[cfg(test)]
mod tests;
