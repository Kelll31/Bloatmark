//! Build using the Rust MSI/CAB libraries. Re-open the serialized database
//! and cabinet before reporting success. This never installs the package.
#[cfg(windows)]
mod file_version;
#[cfg(any(not(windows), test))]
mod pe;
mod schema;
mod version;

use crate::{Error, Result, portable, project::Project};
use msi::{CodePage, LanguageId, Package, PackageType, Select, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use uuid::Uuid;

type Db = Package<Cursor<Vec<u8>>>;
pub(crate) const MAX_MSI: u64 = 384 * 1024 * 1024;
fn guid(code: &str) -> Value {
    Value::Str(format!("{{{code}}}"))
}
fn mismatch(reason: &str) -> Error {
    Error::Verification(reason.into())
}

pub(crate) fn assemble(project: &Project) -> Result<Vec<u8>> {
    let versions = version::columns(project, None)?;
    let mut cabinet = cab::CabinetBuilder::new();
    // cab::read_file decompresses from the beginning of a folder. An
    // independent block chain per release file keeps read-back linear.
    let group = if project.release.is_some() {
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
    db.set_database_codepage(CodePage::Windows1252);
    let summary = db.summary_info_mut();
    summary.set_codepage(CodePage::Windows1252);
    summary.set_arch("x64");
    summary.set_languages(&[LanguageId::from_id(1033)]);
    summary.set_subject(project.display_name().to_owned());
    summary.set_author(project.manufacturer());
    summary.set_creating_application(concat!("Bloatmark ", env!("CARGO_PKG_VERSION")));
    summary.set_uuid(Uuid::new_v4()); // one package code for this physical MSI
    summary.set_page_count(500);
    summary.set_word_count(2); // long names, compressed media, machine context
    summary.set_doc_security(2);
    summary.set_creation_time_to_now();
    schema::write(&mut db, project, &versions)?;
    db.write_stream("payload.cab")?.write_all(&bytes)?;
    if let Some(icon) = project.product_icon() {
        db.write_stream("Icon.Bloatmark.ico")?.write_all(icon)?;
    }
    db.flush()?;
    Ok(db.into_inner()?.into_inner())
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
    let [member] = members.as_slice() else {
        return Err(mismatch("expected a single approved executable"));
    };
    let mut payload = Vec::new();
    cabinet
        .read_file(member)?
        .take(limit + 1)
        .read_to_end(&mut payload)?;
    if payload.len() as u64 > limit {
        return Err(mismatch("oversized verification executable"));
    }
    let expected = fixture(version, approved, payload)?;
    preflight_tables(actual, sha256, &expected)
}

fn preflight_tables(mut actual: Db, sha256: String, expected: &Project) -> Result<Inspection> {
    let mut streams = vec!["payload.cab"];
    if expected.product_icon().is_some() {
        streams.insert(0, "Icon.Bloatmark.ico");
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

fn long_name(value: &Value) -> &str {
    value
        .as_str()
        .unwrap_or_default()
        .split('|')
        .next_back()
        .unwrap_or_default()
}

fn verify_layout(db: &mut Db, p: &Project, versions: &version::Columns) -> Result<()> {
    require_columns(
        db,
        "Directory",
        &["Directory", "Directory_Parent", "DefaultDir"],
    )?;
    let mut dirs = BTreeMap::new();
    for row in db.select_rows(Select::table("Directory"))? {
        dirs.insert(
            row["Directory"].as_str().unwrap_or_default().to_owned(),
            (
                row["Directory_Parent"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                long_name(&row["DefaultDir"]).to_owned(),
            ),
        );
    }
    if !dirs
        .get("INSTALLFOLDER")
        .is_some_and(|(parent, name)| parent == "ProgramFiles64Folder" && name == &p.app_id)
        || !dirs.contains_key("ProgramFiles64Folder")
        || !dirs.contains_key("TARGETDIR")
    {
        return Err(mismatch("invalid installation root"));
    }
    for d in &p.directories {
        if !dirs
            .get(&d.id)
            .is_some_and(|(parent, name)| parent == &d.parent && name == &d.name)
        {
            return Err(mismatch("missing target directory"));
        }
    }
    require_columns(
        db,
        "Component",
        &[
            "Component",
            "ComponentId",
            "Directory_",
            "KeyPath",
            "Attributes",
        ],
    )?;
    let mut components = BTreeMap::new();
    for row in db.select_rows(Select::table("Component"))? {
        let id = row["Component"]
            .as_str()
            .ok_or_else(|| mismatch("missing component id"))?
            .to_owned();
        if row["Attributes"].as_int().unwrap_or(0) & 256 == 0 {
            return Err(mismatch("component is not x64"));
        }
        components.insert(id, row);
    }
    require_columns(db, "FeatureComponents", &["Component_", "Feature_"])?;
    let mut mapped = BTreeSet::new();
    for row in db.select_rows(Select::table("FeatureComponents"))? {
        if row["Feature_"].as_str() != Some("Application") {
            return Err(mismatch("unexpected feature"));
        }
        mapped.insert(row["Component_"].as_str().unwrap_or_default().to_owned());
    }
    if components.len() != mapped.len() || !components.keys().all(|key| mapped.contains(key)) {
        return Err(mismatch("component membership differs"));
    }
    require_columns(
        db,
        "File",
        &[
            "File",
            "Component_",
            "FileName",
            "FileSize",
            "Version",
            "Language",
            "Sequence",
        ],
    )?;
    let mut actual = BTreeMap::new();
    let mut sequence = BTreeSet::new();
    for row in db.select_rows(Select::table("File"))? {
        if !sequence.insert(
            row["Sequence"]
                .as_int()
                .ok_or_else(|| mismatch("missing file sequence"))?,
        ) {
            return Err(mismatch("duplicate file sequence"));
        }
        let id = row["File"]
            .as_str()
            .ok_or_else(|| mismatch("missing file id"))?
            .to_owned();
        actual.insert(id, row);
    }
    let mut digests = BTreeMap::new();
    for f in &p.files {
        let component = components
            .get(&f.component)
            .ok_or_else(|| mismatch("missing component"))?;
        let file = actual.get(&f.id).ok_or_else(|| mismatch("missing file"))?;
        let (version, language) = &versions.by_id[&f.id];
        if &file["Version"] != version || &file["Language"] != language {
            return Err(mismatch(
                "MSI file version or language differs from payload",
            ));
        }
        if component["ComponentId"] != guid(&f.guid)
            || component["Directory_"].as_str() != Some(&f.directory)
            || component["KeyPath"].as_str() != Some(&f.id)
            || file["Component_"].as_str() != Some(&f.component)
            || long_name(&file["FileName"]) != f.name
            || file["FileSize"].as_int() != Some(f.bytes.len() as i32)
        {
            return Err(mismatch(
                "MSI key path or file metadata differs from approved content",
            ));
        }
        digests.insert(f.id.as_str(), (f.digest.as_str(), f.bytes.len()));
    }
    if p.has_shortcut() {
        require_columns(
            db,
            "Shortcut",
            &["Component_", "Directory_", "Target", "Name"],
        )?;
        let shortcuts: Vec<_> = db.select_rows(Select::table("Shortcut"))?.collect();
        if shortcuts.len() != p.files.iter().filter(|f| f.shortcut).count()
            || !p.files.iter().filter(|f| f.shortcut).all(|file| {
                shortcuts.iter().any(|row| {
                    row["Target"].as_str() == Some("Application")
                        && row["Directory_"].as_str() == Some("ProgramMenuFolder")
                        && long_name(&row["Name"]) == p.menu_item(file).1
                        && row["Component_"].as_str() == Some(&file.component)
                })
            })
        {
            return Err(mismatch("shortcut differs from approved content"));
        }
    } else if count(db, "Shortcut")? != 0 {
        return Err(mismatch("unexpected shortcut"));
    }
    if p.registry_guid.is_some() {
        require_columns(
            db,
            "Registry",
            &["Root", "Key", "Value", "Name", "Component_"],
        )?;
        let rows: Vec<_> = db.select_rows(Select::table("Registry"))?.collect();
        if rows.len() != 1
            || rows[0]["Root"].as_int() != Some(2)
            || rows[0]["Key"].as_str() != Some(&format!("Software\\Bloatmark\\{}", p.app_id))
            || rows[0]["Name"].as_str() != Some("ProductVersion")
            || rows[0]["Value"].as_str() != Some(&p.version)
            || rows[0]["Component_"].as_str() != Some("ProductReg")
        {
            return Err(mismatch("unexpected registry value"));
        }
    } else if count(db, "Registry")? != 0 {
        return Err(mismatch("unexpected registry value"));
    }
    require_columns(db, "Media", &["Cabinet"])?;
    let cabinets: Vec<_> = db
        .select_rows(Select::table("Media"))?
        .filter_map(|row| row["Cabinet"].as_str().map(str::to_owned))
        .collect();
    if cabinets.is_empty() {
        return Err(mismatch("no cabinet"));
    }
    for cabinet in cabinets {
        let stream = cabinet
            .strip_prefix('#')
            .ok_or_else(|| mismatch("external cabinet"))?;
        let mut bytes = vec![];
        db.read_stream(stream)?
            .take(MAX_MSI)
            .read_to_end(&mut bytes)?;
        let mut cab = cab::Cabinet::new(Cursor::new(bytes))?;
        let members: Vec<_> = cab
            .folder_entries()
            .flat_map(|f| f.file_entries())
            .map(|file| file.name().to_owned())
            .collect();
        for member in members {
            let (expected, length) = digests
                .remove(member.as_str())
                .ok_or_else(|| mismatch("unexpected cabinet member"))?;
            let mut raw = Vec::new();
            cab.read_file(&member)?
                .take(length as u64 + 1)
                .read_to_end(&mut raw)?;
            if raw.len() != length || portable::digest(&raw) != expected {
                return Err(mismatch("cabinet digest differs"));
            }
        }
    }
    if !digests.is_empty() {
        return Err(mismatch("missing cabinet members"));
    }
    Ok(())
}

fn verify_upgrade(db: &mut Db, p: &Project) -> Result<()> {
    require_columns(db, "InstallExecuteSequence", &["Action", "Sequence"])?;
    let mut seq = BTreeMap::new();
    for row in db.select_rows(Select::table("InstallExecuteSequence"))? {
        seq.insert(
            row["Action"].as_str().unwrap_or_default().to_owned(),
            row["Sequence"].as_int().unwrap_or(0),
        );
    }
    let mut last = 0;
    for action in [
        "FindRelatedProducts",
        "LaunchConditions",
        "InstallValidate",
        "InstallInitialize",
        "RemoveExistingProducts",
        "ProcessComponents",
        "RemoveFiles",
        "InstallFiles",
        "RegisterProduct",
        "PublishProduct",
        "InstallFinalize",
    ] {
        let position = seq.get(action).copied().unwrap_or(0);
        if position <= last {
            return Err(mismatch(&format!("invalid position of {action}")));
        }
        last = position;
    }
    require_columns(
        db,
        "Upgrade",
        &[
            "UpgradeCode",
            "VersionMin",
            "VersionMax",
            "Attributes",
            "ActionProperty",
        ],
    )?;
    let mut older = false;
    let mut newer = None;
    for row in db.select_rows(Select::table("Upgrade"))? {
        if row["UpgradeCode"] != guid(&p.upgrade) {
            return Err(mismatch("foreign upgrade family"));
        }
        let flags = row["Attributes"].as_int().unwrap_or(0);
        if row["VersionMax"].as_str() == Some(&p.version) && flags & (2 | 512) == 0 {
            older = true;
        }
        if row["VersionMin"].as_str() == Some(&p.version) && flags & 2 != 0 {
            newer = row["ActionProperty"].as_str().map(str::to_owned);
        }
    }
    let guard = newer.ok_or_else(|| mismatch("missing downgrade detection"))?;
    require_columns(db, "LaunchCondition", &["Condition"])?;
    if !older
        || !db.select_rows(Select::table("LaunchCondition"))?.any(|r| {
            r["Condition"]
                .as_str()
                .is_some_and(|s| s.contains(&format!("NOT {guard}")))
        })
    {
        return Err(mismatch("missing upgrade rule or downgrade guard"));
    }
    Ok(())
}

fn verify_native_compression(db: &mut Db, columns: &version::Columns) -> Result<()> {
    require_columns(db, "File", &["Attributes"])?;
    if db.summary_info().word_count() != Some(2)
        || db
            .select_rows(Select::table("File"))?
            .any(|row| row["Attributes"] != Value::Int(columns.attributes))
    {
        return Err(mismatch("unexpected native MSI media or file attributes"));
    }
    Ok(())
}

pub(crate) fn verify_bytes(bytes: Vec<u8>, p: &Project) -> Result<Inspection> {
    let sha256 = portable::digest(&bytes);
    let mut db = Package::open(Cursor::new(bytes))?;
    if p.release.is_some() {
        let summary = db.summary_info();
        if summary.page_count() != Some(500)
            || summary.languages() != [LanguageId::from_id(1033)]
            || summary.subject() != Some(p.display_name())
            || summary.author() != Some(p.manufacturer())
            || db.database_codepage() != CodePage::Windows1252
        {
            return Err(mismatch("unexpected release summary"));
        }
        return preflight_tables(db, sha256, p);
    }
    let versions = version::columns(p, Some(&sha256))?;
    verify_native_compression(&mut db, &versions)?;
    verify_database(db, sha256, p, &versions)
}

// WiX owns its File.Attributes defaults. Only the trusted build backend
// selects this path. Guest preflight always requires the exact native schema.
pub(crate) fn verify_wix_bytes(bytes: Vec<u8>, p: &Project) -> Result<Inspection> {
    let sha256 = portable::digest(&bytes);
    let db = Package::open(Cursor::new(bytes))?;
    let versions = version::columns(p, Some(&sha256))?;
    verify_database(db, sha256, p, &versions)
}

fn verify_database(
    mut db: Db,
    sha256: String,
    p: &Project,
    versions: &version::Columns,
) -> Result<Inspection> {
    let result = scan(&mut db, sha256)?;
    if result.product_name != p.display_name()
        || result.version != p.version
        || result.arch != "x64"
        || result.manufacturer != p.manufacturer()
        || result.product_code != format!("{{{}}}", p.product)
        || result.upgrade_code != format!("{{{}}}", p.upgrade)
        || result.package_code.is_empty()
        || result.package_code == result.product_code
        || result.custom_actions != 0
        || result.file_count != p.files.len()
        || result.component_count
            != p.files.len()
                + usize::from(p.registry_guid.is_some())
                + usize::from(p.release.is_some())
    {
        return Err(mismatch(
            "product, architecture, component count or action policy differs",
        ));
    }
    if let Some(expected) = p.product_icon() {
        require_columns(&db, "Icon", &["Name", "Data"])?;
        if !db.select_rows(Select::table("Property"))?.any(|r| {
            r["Property"].as_str() == Some("ARPPRODUCTICON")
                && r["Value"].as_str() == Some("Bloatmark.ico")
        }) || !db
            .select_rows(Select::table("Icon"))?
            .any(|r| r["Name"].as_str() == Some("Bloatmark.ico") && r["Data"] == Value::Binary)
        {
            return Err(mismatch("missing product icon reference"));
        }
        let mut bytes = Vec::new();
        db.read_stream("Icon.Bloatmark.ico")?
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes != expected {
            return Err(mismatch("product icon differs"));
        }
    }
    verify_layout(&mut db, p, versions)?;
    verify_upgrade(&mut db, p)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_preflight_ties_tables_and_payload_to_the_enrolled_fixture() {
        let bytes = b"fixture bytes, never executed".to_vec();
        let hash = portable::digest(&bytes);
        let project = Project::expected_cedar("1.0.0", &hash, bytes).unwrap();
        let msi = assemble(&project).unwrap();
        let info = preflight_cedar(msi.clone(), "1.0.0", &hash).unwrap();
        assert_eq!(info.product_name, "local.cedar");
        assert_eq!(info.sha256, portable::digest(&msi));
        assert!(preflight_cedar(msi.clone(), "1.1.0", &hash).is_err());
        assert!(preflight_cedar(msi.clone(), "1.0.0", &"f".repeat(64)).is_err());
        let mut edited = Package::open(Cursor::new(msi)).unwrap();
        edited
            .insert_rows(msi::Insert::into("Property").row(vec![
                Value::Str("ADDITIONAL_SETTING".into()),
                Value::Str("1".into()),
            ]))
            .unwrap();
        let tampered = edited.into_inner().unwrap().into_inner();
        assert!(preflight_cedar(tampered, "1.0.0", &hash).is_err());
    }

    #[test]
    fn native_compression_is_declared_once_and_matches_the_exact_profile() {
        let bytes = b"fixture bytes, never executed".to_vec();
        let hash = portable::digest(&bytes);
        let project = Project::expected_cedar("1.0.0", &hash, bytes).unwrap();
        let package = assemble(&project).unwrap();
        let mut db = Package::open(Cursor::new(package.clone())).unwrap();
        assert_eq!(db.summary_info().word_count(), Some(2));
        let file = db
            .select_rows(Select::table("File"))
            .unwrap()
            .next()
            .unwrap();
        assert_eq!(file["Attributes"], Value::Int(0));
        verify_bytes(package.clone(), &project).unwrap();
        preflight_cedar(package.clone(), "1.0.0", &hash).unwrap();

        // Redundant compression, explicit uncompressed media, unrelated flags
        // and a nullable value must all be rejected even with the approved CAB.
        for value in [
            Value::Int(0x4000),
            Value::Int(0x2000),
            Value::Int(512),
            Value::Null,
        ] {
            let mut changed = Package::open(Cursor::new(package.clone())).unwrap();
            changed
                .update_rows(msi::Update::table("File").set("Attributes", value))
                .unwrap();
            let tampered = changed.into_inner().unwrap().into_inner();
            assert!(verify_bytes(tampered.clone(), &project).is_err());
            assert!(preflight_cedar(tampered, "1.0.0", &hash).is_err());
        }

        for flags in [0, 3] {
            let mut changed = Package::open(Cursor::new(package.clone())).unwrap();
            changed.summary_info_mut().set_word_count(flags);
            let tampered = changed.into_inner().unwrap().into_inner();
            assert!(verify_bytes(tampered.clone(), &project).is_err());
            assert!(preflight_cedar(tampered, "1.0.0", &hash).is_err());
        }
    }

    #[test]
    fn wix_keeps_its_own_file_attribute_policy() {
        let bytes = b"fixture bytes, never executed".to_vec();
        let hash = portable::digest(&bytes);
        let project = Project::expected_cedar("1.0.0", &hash, bytes).unwrap();
        let mut db = Package::open(Cursor::new(assemble(&project).unwrap())).unwrap();
        db.update_rows(msi::Update::table("File").set("Attributes", Value::Int(512)))
            .unwrap();
        let profile = db.into_inner().unwrap().into_inner();
        verify_wix_bytes(profile.clone(), &project).unwrap();
        assert!(verify_bytes(profile.clone(), &project).is_err());
        assert!(preflight_cedar(profile, "1.0.0", &hash).is_err());
    }

    #[test]
    fn file_table_uses_the_pe_resource_and_rejects_rewrites() {
        let bytes = pe::fixture();
        let hash = portable::digest(&bytes);
        let project = Project::expected_bloatmark("0.1.1", &hash, bytes).unwrap();
        let package = assemble(&project).unwrap();
        let mut db = Package::open(Cursor::new(package.clone())).unwrap();
        let file = db
            .select_rows(Select::table("File"))
            .unwrap()
            .next()
            .unwrap();
        assert_eq!(file["Version"].as_str(), Some("7.12.345.6"));
        assert_eq!(file["Language"].as_str(), Some("1033"));
        verify_bytes(package.clone(), &project).unwrap();
        preflight_bloatmark(package.clone(), "0.1.1", &hash).unwrap();
        for (ver, lang) in [
            (Value::Null, Value::Null),
            (Value::Str("0.1.1.0".into()), Value::Str("1033".into())),
            (Value::Str("7.12.345.6".into()), Value::Str("1034".into())),
        ] {
            let mut changed = Package::open(Cursor::new(package.clone())).unwrap();
            changed
                .update_rows(
                    msi::Update::table("File")
                        .set("Version", ver)
                        .set("Language", lang),
                )
                .unwrap();
            let tampered = changed.into_inner().unwrap().into_inner();
            assert!(verify_bytes(tampered.clone(), &project).is_err());
            assert!(preflight_bloatmark(tampered, "0.1.1", &hash).is_err());
        }
    }

    #[test]
    fn unversioned_pe_keeps_both_columns_null() {
        let mut image = pe::fixture();
        // Clear the PE32+ resource data directory, leaving no version resource.
        image[280..288].fill(0);
        let hash = portable::digest(&image);
        let project = Project::expected_cedar("1.0.0", &hash, image).unwrap();
        let package = assemble(&project).unwrap();
        preflight_cedar(package.clone(), "1.0.0", &hash).unwrap();
        let mut db = Package::open(Cursor::new(package)).unwrap();
        let file = db
            .select_rows(Select::table("File"))
            .unwrap()
            .next()
            .unwrap();
        assert_eq!(file["Version"], Value::Null);
        assert_eq!(file["Language"], Value::Null);
    }

    #[test]
    fn bloatmark_verification_requires_exact_versions_link_icon_and_executable() {
        let v1 = b"first harmless fixture".to_vec();
        let v2 = b"second harmless fixture".to_vec();
        let hash = portable::digest(&v1);
        let hash2 = portable::digest(&v2);
        let first = Project::expected_bloatmark("0.1.0", &hash, v1).unwrap();
        let next = Project::expected_bloatmark("0.1.1", &hash2, v2).unwrap();
        let bytes = assemble(&first).unwrap();
        let a = preflight_bloatmark(bytes.clone(), "0.1.0", &hash).unwrap();
        let b = preflight_bloatmark(assemble(&next).unwrap(), "0.1.1", &hash2).unwrap();
        assert_eq!(a.product_name, "Bloatmark");
        assert_eq!(a.upgrade_code, b.upgrade_code);
        assert_ne!(a.product_code, b.product_code);
        assert!(a.tables.iter().any(|t| t == "Icon"));
        assert!(!a.tables.iter().any(|t| t == "Registry"));
        assert!(preflight_bloatmark(bytes.clone(), "0.1.0", &hash2).is_err());
        assert!(preflight_bloatmark(bytes.clone(), "0.1.1", &hash).is_err());
        assert!(preflight_bloatmark(bytes.clone(), "0.1.2", &hash).is_err());
        assert!(preflight_cedar(bytes.clone(), "1.0.0", &hash).is_err());
        for stream in ["Icon.Bloatmark.ico", "unexpected.bin"] {
            let mut db = Package::open(Cursor::new(bytes.clone())).unwrap();
            db.write_stream(stream)
                .unwrap()
                .write_all(b"changed")
                .unwrap();
            assert!(
                preflight_bloatmark(db.into_inner().unwrap().into_inner(), "0.1.0", &hash).is_err()
            );
        }
        let mut no_menu = first;
        no_menu.files[0].shortcut = false;
        assert!(preflight_bloatmark(assemble(&no_menu).unwrap(), "0.1.0", &hash).is_err());
    }
}
