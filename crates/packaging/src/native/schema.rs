//! Windows Installer database v500. Keep authoring data strongly separated
//! from queries. Only standard actions appear in the execution sequence.
use super::{Db, guid, version::Columns};
use crate::{Result, project::Project};
use msi::{
    Column, Insert, Value,
    Value::{Int, Null},
};

fn text(s: impl AsRef<str>) -> Value {
    Value::Str(s.as_ref().to_owned())
}
fn id(s: &str) -> Column {
    Column::build(s).primary_key().id_string(72)
}
fn reference(s: &str, table: &str) -> Column {
    Column::build(s).foreign_key(table, 1).id_string(72)
}
fn field(s: &str, n: usize) -> Column {
    Column::build(s).nullable().string(n)
}
fn key(s: &str, n: usize) -> Column {
    Column::build(s).nullable().primary_key().string(n)
}
fn short(s: &str) -> Column {
    Column::build(s).int16()
}
fn optional_short(s: &str) -> Column {
    Column::build(s).nullable().int16()
}
fn table(db: &mut Db, name: &str, cols: Vec<Column>, rows: Vec<Vec<Value>>) -> Result<()> {
    db.create_table(name, cols)?;
    db.insert_rows(Insert::into(name).rows(rows))?;
    Ok(())
}

// The long filename grammar also needs a distinct short name. The ordinal,
// category and tilde (forbidden in imported names) keep each alias unique.
fn filename(category: char, index: usize, name: &str) -> Value {
    // Short names allow only plain ASCII, whatever the long extension is.
    let ext: String = name
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(3)
        .collect();
    let mut alias = format!("{category}~{index:05X}");
    if !ext.is_empty() {
        alias.push('.');
        alias.push_str(&ext.to_ascii_uppercase());
    }
    text(format!("{alias}|{name}"))
}

pub(super) fn write(db: &mut Db, p: &Project, versions: &Columns) -> Result<()> {
    table(
        db,
        "Property",
        vec![
            id("Property"),
            Column::build("Value").localizable().string(0),
        ],
        vec![
            vec![text("ProductCode"), guid(&p.product)],
            vec![text("UpgradeCode"), guid(&p.upgrade)],
            vec![text("ProductVersion"), text(&p.version)],
            vec![text("ProductLanguage"), text("1033")],
            vec![text("ProductName"), text(p.display_name())],
            vec![text("Manufacturer"), text(p.manufacturer())],
            vec![text("ALLUSERS"), text("1")],
            vec![text("INSTALLLEVEL"), text("1")],
            vec![text("SecureCustomProperties"), text("BM_OLDER;BM_NEWER")],
        ],
    )?;
    for (property, value) in p.web_links() {
        db.insert_rows(Insert::into("Property").row(vec![text(property), text(value)]))?;
    }
    if p.product_icon().is_some() {
        db.insert_rows(
            Insert::into("Property").row(vec![text("ARPPRODUCTICON"), text(p.icon_name())]),
        )?;
        table(
            db,
            "Icon",
            vec![
                Column::build("Name").primary_key().id_string(57),
                Column::build("Data")
                    .category(msi::Category::Binary)
                    .binary(),
            ],
            vec![vec![text(p.icon_name()), Value::Binary]],
        )?;
    }
    table(
        db,
        "Upgrade",
        vec![
            Column::build("UpgradeCode").primary_key().string(38),
            key("VersionMin", 20),
            key("VersionMax", 20),
            key("Language", 255),
            Column::build("Attributes").primary_key().int32(),
            field("Remove", 255),
            Column::build("ActionProperty").id_string(72),
        ],
        vec![
            // Exclusive upper bound, migrate selected features from older builds.
            vec![
                guid(&p.upgrade),
                Null,
                text(&p.version),
                Null,
                Int(1),
                Null,
                text("BM_OLDER"),
            ],
            // OnlyDetect + VersionMinInclusive. Equal-version payload changes must
            // get a new release number. Windows Installer excludes this ProductCode.
            vec![
                guid(&p.upgrade),
                text(&p.version),
                Null,
                Null,
                Int(258),
                Null,
                text("BM_NEWER"),
            ],
        ],
    )?;
    table(
        db,
        "LaunchCondition",
        vec![
            Column::build("Condition").primary_key().string(255),
            Column::build("Description").localizable().string(255),
        ],
        vec![
            vec![
                text("Installed OR NOT BM_NEWER"),
                text("A newer or equal version is already installed."),
            ],
            vec![
                text("VersionNT64"),
                text("A 64-bit Windows installation is required."),
            ],
        ],
    )?;
    let mut dirs = vec![
        vec![text("TARGETDIR"), Null, text("SourceDir")],
        vec![text("ProgramFiles64Folder"), text("TARGETDIR"), text(".")],
        vec![
            text("INSTALLFOLDER"),
            text("ProgramFiles64Folder"),
            filename('D', 0, &p.app_id),
        ],
    ];
    if p.has_shortcut() {
        dirs.push(vec![
            text("ProgramMenuFolder"),
            text("TARGETDIR"),
            text("."),
        ]);
    }
    for (i, d) in p.directories.iter().enumerate() {
        dirs.push(vec![
            text(&d.id),
            text(&d.parent),
            filename('D', i + 1, &d.name),
        ]);
    }
    table(
        db,
        "Directory",
        vec![
            id("Directory"),
            Column::build("Directory_Parent")
                .nullable()
                .foreign_key("Directory", 1)
                .id_string(72),
            Column::build("DefaultDir").localizable().string(255),
        ],
        dirs,
    )?;
    table(
        db,
        "Feature",
        vec![
            Column::build("Feature").primary_key().id_string(38),
            field("Feature_Parent", 38),
            Column::build("Title").nullable().localizable().string(64),
            Column::build("Description")
                .nullable()
                .localizable()
                .string(255),
            optional_short("Display"),
            short("Level"),
            field("Directory_", 72),
            short("Attributes"),
        ],
        vec![vec![
            text("Application"),
            Null,
            text(p.display_name().chars().take(64).collect::<String>()),
            Null,
            Int(1),
            Int(1),
            text("INSTALLFOLDER"),
            Int(0),
        ]],
    )?;

    let mut components = vec![];
    let mut mappings = vec![];
    let mut files = vec![];
    for (i, f) in p.files.iter().enumerate() {
        components.push(vec![
            text(&f.component),
            guid(&f.guid),
            text(&f.directory),
            Int(256),
            Null,
            text(&f.id),
        ]);
        mappings.push(vec![text("Application"), text(&f.component)]);
        let (version, language) = &versions.by_id[&f.id];
        files.push(vec![
            text(&f.id),
            text(&f.component),
            filename('F', i, &f.name),
            Int(f.bytes.len() as i32),
            version.clone(),
            language.clone(),
            Int(versions.attributes),
            Int(i as i32 + 1),
        ]);
    }
    if let Some(reg) = &p.registry_guid {
        components.push(vec![
            text("ProductReg"),
            guid(reg),
            text("INSTALLFOLDER"),
            Int(260),
            Null,
            text("ProductVersionReg"),
        ]);
        mappings.push(vec![text("Application"), text("ProductReg")]);
    }
    if let Some(folder) = p.series_guid() {
        components.push(vec![
            text("SeriesComponent"),
            guid(&folder),
            text("SeriesFolder"),
            Int(256),
            Null,
            Null,
        ]);
        mappings.push(vec![text("Application"), text("SeriesComponent")]);
    }
    table(
        db,
        "Component",
        vec![
            id("Component"),
            field("ComponentId", 38),
            reference("Directory_", "Directory"),
            short("Attributes"),
            field("Condition", 255),
            field("KeyPath", 72),
        ],
        components,
    )?;
    table(
        db,
        "FeatureComponents",
        vec![
            Column::build("Feature_")
                .primary_key()
                .foreign_key("Feature", 1)
                .id_string(38),
            Column::build("Component_")
                .primary_key()
                .foreign_key("Component", 1)
                .id_string(72),
        ],
        mappings,
    )?;
    table(
        db,
        "File",
        vec![
            id("File"),
            reference("Component_", "Component"),
            Column::build("FileName").localizable().string(255),
            Column::build("FileSize").int32(),
            field("Version", 72),
            field("Language", 20),
            optional_short("Attributes"),
            short("Sequence"),
        ],
        files,
    )?;
    table(
        db,
        "Media",
        vec![
            Column::build("DiskId").primary_key().int16(),
            short("LastSequence"),
            Column::build("DiskPrompt")
                .nullable()
                .localizable()
                .string(64),
            field("Cabinet", 255),
            field("VolumeLabel", 32),
            field("Source", 72),
        ],
        vec![vec![
            Int(1),
            Int(p.files.len() as i32),
            Null,
            text("#payload.cab"),
            Null,
            Null,
        ]],
    )?;
    if p.registry_guid.is_some() {
        table(
            db,
            "Registry",
            vec![
                id("Registry"),
                short("Root"),
                Column::build("Key").localizable().string(255),
                Column::build("Name").nullable().localizable().string(255),
                Column::build("Value").nullable().localizable().string(0),
                reference("Component_", "Component"),
            ],
            vec![vec![
                text("ProductVersionReg"),
                Int(2),
                text(format!("Software\\Bloatmark\\{}", p.app_id)),
                text("ProductVersion"),
                text(&p.version),
                text("ProductReg"),
            ]],
        )?;
    }
    if p.release.is_some() {
        table(
            db,
            "CreateFolder",
            vec![
                Column::build("Directory_")
                    .primary_key()
                    .foreign_key("Directory", 1)
                    .id_string(72),
                Column::build("Component_")
                    .primary_key()
                    .foreign_key("Component", 1)
                    .id_string(72),
            ],
            vec![vec![text("SeriesFolder"), text("SeriesComponent")]],
        )?;
    }
    if p.has_shortcut() {
        table(
            db,
            "Shortcut",
            vec![
                id("Shortcut"),
                reference("Directory_", "Directory"),
                Column::build("Name").localizable().string(128),
                reference("Component_", "Component"),
                Column::build("Target").string(72),
                field("Arguments", 255),
                Column::build("Description")
                    .nullable()
                    .localizable()
                    .string(255),
                optional_short("Hotkey"),
                field("Icon_", 72),
                optional_short("IconIndex"),
                optional_short("ShowCmd"),
                field("WkDir", 72),
                field("DisplayResourceDLL", 255),
                Column::build("DisplayResourceId").nullable().int32(),
                field("DescriptionResourceDLL", 255),
                Column::build("DescriptionResourceId").nullable().int32(),
            ],
            p.links()
                .into_iter()
                .enumerate()
                .map(|(index, link)| {
                    vec![
                        text(&link.id),
                        text("ProgramMenuFolder"),
                        filename('S', index, link.name),
                        text(&link.file.component),
                        text("Application"),
                        if link.arguments.is_empty() {
                            Null
                        } else {
                            text(&link.arguments)
                        },
                        Null,
                        Null,
                        Null,
                        Null,
                        Int(1),
                        text(link.directory),
                        Null,
                        Null,
                        Null,
                        Null,
                    ]
                })
                .collect(),
        )?;
    }
    let mut actions = vec![
        ("FindRelatedProducts", 25),
        ("LaunchConditions", 100),
        ("ValidateProductID", 700),
        ("CostInitialize", 800),
        ("FileCost", 900),
        ("CostFinalize", 1000),
        ("MigrateFeatureStates", 1200),
        ("InstallValidate", 1400),
        ("InstallInitialize", 1500),
        ("RemoveExistingProducts", 1501),
        ("ProcessComponents", 1600),
        ("UnpublishFeatures", 1800),
        ("RemoveFiles", 3500),
        ("RemoveFolders", 3600),
        ("CreateFolders", 3700),
        ("InstallFiles", 4000),
        ("RegisterUser", 6000),
        ("RegisterProduct", 6100),
        ("PublishFeatures", 6300),
        ("PublishProduct", 6400),
        ("InstallFinalize", 6600),
    ];
    if p.has_shortcut() {
        actions.extend([("RemoveShortcuts", 3200), ("CreateShortcuts", 4500)]);
    }
    if p.registry_guid.is_some() {
        actions.extend([
            ("RemoveRegistryValues", 2600),
            ("WriteRegistryValues", 5000),
        ]);
    }
    table(
        db,
        "InstallExecuteSequence",
        vec![
            id("Action"),
            field("Condition", 255),
            optional_short("Sequence"),
        ],
        actions
            .into_iter()
            .map(|(action, seq)| vec![text(action), Null, Int(seq)])
            .collect(),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_keep_the_extension_characters_of_version_one() {
        for (name, short) in [
            ("a.x-y", "F~00001.X-Y"),
            ("b.a_b1", "F~00001.A_B"),
            ("app.exe", "F~00001.EXE"),
            ("настройки.конфиг", "F~00001"),
        ] {
            assert_eq!(filename('F', 1, name), text(format!("{short}|{name}")));
        }
    }
}
