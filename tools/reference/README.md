# 圆与弦 · Independent Typst comparison

This is a fixed-input experiment with its own [lockfile](Cargo.lock). The production CLI does not compile Typst or depend on this tool. Only run the embedded, trusted samples. The root dependency policy covers the production workspace. See the [separate notices](../../THIRD_PARTY.md) before redistributing tools.

## A1 · Reproduce from the repository root

Use a fresh output directory. Cargo needs network access on the first build. After fetching dependencies, the experiment runs offline. No system fonts, installed Typst CLI, PDFs, packages or clock are used.

```sh
export CARGO_TARGET_DIR="$PWD/target/reference"
cd tools/reference
shasum -a 256 -c evidence/inputs.sha256
cargo test --locked
cargo run --locked -- ../../target/trial
diff -u evidence/manifest.txt ../../target/trial/manifest.txt
```

If using a shell for other projects afterwards, unset `CARGO_TARGET_DIR`. Linux [CI](../../.github/workflows/reference.yml) records the hosted OS and compiler, checks fixture hashes, repeats compilation and compares the selected faces, glyphs and positions. PNG encoder bytes and edge coverage need not be portable. Never automatically replace reviewed evidence.

The [original source](fixtures/chord.typ) has a 60 pt circle, a chord 36 pt below its centre, a 96 pt span and a 0.5 pt leader. Typst lays out the native square root and powers. A generated 12 × 12 alpha PNG marks the centre. Its diamond has alpha 192 with transparent corners. [Dark](fixtures/dark.typ) and [transparent](fixtures/clear.typ) pages have white centre marks. Corner and centre samples check both backgrounds.

The [World](src/world.rs) exposes one source, one image and 2026-12-20 for all date requests. It verifies font SHA-256 before parsing. In order, all static, face index zero, no implicit fallback:

| Face and file version | Source | Selection |
| --- | --- | --- |
| InkFacet Sample 2.003 | [Noto Serif CJK SC subset](../../examples/fonts/README.md) | Chinese and punctuation |
| Libertinus Serif Regular 7.051 | [typst-assets 0.15.1](https://github.com/typst/typst-assets/tree/ab9eed7b046c6a29f6cdb8566f4b44fb46a2f57f/files/fonts) | Latin labels |
| NewCMMath Regular 4.0 | Same package | Native mathematics |

Font versions come from the OpenType version strings. The [manifest](evidence/manifest.txt) reports actual PostScript names, sizes, glyph IDs, source clusters and baseline coordinates in points from top left. Shape and image positions are placement origins. Compiling twice after cache eviction must match. Any warning, missing glyph or unexpected transform fails the run.

### Official typst-render outputs

Local baseline on macOS 15.8.4 x86_64, rustc and Cargo 1.100.1, Typst family 0.15.1, tiny-skia 0.12.0. The following are independent comparisons produced by typst-render without bleed at [1](evidence/official-1.png), [2](evidence/official-2.png) and [4](evidence/official-4.png) px/pt.

![Official Typst reference of the circle, formula and chord](evidence/official-1.png)
