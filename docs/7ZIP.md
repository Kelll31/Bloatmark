# 7-Zip on Windows 11

This build compares the x64 MSI editions of 7-Zip **26.06** and **26.07**. The first opens as A and the second as B. The last clean-install observation was on 2026-12-30 UTC. Each side has three fresh virtual machines on a single Hyper-V host.

## Open the comparison

- **Windows desktop** — Start `bloatmark.exe` and choose **Compare 7-Zip**. Select a metric to inspect the individual observations. Press **X** to switch sides.
- **Offline bundle** — Open `START.html`, `START.ru.html` or `START.es.html` and follow the report link.
- **From this checkout** — Run `cargo run --locked --no-default-features -- demo --lang en --out out/7zip`. Open `out/7zip/index.html`. Substitute `ru` or `es` for another default language and choose a new output directory.

Reading the report requires neither 7-Zip nor Hyper-V. Downloads from Alpha 2 onward and source builds bundle the observations. No vendor binaries ship with them. [Alpha 1](ALPHA1-MSI.md) predates this comparison.

## What changed

The installer grew by **3,072 bytes**. The two installation trees have the same 106 file names. Contents changed in 12 files. Logical file lengths grew by **13,156 bytes** in total. The amount of disk space allocated to those files is a separate measurement.

| Measurement | 26.06 | 26.07 | B − A | Ranges overlap |
| --- | ---: | ---: | ---: | --- |
| MSI length, bytes | 2,003,456 | 2,006,528 | +3,072 | No |
| NTFS allocation, bytes | 6,115,696 | 6,123,888 | +8,192 | No |
| First response, ms | 3,428 | 695 | −2,733 | Yes |
| Private working set, bytes | 2,301,952 | 2,265,088 | −36,864 | Yes |
| Private commit, bytes | 4,956,160 | 4,841,472 | −114,688 | Yes |
| Idle CPU, basis points | 0 | 0 | 0 | Yes |
| Logical reads, bytes | 0 | 0 | 0 | Yes |
| Logical writes, bytes | 0 | 0 | 0 | Yes |

Values are medians. A difference requires all three observations on each side. A dash means unavailable. A basis point is 0.01 percentage points. A zero at this resolution can include activity below the rounding threshold. Range overlap refers to the observed minima and maxima. Neither overlapping nor disjoint ranges establish a performance difference on another machine.

## Files that changed

The extra 8 KiB on NTFS split evenly between two files. The two largest increases in logical length came from `7z.dll` and `Lang/ug.txt`. Their combined increase was 9,932 bytes, about 75.5% of the net change in file lengths. The table includes every file whose SHA-256 changed, including files with identical lengths. Each allocation delta uses the two per-version medians.

| Installed file | 26.06, B | 26.07, B | Length change, B | Allocation change, B |
| --- | ---: | ---: | ---: | ---: |
| `7z.dll` | 1,897,984 | 1,903,104 | +5,120 | +4,096 |
| `Lang/ug.txt` | 10,982 | 15,794 | +4,812 | +4,096 |
| `7z.exe` | 574,464 | 576,000 | +1,536 | 0 |
| `7zCon.sfx` | 193,024 | 194,560 | +1,536 | 0 |
| `7zFM.exe` | 1,001,472 | 1,001,984 | +512 | 0 |
| `History.txt` | 12,451 | 12,607 | +156 | 0 |
| `7-zip.dll` | 101,888 | 101,888 | 0 | 0 |
| `7-zip32.dll` | 67,584 | 67,584 | 0 | 0 |
| `7zG.exe` | 722,432 | 722,432 | 0 | 0 |
| `readme.txt` | 1,711 | 1,711 | 0 | 0 |
| `7-zip.chm` | 127,444 | 127,440 | −4 | 0 |
| `7z.sfx` | 214,016 | 213,504 | −512 | 0 |

## First launches by guest

| Version | Guest pair | NTFS, B | Response, µs | Private WS, B | Commit, B | CPU, bp | Read, B | Write, B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 26.06 | 1 | 6,115,696 | 707,868 | 2,301,952 | 4,956,160 | 0 | 0 | 0 |
| 26.06 | 2 | 6,115,696 | 6,672,780 | 2,330,624 | 4,988,928 | 0 | 0 | 0 |
| 26.06 | 3 | 6,115,696 | 3,428,131 | 2,252,800 | 4,866,048 | 0 | 0 | 0 |
| 26.07 | 1 | 6,123,888 | 733,401 | 2,265,088 | 4,841,472 | 0 | 0 | 0 |
| 26.07 | 2 | 6,123,888 | 684,707 | 2,228,224 | 4,841,472 | 0 | 0 | 0 |
| 26.07 | 3 | 6,123,888 | 695,249 | 2,523,136 | 5,214,208 | 0 | 0 | 0 |

Each row comes from one guest. In guest pairs 2 and 3, the first launches of 26.06 took 6,672.780 ms and 3,428.131 ms. The probe checked for a responsive main window 1,243 and 568 times respectively. We retained both observations. Those two guests were the fourth and fifth of six and ran back to back. The 26.06 launch in the very first guest took 707.868 ms, close to all three launches of 26.07. The slow results therefore follow the run order as closely as the version. [Windows was also busy](#windows-activity-during-the-measurements) during these launches. The records cannot establish the cause of either delay. The table keeps the measured time in microseconds. The reader rounds each observation to the nearest millisecond before computing the median. Repeat launches in the same VM have no weight in these tables. The third to fifth launches in each of the six clean-install guests took 45.0 to 65.6 ms for 26.06 and 45.3 to 55.4 ms for 26.07. They show no slower version.

## Windows activity during the measurements

We read the Windows event logs of all six guests after the pilot. The guests were new, but they were not idle.

- **Disk encryption.** Windows started encrypting drive C with BitLocker in every guest before 7-Zip was installed. We had not requested it. Encryption was in progress during all six first launches and for 79 to 120 seconds of each 120-second observation. It was still unfinished when the guests were shut down. Both versions ran under this condition. Without an unencrypted guest, we cannot tell how much it changed the results.
- **First sign-in setup.** Windows was still preparing the new user profile. `OneDriveSetup.exe` was running after the first launch in every guest. In five guests Windows had postponed most of its app registrations until after the shutdown. In the third 26.06 guest it registered 48 apps, during the 3,428.131 ms launch and for about 101 of the 120 observed seconds. This may have contributed to that delay. It has not been shown to be the cause.
- **The slowest launch has no explanation.** App registration had already paused six seconds before the 6,672.780 ms launch. We found no type of logged event that separates both slow launches from the four fast ones. 7-Zip had used 78 to 94 ms of processor time in the slow guests and 47 to 109 ms in the others, so most of the delay was spent waiting. The logs do not show what it waited for. We did not record the processor and disk load of the host.

## Collection

1. We checked the size and SHA-256 of both upstream x64 MSI files. Each fresh Windows 11 Enterprise Evaluation x64 guest had four virtual CPUs, 8 GiB of RAM, a 1920 × 1080 desktop and no network adapter. Each had its own differencing disk from the same base. Guests ran one at a time in the order AB, BA, AB.
2. We installed the offline MSI for the machine. We checked the installed files against the expected payload. Disk allocation covers those files under `Program Files\7-Zip`. This excludes installer caches, metadata elsewhere, directories and temporary peaks.
3. A standard user opened an empty folder in `7zFM.exe`. Readiness required a visible main window with a menu in that process and a response to `WM_NULL`. Elapsed time includes process creation and polling. It does not measure a fully painted screen. We read the installed files to check their hashes before launching the program and did not clear the Windows cache.
4. After 30 seconds of settling, we observed the same process for 120 seconds. Resident memory excludes shared pages. Private commit includes pages outside the working set. Each memory value summarizes 120 one-second observations. In all six guests the private working set fell once by 280 to 296 KiB between the 41st and 60th observation. That step is larger than the 36 KiB difference between the versions, so 30 seconds were not enough for memory to settle. CPU uses process kernel plus user time divided by measured elapsed time and four virtual CPUs. The read and write counts measure logical I/O, including cached operations. They do not measure physical device traffic.
5. The separate lifecycle checks included upgrades from 26.06, repairs of 26.07, repeat launches and removal. Across the six machines 60 of 60 launch windows met the sampling checks. We also compressed, tested and extracted three generated files totalling 9,584,640 bytes in each of 12 round trips. Extraction was checked byte for byte. Those checks do not contribute additional clean-install trials. Both paths removed 26.07, so there is no version-to-version removal comparison. Five seconds after removal, the program folder, shortcuts and registration were gone in 6 of 6 guests. The `7-Zip` settings key of the standard user remained under `HKEY_CURRENT_USER`. We checked only these known locations and did not restart Windows.

## Scope and reproducibility

This is a small observational pilot, with no blank control guests or independently repeated host. It cannot separate the results from [Windows background activity](#windows-activity-during-the-measurements) or establish a portable speed ranking. It contains no post-close observation window or comparative startup-registration, service or uninstall measurements. The private collector and host records stay outside the reader. A reader can recalculate the displayed results from the six observations. The built-in [lab](LAB.md) cannot rerun this pilot.

| Official x64 MSI | Bytes | SHA-256 |
| --- | ---: | --- |
| [7z2606-x64.msi](https://github.com/ip7z/7zip/releases/tag/26.06) | 2,003,456 | `6dc822569e777d9a3ecd5ffcbc22b55600af87e6c5d9810a64e8566cf5a4af9f` |
| [7z2607-x64.msi](https://github.com/ip7z/7zip/releases/tag/26.07) | 2,006,528 | `0b3eed0aafd44d1a22052d84f487ab563fc05ba46260c3181436f2b9f4c3b82b` |

The method is `seven-msi-pilot-v1`. The embedded input is `crates/core/src/pilot/7zip.json` in the source tree. Its SHA-256 is `47f3252bb986e195ac09fc2ac600df2a7f629f7f818bda51784d84f05c10dd84`. File integrity identifies the input. It cannot verify how an observation was made.

The offline report includes `v1.json`, `v2.json`, `comparison.json` and `reverse/comparison.json`. The two directions carry `report_only: true`. Their `complete: false` flag reflects the ten metrics outside the scope of this pilot. All eight measured rows have three usable observations per side. The reader rejects these measurements as [lab-v1](METHOD.md) imports, public catalog submissions and budget inputs. Use [the training command](DATA.md) for the separate synthetic plan exercise.
