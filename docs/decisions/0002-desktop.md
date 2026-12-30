# 0002 · Desktop rendering and developer tools

Accepted for the local Windows candidate, December 2026.

## Prior art

Reviewed [Rustyard at 0abd11622a688baeb3b310e31094c25f1cb310cf](https://github.com/rustyardorg/rustyard/tree/0abd11622a688baeb3b310e31094c25f1cb310cf). The workspace and launcher manifests, feature gates, renderer selection, Iced shell, site modules, contributor ledger, `crates/xtask/src/gui_preview.rs`, CI, development guide and performance notes informed this decision. The upstream checkout was left intact. Bloatmark implements its own widgets, assets, evidence contracts and acknowledgement policy.

## Choices

* One Rust 2024 workspace uses resolver 3. The CLI has a default `gui` feature and a headless build. Clap owns arguments. The core model remains independent of Iced, Win32 and storage.
* Desktop uses Iced 0.14. A single Event → Message → Task flow coordinates optional jobs and foreground updates. Both launchers use the same state and view tree. Studio holds a draft across navigation.
* Windows ships with tiny-skia by default. An optional `gpu` feature enables wgpu 27, DX12 on Windows, Metal on macOS and Vulkan or GLES on other native targets. The GPU-enabled build keeps the software fallback. [Measurements](../PERFORMANCE.md) informed the default.
* A local `cargo xtask gui-preview` command renders production widgets to RGBA in a frozen scene. Named screens, variants, language, DPI, theme and per-pixel comparison support exact repeat checks. The native process profiler separately records real compositor readbacks.
* The original Puff kit supplies the mark, icon set, memory geometry, fonts, examples and contracts. The owner selected a denser horizontal desktop after reviewing the first prototype. The current theme is Desktop 1.2. Versioned input copies in `design/reference` preserve the original token and test data for validation.
* Rust emits HTML, CSS and SVG for viewing from a local folder. Native disclosure controls, fragment links and precomputed directional comparisons work without a runtime, web server, service worker or downloaded library. Search over large indexes lives in the desktop and CLI.
* Contributor credit derives from accepted work and explicit idea attribution. The public projection contains English artwork and Markdown, plus translated participation instructions. The preview ledger is fictional.

## Consequences

The rendering matrix exercises three locales and both themes. A frozen render cannot establish screen-reader support, native dialog behavior or smoothness on a physical display. Local tests, actual window profiles and isolated guest runs produce separate evidence. Graphics measurements must distinguish readback from monitor presentation.
