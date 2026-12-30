# Desktop acceptance

The local Windows candidate uses Puff desktop 1.2. The original 1.1 kit remains a contract for the assets, measurement geometry and samples. The later horizontal layout is described in [Design](DESIGN.md). Check [Windows reproduction](WINDOWS-TESTS.md) for commands. The following historical results cover the original Alpha 1 build and synthetic examples. See the [7-Zip study](7ZIP.md) for the later built-in comparison.

## UI workstreams

| ID | Exercised on this build | Limits |
| --- | --- | --- |
| UI-01 | Verified kit, typed palette, fonts, SVG and component gallery in both themes and three languages | Rust replaces the reference scripts. The desktop uses denser spacing and Inter headings |
| UI-02 | Shared typed trials, medians, units, compatibility, origin, unavailable and zero cases | The local pair is synthetic |
| UI-03 | Report, phase details, two directions of Compare, per-trial values, HTML and local export | Browser pages use precomputed data and native links |
| UI-04 | Original f01–f03 plan and a separate 14-row exercise, review decisions, history, save and reopen | Both exercises retain the build block |
| UI-05 | Host checks, replay, cancel, busy and failure states, coordinator tests for retry, timeout and restart | Real guest installation and recovery still require an enrolled disposable guest |
| UI-06 | Empty public catalog, separate demo, search, filters, pinned selection, version routes, 1000-version fixture | No independent catalog submission has been accepted |
| UI-07 | Three-pane editor, capture inspection, history, review reuse, folder plan, MSI read-back, 100,000 rows | Runtime lifecycle, ICE and an independent guest remain outstanding |
| UI-08 | Offline HTML, JSON, SVG, local links, text escaping and private-marker checks | Local files only. Print styles are provided. Physical print and assistive-device checks remain open |
| UI-09 | Pointer and keyboard tests, both palettes, high DPI and repeat renders | A full physical monitor, native picker and screen-reader matrix is still needed |

## Behavioral scenarios

| Case | Local evidence |
| --- | --- |
| P01 | The generated report exposes DEMO, values, n, units and limitations in the HTML itself. The portable verifier rejects script elements |
| P02 | Filtering retains both versions. Swapping the pair switches the installed-size delta from +25% to −20% |
| P03 | Changing the method produces an incompatibility and suppresses numerical comparison in the affected presentation |
| P04 | Partial input preserves two usable observations and shows the coverage gap. It cannot confer verified status |
| P05 | Geometry tests cover unavailable, zero, 32, 128, 512, 2048, 8192 and out-of-range readings. The label retains the unclamped number |
| P06 | The three-entry example can exclude f03 with a reason and reopen the saved copy. Synthetic origin still blocks package production |
| P07 | Iced event tests cover keyboard search, pinned rows, the report and compare path, inspector commands, menus and modal dismissal. Native file dialogs require a physical session |
| P08 | Frozen views run in English, Russian and Spanish, dark and light. The shell checks language switching and the motion model checks a stationary reduced frame |
| P09 | The missing-prerequisite fixture and local host without enrolled guests expose diagnostics. Replay can be cancelled. No real guest completion is inferred |
| P10 | Export tests check private data, markup escaping and digest validation. Bundle verification checks local file links, HTML fragments and the private sentinel |

## Visual evidence

The primary matrix includes five views, four resolutions, four requested scales, two themes and three languages. The 480 main frames are supplemented by 42 auxiliary frames and 156 state variants. Ten Russian frames have an independent pixel-repeat pass. After trimming local paths from the release binaries we re-rendered all 678 frames. Each matched its pre-trim reference pixel for pixel. Small physical viewports can use a lower effective scale, recorded in `frames.json`. Frame files are generated on demand. A selected set is included under `docs/images`.

Rendering uses the real Iced widgets, a fixed clock, synthetic content, bundled fonts and tiny-skia. The automated checks cover dimensions, visible content, expected surface and mark colors where applicable, plus exact pixels when a reference is supplied. Inspect representative images manually for spacing, wrapping and hierarchy. A repeat compares this build with itself and only checks determinism. It does not certify every translation, guarantee physical DPI behavior, or establish pixel identity with a historical web prototype.

For this pass the compact Lab inspector gained room for its methodology link. The plan export dialog has space for a 64-digit fingerprint and a copy action. Long identifier fixtures exercise 96-character versions. Studio checks the selected evidence row after a large scroll jump. The UI captures are independent of the [real window readback timings](SELF-PROFILE.md).
