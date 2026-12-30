# Static v1 API

Use `bloatmark public export` with local series IDs, then `bloatmark index build` on that directory. The resulting tree works from disk. Each command builds a new directory. No HTML needs a script, server, credentials or external resources.

| Relative resource | Contents |
| --- | --- |
| `v1/products.json` | Onboarded products with measurements and their public IDs |
| `v1/products/{id}.json` | Product metadata and series IDs |
| `v1/series/{public_id}.json` | Minimal anonymous observations, provenance and profile fingerprint |
| `v1/methods/lab-v1.json` | Units, measurement phases, labels and minimum pair count |
| `v1/badges/{public_id}.svg` | Installed allocation median or “Not measured”, with local provenance and no lab approval. See [offline reports](WEB.md). |
| `runs/{public_id}/index.html` | Report for that public document |
| `compare/{id_a}/{id_b}/index.html` | Neighbouring observations within one product and matching profile |
| `demo/index.html` | [Separate 7-Zip pilot](7ZIP.md) with its own methodology, outside `v1/series/` |

The exporter is the only supported source of catalog data. It allowlists product and scenario IDs. It omits free-form names, host IDs, VM IDs, paths, command lines, registry contents, process identifiers, logs and raw payloads. Counters retain their original units. The optional time series is limited to one complete trial per release. Missing samples never create synthetic zeroes.

The public ID is SHA-256 over Bloatmark's compact, typed v1 JSON serialization, before pretty printing. Use the ID in the product index. A change to the projection creates a different ID. A digest only binds content. A consumer must independently decide whether to trust the producer. This build emits local results without lab verification. Invalid, removed or superseded records must not produce an affirmative badge. See [corrections](CORRECTIONS.md).

## Example consumer

For a Rustyard-style app card, look up the product record and select an exact match on `artifact_sha256`, architecture, channel and installation scope. Match `profile_sha256` and `method_id` before comparing. If no such record exists, show “No measurements”. Never join on a displayed version alone. Link to the static run page and show provenance. Do not copy binaries, expose internal paths or infer quality from size.

## CI

[Example workflow](examples/ci.yml) runs only hosted tests and writes a small summary from [Rust](../crates/cli/examples/ci_summary.rs). Copy it to the workflows folder of a reviewed project and select the appropriate trigger and approved action revisions. It checks the expected synthetic violations. A real release gate should invoke `bloatmark budget check` with pre-reviewed observations and treat its exit code as authoritative. Keep lab credentials, privileged self-hosted runners and installer execution out of pull requests. The example is not enabled in this repository.
