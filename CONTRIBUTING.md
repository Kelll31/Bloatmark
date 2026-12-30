# Help improve Bloatmark

[Русский](CONTRIBUTING.ru.md) · [Español](CONTRIBUTING.es.md) · [Project](README.md) · [Conduct](CODE_OF_CONDUCT.md)

Pick a small change that makes somebody's next step easier. You can start with one sentence, one test or a reproducible issue. Your first accepted pull request qualifies for an Explorer badge, including a translation or documentation fix.

![Bloatmark Explorer](community/levels/explorer.svg)

## Choose a first contribution

| Time | Change | What a reviewer can check |
| --- | --- | --- |
| 5 min | [Report a confusing screen or suggest an idea](https://github.com/Kelll31/Bloatmark/issues/new/choose) in English, Russian or Spanish | One task, where it breaks and what should happen |
| 10 min | Improve one sentence in [locales](locales/) or a linked guide | The original key, revised wording and the screen where it appears |
| 20 min | [Test a recipe](docs/LAB.md#contribute-a-recipe) for the Cedar example | A declarative file, expected readiness event and a safe dry run |
| 30 min | [Correct a classification](docs/CORRECTIONS.md) | A tiny invented example, a failing regression test and the change in each affected count |
| With a lab | [Repeat a measurement](docs/METHOD.md) | Public IDs, matched profile, exact digest, method, controls, failed attempts, medians and ranges |
| Code | Improve [Studio](docs/STUDIO.md), [packaging](docs/PACKAGING.md), the CLI or collector | Rust code, one focused test and a user-visible before/after result |

### Try a single edit

Open [the English report strings](locales/en/report.toml) and find `report_median_hint`. The words appear below the comparison heading. Edit one language that you know and regenerate a report. You can also propose wording in the translation issue form without installing Rust.

```console
cargo run --locked -p bloatmark-community -- translations
cargo run --locked -- demo --lang en --out out/wording
```

Open `out/wording/index.html`. Check the 390 px layout and dark theme. Preserve the message key, placeholders, units and the distinction between an unknown value and a measured zero. The [translation guide](docs/TRANSLATING.md) includes a starter generator for a new language.

### Submit a focused change

1. Fork the repository, create a branch and keep related changes together. Avoid splitting a change to earn extra credit.
2. Describe the affected task, the checks you ran and anything you could not verify. Include a link to the public issue when there is one. Put `Idea by @login` in the description if another person proposed it and agrees to be credited.
3. Submit text files only. Exclude binaries, archives, real user paths, private configuration, raw guest evidence, traces and credentials. Use invented fixtures. The [intake check](docs/INTAKE.md) rejects common unsafe inputs before running a candidate. It cannot replace a human privacy review.
4. Review the feedback. A correction belongs with the same change. A maintainer can ask for more evidence or refer a sensitive case to the [private reporting guidance](SECURITY.md).

Use Rust for code, tooling and tests. UI text and recipes use TOML. Describe app identity and objective readiness events. Do not put shell commands or download instructions into recipes. Only the built-in Cedar fixtures can run in this version. Adding another executable action requires a separate reviewed Rust change.

## Put an achievement on your GitHub profile

| Merged PRs | Level |
| ---: | --- |
| 1 | ![Explorer](community/levels/explorer.svg) |
| 3 | ![Diver](community/levels/diver.svg) |
| 10 | ![Navigator](community/levels/navigator.svg) |
| 25 | ![Captain](community/levels/captain.svg) |
| 50 | ![Admiral](community/levels/admiral.svg) |

An implemented idea earns a separate stamp even if you wrote no code. All award names, images and profile snippets are English only. Each new kind of work adds a stamp with a link to the first qualifying PR. Accepted translations, recipes, replications, classification fixes, tests, documentation, bug fixes, UI, packaging, infrastructure and core work all count.

[How recognition works](docs/RECOGNITION.md) explains the optional gallery, stable account IDs, corrections and opting out. The owner has to enable the gallery after publication. While it is offline, you can still open a local example.

```console
cargo run --locked -p bloatmark-community -- preview --out out/community
```

Open `out/community/index.html`. Pick an example, choose a card, compact badge or stamp, and inspect its Markdown. Demo links stay local. Once the live directory is enabled, find your login on the repository's `recognition` branch, open your profile and copy its Markdown into the README of your GitHub profile repository. The image updates at the same address. This is recognition from Bloatmark. GitHub's built-in Achievements remain separate.

## Verify code changes

```console
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
```

The [hosted checks](.github/workflows/checks.yml) keep installation, restart and guest execution off pull-request runners. Check UI text with a keyboard and both themes. Report the native scale and languages tested. A synthetic demo is useful for comparisons and regression tests. It cannot establish a real-world result.

By contributing code, you agree to license it under the same [MIT](LICENSE) terms as Bloatmark’s source code. Keep the copyright and permission notices intact. Fonts and other third-party components retain their own licenses.
