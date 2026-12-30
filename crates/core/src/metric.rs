use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Bytes,
    Milliseconds,
    BasisPoints,
    Count,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Download,
    Install,
    FirstLaunch,
    IdleOpen,
    Closed,
    Residue,
}

macro_rules! metrics {
    ($($variant:ident => ($key:literal, $unit:ident, $phase:ident)),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum Metric { $(#[serde(rename = $key)] $variant),+ }

        impl Metric {
            pub const ALL: [Self; 18] = [$(Self::$variant),+];
            pub fn key(self) -> &'static str { match self { $(Self::$variant => $key),+ } }
            pub fn unit(self) -> Unit { match self { $(Self::$variant => Unit::$unit),+ } }
            pub fn phase(self) -> Phase { match self { $(Self::$variant => Phase::$phase),+ } }
            pub fn title(self, lang: bloatmark_i18n::Lang) -> &'static str { match self { $(Self::$variant => lang.t(concat!("metric_", $key))),+ } }
        }
    };
}

metrics! {
    Download => ("download_bytes", Bytes, Download),
    Installed => ("installed_allocated_bytes", Bytes, Install),
    Launch => ("first_launch_ms", Milliseconds, FirstLaunch),
    Commit => ("idle_private_commit_bytes", Bytes, IdleOpen),
    Resident => ("idle_private_ws_bytes", Bytes, IdleOpen),
    Cpu => ("idle_cpu_bp", BasisPoints, IdleOpen),
    Services => ("services_added", Count, Install),
    Autoruns => ("autoruns_added", Count, Install),
    Program => ("residual_program_bytes", Bytes, Residue),
    User => ("residual_user_bytes", Bytes, Residue),
    Unknown => ("residual_unclassified_bytes", Bytes, Residue),
    Read => ("idle_read_bytes", Bytes, IdleOpen),
    Write => ("idle_write_bytes", Bytes, IdleOpen),
    ClosedCommit => ("closed_private_commit_bytes", Bytes, Closed),
    ClosedResident => ("closed_private_ws_bytes", Bytes, Closed),
    ClosedCpu => ("closed_cpu_bp", BasisPoints, Closed),
    ClosedRead => ("closed_read_bytes", Bytes, Closed),
    ClosedWrite => ("closed_write_bytes", Bytes, Closed),
}

impl fmt::Display for Metric {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

pub const MAX_SAFE: i64 = 9_007_199_254_740_991;

impl Metric {
    pub fn for_kind(kind: crate::Kind) -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .take(if kind == crate::Kind::Synthetic {
                11
            } else {
                Self::ALL.len()
            })
    }
    pub fn valid(self, value: i64, local: bool) -> bool {
        let lower = if local && self == Self::Installed {
            -MAX_SAFE
        } else {
            0
        };
        (lower..=if self.unit() == Unit::BasisPoints {
            10000
        } else {
            MAX_SAFE
        })
            .contains(&value)
    }
}
