//! Shared intermediate representation consumed by both backends. Content is
//! verified on the same buffers later written to the cabinet or project.
use crate::{
    Decision, Error, Plan, Product, Result, Shortcut,
    names::{self, fold, xml},
    portable, product,
    release::Release,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use uuid::Uuid;

pub(crate) fn bloatmark_example(app_id: &str, executable: &str) -> bool {
    app_id == "local.bloatmark" && executable == "app/bloatmark.exe"
}

pub(crate) const PUBLISHER: &str = "Bloatmark Local";
pub(crate) const WIX_VERSION: &str = "7.0.1";

// RFC 9562 UUIDv8: the first 128 SHA-256 bits, with UUID version and variant.
// Domains separate families, products, key paths and generated XML names.
fn identity(domain: &str, key: &str) -> String {
    let digest = Sha256::digest(format!("bloatmark/{domain}/machine/x64/v1\0{key}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
        .hyphenated()
        .to_string()
        .to_uppercase()
}

pub(crate) fn file_identity(app_id: &str, relative: &str) -> (String, String) {
    let key = format!("{app_id}/{}", fold(relative));
    let guid = identity("file-component", &key);
    (key, guid)
}

pub(crate) fn file_id(app_id: &str, relative: &str) -> String {
    name("F", &file_identity(app_id, relative).0)
}

pub(crate) fn upgrade_code(app_id: &str) -> String {
    identity("upgrade", app_id)
}
fn name(prefix: &str, key: &str) -> String {
    format!("{prefix}{}", identity("symbol", key).replace('-', ""))
}

pub(crate) struct Directory {
    pub id: String,
    pub parent: String,
    pub name: String,
}

pub(crate) struct Payload {
    pub id: String,
    pub component: String,
    pub guid: String,
    pub directory: String,
    pub name: String,
    pub target: String,
    pub digest: String,
    pub bytes: Vec<u8>,
    pub shortcut: bool,
}

/// Operator data of a version 2 plan.
pub(crate) struct Details {
    product: Product,
    icon: Option<Vec<u8>>,
    shortcuts: Vec<Shortcut>,
}

fn wix_shortcut(link: &Link) -> String {
    let arguments = if link.arguments.is_empty() {
        String::new()
    } else {
        format!(" Arguments=\"{}\"", wix(&link.arguments))
    };
    format!(
        "          <Shortcut Id=\"{}\" Name=\"{}\"{arguments} Directory=\"ProgramMenuFolder\" WorkingDirectory=\"{}\" Advertise=\"yes\" />\n",
        link.id,
        wix(link.name),
        link.directory
    )
}

/// One advertised Start menu shortcut, ready for either backend.
pub(crate) struct Link<'a> {
    pub id: String,
    pub file: &'a Payload,
    pub name: &'a str,
    /// Escaped for the Formatted column. Empty means no arguments.
    pub arguments: String,
    pub directory: &'a str,
}

/// Text for a WiX attribute: XML entities, then preprocessor variables and
/// binder references that a file name must never trigger.
fn wix(text: &str) -> String {
    ["loc.", "wix.", "bind."]
        .iter()
        .fold(xml(text).replace('$', "$$"), |text, variable| {
            text.replace(&format!("!({variable}"), &format!("!!({variable}"))
        })
}

pub(crate) struct Project {
    pub details: Option<Details>,
    pub app_id: String,
    pub version: String,
    pub upgrade: String,
    pub product: String,
    pub directories: Vec<Directory>,
    pub files: Vec<Payload>,
    pub registry_guid: Option<String>,
    pub release: Option<Release>,
}

impl Project {
    pub fn resolve(plan: &Plan, store: &Path) -> Result<Self> {
        plan.lint().require_ready()?;
        let (source, original) = portable::manifest(plan)?;
        if plan.kind != "portable"
            || source != plan.source_sha256
            || portable::get(store, &source)? != original
        {
            return Err(Error::Blocked(
                "source identity is not in this private store".into(),
            ));
        }
        Self::from_plan(plan, |hash| portable::get(store, hash))
    }

    /// Compose an approved plan. The reader answers with bytes that match the
    /// requested digest.
    pub fn from_plan(plan: &Plan, mut read: impl FnMut(&str) -> Result<Vec<u8>>) -> Result<Self> {
        let selected = plan
            .entries
            .iter()
            .filter(|e| e.decision == Decision::Include)
            .map(|e| (e.kind.as_str(), e.target.as_str(), e.source_ref.as_deref()))
            .collect();
        let mut project = Self::compose(&plan.app_id, &plan.version, selected, &mut read)?;
        if let Some(product) = &plan.product {
            let key = serde_json::to_string(&(&project.product, product, &plan.shortcuts))?;
            project.product = identity("product-v2", &key);
            project.details = Some(Details {
                product: product.clone(),
                icon: product
                    .icon
                    .as_deref()
                    .map(|hash| {
                        read(hash).and_then(product::checked_icon).map_err(|e| {
                            Error::Blocked(format!("choose the product icon again: {e}"))
                        })
                    })
                    .transpose()?,
                shortcuts: plan.shortcuts.clone(),
            });
        }
        Ok(project)
    }

    /// An independent, fixed expectation for the two guest MSI fixtures.
    /// Only the executable bytes are sourced from the incoming cabinet. They
    /// have to match the private guest enrollment before we inspect its tables.
    pub fn expected_cedar(version: &str, digest: &str, bytes: Vec<u8>) -> Result<Self> {
        if !matches!(version, "1.0.0" | "1.1.0") || portable::digest(&bytes) != digest {
            return Err(Error::Verification(
                "cabinet differs from the enrolled Cedar binary".into(),
            ));
        }
        let mut data = Some(bytes);
        Self::compose(
            "local.cedar",
            version,
            vec![
                ("file", "app/Cedar.exe", Some(digest)),
                ("shortcut", "menu/Start.lnk", Some(digest)),
                ("registry", "registry/ProductVersion", None),
            ],
            |_| {
                data.take()
                    .ok_or_else(|| Error::Verification("duplicate fixture payload".into()))
            },
        )
    }

    /// The lab-only Bloatmark package is the single CLI/GUI executable and
    /// advertised menu link from examples/bloatmark_package.rs. No registry
    /// component, custom action or caller-controlled path is permitted.
    pub fn expected_bloatmark(version: &str, digest: &str, bytes: Vec<u8>) -> Result<Self> {
        if !matches!(version, "0.1.0" | "0.1.1") || portable::digest(&bytes) != digest {
            return Err(Error::Verification(
                "cabinet differs from the approved Bloatmark binary".into(),
            ));
        }
        let mut data = Some(bytes);
        Self::compose(
            "local.bloatmark",
            version,
            vec![
                ("file", "app/bloatmark.exe", Some(digest)),
                ("shortcut", "menu/Start.lnk", Some(digest)),
            ],
            |_| {
                data.take()
                    .ok_or_else(|| Error::Verification("duplicate fixture payload".into()))
            },
        )
    }

    /// Only the fixed, checksum-pinned desktop release may import its bundled
    /// SQLite demo or author two shortcuts. Ordinary imports stay restricted.
    pub(crate) fn desktop(release: &Release, objects: BTreeMap<String, Vec<u8>>) -> Result<Self> {
        let files = release.files();
        let targets: Vec<_> = files.keys().map(|name| format!("app/{name}")).collect();
        let mut selected: Vec<_> = targets
            .iter()
            .zip(files.values())
            .map(|(target, hash)| ("file", target.as_str(), Some(hash.as_str())))
            .collect();
        selected.extend([
            ("shortcut", "menu/Bloatmark.lnk", Some(release.exe_sha256())),
            (
                "shortcut",
                "menu/Bloatmark Studio.lnk",
                Some(release.studio_sha256()),
            ),
        ]);
        let mut project =
            Self::compose(crate::release::APP, release.version(), selected, |hash| {
                objects
                    .get(hash)
                    .cloned()
                    .ok_or_else(|| Error::Verification("missing release object".into()))
            })?;
        project.release = Some(release.clone());
        // The published ZIP contains this deliberately empty directory. The
        // Index loader uses it to distinguish a bundled catalog from no site.
        project.directories.push(Directory {
            id: "SeriesFolder".into(),
            parent: name("D", "/site/v1"),
            name: "series".into(),
        });
        Ok(project)
    }

    fn compose(
        app_id: &str,
        version: &str,
        mut selected: Vec<(&str, &str, Option<&str>)>,
        mut read: impl FnMut(&str) -> Result<Vec<u8>>,
    ) -> Result<Self> {
        selected.sort_by_key(|e| e.1);
        let shortcuts: BTreeSet<_> = selected
            .iter()
            .filter(|e| e.0 == "shortcut")
            .filter_map(|e| e.2)
            .collect();
        let registry = selected.iter().any(|e| e.0 == "registry");
        let key = serde_json::to_string(&(app_id, version, &selected))?;
        let mut project = Self {
            details: None,
            app_id: app_id.to_owned(),
            version: version.to_owned(),
            upgrade: upgrade_code(app_id),
            product: identity("product", &key),
            directories: vec![],
            files: vec![],
            registry_guid: registry.then(|| identity("registry-version", app_id)),
            release: None,
        };
        let mut dirs = BTreeMap::new();
        let mut used = 0;
        let mut components = BTreeSet::new();
        for (_, target, source) in selected.into_iter().filter(|e| e.0 == "file") {
            let hash = source.ok_or_else(|| Error::Blocked("missing file digest".into()))?;
            let payload = read(hash)?;
            used += payload.len() as u64;
            if used > portable::MAX_TOTAL {
                return Err(Error::Blocked("payload exceeds 256 MiB".into()));
            }
            let raw = target
                .strip_prefix("app/")
                .ok_or_else(|| Error::Blocked("unapproved root".into()))?;
            let mut parts: Vec<_> = raw.split('/').collect();
            let leaf = parts
                .pop()
                .filter(|p| names::wide_part(p))
                .ok_or_else(|| Error::Blocked("invalid filename".into()))?;
            let mut directory = "INSTALLFOLDER".to_owned();
            let mut path = String::new();
            for part in parts {
                path.push('/');
                path.push_str(part);
                let normalized = fold(&path);
                let id = name("D", &normalized);
                if let Some(old) = dirs.insert(normalized, path.clone()) {
                    if old != path {
                        return Err(Error::Blocked(
                            "directory spelling differs only by case".into(),
                        ));
                    }
                } else {
                    project.directories.push(Directory {
                        id: id.clone(),
                        parent: directory,
                        name: part.to_owned(),
                    });
                }
                directory = id;
            }
            let (key, guid) = file_identity(app_id, raw);
            if !components.insert(guid.clone()) {
                return Err(Error::Blocked("duplicate component identity".into()));
            }
            project.files.push(Payload {
                id: name("F", &key),
                component: name("C", &key),
                guid,
                directory,
                name: leaf.into(),
                target: target.to_owned(),
                digest: hash.to_owned(),
                bytes: payload,
                shortcut: shortcuts.contains(hash) && leaf.to_ascii_lowercase().ends_with(".exe"),
            });
        }
        Ok(project)
    }

    pub fn product_icon(&self) -> Option<&[u8]> {
        if let Some(details) = &self.details {
            return details.icon.as_deref();
        }
        (self.release.is_some()
            || self
                .files
                .iter()
                .any(|f| bloatmark_example(&self.app_id, &f.target)))
        .then_some(include_bytes!("../../../assets/brand/Bloatmark.ico"))
    }

    pub fn icon_name(&self) -> &'static str {
        if self.details.is_some() {
            "Product.ico"
        } else {
            "Bloatmark.ico"
        }
    }

    pub fn display_name(&self) -> &str {
        if let Some(details) = &self.details {
            &details.product.name
        } else if let Some(release) = &self.release {
            release.product_name()
        } else if self.product_icon().is_some() {
            "Bloatmark"
        } else {
            &self.app_id
        }
    }

    pub fn manufacturer(&self) -> &str {
        if let Some(details) = &self.details {
            &details.product.publisher
        } else if self.release.is_some() {
            crate::release::APP
        } else {
            PUBLISHER
        }
    }

    /// Optional links shown by Windows in the list of installed programs.
    pub fn web_links(&self) -> Vec<(&'static str, &str)> {
        let Some(details) = &self.details else {
            return Vec::new();
        };
        [
            ("ARPURLINFOABOUT", details.product.website.as_str()),
            ("ARPHELPLINK", details.product.support.as_str()),
        ]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect()
    }

    pub fn links(&self) -> Vec<Link<'_>> {
        let Some(details) = &self.details else {
            return self.fixed_links();
        };
        details
            .shortcuts
            .iter()
            .filter_map(|item| {
                let file = self.files.iter().find(|f| f.target == item.target)?;
                Some(Link {
                    id: name("S", &format!("{}/{}", self.app_id, fold(&item.name))),
                    file,
                    name: &item.name,
                    arguments: product::formatted(&item.arguments),
                    directory: &file.directory,
                })
            })
            .collect()
    }

    fn fixed_links(&self) -> Vec<Link<'_>> {
        self.files
            .iter()
            .filter(|f| f.shortcut)
            .map(|file| {
                let (id, name) = self.menu_item(file);
                Link {
                    id: id.into(),
                    file,
                    name,
                    arguments: String::new(),
                    directory: "INSTALLFOLDER",
                }
            })
            .collect()
    }

    /// Every text that reaches the installer database, for the choice of its
    /// code page.
    pub fn texts(&self) -> Vec<String> {
        let names = self.directories.iter().map(|d| &d.name);
        let mut texts: Vec<_> = names
            .chain(self.files.iter().map(|f| &f.name))
            .cloned()
            .collect();
        for link in self.links() {
            texts.extend([link.name.to_owned(), link.arguments]);
        }
        texts.extend([self.display_name().into(), self.manufacturer().into()]);
        texts
    }

    fn menu_item(&self, file: &Payload) -> (&'static str, &str) {
        if self.release.is_none() {
            ("StartLink", self.display_name())
        } else if file.target == "app/bloatmark-studio.exe" {
            ("StudioLink", "Bloatmark Studio")
        } else {
            ("StartLink", "Bloatmark")
        }
    }

    pub fn series_guid(&self) -> Option<String> {
        self.release
            .as_ref()
            .map(|_| identity("directory-component", "Bloatmark/site/v1/series"))
    }

    pub fn has_shortcut(&self) -> bool {
        !self.links().is_empty()
    }

    pub fn wix_source(&self, code_page: i32) -> String {
        // Identifiers, versions and the product id are ASCII by grammar.
        // File names and operator text pass through `wix`.
        let code_page = match code_page {
            1252 => String::new(),
            other => format!(" Codepage=\"{other}\""),
        };
        let mut xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
  <Package Name="{}" Manufacturer="{}" Version="{}" ProductCode="{}" UpgradeCode="{}" Scope="perMachine" Language="1033" InstallerVersion="500" Compressed="yes"{code_page}>
    <MajorUpgrade Schedule="afterInstallInitialize" DowngradeErrorMessage="A newer or equal version is already installed." />
    <MediaTemplate EmbedCab="yes" />
    <StandardDirectory Id="ProgramFiles64Folder">
      <Directory Id="INSTALLFOLDER" Name="{}" />
    </StandardDirectory>
"#,
            wix(self.display_name()),
            wix(self.manufacturer()),
            self.version,
            self.product,
            self.upgrade,
            self.app_id
        );
        if self.product_icon().is_some() {
            xml.push_str(&format!(
                r#"    <Icon Id="{0}" SourceFile="{0}" />
    <Property Id="ARPPRODUCTICON" Value="{0}" />
"#,
                self.icon_name()
            ));
        }
        for (property, value) in self.web_links() {
            xml.push_str(&format!(
                "    <Property Id=\"{property}\" Value=\"{}\" />\n",
                wix(value)
            ));
        }
        if self.has_shortcut() {
            xml.push_str("    <StandardDirectory Id=\"ProgramMenuFolder\" />\n");
        }
        for d in &self.directories {
            xml.push_str(&format!(
                "    <DirectoryRef Id=\"{}\"><Directory Id=\"{}\" Name=\"{}\" /></DirectoryRef>\n",
                d.parent,
                d.id,
                wix(&d.name)
            ));
        }
        xml.push_str("    <Feature Id=\"Application\" Title=\"Application\" Level=\"1\">\n");
        let links = self.links();
        for f in &self.files {
            xml.push_str(&format!(
                "      <Component Id=\"{}\" Directory=\"{}\" Guid=\"{}\" Bitness=\"always64\">\n        <File Id=\"{}\" Name=\"{}\" Source=\"payload\\{}\" KeyPath=\"yes\"",
                f.component,f.directory,f.guid,f.id,wix(&f.name),f.digest
            ));
            let items: String = links
                .iter()
                .filter(|link| link.file.id == f.id)
                .map(wix_shortcut)
                .collect();
            if items.is_empty() {
                xml.push_str(" />\n");
            } else {
                xml.push_str(&format!(">\n{items}        </File>\n"));
            }
            xml.push_str("      </Component>\n");
        }
        if let Some(guid) = &self.registry_guid {
            xml.push_str(&format!("      <Component Id=\"ProductReg\" Directory=\"INSTALLFOLDER\" Guid=\"{guid}\" Bitness=\"always64\">\n        <RegistryValue Id=\"ProductVersionReg\" Root=\"HKLM\" Key=\"Software\\Bloatmark\\{}\" Name=\"ProductVersion\" Value=\"{}\" Type=\"string\" KeyPath=\"yes\" />\n      </Component>\n",self.app_id,self.version));
        }
        xml.push_str("    </Feature>\n  </Package>\n</Wix>\n");
        xml
    }
}
