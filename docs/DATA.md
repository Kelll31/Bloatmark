# Data and CLI reference

Bloatmark reads UTF-8. All code and tests in this repository are Rust. The SQL in the supplied test vectors runs only in an independent conformance test. The application uses its own SQLite migration. Raw counters are integers. Missing observations use JSON null. Baseline ID, run ID and the pair's evidence digests are distinct identifiers.

Measured series carry the collector's full version into the public projection. The numeric version may have an `-alpha.N`, `-beta.N` or `-rc.N` suffix, where N is a decimal number without leading zeros. Comparisons require matching collector versions. Free-form build identifiers are rejected. The synthetic v1 schema and Windows Installer product versions still use three numeric fields.

## Command map

| Need | Command, after `bloatmark` |
| --- | --- |
| Check host capabilities without changing them | `doctor --json` |
| Measured 7-Zip comparison | `demo --out out/demo` |
| Synthetic training database and plan | `demo --fixture cedar --out out/fixture` |
| Open the desktop catalog | `index open` or `index open out/site` |
| Open Studio with a plan | `studio open out/fixture/plan.json` |
| Profile the reader process in its own hidden window | `lab self-profile --screen report --seconds 5 --lang en --out out/desktop-profile` |
| Import synthetic files in one transaction | `series import A.json B.json --db out/demo.sqlite` |
| List stored IDs | `series list --synthetic --db out/fixture/demo.sqlite` |
| Reconstruct a series and recheck attached evidence | `series show ID --db FILE` |
| Compare paths or database IDs | `compare A B --out out/comparison --json` |
| Single report or comparison | `report B --base A --out out/report --lang ru` |
| Check strict budget rules | `budget check --base A --candidate B --rules budgets.toml` |
| Validate recipe/profile without guest launch | `lab plan recipes/cedar-v1.toml --lab labs/win11.toml --repeat 3` |
| Review one guest envelope | `lab inspect EVIDENCE.json` |
| Review changes at two stages | `lab diff EVIDENCE.json --before 1 --after 2` |
| Import matched experiment and control files | `lab import RUN.json CONTROL.json --db private/lab.sqlite` |
| Retrieve the plan attached to a demo series | `package plan --series ID --db out/fixture/demo.sqlite --out copy.json` |
| Open an approved local project in the native editor | `studio open PLAN.json` |
| Select the plan attached to an existing series | `studio open --series ID --db out/fixture/demo.sqlite` |
| Save a decision to a new file | `plan decide PLAN.json f03 exclude --actor reviewer --note "Optional preset" --out copy.json` |
| Reuse compatible decisions | `plan reapply NEW.json PREVIOUS.json --out result.json` |
| Review remaining blockers | `plan lint PLAN.json --json` |
| Build local public files for multiple IDs | `public export --series ID1 --series ID2 --db private/lab.sqlite --out out/public` |
| Generate the local site from approved projections | `index build out/public --out out/site` |
| Find matching records offline | `index search out/site cedar` |
| Compare any two public IDs | `index compare out/site A B --out out/pair` |

The desktop commands require a build with the default `gui` feature. A headless executable reports a missing capability with exit 3. See [process profiles](SELF-PROFILE.md) for the observation format and the difference between the build feature and the GPU counter flag.

See [packaging](PACKAGING.md) for WiX, MSI, transforms, MSIX, Intune and the separate verification guest. See [lab](LAB.md) for the private enrollment and evidence format. Use a fresh output directory. With `--json`, stdout carries a single v1 document. Machine keys stay in English. A review command that saves an unresolved plan may succeed even when a subsequent lint gate blocks it.

| Exit | Meaning |
| --- | --- |
| 0 | Requested operation succeeded |
| 1 | Unexpected I/O or internal failure |
| 2 | Invalid input, unsupported document or ID conflict |
| 3 | Required backend or dedicated guest unavailable |
| 4 | Incomplete, incompatible or inconsistent evidence |
| 5 | Budget blocked the release |
| 6 | Plan prevents this operation |
| 7 | Package verification failed |

## Trust boundaries

- The [7-Zip example](7ZIP.md) is a fixed display-only pair. The report includes two source documents, forward and reverse comparisons and translated pages. It never writes to the training database. Its JSON cannot be used for catalog imports, package plans or budget checks. The comparison carries `report_only: true` and `complete: false`. Eight metrics are in scope. The ten other fields in the full lab schema have no observations. Missing observation windows are excluded per metric.
- The input schema for synthetic release files is [demo-series](../tests/vectors/v1/contracts/demo-series.schema.json). The paired [demo plan](../tests/vectors/v1/contracts/demo-plan.schema.json) contains no payload. An edited copy adds a local history array. Unknown schema versions, extra fields, duplicate IDs and invalid counters fail validation.
- Guest v1 records include a job binding, agent, image and source SHA-256, VM identity, a per-job nonce, UTC and monotonic phase timing, snapshots, observations and quality flags. Only paired raw records accepted by the guest validator enter the local import path. The validator recomputes counters and classes. Local evidence is not a trusted attestation.
- Raw local objects live beside the selected database, for example `private/lab.evidence/<sha256>`. Content is checked on write and read. The separate package store defaults to a folder in your Windows profile. An older `.bloatmark/objects` store in the project is used only for plans whose files exist nowhere else. Use a private directory on a restricted volume. Set retention and backup policies outside Bloatmark. Evidence is not automatically purged.
- A series identifier is the provenance and SHA-256 of its canonical v1 document. The database stores it alongside indexed counters. Incomplete batches cannot change visible SQLite rows. A failed import can leave unreferenced private content-addressed objects. Reopening verifies the document and counters. Conflicting run IDs fail the transaction.
- Preserve the database and evidence directory together. Synthetic and local imports cannot share a database. Without an explicit `--db`, the respective paths are `.bloatmark/demo.sqlite` and `.bloatmark/local.sqlite`. The explicit Cedar fixture creates a database in its own output directory.
- CLI-generated reports are private local material. Only [the public API projection](INTEGRATION.md) is intended for a catalog. Export does not send anything over the network.
