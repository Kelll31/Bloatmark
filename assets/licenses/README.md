# Supplemental license texts for the portable Windows build

The portable bundle generator reads package notices from the local Cargo registry. Some published archives omit the license at the root of their upstream workspace. These copies come from the revisions recorded in the corresponding packages’ `.cargo_vcs_info.json` files.

| Local file | Source |
| --- | --- |
| [clipboard-win-BSL.txt](clipboard-win-BSL.txt) | [clipboard-win 5.5.1](https://github.com/DoumanAsh/clipboard-win/blob/f5c82a7986ab40b61fc11969cdc10a243e73c175/LICENSE) |
| [lyon-MIT.txt](lyon-MIT.txt) | [lyon_geom 1.0.20](https://github.com/nical/lyon/blob/db98d26a1a90076a7a894262dcb51117eef643c8/LICENSE-MIT) and [lyon_path 1.0.19](https://github.com/nical/lyon/blob/56219c95c658d4f39de7b190d98e57d5773ba241/LICENSE-MIT) |
| [zune-notice.txt](zune-notice.txt) | [zune-core 0.4.12](https://github.com/etemesi254/zune-image/blob/f8fbb123d5ed04441e8324a555bfcda0cb1bd28f/LICENSE.md) and [zune-jpeg 0.4.21](https://github.com/etemesi254/zune-image/blob/fa2c767a01d7d9373911d0bf63e0588553d67e0e/LICENSE.md) |
| [zune-ZLIB.txt](zune-ZLIB.txt) | [zune-core 0.4.12](https://github.com/etemesi254/zune-image/blob/f8fbb123d5ed04441e8324a555bfcda0cb1bd28f/LICENSE-ZLIB) and [zune-jpeg 0.4.21](https://github.com/etemesi254/zune-image/blob/fa2c767a01d7d9373911d0bf63e0588553d67e0e/LICENSE-ZLIB) |

The Iced workspace members inherit the same MIT license. The generator uses the license in the local `iced 0.14.0` package for the listed workspace members. The [widget](https://github.com/iced-rs/iced/blob/54abf81d13fec06d4d9ac754b03ce2c3313e8a1f/LICENSE) and [winit](https://github.com/iced-rs/iced/blob/38237dd294da3256c2ac4d3f8288fc73956c91e0/LICENSE) patch releases carry the same upstream text. See the [licensing notes](../../docs/LICENSING.md) for the artwork and Iced credits.

## Renderer and icon font review

The SHA-256 of `iced_tiny_skia 0.14.1` is `c267596d742714b1853cc10c3983a367762816fc4836bd3b79f76ce76787d6f8`. It matches Cargo.lock and the [registry entry](https://github.com/rust-lang/crates.io-index/blob/94ee65e5e747ca11783cde12a3fef0572f7a5bf3/ic/ed/iced_tiny_skia#L7). The published manifest says MIT. The original manifest inherits the workspace license.

The packaged VCS revision `0ecf60664df7b8ac7d7aef5f7279d5323027f693` could not be retrieved. Two public revisions contain byte-identical copies of all 11 Rust files and the original Cargo manifest, a total of 98,566 bytes. To repeat the comparison, use the files from the archive under `src/` and `Cargo.toml.orig` against `tiny_skia/src/` and `tiny_skia/Cargo.toml` in [df71aa9](https://github.com/iced-rs/iced/tree/df71aa93b9750b20f45dcc4b2137c6c15488e3ee/tiny_skia) or [38237dd](https://github.com/iced-rs/iced/tree/38237dd294da3256c2ac4d3f8288fc73956c91e0/tiny_skia). Compare raw files without converting line endings. This establishes equivalent source content. The original commit identity remains unverified.

Both revisions carry the same 1,073-byte MIT notice as `iced 0.14.0` with SHA-256 `fc9086ba4eba4b77e4c603906362742bc3715ffa2c7810c6074fe7780d3a0398`. The [icon font notice](iced-icons-OFL.txt) accompanies the unmodified Iced font in the two desktop binaries. Its SHA-256 is `2289860dbd2201295bf451deb155561abf4b1fb06899d6f1f81eb294bfebb7ec`. The packaging tool verifies these two hashes. Review new versions before extending the mappings.

This set covers supplemental files only. The bundled fonts keep their original license files under `assets/fonts`.
