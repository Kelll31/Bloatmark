//! Fixed, local test pairs. The elevated host tool cannot select an installer,
//! command, disk, guest, or destination from untrusted job data.
use crate::{Result, ensure};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

pub(crate) const ISO_DIGEST: &str =
    "bc3f24086ebadc94489066b5ad78089e2cf5c3491e90e790bb81a2b199c10e38";
pub(crate) const ISO_SIZE: u64 = 8_225_329_152;
pub(crate) const PARENT_BYTES: u64 = 100 * 1024 * 1024 * 1024;
pub(crate) const SESSION: &str = "bloatmark-lab-session.exe";
pub(crate) const VERIFIER: &str = "bloatmark-verify-guest.exe";
pub(crate) const ISO: &str = r"target\hyperv-lab\media\win11-eval-x64.iso";
pub(crate) const AGENT: &str = r"target\release\bloatmark-verify-guest.exe";
pub(crate) const RUNNER: &str = r"target\hyperv-session\release\bloatmark-lab-session.exe";

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut dst = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(dst, "{byte:02x}").expect("String");
    }
    dst
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

pub(crate) fn file_digest(file: &mut File) -> Result<String> {
    let mut sha = Sha256::new();
    let mut reader = BufReader::with_capacity(2 * 1024 * 1024, file);
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    Ok(hex(&sha.finalize()))
}

pub(crate) fn sha(path: &Path) -> Result<String> {
    file_digest(&mut File::open(path)?)
}

pub(crate) fn regular(path: &Path) -> Result<()> {
    for p in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        let m = p.symlink_metadata()?;
        ensure(!m.is_symlink(), "symbolic link in path")?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure(m.file_attributes() & 0x400 == 0, "reparse point in path")?;
        }
    }
    Ok(())
}

pub(crate) fn checked_copy(from: &Path, to: &Path, hash: &str) -> Result<()> {
    regular(from)?;
    ensure(from.is_file(), "approved input missing")?;
    regular(to.parent().ok_or("destination parent missing")?)?;
    let mut src = File::open(from)?;
    let mut dst = File::create_new(to)?;
    std::io::copy(&mut src, &mut dst)?;
    dst.sync_all()?;
    drop(dst);
    ensure(sha(to)? == hash, "staged file digest changed")
}

pub(crate) fn load_json(path: &Path) -> Result<Value> {
    regular(path)?;
    ensure(
        path.metadata()?.len() < 1024 * 1024,
        "input descriptor too large",
    )?;
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub(crate) fn read_installer(path: &Path) -> Result<Vec<u8>> {
    const LIMIT: u64 = 128 * 1024 * 1024;
    regular(path)?;
    let file = File::open(path)?;
    let meta = file.metadata()?;
    ensure(
        meta.is_file() && (1..=LIMIT).contains(&meta.len()),
        "invalid installer size or type",
    )?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure(
        bytes.len() as u64 == meta.len(),
        "installer changed while it was read",
    )?;
    Ok(bytes)
}

/// One output directory of the native builder with a matching receipt.
pub(crate) struct Built {
    pub(crate) msi: PathBuf,
    pub(crate) bytes: Vec<u8>,
    pub(crate) sha256: String,
    pub(crate) receipt: Value,
}

impl Built {
    pub(crate) fn open(dir: &Path) -> Result<Self> {
        let msi = dir.join("package.msi");
        let receipt = load_json(&dir.join("build.json"))?;
        let bytes = read_installer(&msi)?;
        let sha256 = digest(&bytes);
        ensure(
            receipt["schema_version"] == 1
                && receipt["file"] == "package.msi"
                && receipt["backend"] == "native"
                && receipt["database_api"] == "passed"
                && receipt["sha256"] == sha256,
            "build receipt and MSI disagree",
        )?;
        Ok(Self {
            msi,
            bytes,
            sha256,
            receipt,
        })
    }
}

/// The layout every complete Bloatmark package shares, whatever its version.
pub(crate) fn desktop_layout(info: &bloatmark_packaging::Inspection) -> bool {
    info.arch == "x64"
        && info.custom_actions == 0
        && ["Shortcut", "Icon", "CreateFolder"]
            .iter()
            .all(|table| info.tables.iter().any(|name| name.as_str() == *table))
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Package {
    pub(crate) msi: PathBuf,
    pub(crate) sha256: String,
    pub(crate) exe_sha256: String,
    // Absent for the lab and alpha pairs, whose published plan pins must keep
    // the same serialized bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sums_sha256: Option<String>,
    pub(crate) version: String,
    pub(crate) product: String,
    pub(crate) family: String,
}
fn package(dir: &str, app: &str, version: &str) -> Result<Package> {
    let dir = Path::new(dir);
    let plan = load_json(&dir.join("plan.json"))?;
    let build = load_json(&dir.join("build/build.json"))?;
    let msi = dir.join("build/package.msi");
    regular(&msi)?;
    let digest = sha(&msi)?;
    let info = &build["inspection"];
    let file = &plan["entries"][0];
    let payload = file["source_ref"].as_str().ok_or("no content address")?;
    ensure(hex_digest(payload), "invalid payload digest")?;
    let object = dir.join("objects").join(payload);
    let object = if object.exists() {
        object
    } else {
        dir.parent()
            .ok_or("missing Cedar parent")?
            .join("objects")
            .join(payload)
    };
    regular(&object)?;
    ensure(sha(&object)? == payload, "payload digest mismatch")?;
    ensure(
        plan["app_id"] == format!("local.{app}")
            && plan["version"] == version
            && plan["kind"] == "portable"
            && plan["scope"] == "machine"
            && file["kind"] == "file"
            && file["decision"] == "include"
            && build["sha256"] == digest
            && build["backend"] == "native"
            && info["sha256"] == digest
            && info["version"] == version
            && info["arch"] == "x64"
            && info["custom_actions"] == 0
            && info["file_count"] == 1
            && build["database_api"] == "passed",
        "expected the workspace-built, single-file, x64 package",
    )?;
    let preflight = match app {
        "cedar" => bloatmark_packaging::check_cedar_artifact(&msi, version, payload)?,
        "bloatmark" => bloatmark_packaging::check_bloatmark_artifact(&msi, version, payload)?,
        _ => return Err("unknown lab fixture".into()),
    };
    ensure(
        preflight.sha256 == digest
            && info["product_code"] == preflight.product_code
            && info["upgrade_code"] == preflight.upgrade_code,
        "native package layout mismatch",
    )?;
    Ok(Package {
        msi,
        sha256: digest,
        exe_sha256: payload.into(),
        sums_sha256: None,
        version: version.into(),
        product: info["product_code"]
            .as_str()
            .ok_or("missing product")?
            .into(),
        family: info["upgrade_code"]
            .as_str()
            .ok_or("missing upgrade family")?
            .into(),
    })
}

pub(crate) fn hex_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Pair {
    pub(crate) name: &'static str,
    pub(crate) a: Package,
    pub(crate) b: Package,
}
impl Pair {
    pub(crate) fn job(&self) -> Value {
        let mut job = serde_json::json!({"schema_version":1,
            "baseline_sha256":self.a.sha256,"candidate_sha256":self.b.sha256});
        if crate::release::profile(self.name) {
            job["baseline_sums_sha256"] = self.a.sums_sha256.clone().into();
            job["candidate_sums_sha256"] = self.b.sums_sha256.clone().into();
        } else if self.name == "bloatmark" || crate::alpha::application(self.name) {
            job["baseline_exe_sha256"] = Value::String(self.a.exe_sha256.clone());
            job["candidate_exe_sha256"] = Value::String(self.b.exe_sha256.clone());
        }
        job
    }
}
// Optional, explicitly named rebuilds stay separate from the archived
// artifacts. Only this executable's build-time selection may affect the
// packages staged on a fresh machine. Prior evidence is always checked
// against the old package bytes and approval pin.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fixtures {
    Original,
    Profile,
    Versioned,
}

impl Fixtures {
    fn parse(name: Option<&str>) -> Result<Self> {
        match name {
            None | Some("original") => Ok(Self::Original),
            Some("profile") => Ok(Self::Profile),
            Some("versioned") => Ok(Self::Versioned),
            _ => Err("unsupported fixed lab fixtures".into()),
        }
    }

    fn cedar(self) -> &'static str {
        match self {
            Self::Original => "out/lab-only/cedar",
            Self::Profile | Self::Versioned => "out/hyperv/fixtures/cedar",
        }
    }

    fn candidate(self) -> &'static str {
        match self {
            Self::Original | Self::Profile => "target/hyperv-lab/candidate",
            Self::Versioned => "out/hyperv/fixtures/bloatmark-0.1.1",
        }
    }

    // Only select between fixed local constants. Never open a path from
    // stored metadata, even if the remaining fields look like a valid run.
    pub(crate) fn previous(stored: &Value) -> Result<Self> {
        [Self::Original, Self::Profile, Self::Versioned]
            .into_iter()
            .find(|set| {
                let paths = [
                    (&stored[0]["a"], format!("{}/v1", set.cedar())),
                    (&stored[0]["b"], format!("{}/v2", set.cedar())),
                    (&stored[1]["a"], "out/lab-only/bloatmark".into()),
                    (&stored[1]["b"], set.candidate().into()),
                ];
                paths.into_iter().all(|(item, dir)| {
                    let path = Path::new(&dir).join("build/package.msi");
                    item["msi"].as_str() == path.to_str()
                })
            })
            .ok_or_else(|| "previous packages are outside the approved fixture sets".into())
    }
}

pub(crate) fn pairs() -> Result<[Pair; 2]> {
    fixed_pairs(Fixtures::parse(option_env!("BLOATMARK_LAB_FIXTURES"))?)
}

pub(crate) fn fixed_pairs(set: Fixtures) -> Result<[Pair; 2]> {
    let cedar = Pair {
        name: "cedar",
        a: package(&format!("{}/v1", set.cedar()), "cedar", "1.0.0")?,
        b: package(&format!("{}/v2", set.cedar()), "cedar", "1.1.0")?,
    };
    let product = Pair {
        name: "bloatmark",
        a: package("out/lab-only/bloatmark", "bloatmark", "0.1.0")?,
        b: package(set.candidate(), "bloatmark", "0.1.1")?,
    };
    for pair in [&cedar, &product] {
        ensure(
            pair.a.product != pair.b.product
                && pair.a.family == pair.b.family
                && pair.a.sha256 != pair.b.sha256
                && pair.a.exe_sha256 != pair.b.exe_sha256,
            "expected two distinct executables and products in one upgrade family",
        )?;
    }
    ensure(
        cedar.a.family != product.a.family,
        "test applications must be distinct",
    )?;
    ensure(
        load_json(&Path::new(set.cedar()).join("job.json"))? == cedar.job(),
        "Cedar approval mismatch",
    )?;
    Ok([cedar, product])
}

#[derive(Serialize)]
pub(crate) struct Plan {
    pub(crate) media: &'static str,
    pub(crate) agent: String,
    pub(crate) session: String,
    pub(crate) controller: String,
    pub(crate) pairs: [Pair; 2],
}

impl Plan {
    pub(crate) fn load() -> Result<Self> {
        Self::with_pairs(pairs()?)
    }

    pub(crate) fn with_pairs(pairs: [Pair; 2]) -> Result<Self> {
        for p in [AGENT, RUNNER, ISO] {
            regular(Path::new(p))?;
        }
        ensure(
            fs::metadata(ISO)?.len() == ISO_SIZE,
            "expected Microsoft en-US evaluation media",
        )?;
        Ok(Self {
            media: ISO_DIGEST,
            agent: sha(Path::new(AGENT))?,
            session: sha(Path::new(RUNNER))?,
            controller: sha(&std::env::current_exe()?)?,
            pairs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archived_inputs_cannot_select_an_arbitrary_path() {
        for set in [Fixtures::Original, Fixtures::Profile, Fixtures::Versioned] {
            let item =
                |dir: &str| serde_json::json!({"msi": Path::new(dir).join("build/package.msi")});
            let mut rows = serde_json::json!([
                {"a":item(&format!("{}/v1",set.cedar())),"b":item(&format!("{}/v2",set.cedar()))},
                {"a":item("out/lab-only/bloatmark"),"b":item(set.candidate())}
            ]);
            assert_eq!(Fixtures::previous(&rows).unwrap(), set);
            rows[1]["b"]["msi"] = r"\\other\lab\package.msi".into();
            assert!(Fixtures::previous(&rows).is_err());
        }
        assert!(Fixtures::parse(Some("other")).is_err());
        assert!(Fixtures::previous(&Value::Null).is_err());
    }
}
