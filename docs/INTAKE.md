# Screen a proposed change

Run the verifier from a reviewed Bloatmark checkout or a trusted build artifact. Keep the candidate commit in the same **local Git object database** as the selected base. Leave the candidate tree unchecked out. Use an ordinary repository root with its own `.git` directory, or a bare repository. Keep the workspace, Git configuration, executable search path, Cargo cache and runner under maintainer control.

## Local check

Choose the full commit IDs from trusted event metadata. For a pull request, supply the event's target and head commits and use `--merge-base`. The verifier compares the proposed head against their unique best common ancestor. Provide a complete local graph, for example a trusted CI checkout with `fetch-depth: 0`. Missing ancestors, shallow history, unrelated histories or multiple best ancestors stop the check. Replace both placeholders before running this from the trusted workspace.

```text
cargo run --locked --offline -p bloatmark-community -- screen --root . --merge-base --base <target-commit-id> --head <head-commit-id>
```

For an exact tree comparison, omit `--merge-base` and supply the intended baseline commit directly. Recent changes on a diverged target branch will then also appear in the diff.

Use Git with `--no-lazy-fetch` support. Git 2.55.0 for Windows was used for the local checks. The Cargo command needs the locked dependencies in the local cache. An already built `bloatmark-community` can run the same `screen` arguments without Cargo. The repository defaults to `.`. Missing Git objects, tags, branch names, revision expressions and short hashes fail the check. The command does not download missing objects. Both 40-digit and 64-digit commit IDs are supported.

A successful CLI run reports only the number of checked files. Use a nonzero exit as a stop signal. The reported change number refers to the order in the raw Git diff, counting deletions. The verifier omits candidate filenames and file contents from errors. Inspect the offending change locally with a trusted viewer. Never paste private file contents into a public issue or CI summary.

## What is checked

The Rust verifier uses Git's raw, NUL-delimited tree diff and reads blobs by object ID through `git cat-file --batch`. It requests no external diff, text conversion, replacement objects, submodule traversal, checkout, filters or hooks. A rename is checked as an addition. Unchanged files and removed blobs are not inspected, so deleting an old attachment is permitted.

| Check | Rejection criteria |
| --- | --- |
| Object kind | Symlinks, submodules, unknown Git entry modes, invalid UTF-8 paths, paths over 1,024 bytes, ambiguous Windows separators and case collisions among incoming names |
| Resource limits | More than 2,048 diff entries including deletions, a raw diff above 4 MiB, a file above 2 MiB or incoming file contents above 32 MiB in total |
| Attachments | Non-UTF-8 data, binary control bytes, common binary and database extensions, Git LFS pointers and binary patch markers |
| Private data | Known lab enrollment and guest files, raw captures and payload directories, user-specific profile paths, recognized raw evidence objects, private keys, common token signatures and credential assignments |

The limits are local policy for contributions. They are separate from the lab's evidence format. Send a reviewed text recipe, a translation, a small anonymous synthetic fixture or a regression test. Keep raw artifacts and machine-specific profiles in the operator's private store. See [the recipe walkthrough](LAB.md#contribute-a-recipe).

## Trust boundary

Screening is a preliminary rejection check. It cannot certify code safety or absence of secrets. It does not interpret arbitrary encodings, discover every credential convention or inspect intermediate commits, commit messages, author metadata or unchanged files. A clean final tree can still have sensitive history. Withhold affected commits and follow the project's private reporting process if a secret was ever included.

The check assumes trusted local Git metadata and a maintained Git installation. Execute it in a runner without publication credentials, with filesystem, memory, CPU and wall-time limits. Keep candidate input away from the trusted Cargo manifests, build scripts, toolchain overrides and workflow definitions. Bind later jobs to the exact screened head and repeat the check if the head changes. Review code before granting it privileges. Run subsequent PR tests in an unprivileged isolated environment without secrets or a lab connection.

## Regression tests

```text
cargo test --locked --offline -p bloatmark-community --lib intake::tests
```

The tests use Rust and temporary Git object databases under `target/intake-tests`. They do not update this checkout's refs, index, configuration or working files.
