//! Inputs are copied only into a new, offline child of a verified base disk.
use crate::inputs::{self, AGENT, Pair, Plan, RUNNER, checked_copy, regular};
use crate::platform::{cmd, full_access, native, path_text, q};
use crate::{Result, ensure, write_new};
use std::fs;
use std::io::Write;
use std::path::Path;
use uuid::Uuid;
use zeroize::Zeroizing;

// Files containing guest-only login data start empty. Deny any concurrent
// opens, protect the DACL, then verify the actual ACEs before writing data.
fn private_new(path: &Path, contents: &[u8]) -> Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0);
    }
    let mut file = opts.open(path)?;
    full_access(path, false, false)?;
    let file_name = q(path)?;
    cmd(&format!(
        r#"
$acl = Get-Acl -LiteralPath {file_name}
$aces = @($acl.GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier]))
if (!$acl.AreAccessRulesProtected -or $aces.Count -ne 2) {{ throw 'test credentials require a private file' }}
foreach($sid in 'S-1-5-18','S-1-5-32-544') {{
    $match = @($aces | Where-Object {{
        $_.IdentityReference.Value -eq $sid -and !$_.IsInherited -and
        $_.AccessControlType -eq 'Allow' -and $_.FileSystemRights -eq 'FullControl'
    }})
    if($match.Count -ne 1) {{ throw 'unverified ACL on guest credential file' }}
}}
"#
    ))?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(())
}

pub(crate) struct Accounts {
    pub(crate) hostname: String,
    pub(crate) operator: Zeroizing<String>,
    reader: Zeroizing<String>,
}
fn secret() -> Zeroizing<String> {
    Zeroizing::new(format!("Z9q!{}", Uuid::new_v4().simple()))
}
impl Accounts {
    pub(crate) fn new(vm: Uuid) -> Self {
        Self {
            hostname: format!("BM{}", &vm.simple().to_string()[..10]).to_ascii_uppercase(),
            operator: secret(),
            reader: secret(),
        }
    }
    fn answer(&self) -> Zeroizing<String> {
        Zeroizing::new(
            include_str!("answer.xml")
                .replace("@COMPUTER@", &self.hostname)
                .replace("@ADMIN@", &self.operator)
                .replace("@STANDARD@", &self.reader),
        )
    }
}
pub(crate) fn marker(plan: &Plan, owner: Uuid, vm: Uuid, base: &str) -> String {
    let [first, last] = if crate::alpha::profile(plan.pairs[0].name) {
        crate::alpha::CEDAR
    } else {
        [
            plan.pairs[0].a.exe_sha256.as_str(),
            plan.pairs[0].b.exe_sha256.as_str(),
        ]
    };
    format!(
        r#"schema_version = 1
purpose = "verification"
owner_id = "{owner}"
vm_id = "{vm}"
image_sha256 = "{base}"
agent_sha256 = "{agent}"
cedar_v1_sha256 = "{first}"
cedar_v2_sha256 = "{last}"
"#,
        agent = plan.agent,
    )
}

pub(crate) struct Injection<'a> {
    pub(crate) plan: &'a Plan,
    pub(crate) pair: &'a Pair,
    pub(crate) owner: Uuid,
    pub(crate) vm: Uuid,
    pub(crate) base: &'a str,
    pub(crate) accounts: &'a Accounts,
}

impl Injection<'_> {
    pub(crate) fn stage_disk(&self, volume: &Path) -> Result<()> {
        ensure(
            self.base.len() == 64
                && self.vm != self.owner
                && volume.join(r"Windows\System32\config\SYSTEM").is_file(),
            "a freshly applied Windows partition is required",
        )?;
        regular(volume)?;
        let programdata = volume.join("ProgramData");
        regular(&programdata)?;
        let lab = programdata.join("BloatmarkLab");
        fs::create_dir(&lab)?;
        full_access(&lab, true, true)?;
        let dir = lab.join("verification");
        fs::create_dir(&dir)?;
        let logs = dir.join("logs");
        let reports = dir.join("reports");
        fs::create_dir(&logs)?;
        full_access(&logs, false, true)?;
        fs::create_dir(&reports)?;
        // Standard users may add reports, but may not replace an administrator's report.
        native(
            "icacls.exe",
            &[
                path_text(&reports)?,
                "/grant",
                "*S-1-5-32-545:(WD)",
                "*S-1-3-0:(OI)(IO)M",
            ],
        )?;
        write_new(
            &lab.join("guest.toml"),
            marker(self.plan, self.owner, self.vm, self.base).as_bytes(),
        )?;
        write_new(&lab.join("kind.txt"), self.pair.name.as_bytes())?;
        let reader = lab.join("reader.txt");
        private_new(&reader, self.accounts.reader.as_bytes())?;
        checked_copy(
            Path::new(AGENT),
            &lab.join(inputs::VERIFIER),
            &self.plan.agent,
        )?;
        checked_copy(
            Path::new(RUNNER),
            &lab.join(inputs::SESSION),
            &self.plan.session,
        )?;
        let pair = self.pair;
        checked_copy(&pair.a.msi, &dir.join("baseline.msi"), &pair.a.sha256)?;
        checked_copy(&pair.b.msi, &dir.join("candidate.msi"), &pair.b.sha256)?;
        write_new(
            &dir.join("job.json"),
            &serde_json::to_vec_pretty(&pair.job())?,
        )?;
        let panther = volume.join(r"Windows\Panther");
        if !panther.try_exists()? {
            fs::create_dir(&panther)?;
        }
        regular(&panther)?;
        let xml = panther.join("unattend.xml");
        private_new(&xml, self.accounts.answer().as_bytes())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_shot_credentials_and_restricted_entry_point() {
        let a = Accounts::new(Uuid::new_v4());
        let b = Accounts::new(Uuid::new_v4());
        assert!(a.reader != a.operator && a.operator != b.operator && a.reader != b.reader);
        assert!(a.hostname.len() <= 15);
        let xml = a.answer();
        assert!(!xml.contains('@'));
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let commands: Vec<_> = doc
            .descendants()
            .filter(|n| n.tag_name().name() == "CommandLine")
            .map(|n| n.text().unwrap())
            .collect();
        assert_eq!(
            commands,
            [
                r"C:\Windows\System32\cmd.exe /d /c C:\ProgramData\BloatmarkLab\bloatmark-lab-session.exe 1>C:\ProgramData\BloatmarkLab\verification\logs\bootstrap.log 2>&1"
            ]
        );
        assert_eq!(
            doc.descendants()
                .filter(|n| n.tag_name().name() == "LocalAccount")
                .count(),
            2
        );
        assert_eq!(xml.matches(a.reader.as_str()).count(), 1);
        assert_eq!(xml.matches(a.operator.as_str()).count(), 2);
        assert!(!xml.contains("ProductKey"));
    }
}
