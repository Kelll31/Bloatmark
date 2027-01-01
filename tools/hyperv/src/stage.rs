//! Inputs are copied only into a new, offline child of a verified base disk.
use crate::inputs::{self, AGENT, Pair, Plan, RUNNER, checked_copy, regular};
use crate::platform::{cmd, full_access, native, path_text, q};
use crate::trial::Identity;
use crate::{Result, ensure, write_new};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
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
        self.filled(include_str!("answer.xml"))
    }
    /// For a guest that restarts while it works.
    pub(crate) fn lasting_answer(&self) -> Zeroizing<String> {
        let text = include_str!("answer.xml")
            .replacen("<LogonCount>1<", &format!("<LogonCount>{SIGN_INS}<"), 1)
            .replacen("  </settings>", UNENCRYPTED, 1);
        self.filled(&text)
    }
    fn filled(&self, text: &str) -> Zeroizing<String> {
        Zeroizing::new(
            text.replace("@COMPUTER@", &self.hostname)
                .replace("@ADMIN@", &self.operator)
                .replace("@STANDARD@", &self.reader),
        )
    }
}

/// More automatic sign-ins than a check can need. Windows adds one itself.
const SIGN_INS: u32 = 9;

/// Windows would start to encrypt the disk during the first sign-in. The
/// evidence is read from that disk after the guest has stopped.
const UNENCRYPTED: &str = r#"    <component name="Microsoft-Windows-Deployment" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add">
          <Order>1</Order>
          <Path>C:\Windows\System32\reg.exe add HKLM\SYSTEM\CurrentControlSet\Control\BitLocker /v PreventDeviceEncryption /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
      </RunSynchronous>
    </component>
  </settings>"#;

fn enrolled(plan: &Plan) -> [&str; 2] {
    if crate::alpha::application(plan.pairs[0].name) {
        crate::alpha::CEDAR
    } else {
        [
            plan.pairs[0].a.exe_sha256.as_str(),
            plan.pairs[0].b.exe_sha256.as_str(),
        ]
    }
}
pub(crate) fn marker(agent: &str, guest: &Identity, [first, last]: [&str; 2]) -> String {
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
        owner = guest.owner,
        vm = guest.vm,
        base = guest.base,
    )
}

pub(crate) struct Injection<'a> {
    pub(crate) plan: &'a Plan,
    pub(crate) pair: &'a Pair,
    pub(crate) guest: &'a Identity<'a>,
}

/// Creates the private lab folder on a disk that Windows has never started
/// from. Returns it with its folder for the work itself.
pub(crate) fn new_lab(volume: &Path, guest: &Identity) -> Result<(PathBuf, PathBuf)> {
    ensure(
        guest.base.len() == 64
            && guest.vm != guest.owner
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
    for name in ["logs", "reports"] {
        fs::create_dir(dir.join(name))?;
    }
    full_access(&dir.join("logs"), false, true)?;
    Ok((lab, dir))
}

/// Windows Setup reads the one-shot accounts from here and clears them.
pub(crate) fn answer_file(volume: &Path, text: &str) -> Result<()> {
    let panther = volume.join(r"Windows\Panther");
    if !panther.try_exists()? {
        fs::create_dir(&panther)?;
    }
    regular(&panther)?;
    private_new(&panther.join("unattend.xml"), text.as_bytes())
}

impl Injection<'_> {
    pub(crate) fn stage_disk(&self, volume: &Path) -> Result<()> {
        let (lab, dir) = new_lab(volume, self.guest)?;
        let reports = dir.join("reports");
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
            marker(&self.plan.agent, self.guest, enrolled(self.plan)).as_bytes(),
        )?;
        write_new(&lab.join("kind.txt"), self.pair.name.as_bytes())?;
        let reader = lab.join("reader.txt");
        private_new(&reader, self.guest.accounts.reader.as_bytes())?;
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
        answer_file(volume, &self.guest.accounts.answer())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn application_guests_keep_the_enrolled_cedar_pair() {
        for pairs in [
            crate::release::tests::sample(),
            crate::folder::tests::sample(),
        ] {
            keeps_the_cedar_pair(pairs);
        }
    }
    fn keeps_the_cedar_pair(pairs: [Pair; 2]) {
        let plan = Plan {
            media: inputs::ISO_DIGEST,
            agent: "a".repeat(64),
            session: "b".repeat(64),
            controller: "c".repeat(64),
            pairs,
        };
        let vm = Uuid::new_v4();
        let guest = Identity {
            owner: Uuid::new_v4(),
            vm,
            base: &"d".repeat(64),
            accounts: &Accounts::new(vm),
        };
        let text = marker(&plan.agent, &guest, enrolled(&plan));
        for (field, digest) in ["cedar_v1_sha256", "cedar_v2_sha256"]
            .into_iter()
            .zip(crate::alpha::CEDAR)
        {
            assert!(text.contains(&format!("{field} = \"{digest}\"\n")));
        }
        for pair in &plan.pairs {
            for package in [&pair.a, &pair.b] {
                assert!(!text.contains(&package.exe_sha256));
            }
        }
    }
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
    #[test]
    fn a_restarting_guest_signs_in_again_and_stays_readable() {
        let accounts = Accounts::new(Uuid::new_v4());
        let (once, lasting) = (accounts.answer(), accounts.lasting_answer());
        assert!(once.contains("<LogonCount>1</LogonCount>"));
        assert!(!once.contains("PreventDeviceEncryption"));
        let doc = roxmltree::Document::parse(&lasting).unwrap();
        let text = |name: &str| {
            let mut found = doc.descendants().filter(|n| n.tag_name().name() == name);
            let node = found.next().unwrap();
            assert!(found.next().is_none(), "{name}");
            (node, node.text().unwrap_or_default())
        };
        assert_eq!(text("LogonCount").1, "9");
        let (node, command) = text("Path");
        assert!(command.ends_with("/v PreventDeviceEncryption /t REG_DWORD /d 1 /f"));
        let pass = node.ancestors().find(|n| n.tag_name().name() == "settings");
        assert_eq!(pass.unwrap().attribute("pass"), Some("specialize"));
        // Nothing else differs.
        let plain = lasting
            .replace("<LogonCount>9<", "<LogonCount>1<")
            .replace(UNENCRYPTED, "  </settings>");
        assert_eq!(plain, *once);
    }
}
