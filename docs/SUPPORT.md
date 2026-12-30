# Support matrix

| Input | Current route | Limit |
| --- | --- | --- |
| [7-Zip 26.06 and 26.07 x64](7ZIP.md) | Built-in comparison, source observations and offline reports | One Windows 11 pilot. Display only. The reader does not launch vendor installers |
| Synthetic Cedar v1 JSON | Compare, budget, SQLite, report, plan review | Always blocked for packaging and real catalog export |
| Cedar 1.0.0 and 1.1.0 | Built-in scenarios, scoped agent, Hyper-V pool | Dedicated provisioned guests required. No confirmed pilot yet |
| Owned portable files | Review, x64 machine MSI, WiX source, optional Start menu shortcut and version registry value | Review each digest, use a separate guest for verification |
| Existing MSI | Read-only table inspection, limited property transforms, local Intune materials | Do not recapture or silently wrap arbitrary vendor packages |
| Simple compatible Win32 payload | Unsigned MSIX via installed Windows SDK | File-only route. Signing, Store validation and deployment are separate |
| Vendor EXE or online installer | No generic execution backend | Needs an approved recipe, source provenance and isolated profile |
| Driver, service, custom action or machine-bound state | Blocked for capture-based packaging | Unsupported effects must stay visible |

## Pilot backlog

These cross-product comparisons are proposals. Two releases of one archiver have been measured in a separate Windows 11 pilot.

| Category | Candidates | Reproducible task |
| --- | --- | --- |
| Archivers | 7-Zip, PeaZip | Extract the same self-authored archive and verify hashes |
| Editors | Notepad++, Notepad4 | Open a UTF-8 sample, find a token and save a copy |
| PDF | SumatraPDF, PDF-XChange Editor | Navigate to a fixed page of a local test document |
| Media | VLC, MPC-HC | Play the same self-authored silent clip at a fixed decode setting |
| Browsers | Firefox, Brave | Load the same offline pages in clean profiles |

A cross-product pilot needs two comparable products and two versions of at least one of them. Record the official distribution, rights, signature, digest, edition, objective readiness and category task before running. A new build of the same version has a new artifact identity.
