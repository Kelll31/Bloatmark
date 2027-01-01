//! Parse only the patterns written by this lab's en-US, verbose MSI sessions.
//! A new log dialect is a reason for review, never a successful match.
use crate::{Result, alpha, ensure, folder, inputs::Pair, release};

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

/// A text of the package as Windows Installer logs it. The engine sizes texts
/// from a UTF-8 database by their UTF-8 length and leaves the rest as NUL
/// characters, which the log shows as `[~]`. Any other count is refused.
fn logged(kind: &str, value: &str) -> String {
    let spare = match folder::find(kind) {
        Some(trial) if trial.is_utf8() => value.len() - value.encode_utf16().count(),
        _ => 0,
    };
    format!("{value}{}", "[~]".repeat(spare))
}

fn property(text: &str, name: &str, value: &str) -> bool {
    field(text, 'S', name, value)
}

struct Layout {
    directory: &'static str,
    /// Program and Start menu link, the link as the log shows it.
    entries: Vec<(&'static str, String)>,
}

fn layout(kind: &str) -> Result<Layout> {
    if let Some(trial) = folder::find(kind) {
        return Ok(Layout {
            directory: trial.directory(),
            entries: trial
                .links()
                .map(|(name, _)| (trial.program(), logged(kind, name)))
                .into(),
        });
    }
    match kind {
        "cedar" => Ok(Layout {
            directory: "local.cedar",
            entries: vec![("Cedar.exe", "local.cedar".into())],
        }),
        "bloatmark" => Ok(Layout {
            directory: "local.bloatmark",
            entries: vec![("bloatmark.exe", "Bloatmark".into())],
        }),
        _ if alpha::profile(kind) => Ok(Layout {
            directory: "Bloatmark",
            entries: vec![
                ("bloatmark.exe", "Bloatmark".into()),
                ("bloatmark-studio.exe", "Bloatmark Studio".into()),
            ],
        }),
        _ => Err("unknown installer profile".into()),
    }
}

// The release names follow the packaged version, so they come from the same
// API that checked the package and never from a literal in this parser.
fn product_name(kind: &str, version: &str) -> Result<String> {
    if let Some(trial) = folder::find(kind) {
        ensure(
            trial.versions().contains(&version),
            "version does not belong to this folder trial",
        )?;
        return Ok(logged(kind, trial.product_name()));
    }
    if release::profile(kind) {
        return release::product_name(kind, version);
    }
    alpha::product_name(version).map(str::to_owned)
}

fn removed(text: &str, product: &crate::inputs::Package, app: &Layout) -> bool {
    op(
        text,
        "ProductInfo",
        &format!("ProductKey={},", product.product),
    ) && app.entries.iter().all(|(exe, link)| {
        op(text, "FileRemove", &format!("FileName={exe},"))
            && op(text, "ShortcutRemove", &format!("|{link})"))
    }) && op(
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
    let app = layout(pair.name)?;
    if alpha::application(pair.name) {
        ensure(
            property(text, "ProductName", &product_name(pair.name, &p.version)?),
            "unexpected release product name",
        )?;
    }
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
    if log == "uninstall.log" {
        ensure(
            property(text, "REMOVE", "ALL") && removed(text, b, &app),
            "candidate uninstall lacks removal or unregistration records",
        )?;
        return Ok("candidate removal, executable, shortcut and product unregistration");
    }
    ensure(
        app.entries
            .iter()
            .all(|(exe, _)| op(text, "FileCopy", &format!("DestName={exe},"))),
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
            && app.entries.iter().all(|(exe, link)| {
                op(
                    text,
                    "ComponentRegister",
                    &format!(r"KeyPath=C:\Program Files\{}\{exe},State=3,", app.directory),
                ) && op(
                    text,
                    "ShortcutCreate",
                    &format!("|{link},Feature=Application,"),
                )
            })
            && op(
                text,
                "ProductRegister",
                &format!("UpgradeCode={},VersionString={},", p.family, p.version),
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
                    && (!alpha::application(pair.name)
                        || field(
                            text,
                            'N',
                            "ProductName",
                            &product_name(pair.name, &a.version)?,
                        ))
                    && removed(text, a, &app)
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
    fn trial(kind: &'static str, from: &str, to: &str) -> Pair {
        let version = |version: &str, tag: &str| crate::inputs::Package {
            product: tag.to_owned(),
            version: version.to_owned(),
            family: "F".into(),
            msi: Default::default(),
            sha256: Default::default(),
            exe_sha256: Default::default(),
            sums_sha256: None,
        };
        Pair {
            name: kind,
            a: version(from, "A"),
            b: version(to, "B"),
        }
    }

    fn release_trials() -> Result<[Pair; 2]> {
        use bloatmark_packaging::release::{CURRENT, PUBLISHED, lab_next, msi_version};
        let current = msi_version(CURRENT)?;
        Ok([
            trial(release::UPGRADE, &msi_version(PUBLISHED)?, &current),
            trial(release::NEXT, &current, &msi_version(&lab_next()?)?),
        ])
    }

    #[test]
    fn full_upgrade_needs_both_executables_and_both_machine_links() -> Result<()> {
        let [upgrade, next] = release_trials()?;
        for pair in [
            trial(alpha::INSTALL, "0.1.0", "0.1.1"),
            trial(alpha::UPGRADE, "0.0.65535", "0.1.0"),
            upgrade,
            next,
        ] {
            let from = &pair.a.version;
            let to = &pair.b.version;
            let name_a = product_name(pair.name, from)?;
            let name_b = product_name(pair.name, to)?;
            let text = format!(
                r"Property(S): ProductCode = B
Property(S): ProductVersion = {to}
Property(S): ProductName = {name_b}
Property(S): UpgradeCode = F
Property(S): BM_OLDER = A
Property(N): ProductCode = A
Property(N): ProductVersion = {from}
Property(N): ProductName = {name_a}
Property(N): UpgradeCode = F
Property(N): UPGRADINGPRODUCTCODE = B
Property(N): REMOVE = ALL
MSI (s) (12:34): Executing op: ProductInfo(ProductKey=A,)
MSI (s) (12:34): Executing op: FileRemove(FileName=bloatmark.exe,)
MSI (s) (12:34): Executing op: FileRemove(FileName=bloatmark-studio.exe,)
MSI (s) (12:34): Executing op: ShortcutRemove(Name=S~00001|Bloatmark)
MSI (s) (12:34): Executing op: ShortcutRemove(Name=S~00000|Bloatmark Studio)
MSI (s) (12:34): Executing op: ProductUnregister(UpgradeCode=F)
Action ended 09:00:00: RemoveExistingProducts. Return value 1.
MSI (s) (12:34): Executing op: ProductInfo(ProductKey=B,)
MSI (s) (12:34): Executing op: ComponentRegister(KeyPath=C:\Program Files\Bloatmark\bloatmark.exe,State=3,)
MSI (s) (12:34): Executing op: ComponentRegister(KeyPath=C:\Program Files\Bloatmark\bloatmark-studio.exe,State=3,)
MSI (s) (12:34): Executing op: FileCopy(DestName=bloatmark.exe,)
MSI (s) (12:34): Executing op: FileCopy(DestName=bloatmark-studio.exe,)
MSI (s) (12:34): Executing op: ShortcutCreate(Name=S~00001|Bloatmark,Feature=Application,)
MSI (s) (12:34): Executing op: ShortcutCreate(Name=S~00000|Bloatmark Studio,Feature=Application,)
MSI (s) (12:34): Executing op: ProductRegister(UpgradeCode=F,VersionString={to},)
MSI (s) (12:34): Executing op: ProductPublish(PackageKey=K)
Action ended 09:00:00: InstallFinalize. Return value 1.
MSI (c) (00:30): MainEngineThread is returning 0"
            );
            check(&text, &pair, "upgrade.log", 0)?;
            for token in [
                name_a.as_str(),
                name_b.as_str(),
                "FileName=bloatmark-studio.exe,",
                "DestName=bloatmark-studio.exe,",
                "DestName=bloatmark.exe,",
                "|Bloatmark Studio)",
                "|Bloatmark Studio,Feature=Application,",
                "|Bloatmark,Feature=Application,",
                r"Program Files\Bloatmark\bloatmark-studio.exe",
                "UPGRADINGPRODUCTCODE = B",
            ] {
                assert!(
                    check(&text.replace(token, "changed"), &pair, "upgrade.log", 0).is_err(),
                    "{token}"
                );
            }
            assert!(check(&text, &trial("bloatmark", from, to), "upgrade.log", 0).is_err());
            assert!(check(&text, &trial(pair.name, to, from), "upgrade.log", 0).is_err());
        }
        Ok(())
    }

    #[test]
    fn a_folder_package_needs_its_program_and_both_links() -> Result<()> {
        for known in &bloatmark_packaging::folder::TRIALS {
            let [from, to] = known.versions();
            let pair = trial(known.name(), from, to);
            let (exe, dir) = (known.program(), known.directory());
            let name = logged(known.name(), known.product_name());
            let [first, second] = known.links().map(|(link, _)| logged(known.name(), link));
            let text = format!(
                r"Property(S): ProductCode = A
Property(S): ProductVersion = {from}
Property(S): ProductName = {name}
Property(S): UpgradeCode = F
MSI (s) (12:34): Executing op: ProductInfo(ProductKey=A,)
MSI (s) (12:34): Executing op: ComponentRegister(KeyPath=C:\Program Files\{dir}\{exe},State=3,)
MSI (s) (12:34): Executing op: FileCopy(DestName={exe},)
MSI (s) (12:34): Executing op: ShortcutCreate(Name=S~00001|{first},Feature=Application,)
MSI (s) (12:34): Executing op: ShortcutCreate(Name=S~00000|{second},Feature=Application,)
MSI (s) (12:34): Executing op: ProductRegister(UpgradeCode=F,VersionString={from},)
MSI (s) (12:34): Executing op: ProductPublish(PackageKey=K)
Action ended 09:00:00: InstallFinalize. Return value 1.
MSI (c) (00:30): MainEngineThread is returning 0"
            );
            check(&text, &pair, "install.log", 0)?;
            for token in [
                format!("ProductName = {name}"),
                format!("DestName={exe}"),
                format!("|{first},"),
                format!("|{second},"),
                format!(r"{dir}\{exe}"),
            ] {
                let changed = text.replace(&token, "changed");
                assert!(check(&changed, &pair, "install.log", 0).is_err(), "{token}");
            }
            assert!(product_name(known.name(), "0.1.0").is_err());
        }
        Ok(())
    }

    /// `[~]` is how a log shows a NUL character. The counts come from the
    /// guest logs of run d2749c99.
    #[test]
    fn a_utf8_package_logs_its_texts_with_an_exact_number_of_nuls() -> Result<()> {
        let nuls = |count| "[~]".repeat(count);
        for (value, count) in [
            ("Редактор 日本語 ñ", 15),
            ("Редактор 日本語", 14),
            ("Catálogo ñ 日本語 (Ω)", 9),
            ("plain", 0),
        ] {
            let expected = format!("{value}{}", nuls(count));
            assert_eq!(logged("folder-mixed", value), expected);
            assert_eq!(logged("folder-cyrillic", value), value);
            assert_eq!(logged(release::NEXT, value), value);
        }
        let mixed = trial("folder-mixed", "1.0.0", "1.1.0");
        let app = layout(mixed.name)?;
        let log = |first: usize, second: usize| {
            format!(
                r"MSI (s) (AC:E8): Executing op: ProductInfo(ProductKey=A,)
MSI (s) (AC:E8): Executing op: FileRemove(FileName=Редактор 日本語 (x64)+.exe,)
MSI (s) (AC:E8): Executing op: ShortcutRemove(Name=S~00000|Редактор 日本語{})
MSI (s) (AC:E8): Executing op: ShortcutRemove(Name=S~00001|Catálogo ñ 日本語 (Ω){})
MSI (s) (AC:E8): Executing op: ProductUnregister(UpgradeCode=F)",
                nuls(first),
                nuls(second)
            )
        };
        assert!(removed(&log(14, 9), &mixed.a, &app));
        for (first, second) in [(0, 0), (13, 9), (14, 10)] {
            assert!(!removed(&log(first, second), &mixed.a, &app));
        }
        Ok(())
    }

    #[test]
    fn a_release_pair_accepts_only_its_own_two_versions() -> Result<()> {
        use bloatmark_packaging::release::{CURRENT, PUBLISHED, lab_next, msi_version};
        let (published, next) = (msi_version(PUBLISHED)?, msi_version(&lab_next()?)?);
        assert_eq!(
            product_name(release::UPGRADE, &published)?,
            "Bloatmark Alpha 1"
        );
        assert!(product_name(release::UPGRADE, &next).is_err());
        assert!(product_name(release::NEXT, &published).is_err());
        for kind in [release::UPGRADE, release::NEXT] {
            assert!(product_name(kind, &msi_version(CURRENT)?).is_ok());
            // The private neighbours of Alpha 1 belong to the alpha suite.
            assert!(product_name(kind, "0.0.65535").is_err());
            assert!(product_name(kind, "0.1.1").is_err());
        }
        Ok(())
    }

    #[test]
    fn release_repair_and_uninstall_cover_both_applications() -> Result<()> {
        for pair in release_trials()? {
            let head = |p: &crate::inputs::Package| -> Result<String> {
                Ok(format!(
                    "Property(S): ProductCode = {}\nProperty(S): ProductVersion = {}\nProperty(S): ProductName = {}\nProperty(S): UpgradeCode = F\n",
                    p.product,
                    p.version,
                    product_name(pair.name, &p.version)?
                ))
            };
            let done = "Action ended 09:00:00: InstallFinalize. Return value 1.\nMSI (c) (00:30): MainEngineThread is returning 0";
            let repair = format!(
                "{}Property(S): REINSTALL = ALL\nProperty(S): REINSTALLMODE = a\nMSI (s) (12:34): Executing op: FileCopy(DestName=bloatmark.exe,)\nMSI (s) (12:34): Executing op: FileCopy(DestName=bloatmark-studio.exe,)\n{done}",
                head(&pair.a)?
            );
            check(&repair, &pair, "repair.log", 0)?;
            assert!(check(&repair, &pair, "uninstall.log", 0).is_err());
            let uninstall = format!(
                "{}Property(S): REMOVE = ALL\nMSI (s) (12:34): Executing op: ProductInfo(ProductKey=B,)\nMSI (s) (12:34): Executing op: FileRemove(FileName=bloatmark.exe,)\nMSI (s) (12:34): Executing op: FileRemove(FileName=bloatmark-studio.exe,)\nMSI (s) (12:34): Executing op: ShortcutRemove(Name=S~00001|Bloatmark)\nMSI (s) (12:34): Executing op: ShortcutRemove(Name=S~00000|Bloatmark Studio)\nMSI (s) (12:34): Executing op: ProductUnregister(UpgradeCode=F)\n{done}",
                head(&pair.b)?
            );
            check(&uninstall, &pair, "uninstall.log", 0)?;
            for (log, text) in [("repair.log", &repair), ("uninstall.log", &uninstall)] {
                for token in ["bloatmark-studio.exe", "ProductName = Bloatmark", "= F"] {
                    assert!(
                        check(&text.replace(token, "changed"), &pair, log, 0).is_err(),
                        "{log} {token}"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn release_downgrade_must_find_the_newer_product() -> Result<()> {
        for pair in release_trials()? {
            let text = format!(
                "Property(S): ProductCode = A\nProperty(S): ProductVersion = {}\nProperty(S): ProductName = {}\nProperty(S): UpgradeCode = F\nProperty(S): BM_NEWER = B\nAction start 9:52:43: LaunchConditions.\nA newer or equal version is already installed.\nAction ended 9:52:43: LaunchConditions. Return value 3.\nMSI (c) (00:30): MainEngineThread is returning 1603",
                pair.a.version,
                product_name(pair.name, &pair.a.version)?
            );
            check(&text, &pair, "downgrade.log", 1603)?;
            assert!(check(&text, &pair, "downgrade.log", 1638).is_err());
            let wrong = text.replace("BM_NEWER = B", "BM_NEWER = A");
            assert!(check(&wrong, &pair, "downgrade.log", 1603).is_err());
        }
        Ok(())
    }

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
