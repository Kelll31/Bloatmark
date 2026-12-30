# Translate Bloatmark

[English guide](../CONTRIBUTING.md) · [По-русски](../CONTRIBUTING.ru.md) · [En español](../CONTRIBUTING.es.md)

The CLI, offline reports, catalog, Studio and recognition pages share [one Rust loader](../crates/i18n/build.rs). Messages are compiled into the executables. There is no runtime translation service, language download or dynamic code in a language pack.

## Change one message

1. Start with [English](../locales/en/), [Russian](../locales/ru/) or [Spanish](../locales/es/). Each file is a flat UTF-8 TOML map. Edit the text to the right of the equals sign.
2. Leave command names, field IDs, hashes, units such as MiB and percentages unchanged. Preserve names in braces such as `{tier}`. Their order can change. A missing measurement must not read like zero.
3. Run the checks and open the affected screen. Change the output directory between exports.

```console
cargo run --locked -p bloatmark-community -- translations
cargo test --locked -p bloatmark-i18n
cargo run --locked -- languages --json
cargo run --locked -- demo --lang es --out out/spanish-example
cargo run --locked -- index open --lang es
```

| File inside a locale | What it covers |
| --- | --- |
| `language.toml` | Native display name |
| `shared.toml` | Measurement names, package blockers, verification steps and shared messages |
| `report.toml` | Static HTML, diagrams, methods, unit labels and decimal separator |
| `puff.toml` | Shared window, preferences, lab actions and guide |
| `browser.toml` | Index, report, data coverage, filters and comparison |
| `browser_pilot.toml` | 7-Zip comparison, collection method, measurement definitions and limits |
| `studio.toml` | Studio decisions, review, packaging and keyboard actions |
| `editor.toml` | Project tree, file details, history and editor dialogs |
| `web.toml` | Catalog navigation, exported views and supporting explanations |
| `cli.toml` | Public command help, arguments and exit guidance |
| `start.toml` | Portable edition welcome page |
| `community.toml` | Contributor directory and instructions. Award text always stays in English |

## Start a language

With an unused language code, create a draft outside the active catalogs.

```console
cargo run --locked -p bloatmark-community -- kit --code pt-BR --name "Português (Brasil)"
```

This writes `out/locales/pt-BR/`. Each English message is a comment. Remove the initial `# ` and translate that message. Use one key per line, double-quoted strings and no markup. Keep the display name short and native. Do not mix scripts or insert control characters to make a label fit. The generator refuses to replace an existing folder.

For a local preview copy that folder into `locales/pt-BR/`. Alternatively start directly under `locales` by passing `--root locales` on the first run. A new locale with a `language.toml` file is discovered at compile time. No Rust enum, UI list or route needs a hand edit. Use conventional language tags with alphabetic subtags such as `fr` or `pt-BR`. Complex BCP 47 extensions, general plural rules, right-to-left layout and full script-specific font coverage are outside this first implementation. Verify glyphs, wrapping and reading order for a new script before enabling it.

```console
cargo run --locked -- demo --lang pt-BR --out out/pt-preview
cargo run --locked -p bloatmark-community -- translations
```

Missing text falls back to English during preview. The check lists missing keys and exits 2 until complete. A duplicate, unknown key or mismatched placeholder set fails compilation and names the relevant message. A translation of a single existing language can be submitted by itself. To collaborate on a new partial language, share the proposed lines in the translation issue or keep a draft PR. Complete a new language before merging its active directory.

## Review checklist

- Check keyboard navigation, offline desktop reports, horizontal workspaces from 1060 × 620 logical pixels and 100–200% scaling. Try a long string and both themes.
- Verify the language selector, the links between languages and fallback for a regional tag. On Windows the desktop reads the OS locale on first launch, with English as the fallback. A manual choice is shared by both windows. CLI `--lang` takes precedence for that run.
- IDs, exit codes, JSON numbers and serialized plans stay language independent. Raw system errors, evidence, file paths and technical codes may remain in their original language.
- Check examples, synthetic warnings and the administrative verification profile. A translated warning must retain its meaning.
- Award names, graphics and shareable snippets are English only. Do not translate them. If their design changes, regenerate the static guide assets with `cargo run --locked -p bloatmark-community -- levels --out out/new-levels`. Compare with [community/levels](../community/levels/). Keep unrelated files unchanged.

Accepted translations receive the same first-merge level as code and a separate translation stamp. See [recognition](RECOGNITION.md).
