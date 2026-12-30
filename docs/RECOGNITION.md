# Bloatmark contributor recognition

[English](../CONTRIBUTING.md) · [Русский](../CONTRIBUTING.ru.md) · [Español](../CONTRIBUTING.es.md)

The project recognizes merged changes and credited ideas. Bloatmark awards are images for a profile README, with a record of the accepted work behind each image. They do not grant any rights on the project or certify the results of a benchmark.

## Try it locally

```console
cargo run --locked -p bloatmark-community -- preview --out out/community
```

Open `out/community/index.html`, `index.ru.html` or `index.es.html`. The six fictional profiles demonstrate every level, including a person whose idea was implemented by somebody else. Each preview carries a visible sample label. Its links stay relative. Generating a preview does not contact GitHub.

## Add a real card to a profile

Once the owner has enabled contributor publishing, open the repository's `recognition` branch. In the directory README, search for your GitHub login, then select your row. Each personal page has Markdown blocks for a full card, a compact badge and individual stamps. Choose the language of the instructions and copy one block to the [README of your GitHub profile repository](https://docs.github.com/en/account-and-profile/how-tos/profile-customization/managing-your-profile-readme).

The image is on the recognition branch. Its link opens the profile evidence table, which lists dates, categories and original merged PRs. The numeric account ID in the path survives a login change. A copied SVG file or a screenshot alone cannot establish credit. Check the owner, branch and linked evidence. Images cached by other sites can lag behind a refresh.

Paths are stable for the life of the repository.

| Relative address on the recognition branch | Content |
| --- | --- |
| `README.md`, `README.ru.md`, `README.es.md` | Searchable directory |
| `people/<id>/README.md` | Profile, link snippets and PR evidence |
| `people/<id>/badge.svg` | Compact badge |
| `people/<id>/card.svg` | Personal card with level, login, contributor number and totals |
| `people/<id>/stamp-language.svg` | Translation stamp for a qualifying account |
| `contributors.json` | Public projection with schema version and a preview flag |

Awards are English only. The instructions are multilingual. Every directory uses the same canonical English images, names, Markdown snippets and evidence links. There are no language-specific SVG variants. The self-contained HTML versions are for local viewing. No separate website, hosted app, comment bot, sign-up or browser script is required.

## What counts

One accepted PR to the default branch counts once. Thresholds are 1, 3, 10, 25 and 50 merges. A docs-only or translation-only PR qualifies. Close or consolidate artificial splits before merging. Use the reviewed label `skip-credit` to omit a PR, including associated ideas. Bots, deleted accounts and unmerged work do not count. A PR can earn several distinct stamps. Repeating a category retains its first evidence link.

| Stamp | Source |
| --- | --- |
| Idea | The two maintainer labels below and a live public user ID |
| Translation | `locales/`, `crates/i18n/`, `translation` or `credit-language` |
| Recipe | A TOML file under `recipes/` or `credit-recipe` |
| Replication | A reviewed public result and `credit-replication` |
| Classification | A reviewed rule correction and `credit-classification` |
| Documentation | Markdown under `docs/` or at the root, or `credit-docs` |
| Testing | Test paths, a test module or `credit-quality` |
| Bug fix | `bug`, `bugfix` or `credit-fix` |
| Interface | Native Studio, HTML reports or `credit-studio` |
| Packaging | Packaging crate or `credit-packaging` |
| Infrastructure | GitHub configuration, community tooling, brand tooling or `credit-infra` |
| Core | Non-test Rust in the CLI engine, core, storage or lab, or `credit-engine` |

For an idea, link the original issue and add `Idea by @login` to the PR description with the person's consent. A maintainer checks the issue and the [public account ID](https://docs.github.com/en/rest/users/users#get-a-user-using-their-id), then applies both `credit-idea` and `idea-by-<numeric-id>` to the PR. Use one numeric label for each originator. The description cannot authorize or transfer an award. Self-credit and repeated IDs are ignored. An idea earns its own stamp, contributor number and card. It does not increment a PR count.

The ordering key is UTC merge time, followed by PR number. The author precedes the credited idea authors, who are ordered by numeric ID. Display numbers describe this history. A corrected attribution, excluded PR or deleted account can change them. The account ID is the stable key.

## Review and privacy

Open a correction with public PR links and the affected stamp. The maintainer verifies the correction and updates the labels. To opt out of all future listings, give the maintainer your own public numeric ID through an agreed channel. After confirming the account, add the ID as an integer to [the exclusion list](../community/hidden.json). The next refresh omits the profile and its files from the current snapshot. Its number stays reserved. Past Git commits, forks and image caches may still contain previously public information. A public exclusion list itself reveals the numeric IDs. Use a confidential channel to discuss sensitive removal.

The collector reads the [public pull request API](https://docs.github.com/en/rest/pulls/pulls) through `gh`. It matches the current default branch, rejects private repositories and checks each merged PR against its metadata. It fails on changed ownership, duplicate PR IDs, incomplete file lists, transport errors or the API's 3,000-file ceiling. It does a full rebuild, so API limits can delay a large repository. Public output excludes bodies, email, avatars, raw labels and filenames. Local, independently generated output is never proof of an official award.

## Maintainer setup

Code contributions use the project’s [MIT license](../LICENSE). The owner must first authorize publication, review the profiles and approve GitHub Actions for the public repository. Existing source files alone publish nothing. The [recognition workflow](../.github/workflows/recognition.yml) is dormant until an administrator sets the repository variable `BLOATMARK_RECOGNITION` to `enabled`.

1. Review public history using `cargo run --locked -p bloatmark-community -- collect --repo OWNER/REPO --out out/review`. This uses authenticated read-only requests via an already configured GitHub CLI. Inspect the result and exclusions locally.
2. Reserve the `recognition` branch for generated files. The first run can create it. A conflicting branch without the expected project marker is rejected. Protect the default branch and require review for the workflow, build files and community tooling.
3. Enable the variable and run **Contributor profiles** manually against the default branch. The workflow also runs on subsequent pushes to that branch. Run it manually to refresh edited labels or a renamed profile when there was no push. Disable the variable to stop refreshes.
4. Verify the directory and an image on GitHub, then follow its link back to the merged work. Check all language links before announcing availability.

The workflow accepts no PR trigger and checks out only reviewed project history. The builder uses a temporary Git index, creates a separate tree and preserves the existing recognition history. An unchanged tree keeps the same commit. A final ordinary fast-forward push targets that one branch. It never force-pushes, edits a contributor's profile, sends a comment or publishes a package. A denied push or API failure leaves the last published revision in place. The repository token needs only the declared permissions. See GitHub's [secure use guidance](https://docs.github.com/en/actions/reference/security/secure-use).

Local tests cover paginated responses with 101 PRs and 101 files, synthetic and filtered accounts, changed logins, threshold boundaries, evidence links, duplicate credits and isolated Git trees. Actual remote setup and publication require owner action and have not been performed.
