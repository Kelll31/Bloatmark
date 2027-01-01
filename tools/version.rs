// Release order inside one MAJOR.MINOR.PATCH. The Windows PE resources and the
// MSI builder include this file, so both numbers grow together. A published
// range must never move: Windows compares these numbers during an upgrade.
const BETA: u16 = 300;
const RC: u16 = 600;
const FINAL: u16 = 900;

/// `alpha.2` is 2, `beta.1` is 301, `rc.1` is 601 and a final release is 900.
fn release_ordinal(prerelease: &str) -> Option<u16> {
    if prerelease.is_empty() {
        return Some(FINAL);
    }
    let (channel, number) = prerelease.split_once('.')?;
    let base = match channel {
        "alpha" => 0,
        "beta" => BETA,
        "rc" => RC,
        _ => return None,
    };
    let n: u16 = number.parse().ok()?;
    if !(1..BETA).contains(&n) || n.to_string() != number {
        return None;
    }
    Some(base + n)
}
