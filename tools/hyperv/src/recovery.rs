//! Second retrieval after the original host stopped before it could export
//! evidence. No boot, installer, guest commands, credentials or VM changes.
//! The failed controller's result and all previous evidence remain untouched.
use crate::trial::Inputs;
use crate::{
    Audit, Result,
    disks::{self, Base},
    ensure, evidence, hardware,
    inputs::{self, Pair, Plan, regular},
    location,
    platform::{cmd, q, quote},
    vm::{CHECK, SNAPSHOT},
    write_new,
};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub(crate) fn small(path: &Path) -> Result<String> {
    regular(path)?;
    ensure(
        path.is_file() && path.metadata()?.len() < 1024 * 1024,
        "unexpected audit metadata",
    )?;
    Ok(fs::read_to_string(path)?)
}
pub(crate) fn data(path: &Path) -> Result<Value> {
    Ok(serde_json::from_str(&small(path)?)?)
}

pub(crate) fn prior(
    a: &Audit,
    mut plan: Plan,
    previous: &str,
    fresh_trial: bool,
) -> Result<(Plan, Base)> {
    regular(&a.root)?;
    let inputs = a.root.join("inputs.json");
    let stored = data(&inputs)?;
    let host = stored["controller"].as_str().ok_or("missing controller")?;
    ensure(inputs::hex_digest(host), "invalid original controller")?;
    plan.controller = host.into();
    // A repeat may use a corrected verifier, but it must authenticate the
    // old evidence with the original, separately pinned verifier digest.
    if fresh_trial {
        let agent = stored["agent"]
            .as_str()
            .ok_or("missing original verifier")?;
        ensure(inputs::hex_digest(agent), "bad old verifier digest")?;
        plan.agent = agent.into();
        if stored["pairs"] != serde_json::to_value(&plan.pairs)? {
            plan.pairs = inputs::fixed_pairs(inputs::Fixtures::previous(&stored["pairs"])?)?;
        }
    }
    ensure(
        plan.pin()? == previous
            && small(&a.root.join("hardware.pin"))? == previous
            && small(&a.root.join("deployment.started"))? == previous
            && stored == serde_json::to_value(&plan)?,
        "original run and reviewed packages do not match",
    )?;
    let result = data(&a.root.join("result.json"))?;
    ensure(
        result["schema_version"] == 1
            && result["run_id"] == a.owner.to_string()
            && result["passed"] == false
            && result["base_unchanged"] == true
            && ["cedar", "bloatmark"].iter().any(|field| {
                result[*field] == "incomplete" || (fresh_trial && result[*field] == "failed")
            })
            && small(&a.root.join("events.log"))?
                .lines()
                .any(|s| s.contains(" FAILED: ")),
        "requires a finished, incomplete run with unchanged base",
    )?;
    let digest = small(&a.root.join("base.sha256"))?;
    let digest = digest
        .strip_suffix("  Base.vhdx\n")
        .ok_or("missing base digest")?
        .to_owned();
    ensure(inputs::hex_digest(&digest), "invalid base digest")?;
    let path = location(&std::env::current_dir()?, a.owner)?.join("Base.vhdx");
    regular(&path)?;
    Ok((plan, Base { path, digest }))
}

pub(crate) struct Attached {
    id: Uuid,
    disk: PathBuf,
    check: String,
}
impl Attached {
    pub(crate) fn approved(source: &Audit, base: &Base, kind: &str) -> Result<Self> {
        let dir = source.root.join(kind);
        let id_text = small(&dir.join("created.id"))?;
        let id = Uuid::parse_str(&id_text)?;
        let inventory = data(&dir.join("inventory.json"))?;
        let name = hardware::name(source.owner, kind);
        let disk = dir.join("Windows.vhdx");
        regular(&disk)?;
        ensure(
            !id.is_nil()
                && id.to_string() == id_text
                && inventory["vm_id"] == id_text
                && inventory["name"] == name
                && inventory["owner"] == source.owner.to_string()
                && inventory["image_sha256"] == base.digest
                && inventory["disk"] == serde_json::to_value(&disk)?
                && inventory["guest"]["network_adapters"] == 0
                && inventory["guest"]["dvd_drives"] == 0,
            "guest identity and original inventory differ",
        )?;
        let notes = format!("BloatmarkLab/{}/{}", source.owner, base.digest);
        let check = format!(
            "$name={}\n$id=[guid]{}\n$disk={}\n$notes={}\n$base={}\n$folder={}\n{CHECK}\n{LOCATION}\n",
            quote(&name),
            quote(&id_text),
            q(&disk)?,
            quote(&notes),
            q(&base.path)?,
            q(&location(&std::env::current_dir()?, source.owner)?.join(kind))?
        );
        Ok(Self { id, disk, check })
    }

    pub(crate) fn offline_identity(self) -> (Uuid, String) {
        (self.id, format!("{}{OFFLINE}\n{SNAPSHOT}", self.check))
    }

    fn wait_off(&self, start: Instant) -> Result<()> {
        loop {
            let state = cmd(&format!("{}[string]$vm.State", self.check))?;
            if state == "Off" {
                return Ok(());
            }
            ensure(
                state == "Stopping" && start.elapsed() < Duration::from_secs(30 * 60),
                "only a powered-off or already shutting down VM is eligible",
            )?;
            std::thread::sleep(Duration::from_secs(10));
        }
    }
    fn profile(&self) -> Result<Value> {
        Ok(serde_json::from_str(&cmd(&format!(
            "{}{OFFLINE}\n{SNAPSHOT}",
            self.check
        ))?)?)
    }
}
const LOCATION: &str = r#"
if ($vm.CheckpointType -ne 'Disabled' -or @(Get-VMSnapshot -VM $vm).Count -ne 0 -or
    ($vm.ConfigurationLocation.TrimEnd('\') -ne $folder -and
    !$vm.ConfigurationLocation.StartsWith(($folder + '\'),[StringComparison]::OrdinalIgnoreCase))){
    throw 'not an isolated VM in its reviewed directory'
}
"#;
const OFFLINE: &str = r#"
if ($vm.State -ne 'Off'){throw 'a powered-off machine is required'}
$child=Get-VHD -Path $disk
$parent=Get-VHD -Path $base
if ($child.Path -ne $disk -or $child.Attached -or $child.ParentPath -ne $base -or
    $child.VhdType -ne 'Differencing' -or $parent.Path -ne $base -or $parent.Attached -or
    $parent.ParentPath -or $parent.VhdType -ne 'Dynamic' -or $parent.Size -ne 100GB -or
    !(Test-VHD -Path $disk)){throw 'unverified or active disk chain'}
"#;

// Diagnostic data never contributes to a passing verdict. Store only inert
// bytes from the known machine shortcut. Never resolve or activate a link.
fn shortcut_probe(root: &Path, folder: &Path, kind: &str) -> Result<()> {
    let dir = root.join(r"ProgramData\Microsoft\Windows\Start Menu\Programs");
    regular(&dir)?;
    let names = match kind {
        "bloatmark" => ["Bloatmark.lnk", "S~00000.lnk", "local.bloatmark.lnk"],
        "cedar" => ["local.cedar.lnk", "S~00000.lnk", "Cedar.lnk"],
        _ => return Err("unknown shortcut".into()),
    };
    let mut list = Vec::new();
    for (n, name) in names.into_iter().enumerate() {
        let path = dir.join(name);
        if !path.try_exists()? {
            continue;
        }
        regular(&path)?;
        let md = path.metadata()?;
        ensure(md.is_file() && md.len() <= 256 * 1024, "oversized shortcut")?;
        let data = fs::read(&path)?;
        let dump = folder.join(format!("shortcut-{n}.bin"));
        write_new(&dump, &data)?;
        let flags = data
            .get(20..24)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(u32::from_le_bytes);
        list.push(
            json!({"name":name,"bytes":md.len(),"sha256":inputs::sha(&dump)?,
            "flags":flags,"darwin_block":data.windows(4).any(|s|s==[6,0,0,0xa0])}),
        );
    }
    write_new(
        &folder.join("shortcuts.json"),
        &serde_json::to_vec_pretty(&list)?,
    )
}

// Read existence flags only, without collecting profile contents. Each
// directory is checked before descending so an absent directory is harmless
// and no link in the guest can redirect this check onto the host.
fn profile_probe(root: &Path, folder: &Path) -> Result<()> {
    use crate::evidence::offline::present;
    let data = json!({
        "local": present(root, r"Users\BmReader\AppData\Local", false)?,
        "programs": present(root, r"Users\BmReader\AppData\Roaming\Microsoft\Windows\Start Menu\Programs", false)?,
        "startup": present(root, r"Users\BmReader\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup", false)?,
        "cedar": present(root, r"Users\BmReader\AppData\Local\Bloatmark.Cedar", false)?,
        "preferences": present(root, r"Users\BmReader\AppData\Local\Bloatmark.Cedar\preferences.ini", true)?,
        "project": present(root, r"Users\BmReader\AppData\Local\Bloatmark.Cedar\project.txt", true)?
    });
    write_new(
        &folder.join("profile-flags.json"),
        &serde_json::to_vec_pretty(&data)?,
    )
}

fn retrieve(a: &Audit, source: &Audit, pair: &Pair, plan: &Plan, base: &Base) -> Result<String> {
    let guest = Attached::approved(source, base, pair.name)?;
    let folder = a.root.join(pair.name);
    fs::create_dir(&folder)?;
    let dest = folder.join("evidence");
    fs::create_dir(&dest)?;
    a.note(&format!(
        "{} checking powered-off profile {}",
        pair.name, guest.id
    ))?;
    let profile = guest.profile()?;
    let inventory = source.root.join(pair.name).join("inventory.json");
    write_new(
        &folder.join("inventory.json"),
        small(&inventory)?.as_bytes(),
    )?;
    write_new(
        &folder.join("observed.json"),
        &serde_json::to_vec_pretty(&profile)?,
    )?;
    let verdict = disks::with_volume(&guest.disk, base, true, |root| {
        let status = evidence::collect(
            root,
            &dest,
            pair,
            &source.owner.to_string(),
            &guest.id.to_string(),
            &plan.agent,
        )?;
        if status == "failed"
            && let Err(e) = shortcut_probe(root, &folder, pair.name)
        {
            a.note(&format!(
                "{} shortcut diagnostic unavailable: {e}",
                pair.name
            ))?;
        }
        if status == "failed"
            && pair.name == "cedar"
            && let Err(e) = profile_probe(root, &folder)
        {
            a.note(&format!("Cedar profile diagnostic unavailable: {e}"))?;
        }
        Ok(status)
    })?;
    ensure(
        guest.profile()? == profile,
        "profile changed during read-only collection",
    )?;
    a.note(&format!("{} evidence: {verdict}", pair.name))?;
    Ok(verdict)
}

pub(crate) fn inspect(a: &Audit, source: &Audit, plan: &Plan, base: &Base) -> Result<bool> {
    let start = Instant::now();
    for pair in &plan.pairs {
        let guest = Attached::approved(source, base, pair.name)?;
        a.note(&format!(
            "{} checking shutdown without changing power state",
            pair.name
        ))?;
        guest.wait_off(start)?;
        guest.profile()?;
    }
    a.note("Both guests are off. Checking original parent SHA-256")?;
    ensure(
        inputs::sha(&base.path)? == base.digest,
        "parent image changed",
    )?;
    let mut results = Vec::new();
    for pair in &plan.pairs {
        match retrieve(a, source, pair, plan, base) {
            Ok(status) => results.push(status),
            Err(e) => {
                a.note(&format!("{} recovery error: {e}", pair.name))?;
                results.push("incomplete".to_owned());
            }
        }
    }
    let intact = inputs::sha(&base.path)? == base.digest;
    let passed = intact && results == ["passed", "passed"];
    let result = json!({"schema_version":1,"run_id":a.owner.to_string(),"passed":passed,
        "base_unchanged":intact,"cedar":results[0],"bloatmark":results[1],"collection":"offline_read_only"});
    write_new(
        &a.root.join("result.json"),
        &serde_json::to_vec_pretty(&result)?,
    )?;
    ensure(intact, "parent image changed during collection")?;
    Ok(passed)
}

pub(crate) fn run(pin: &str, owner: &str, previous: &str) -> Result<()> {
    ensure(
        cfg!(all(windows, target_arch = "x86_64"))
            && inputs::hex_digest(pin)
            && inputs::hex_digest(previous),
        "recovery requires two reviewed plan pins",
    )?;
    let id = Uuid::parse_str(owner)?;
    ensure(
        id.to_string() == owner && !id.is_nil(),
        "canonical UUID required",
    )?;
    let exe = std::env::current_exe()?;
    let repo = exe
        .ancestors()
        .nth(4)
        .ok_or("unexpected recovery directory")?;
    ensure(
        exe == repo.join(r"target\hyperv-recovery\release\bloatmark-hyperv.exe"),
        "unexpected recovery executable path",
    )?;
    std::env::set_current_dir(repo)?;
    let source = Audit {
        owner: id,
        root: location(repo, id)?,
    };
    let plan = Plan::load()?;
    ensure(plan.pin()? == pin, "recovery tool or inputs changed")?;
    let host = plan.controller.clone();
    let (plan, base) = prior(&source, plan, previous, false)?;
    let a = Audit {
        owner: id,
        root: source.root.join(format!("recovery-{}", &pin[..12])),
    };
    fs::create_dir(&a.root)?;
    regular(&a.root)?;
    write_new(
        &a.root.join("inputs.json"),
        &serde_json::to_vec_pretty(&plan)?,
    )?;
    let receipt = json!({"controller":host,"collector_pin":pin,"source_pin":previous,"run_id":id.to_string(),"source":source.root});
    write_new(
        &a.root.join("collector.json"),
        &serde_json::to_vec_pretty(&receipt)?,
    )?;
    match inspect(&a, &source, &plan, &base).and_then(|passed| {
        ensure(
            passed,
            "incomplete or failed matrix, inspect private evidence",
        )
    }) {
        Ok(()) => a.note("Both independent MSI verification matrices passed"),
        Err(e) => {
            a.note(&format!("FAILED: {e}"))?;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn profile_diagnostic_reads_presence_only_and_creates_no_guest_folders() -> crate::Result<()> {
        let volume = tempfile::tempdir()?;
        let report = tempfile::tempdir()?;
        let root = volume.path();
        let cedar = root.join(r"Users\BmReader\AppData\Local\Bloatmark.Cedar");
        let programs =
            root.join(r"Users\BmReader\AppData\Roaming\Microsoft\Windows\Start Menu\Programs");
        std::fs::create_dir_all(&cedar)?;
        std::fs::create_dir_all(&programs)?;
        std::fs::write(cedar.join("preferences.ini"), "not part of the evidence")?;
        super::profile_probe(root, report.path())?;
        let flags = super::data(&report.path().join("profile-flags.json"))?;
        assert_eq!(
            flags,
            serde_json::json!({
                "local":true,"programs":true,"startup":false,"cedar":true,"preferences":true,"project":false
            })
        );
        assert!(!programs.join("Startup").exists());
        assert!(!cedar.join("project.txt").exists());
        Ok(())
    }

    #[test]
    fn recovery_never_changes_guest_state() {
        let text = include_str!("recovery.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        for word in [
            "Stop-VM",
            "Start-VM",
            "Set-VM",
            "Invoke-Command",
            "Remove-",
            "stage_disk",
            "msiexec",
            "remove_file",
        ] {
            assert!(!text.contains(word));
        }
        assert!(super::OFFLINE.contains("$vm.State -ne 'Off'"));
        assert!(super::OFFLINE.contains("$child.ParentPath -ne $base"));
        assert!(super::LOCATION.contains("Get-VMSnapshot"));
        assert!(text.contains("result[\"passed\"]") && text.contains("\"incomplete\""));
    }
}
