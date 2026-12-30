# 0001 · Offline evidence and packaging

Accepted 2026-12-29. Rust 2024, pinned toolchain, one workspace. The portable core has no UI, OS or network dependencies. SQLite stores immutable series and observations. A CLI orchestrates the lab, package engine and a native Rust editor. HTML, SVG, TOML, XML and JSON are data formats. No JavaScript, Python runtime, build scripts in other languages or cloud account are required.

The input repository was empty. Existing tools cover related parts of the problem. [Receipt](https://github.com/akshaytheflash/receipt) runs an installer with the caller's permissions. [SystemDiff](https://github.com/XiaojuCH/SystemDiff) documents startup and service snapshots. [InstallReceipt](https://github.com/upadhyay74aman/InstallReceipt) records a before/after inspection. We need paired isolated runs, a versioned evidence contract and separate package verification. No code or assets from these tools are incorporated.

Demo series accept synthetic data only. Local measurements enter via the guest evidence validator. A separate public projection limits which fields can leave the lab. No importer can assign lab verification. Never install a subject on the host. A binary package, a successful table inspection and a passed independent VM test are different outcomes.

The initial scope left licensing and release decisions open.

On 30 December 2026 the owner selected the [MIT License](../../LICENSE) for Bloatmark source code and [original artwork](../LICENSING.md) and authorized the first public GitHub alpha. Third-party components and fonts retain their own licenses. Authenticode signing, publishing to package registries and enabling contributor profiles remain separate decisions.
