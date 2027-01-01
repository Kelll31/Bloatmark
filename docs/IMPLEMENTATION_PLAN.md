# Implementation plan and handoff

The local Windows candidate uses the approved landscape interface. Start with [status](STATUS.md), [desktop evidence](UI-ACCEPTANCE.md) and the [Windows runbook](WINDOWS-TESTS.md). Preserve any local work. The [releases page](https://github.com/Kelll31/Bloatmark/releases) lists the published versions. This checkout can be newer.

| Step | Current result |
| --- | --- |
| Preserve domain rules and ingest Puff | SHA-checked v1 inputs and fonts, Rust conformance tests, desktop tokens recorded separately |
| Shell | One Iced desktop, Windows locale detection, theme selection and reduced motion. Software renderer by default after measuring both options |
| Reader | Index, Report, Compare, independent directions, provenance, absent values, local exports and separate demo |
| Lab | Readiness, real coordinator and isolated guest protocol, explicitly synthetic replay, failure and cancellation states |
| Studio | Three-pane review, batch decisions, verified file references, export, package construction, independent verification results |
| Contribution | Localized guides, issue forms, ledger, opt-out, English recognition and shareable profile snippets |
| Local acceptance | Formatting, linting, tests, preview matrix, process profiling, package read-back and artifact verification |
| Current external dependency | A prepared, disposable and explicitly enrolled Windows test environment for empirical validation |

## Resume with a real test environment

1. Check `bloatmark doctor --json` on the intended lab machine and read [Lab](LAB.md). This development host lacks the enrollment and service. Preserve `lab_ready = false` until the prerequisites are met.
2. On the enrolled machine run the owned Cedar control and treatment pairs with three clean repetitions per version. Verify evidence import and restore behavior, including cancellation, deliberate failure and restart recovery.
3. Review a new plan against the resulting evidence. Recheck the second application in a different verification guest. Exercise installation, repair, upgrade, downgrade and removal and compare any residuals. Record gaps and retain raw data privately.
4. Before a stable release, complete the [roadmap checks](ROADMAP.md). The repository owner controls licensing, signing, opt-in and publication.

Keep fixtures and public observations separate. A missing measurement must remain absent. A generated package or a passing table check cannot confer a verified lifecycle.
