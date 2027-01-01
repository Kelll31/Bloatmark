# Bloatmark Alpha 2 installer for Windows x64

This guide belongs to `0.1.0-alpha.2`. It ships inside the package it describes, so it cannot contain the digest of that package. Take the SHA-256 from the `.sha256` file next to the MSI. Download both from the [releases page](https://github.com/Kelll31/Bloatmark/releases). The [Alpha 1 guide](ALPHA1-MSI.md) covers the earlier release.

The [Alpha 2 release notes](https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.2) identify the exact installer tested in Windows guests. If you rebuild the MSI, it gets a new package code and digest. Test that build separately.

Alpha 2 is a test build. The Windows binaries and installer have no Authenticode signature. The MSI installs the same files as the portable ZIP.

## Install, upgrade or remove

1. Compare the SHA-256 of the MSI with its `.sha256` file. The per-machine install asks for administrator approval. It installs to `C:\Program Files\Bloatmark` and creates **Bloatmark** and **Bloatmark Studio** in the Start menu.
2. To upgrade from Alpha 1, save your work, close both applications and run the new MSI. It replaces Alpha 1. Upgrading while an application is open has not been tested.
3. Going back needs a removal first. The Alpha 1 installer refuses to run over a newer version.
4. To remove the installation, open **Settings → Apps → Installed apps → Bloatmark Alpha 2 → Uninstall**. Preferences and the private file store stay in `%LOCALAPPDATA%\Bloatmark`. The `objects` folder there holds copies of the files you imported into Studio. Saved plans need them to build a package. To reset only the preferences, delete `language.txt` and `appearance.json`. Delete the whole folder only if you no longer need those plans.

## Version numbers

Windows Installer compares three numbers and ignores labels such as `alpha`. Each release therefore gets its own number.

| Release | ProductVersion |
| --- | --- |
| 0.1.0-alpha.1 | 0.1.0 |
| 0.1.0-alpha.2 | 0.1.2 |
| 0.1.0-beta.1 | 0.1.301 |
| 0.1.0-rc.1 | 0.1.601 |
| 0.1.0 | 0.1.900 |
| 0.1.1-alpha.1 | 0.1.1001 |

The third number is the patch number times 1000, plus the position inside that patch. Alpha 1 is the only exception because it was published before this rule. The UpgradeCode stays `{D61D7F19-661E-80D0-BE93-24B33B32D136}` for every release. The three programs carry the same position in the fourth field of their file version, for example `0.1.0.2`.

## Build it

Create the portable archive as described in [Windows checks](WINDOWS-TESTS.md#portable-build-and-read-back), extract it and verify it. Then pass the directory, the SHA-256 of its `SHA256SUMS` file and an unused output directory.

```text
cargo run --release --locked -p bloatmark-packaging --example release_msi -- out/check <SHA-256 of SHA256SUMS> out/release-msi/current
```

The builder refuses a directory that differs from the approved list, and programs whose file version belongs to another release. It reads the finished package back and compares every table, file and shortcut. It installs nothing. `build/build.json` states which checks ran. An installation, an upgrade and a removal still have to be tested in a disposable Windows guest for each exact MSI.
