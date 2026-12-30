# Bloatmark architecture

The reader includes a fixed [7-Zip study](7ZIP.md) and a separate training fixture. A private lab-v1 measurement requires approved guest evidence. A public catalog accepts restricted projections. A contributor badge identifies a contribution. Only the dedicated verification path can evaluate a package lifecycle.

| Crate | Responsibility | Main boundary |
| --- | --- | --- |
| `bloatmark-core` | Typed metrics, trials, medians, compatibility, budgets and projections | Reject unknown format versions, duplicate keys and invalid units |
| `bloatmark-storage` | SQLite transactions, evidence references, object store and immutable results | Separate synthetic and measured records, verify attached content |
| `bloatmark-lab` | Doctor, recipes, paired scheduling, guest protocol, Windows sampling and self-profile | Owned Cedar scenarios, enrolled disposable machines and separate process telemetry |
| `bloatmark-packaging` | Plan review, provenance, approvals, WiX, MSI, limited MST and MSIX routes | Recheck object digests and eligibility before materializing any package |
| `bloatmark-studio` | Iced shell, Index, Report, Compare, Lab, Studio, local preferences and previews | Public rows for browsing, explicit file choices for private edits |
| `bloatmark-puff` | Bounded memory model, animation, SVG and frame cache | A missing sample produces no fish |
| `bloatmark-i18n` | Embedded translation tables and placeholder checks | Stable identifiers, locale-specific text |
| `bloatmark-community` | Contribution intake, attribution, English awards and localized offline pages | Derive credits from accepted changes, keep previews separate |
| `bloatmark` | Clap commands, report writers, native launch and static catalog builder | No-argument desktop, independent command-line build |
| `xtask` | Reference checks, real widget previews, archive construction and inspection | Local output only |

## Built-in comparison

The core decodes two immutable 7-Zip records from a compact set of observations. It verifies the file digest, exact installer identities, trial counts and version-specific schema before constructing the two display views. Only that pair can use the pilot rules. The reader, CLI and portable verifier share the same median and change calculations. The import, collection and budgeting paths remain separate.

## From lab-v1 observation to a comparison

1. A fixed recipe and lab profile identify the artifact, environment, task, timing and coverage. The planner assigns treatment and control to independent clean guests. Each repetition has a unique identity.
2. Guest collectors record the defined S0–S6 observations, process counters and issues. The coordinator keeps a journal and a separate lease for each job. Failure or cancellation preserves incomplete state.
3. Import checks provenance, matching controls, identity, coverage and measurement invariants. The store records input references and derived observations transactionally. A rerun creates new evidence.
4. The core selects eligible trials separately for each metric. Three usable repeats plus compatible conditions are required to compare a metric. Missing values stay missing. A measured zero counts as data.
5. The public projection strips machine-specific details. The browser, CLI and static reports share the same arithmetic. Generated files include explicit origin, supporting samples and units. See [data](DATA.md), [method](METHOD.md) and [lab](LAB.md).

## From review to a package

A plan references stable evidence IDs. It separates changes during installation from first-run state. Decisions are recorded with their reason, operator and prior state. Only allowed targets with an approved payload may enter a build. Changed bytes invalidate digest-based reuse. Exports create new files. A successful export or table read-back cannot establish independent runtime verification. See [Studio](STUDIO.md) and [packaging](PACKAGING.md).

## Desktop

Both Windows entry points call the same library. The main binary opens the local catalog. The Studio launcher starts a built-in exercise unless given a path. A desktop route owns its local scroll and selection state. Drop targets, asynchronous jobs, modal keyboard handling and completion notices use typed messages. The visual test runner builds the same Iced tree against a software compositor with embedded fonts. [Decision 0002](decisions/0002-desktop.md) records the renderer tradeoffs.

## Distribution

The portable archive contains the reader, editor, contribution utility, three-language examples, documents and assets. Guest binaries, installers and any operator evidence remain outside it. Each included file has a SHA-256 entry. The generator reopens the ZIP and compares its members with the source bytes. The separately generated source archive uses the repository inventory and an extension allowlist. Publishing, signing and enrollment are independent owner operations.
