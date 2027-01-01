//! Read-back checks of a serialized package against its approved project.
use super::{
    Db, Inspection, MAX_MSI, Summary, code_page, count, guid, mismatch, preflight_tables,
    require_columns, scan, version,
};
use crate::{Result, portable, project::Project};
use msi::{LanguageId, Package, Select, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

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
        // WiX writes the whole language list, this builder what the column holds.
        let languages = |value: &Value| {
            let text = value.as_str().unwrap_or_default();
            version::fitting(text).to_owned()
        };
        if &file["Version"] != version || languages(&file["Language"]) != languages(language) {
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
            &[
                "Component_",
                "Directory_",
                "Target",
                "Name",
                "Arguments",
                "WkDir",
            ],
        )?;
        let shortcuts: Vec<_> = db.select_rows(Select::table("Shortcut"))?.collect();
        let links = p.links();
        if shortcuts.len() != links.len()
            || !links.iter().all(|link| {
                shortcuts.iter().any(|row| {
                    row["Target"].as_str() == Some("Application")
                        && row["Directory_"].as_str() == Some("ProgramMenuFolder")
                        && long_name(&row["Name"]) == link.name
                        && row["Component_"].as_str() == Some(&link.file.component)
                        && row["Arguments"].as_str().unwrap_or_default() == link.arguments
                        && row["WkDir"].as_str() == Some(link.directory)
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

pub(super) fn verify_native_compression(db: &mut Db, columns: &version::Columns) -> Result<()> {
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
    if db.database_codepage() != code_page(p) {
        return Err(mismatch("unexpected database code page"));
    }
    if p.details.is_some() {
        Summary::of(p).check(&db)?;
    }
    if p.release.is_some() {
        let summary = db.summary_info();
        if summary.page_count() != Some(500)
            || summary.languages() != [LanguageId::from_id(1033)]
            || summary.subject() != Some(p.display_name())
            || summary.author() != Some(p.manufacturer())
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

pub(super) fn verify_database(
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
    let properties: BTreeMap<_, _> = db
        .select_rows(Select::table("Property"))?
        .filter_map(|r| {
            Some((
                r["Property"].as_str()?.to_owned(),
                r["Value"].as_str()?.to_owned(),
            ))
        })
        .collect();
    if p.web_links()
        .iter()
        .any(|(name, value)| properties.get(*name).map(String::as_str) != Some(value))
    {
        return Err(mismatch("product links differ"));
    }
    if let Some(expected) = p.product_icon() {
        require_columns(&db, "Icon", &["Name", "Data"])?;
        if properties.get("ARPPRODUCTICON").map(String::as_str) != Some(p.icon_name())
            || !db
                .select_rows(Select::table("Icon"))?
                .any(|r| r["Name"].as_str() == Some(p.icon_name()) && r["Data"] == Value::Binary)
        {
            return Err(mismatch("missing product icon reference"));
        }
        let mut bytes = Vec::new();
        db.read_stream(&format!("Icon.{}", p.icon_name()))?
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
