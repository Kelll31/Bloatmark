# Puff 1.1 memory indicator

The Rust crate `bloatmark-puff` generates self-contained SVG without a display server, a browser or external dependencies. Its stationary silhouettes match [the five approved frames](../assets/motion/frames) and the shape inside [the 512 MiB brand mark](../assets/brand/fugu.svg).

## What the silhouette means

Use the same RAM metric on both sides of a comparison. Running shows idle physical memory, including when a CPU panel is visible. Closed uses memory after the window is closed. Put the measured value, phase and unit beside the figure. The header wordmark is always static. Disk, download, uninstall and VM preparation use separate diagrams.

`mib(bytes)` divides optional bytes by 1,048,576 before rounding. For a positive value, `level(mib)` clamps log₂(MiB / 32) / 8 to 0…1. Zero has level 0. Unknown, negative and non-finite readings have no level and produce an empty SVG string. Display the reason for a missing reading in text. Never substitute a zero.

| MiB | Level | Appearance |
| --- | --- | --- |
| 0, 32 | 0 | Slender body, the accessible label distinguishes the readings |
| 128 | 0.25 | Five emerging spines |
| 512 | 0.5 | Puff brand silhouette |
| 2048 | 0.75 | Ten spines |
| 8192 and above | 1 | Full body and droplet. The value in the label stays uncapped |

## Rendering

- `frame(memory_mib, seconds, reduced_motion)` returns a fixed 460 × 380 viewBox. A stationary frame uses `true`. A live frame adds the reference tail wave, blink and vertical movement. Use elapsed seconds from a monotonic clock.
- `icon(memory_mib)` crops a stationary silhouette to its actual outline plus six SVG units. It is suitable for a compact decorative mark. Use fixed frames to compare size.
- `Transition::new(mib)` starts at the given level. Call `set(mib, now_seconds, reduced_motion)` on input. A second input samples the in-flight shape before starting a 480 ms cosine transition. Call `frame(now_seconds, reduced_motion)` on redraw. Unsubscribe after the final frame when `is_active(now_seconds)` becomes false. Call `finish()` on hide, pause or a change to reduced motion.
- `FrameCache<T>` holds one converted frame. It reuses a stable handle, caps idle sampling at 30 Hz and clears the entry on missing data. For an Iced handle the conversion closure is `|s| iced::widget::svg::Handle::from_memory(s.into_bytes())`. No UI toolkit is linked to the model.
- `drift(seconds, reduced_motion)` returns separate offsets for a decorative school and bubbles using the 4.2 and 3.2 second design cycles. Do not start a subscription for every table row.

## Local checks and preview

```text
cargo test --locked -p bloatmark-puff
cargo run --locked -p bloatmark-puff --example fugu -- target/fugu-demo.svg
```

The example creates a new file, or writes SVG to standard output when no path is specified. The eight-second loop uses one discrete SVG transform over 96 individually generated figures. Print and reduced-motion views show the 512 MiB figure. This demonstration is independent of measured data.
