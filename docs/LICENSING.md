# Licensing and credits

The [MIT license](../LICENSE) covers Bloatmark's code, documentation, original artwork and synthetic Cedar examples. Keep the copyright and permission notice with copies. Third-party components retain the terms below.

## The pufferfish

[Kelll31](https://github.com/Kelll31) drew the original [SVG pufferfish](../assets/brand/fugu.svg). The developer supplied the Puff designs and authorized distribution of the Bloatmark artwork under MIT. This includes the light and dark wordmarks, app icon, 24 interface icons, memory indicator, motion frames and contributor badges. The badges and cards are rendered in Rust. Screenshots in this repository use synthetic examples or the bundled [7-Zip measurements](7ZIP.md).

You can adapt the artwork under MIT. The copyright license does not grant trademark rights or imply endorsement. Identify a modified build as your own and do not present a fork as an official Bloatmark release.

## Fonts

The font files have their own [SIL Open Font License 1.1](https://openfontlicense.org/open-font-license-official-text/) notices. The desktop uses Inter and DM Mono. The design kit also includes Fraunces and Lora. The embedded copyright records below are preserved alongside the supplied license files, including where the dates differ.

| Family | Embedded copyright | Terms |
| --- | --- | --- |
| Inter Regular and Bold | Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter) | [OFL](../assets/fonts/inter-OFL.txt) |
| DM Mono Regular | Copyright 2020 The DM Mono Project Authors (https://www.github.com/googlefonts/dm-mono) | [OFL](../assets/fonts/dm-mono-OFL.txt) |
| Fraunces Bold | Copyright 2020 The Fraunces Project Authors (github.com/undercasetype/Fraunces) | [OFL](../assets/fonts/fraunces-OFL.txt) |
| Lora Bold | Copyright 2011 The Lora Project Authors (https://github.com/cyrealtype/Lora-Cyrillic), with Reserved Font Name "Lora". | [OFL](../assets/fonts/lora-OFL.txt) |

The two desktop executables also embed [Iced-Icons.ttf](https://github.com/iced-rs/iced/blob/3997291f318a8bc06fa522f5579836fb3feb94df/graphics/fonts/Iced-Icons.ttf) unmodified. Its check and directional glyphs come from [Font Awesome 4](https://fontawesome.com/v4/license/) via [Fontello](https://github.com/fontello/awesome-uni.font/blob/c3e6d81b31ccc2c04f001df8c206a6aa250bd70b/config.yml). Iced added the [Iced logo](https://github.com/iced-rs/iced/pull/2902). See the [icon font credits and OFL](../assets/licenses/iced-icons-OFL.txt).

## Iced and other Rust dependencies

Iced is copyright 2019 Héctor Ramón, Iced contributors. Its [MIT notice](https://github.com/iced-rs/iced/blob/38237dd294da3256c2ac4d3f8288fc73956c91e0/LICENSE) is included in `THIRD-PARTY-NOTICES.txt` in the portable archive. The file groups identical notices and lists each reviewed version in the default Windows x64 dependency graph of the reader, Studio and the community tool. It includes procedural macros. Other feature sets and targets require their own review.

The [published iced_tiny_skia 0.14.1](https://crates.io/crates/iced_tiny_skia/0.14.1) archive declares MIT. Its Cargo checksum matches the project lockfile. The source revision recorded inside the archive was unavailable on GitHub. All 11 Rust source files and the original Cargo manifest match [the same renderer in the Iced repository](https://github.com/iced-rs/iced/tree/38237dd294da3256c2ac4d3f8288fc73956c91e0/tiny_skia) byte for byte. That revision contains the [workspace license declaration](https://github.com/iced-rs/iced/blob/38237dd294da3256c2ac4d3f8288fc73956c91e0/Cargo.toml#L150-L161) and the same MIT notice shipped in `iced 0.14.0`.

The installer laboratory does not distribute Windows, virtual disks, third-party installers or user measurements. Neither synthetic examples nor the contributor preview confer permission to publish private data or other people's profiles.
