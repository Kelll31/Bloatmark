//! What one guest receives, how its progress is read, and what comes back.
//! The controller itself treats all guests alike.
use crate::{
    Result, evidence,
    inputs::{self, Pair, Plan},
    stage::{Accounts, Injection},
};
use serde::Serialize;
use std::{path::Path, time::Duration};
use uuid::Uuid;

/// Who the guest is. Written to its disk before the first start.
pub(crate) struct Identity<'a> {
    pub(crate) owner: Uuid,
    pub(crate) vm: Uuid,
    pub(crate) base: &'a str,
    pub(crate) accounts: &'a Accounts,
}

/// How long the controller waits before it stops a guest.
#[derive(Clone, Copy)]
pub(crate) struct Patience {
    pub(crate) limit: Duration,
    /// Windows may restart on its own before or during the work.
    pub(crate) restarts: bool,
    /// Pause between two looks at a working guest.
    pub(crate) poll: u64,
}

pub(crate) trait Trial {
    fn name(&self) -> &'static str;
    fn patience(&self) -> Patience;
    /// Reads progress inside the guest and never starts anything there.
    fn query(&self) -> &'static str;
    fn stages(&self) -> &'static [&'static str];
    fn stage(&self, volume: &Path, guest: &Identity) -> Result<()>;
    /// Copies the evidence from the read-only disk of the stopped guest.
    fn collect(&self, volume: &Path, out: &Path, owner: &str, vm: &str) -> Result<String>;
}

/// A reviewed set of inputs. Its serialized form is what the operator pins.
pub(crate) trait Inputs: Serialize {
    fn trials(&self) -> Vec<Box<dyn Trial + '_>>;
    /// The outcome that every guest must reach. It also names the field of
    /// the result, so that a finished check is never read as a passed one.
    fn goal(&self) -> &'static str;
    fn pin(&self) -> Result<String> {
        Ok(inputs::digest(&serde_json::to_vec(self)?))
    }
}

struct Matrix<'a> {
    plan: &'a Plan,
    pair: &'a Pair,
}

impl Inputs for Plan {
    fn trials(&self) -> Vec<Box<dyn Trial + '_>> {
        let trial = |pair| Box::new(Matrix { plan: self, pair }) as Box<dyn Trial>;
        self.pairs.iter().map(trial).collect()
    }
    fn goal(&self) -> &'static str {
        "passed"
    }
}

// A cold Windows setup shares one HDD with the other fresh guest. Give
// first sign-in 30 minutes, then the runner's 32-minute session allowance
// plus a short interval for first-logon transport and polling.
pub(crate) fn matrix_patience(kind: &str) -> Patience {
    let application = crate::alpha::application(kind);
    let minutes = if application { 65 } else { 45 };
    Patience {
        limit: Duration::from_secs(minutes * 60),
        restarts: application,
        poll: 12,
    }
}

const PROGRESS: &str = r#"
    $dir='C:\ProgramData\BloatmarkLab\verification'
    if(Test-Path -LiteralPath "$dir\logs\session.json" -PathType Leaf){return 'complete'}
    if(Test-Path -LiteralPath "$dir\reports\verification.json" -PathType Leaf){return 'report'}
    foreach($s in 'residue','uninstall','relaunch','upgrade','launch','install') {
        if(Test-Path -LiteralPath "$dir\reports\$s.started" -PathType Leaf){return $s}
    }
    if ((Test-Path -LiteralPath "$dir\logs\bootstrap.log" -PathType Leaf) -and
       !(Get-Process -Name bloatmark-lab-session -ErrorAction SilentlyContinue) -and
       (Get-Item -LiteralPath "$dir\logs\bootstrap.log").Length -gt 0){return 'bootstrap failed'}
    return 'preparing'
"#;

impl Trial for Matrix<'_> {
    fn name(&self) -> &'static str {
        self.pair.name
    }
    fn patience(&self) -> Patience {
        matrix_patience(self.pair.name)
    }
    fn query(&self) -> &'static str {
        PROGRESS
    }
    fn stages(&self) -> &'static [&'static str] {
        &[
            "install",
            "launch",
            "upgrade",
            "relaunch",
            "uninstall",
            "residue",
            "report",
        ]
    }
    fn stage(&self, volume: &Path, guest: &Identity) -> Result<()> {
        Injection {
            plan: self.plan,
            pair: self.pair,
            guest,
        }
        .stage_disk(volume)
    }
    fn collect(&self, volume: &Path, out: &Path, owner: &str, vm: &str) -> Result<String> {
        evidence::collect(volume, out, self.pair, owner, vm, &self.plan.agent)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn progress_is_only_read() {
        for query in [super::PROGRESS, crate::exam::PROGRESS] {
            for verb in ["msiexec", "Start-", "Set-", "Remove-", "New-", "Out-File"] {
                assert!(!query.contains(verb), "{verb}");
            }
        }
    }
}
