//! Parse only the patterns written by this lab's en-US, verbose MSI sessions.
//! A new log dialect is a reason for review, never a successful match.
use crate::{Result, ensure, inputs::Pair};

pub(super) fn decode(bytes: &[u8]) -> Result<String> {
    let source = bytes
        .strip_prefix(&[0xff, 0xfe])
        .ok_or("expected UTF-16LE MSI log")?;
    let (pairs, rest) = source.as_chunks::<2>();
    ensure(rest.is_empty(), "truncated Windows Installer log")?;
    Ok(String::from_utf16(
        &pairs
            .iter()
            .map(|&w| u16::from_le_bytes(w))
            .collect::<Vec<_>>(),
    )?)
}

fn client_exit(text: &str) -> Option<i32> {
    // The upgrade contains another installer's server-side exit. Only the
    // final outer client record describes the operation launched by the agent.
    text.lines()
        .rev()
        .filter(|s| s.starts_with("MSI (c) "))
        .find_map(|s| s.split_once(": MainEngineThread is returning "))
        .and_then(|(_, code)| code.trim().parse().ok())
}

fn field(text: &str, scope: char, name: &str, value: &str) -> bool {
    let prefix = format!("Property({scope}): {name} = ");
    let mut found = text.lines().filter_map(|line| line.strip_prefix(&prefix));
    found.next() == Some(value) && found.next().is_none()
}

fn property(text: &str, name: &str, value: &str) -> bool {
    field(text, 'S', name, value)
}

fn removed(text: &str, product: &crate::inputs::Package, exe: &str, link: &str) -> bool {
    op(
        text,
        "ProductInfo",
        &format!("ProductKey={},", product.product),
    ) && op(text, "FileRemove", &format!("FileName={exe},"))
        && op(text, "ShortcutRemove", &format!("|{link})"))
        && op(
            text,
            "ProductUnregister",
            &format!("UpgradeCode={})", product.family),
        )
}

fn op(text: &str, name: &str, token: &str) -> bool {
    text.lines()
        .filter(|line| line.starts_with("MSI (s) "))
        .filter_map(|line| line.split_once(": Executing op: "))
        .any(|(_, detail)| {
            detail
                .split_once('(')
                .is_some_and(|(key, value)| key == name && value.contains(token))
        })
}

fn action(text: &str, name: &str, rc: i32) -> bool {
    let tail = format!(": {name}. Return value {rc}.");
    text.lines()
        .any(|line| line.starts_with("Action ended ") && line.ends_with(&tail))
}

fn refusal(text: &str, candidate: &str) -> Result<()> {
    ensure(
        property(text, "BM_NEWER", candidate),
        "downgrade did not detect the expected newer product",
    )?;
    let start = text
        .lines()
        .position(|line| line.starts_with("Action start ") && line.ends_with(": LaunchConditions."))
        .ok_or("no LaunchConditions start")?;
    let mut reason = false;
    for line in text.lines().skip(start + 1) {
        if line.starts_with("Action ended ") {
            ensure(
                reason && line.ends_with(": LaunchConditions. Return value 3."),
                "not the approved LaunchConditions failure",
            )?;
            ensure(
                !text.lines().any(|l| {
                    l.contains(": Executing op: ")
                        || (l.starts_with("Action start ")
                            && (l.ends_with(": InstallInitialize.")
                                || l.ends_with(": RemoveExistingProducts.")))
                }),
                "downgrade entered the execution phase",
            )?;
            return Ok(());
        }
        reason |= line.contains("A newer or equal version is already installed.");
    }
    Err("LaunchConditions did not finish".into())
}

pub(super) fn check(text: &str, pair: &Pair, log: &str, code: i32) -> Result<&'static str> {
    ensure(
        client_exit(text) == Some(code),
        "final Windows Installer client exit does not match report",
    )?;
    let (a, b) = (&pair.a, &pair.b);
    let p = if matches!(log, "upgrade.log" | "uninstall.log") {
        b
    } else {
        a
    };
    ensure(
        property(text, "ProductCode", &p.product)
            && property(text, "ProductVersion", &p.version)
            && property(text, "UpgradeCode", &p.family),
        "wrong product, family or version in installer properties",
    )?;
    if log == "downgrade.log" {
        // 1638 is a legitimate Installer refusal but does not demonstrate
        // this package's custom launch condition.
        ensure(
            code == 1603,
            "separate review required for a non-LaunchConditions refusal",
        )?;
        refusal(text, &b.product)?;
        return Ok("newer product detected, LaunchConditions refused baseline before transaction");
    }
    ensure(
        code == 0 && action(text, "InstallFinalize", 1),
        "missing successful installation transaction",
    )?;
    let exe = if pair.name == "cedar" {
        "Cedar.exe"
    } else {
        "bloatmark.exe"
    };
    let link = if pair.name == "cedar" {
        "local.cedar"
    } else {
        "Bloatmark"
    };
    if log == "uninstall.log" {
        ensure(
            property(text, "REMOVE", "ALL") && removed(text, b, exe, link),
            "candidate uninstall lacks removal or unregistration records",
        )?;
        return Ok("candidate removal, executable, shortcut and product unregistration");
    }
    ensure(
        op(text, "FileCopy", &format!("DestName={exe},")),
        "executable copy missing",
    )?;
    if log == "repair.log" {
        ensure(
            property(text, "REINSTALL", "ALL") && property(text, "REINSTALLMODE", "a"),
            "unexpected repair mode",
        )?;
        return Ok("forced repair copied baseline executable");
    }
    ensure(
        op(text, "ProductInfo", &format!("ProductKey={},", p.product))
            && op(
                text,
                "ComponentRegister",
                &format!(
                    r"KeyPath=C:\Program Files\local.{}\{},State=3,",
                    pair.name, exe
                ),
            )
            && op(
                text,
                "ProductRegister",
                &format!("UpgradeCode={},VersionString={},", p.family, p.version),
            )
            && op(
                text,
                "ShortcutCreate",
                &format!("|{link},Feature=Application,"),
            )
            && op(text, "ProductPublish", "PackageKey="),
        "product publication, shortcut or local key path missing",
    )?;
    match log {
        "install.log" => Ok("baseline registration, key path, executable and shortcut"),
        "upgrade.log" => {
            ensure(
                property(text, "BM_OLDER", &a.product)
                    && field(text, 'N', "ProductCode", &a.product)
                    && field(text, 'N', "ProductVersion", &a.version)
                    && field(text, 'N', "UpgradeCode", &a.family)
                    && field(text, 'N', "UPGRADINGPRODUCTCODE", &b.product)
                    && field(text, 'N', "REMOVE", "ALL")
                    && removed(text, a, exe, link)
                    && action(text, "RemoveExistingProducts", 1),
                "upgrade does not confirm removal of enrolled baseline",
            )?;
            Ok(
                "related baseline removed and new product registered with expected version and payload",
            )
        }
        _ => Err("unknown installer step".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrade_properties_are_scoped_and_unambiguous() {
        let log = "Property(N): ProductCode = A\r\nProperty(S): ProductCode = B\r\n";
        assert!(field(log, 'N', "ProductCode", "A"));
        assert!(property(log, "ProductCode", "B"));
        assert!(!property(log, "ProductCode", "A"));
        assert!(!property(
            &format!("{log}Property(S): ProductCode = A\n"),
            "ProductCode",
            "B"
        ));
        assert!(!field("Property(S): REMOVE = ALL", 'N', "REMOVE", "ALL"));
    }
    #[test]
    fn only_a_complete_outer_client_exit_counts() {
        let text = "MSI (s) (A8:D0) [10:00:00:012]: MainEngineThread is returning 0\r\nMSI (c) (00:30) [10:00:00:024]: MainEngineThread is returning 1603\r\n";
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(client_exit(&decode(&bytes).unwrap()), Some(1603));
        bytes.pop();
        assert!(decode(&bytes).is_err());
        assert_eq!(client_exit(text.lines().next().unwrap()), None);
        assert_eq!(
            client_exit(&format!(
                "{text}MSI (c) (00:30): MainEngineThread is returning oops"
            )),
            None
        );
    }
    #[test]
    fn a_generic_failure_or_loose_phrase_is_not_a_refusal() {
        let ok = "Action start 9:52:43: LaunchConditions.\r\nProduct: Cedar -- A newer or equal version is already installed.\r\nAction ended 9:52:43: LaunchConditions. Return value 3.\r\nProperty(S): BM_NEWER = {candidate}\r\n";
        assert!(refusal(ok, "{candidate}").is_ok());
        let phrase = "A newer or equal version is already installed.";
        for bad in [
            ok.replace("candidate", "different"),
            ok.replace("value 3", "value 1"),
            format!("{}\n{phrase}", ok.replace(phrase, "")),
            format!("{ok}Action start 9:52:44: InstallInitialize.\r\n"),
            format!("{ok}MSI (s) (12:34): Executing op: ProductRegister()"),
        ] {
            assert!(refusal(&bad, "{candidate}").is_err())
        }
    }
    #[test]
    fn no_matching_an_arbitrary_property_as_an_operation() {
        let detail = ": Executing op: ProductRegister(UpgradeCode={code},VersionString=0.1.1,)";
        assert!(op(
            &format!("MSI (s) (12:34) [01:02:03:004]{detail}"),
            "ProductRegister",
            "VersionString=0.1.1,"
        ));
        assert!(!op(
            &format!("Property(S): Info = {detail}"),
            "ProductRegister",
            "VersionString=0.1.1,"
        ));
        assert!(!action(
            "Property(S): Info = Action ended 9:52:43: RemoveExistingProducts. Return value 1.",
            "RemoveExistingProducts",
            1
        ));
    }
}
