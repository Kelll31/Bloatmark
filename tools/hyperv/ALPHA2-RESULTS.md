# Alpha 2 MSI guest results for development builds

See the [Alpha 2 release notes](https://github.com/Kelll31/Bloatmark/releases/tag/v0.1.0-alpha.2) for the published MSI and its guest checks. The two builds below predate the final Studio changes. Their results apply only to the listed digests.

| MSI, ProductVersion 0.1.2 | SHA-256 | Guest check |
| --- | --- | --- |
| Second build of 2026-12-31, before the release | `dffd83ab2e631520ed2b685814c7d5dcc74b755653687455e6da7cba71aabe41` | **Passed** on 2026-12-31 UTC, run `ef583fd7` |
| First build of 2026-12-31 | `f06aac51c98e5e837a060e8971bf06885cf74624c16a8875afb636c9fa6b75e1` | Passed on 2026-12-31 UTC, run `38b087c9` |

The second build adds the note about disk encryption and Windows setup during the 7-Zip pilot to the desktop app, the offline report and `docs/7ZIP.md`. It also corrects several guide texts and the changelog. The list of installed files is the same. It was built from a portable directory whose `SHA256SUMS` has the digest `6dd958759276d76c84c6e15417722d4449817aebf4a944083cc9ca37df60d74d`. Both packages of its run passed 102 internal consistency evaluators (ICE) without a warning or an error.

This file is not part of the portable archive or the MSI. Results go here so that recording them does not change the package. It is part of the source archive.

## Result

Each run used two new offline Windows 11 Enterprise Evaluation x64 guests with 4 vCPUs and 8 GiB. The controller reported both guests as passed and the base disk as unchanged. `release-audit-msi` then replayed the reports, file digests and ten Windows Installer logs, and exited with code 0. Both runs gave the same result.

| Guest | Installed first | Upgraded to | Checks |
| --- | --- | --- | --- |
| `release-upgrade` | Alpha 1 | Alpha 2 | 12 / 12 |
| `release-next` | Alpha 2 | Private alpha.3 | 12 / 12 |

Each guest covered a clean install, installed files and shortcuts, a launch by a standard user, a saved plan, repair, upgrade, refusal of the older MSI, a launch after the upgrade, removal, leftovers and the preserved plan.

Not covered: an upgrade while Bloatmark is open, a reboot, the interactive installer pages, other Windows builds and a full registry comparison. The binaries and the MSI have no Authenticode signature.

| Input, SHA-256 | Second build | First build |
| --- | --- | --- |
| Alpha 2 MSI, 0.1.2 | `dffd83ab2e631520ed2b685814c7d5dcc74b755653687455e6da7cba71aabe41` | `f06aac51c98e5e837a060e8971bf06885cf74624c16a8875afb636c9fa6b75e1` |
| `SHA256SUMS` of its portable directory | `6dd958759276d76c84c6e15417722d4449817aebf4a944083cc9ca37df60d74d` | `20fc8cb2543f8ef885490fbbe6e6247bb5b927473cd5a43f8de2033fbc923203` |
| Private alpha.3 fixture, 0.1.3, never a release | `d42ff52f1bbc1b932f4537c82c30a1a9b59db1e3e7b95fe6bb56424c79a3931f` | `db88d7a15bcc6d06604686717b4f8b07a5ea7834a150346ffccc8c6f9a20eb2e` |
| Published Alpha 1 MSI, 0.1.0 | `b9b405b19c9b92a547931a4e266663b20171a23c3730e6de011f89177c32c2b9` | the same |

## Lab faults

**Short losses of contact in run `ef583fd7`.** Three progress queries hit the 30-second limit of the controller, one in `release-upgrade` and two in `release-next`. The next query worked each time, and both guests finished within 25 minutes of their start.

**The first run stopped before any guest started.** Owner `38464300-3a9d-4aa0-a163-af3f41ead8e6`. `bcdboot` failed with `Failed to create a new system store. Status = [c0000035]`. It says nothing about the MSI. The cause on this host is not proven. Both passed runs started from the verified base of an earlier passed run, see `--base` in the [release suite](README.md#release-suite).

**In run `38b087c9` the controller lost sight of `release-next` for 50 minutes.** The guest itself kept working. Its journal shows all six stages finished at 10:11:51 UTC, about ten minutes after sign-in. The controller waited for its 65-minute limit, shut the guest down normally and read the finished reports from the disk.

* Windows started encrypting drive C with BitLocker at 10:02:28 UTC, without a request from the lab. The sweep ended at 10:25:08. The guest disk grew from about 5.5 to 19.0 GB.
* A progress query hit the 30-second limit of the controller at 10:03:03. The guest logged a sign-in only at 10:03:14, then no later PowerShell Direct sign-in, not even after the encryption had ended. The cause is not known.
* Encryption alone does not explain it. The `release-upgrade` guest was encrypting from 10:02:21 UTC and still answered every query until it finished at 10:11:42. Windows was also still registering apps in `release-next`, while in `release-upgrade` it had suspended that work. This is a difference, not a proven cause.
* Progress queries never decide the verdict. It comes from the guest reports, the installer logs and the powered-off disk.

The lab does not turn automatic encryption off. Windows started it in both guests of run `38b087c9`. We did not check the logs of run `ef583fd7` for it. Rule it out before taking timing or disk measurements.

## Evidence

| Item | Run `ef583fd7`, second build | Run `38b087c9`, first build |
| --- | --- | --- |
| Run directory | `G:\Bloatmark-Lab-ef583fd7-779f-4354-86c2-85b9af3238a9` | `G:\Bloatmark-Lab-38b087c9-ccab-47b1-bb85-c1e4599ed784` |
| Plan pin | `57d10cca7ed201ff2750cc2643b04970f30c66f1c798d4a3a86804fe11a9a5ab` | `0cb0b0bc1e99e92305d78e2e65c7837fa9ecb153e63f694bee0f696ffa51f1ca` |
| Controller, SHA-256 | `d04aa21abff02b40f47bfcbd39aeca8ad956679581e303baf6542620476850ea` | `046371573a260b979d80174862a3f8a1884998729ca27a6c9f8226fca6043819` |
| Audit output | `out/release-msi/audit-ef583fd7.txt` | `out/release-msi/audit-38b087c9.txt` |
| Packages | `out/release-msi/run-ef583fd7/{current,next}` | `out/release-msi/run-38b087c9/{current,next}` |

Windows logs of the `release-next` guest of run `38b087c9` are in `out/alpha2-check/guest-diag/38b087c9-ccab-47b1-bb85-c1e4599ed784`. All of these are local and are not committed.

The audit reads both packages from `out/release-msi/current` and `out/release-msi/next`. To repeat the audit of an older run, put its packages back at those paths. With copies of them in place, a newer controller of the same version gave the same audit output.
