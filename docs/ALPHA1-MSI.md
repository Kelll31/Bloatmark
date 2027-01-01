# Bloatmark Alpha 1 installer for Windows x64

[Download the MSI](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.msi) · [MSI checksum](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.msi.sha256) · [Portable ZIP](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/Bloatmark-0.1.0-alpha.1-windows-x64.zip) · [Release notes](https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.1)

Alpha 1 is a test build. The Windows binaries and installer have no Authenticode signature. The ZIP and MSI contain the same application files, including all three executables, offline guides, synthetic Cedar data, licenses and notices. No virtual disks, lab agents or private measurements ship in either download.

## Install or remove

1. Check the SHA-256 below before running the MSI. The per-machine install asks for administrator approval. It installs to `C:\Program Files\Bloatmark` and creates **Bloatmark** and **Bloatmark Studio** in the Start menu.
2. Launch **Bloatmark** as a standard user. Choose **Open demo** to compare two synthetic releases. Start **Bloatmark Studio** to review the sample plan.
3. Save your own work outside Program Files. When importing a folder in Studio, choose a writable object store. The portable ZIP is convenient for working in a single user-owned folder.
4. To remove the installation, save your work, close both applications and open **Settings → Apps → Installed apps → Bloatmark Alpha 1 → Uninstall**. To reset preferences, remove only `language.txt` and `appearance.json` from `%LOCALAPPDATA%\Bloatmark`. Keep the `objects` folder if you have used [Alpha 2](ALPHA2-MSI.md), including the portable version. Studio needs those files to rebuild saved plans.

## Identify this exact package

| Item | Value |
| --- | --- |
| Release | `v0.1.0-alpha.1` |
| Windows Installer ProductVersion | `0.1.0` |
| ProductName | Bloatmark Alpha 1 |
| ProductCode | `{14D592BE-58EB-8C49-B903-7D041B6AFFC8}` |
| UpgradeCode | `{D61D7F19-661E-80D0-BE93-24B33B32D136}` |
| PackageCode | `{1354161B-A3E7-48F7-A0F3-9B17491A861C}` |
| MSI | 15,044,608 bytes |
| MSI SHA-256 | `b9b405b19c9b92a547931a4e266663b20171a23c3730e6de011f89177c32c2b9` |
| Windows ZIP SHA-256 | `d25d39c1e30409d409d8f32814de57f669d83135e51f2d2bd2207a838d1416b1` |
| Embedded file list SHA-256 | `9fd6ad85bb6c5ca770cdcb3ff9ec23100ff3ee899bae293d994044b2c037e366` |

The Windows Installer version is numeric. The release tag, download name and Installed apps entry identify Alpha 1. This installer has its own upgrade family, independent of the earlier development packages.

[GitHub Actions](https://github.com/Kelll31/Bloatmark/actions/runs/52743717114) attested the two ZIP archives and their [checksum file](https://github.com/Kelll31/Bloatmark/releases/download/v0.1.0-alpha.1/SHA256SUMS). The release MSI was assembled locally from that Windows ZIP after the tag. The original tag, archives and checksums remain unchanged. The separate MSI checksum lets you verify a download. It does not authenticate a publisher.

```powershell
Get-FileHash -Algorithm SHA256 .\Bloatmark-0.1.0-alpha.1-windows-x64.msi
```

## What was tested

The Rust builder and Windows Installer database API checked the exact package. The release profile checked all 295 files, the empty catalog directory, 296 components, two Start menu shortcuts and the embedded icon. There are no custom actions. Windows SDK MsiVal2 ran 102 distinct ICE checks on a copy of each MSI using `darice.cub`. A local copy of the runner used a private activation manifest for EvalCom2. Results contained zero warnings and zero errors. SHA-256 checks confirmed that the originals were unchanged.

Two fresh, offline Hyper-V VMs used Windows 11 Enterprise Evaluation x64 with 4 vCPUs and 8 GiB each. Each ran 12 checks. The two other versions below are private test fixtures. They have never been product releases.

| Guest | Initial installation | Upgrade | Result |
| --- | --- | --- | --- |
| 1 | Alpha 1 | Private 0.1.1 | 12 / 12 |
| 2 | Private 0.0.65535 | Alpha 1 | 12 / 12 |

For both paths the guest checked registration, installed files and shortcuts. A standard account ran the CLI demo and opened the Index and Studio windows. It saved a reviewed plan. The test removed the installed primary executable and checked that a repair restored the correct file. After the upgrade, the older MSI was rejected. The test checked the newer files and registration after that attempt. The guest reopened the applications, uninstalled the product and checked the retained plan.

The host then checked the powered-off disks read-only, compared the service-name evidence and reviewed the Windows Installer logs. The test covered the installed program tree, shortcuts, product registration and a known user file. It did not enumerate the entire registry or exercise a reboot, every Windows build or the interactive installer UI.

| Private test MSI | SHA-256 |
| --- | --- |
| 0.0.65535 | `763dbc5eee237460d0fe7d245b36ba7f275e486a249270531848356171fc2da4` |
| 0.1.1 | `90eef6b5ce6916957d57392cb06e674236b664f6ebe6402fe31cb947b7955585` |

## Build from the published ZIP

Use a checkout containing [the installer builder](https://github.com/Kelll31/Bloatmark/blob/main/crates/packaging/examples/alpha_msi.rs). It was added after the original Alpha 1 tag. Verify the Windows archive against its SHA-256 above. Extract the entire archive, retaining empty directories. Point the first argument to the directory containing `bloatmark.exe` and `SHA256SUMS`. Choose an unused output path.

```text
cargo run --release --locked -p bloatmark-packaging --example alpha_msi -- --alpha-only target/alpha1/hosted-unpacked out/rebuilt-alpha1
```

This creates `out/rebuilt-alpha1/alpha/package.msi` and `build.json` without an installation. The public mode does not require the private fixtures. Rebuilds use a fresh PackageCode and have a different file digest. The lifecycle results above apply only to the exact MSI in the release. A new build needs its own validation.
