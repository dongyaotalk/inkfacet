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

## A2 · Owned text column

The command above also runs [replay](src/replay.rs). The A1 [Linux run](https://github.com/dongyaotalk/inkfacet/actions/runs/50661366708) confirmed the manifest on Ubuntu 26.04.1 x86_64 with rustc and Cargo 1.100.1. The measurements below use the local A1 machine.

The rectangle starts at (12,12) pt and spans 224 × 150 pt. The importer is specific to this column. The five shapes and image in the diagram are counted and excluded. All 17 text runs and the separate radical rule retain their paint order. Seven known spaces move the cursor without emitting ink, leaving 37 outlines. The page-space baseline subtracts the upward pen displacement and offset, then updates both advances. A hand calculation with vertical advance −4 pt covers a case absent from the fixture.

Only an InkFacet PageScene crosses the extraction scope. It holds three separate owned byte vectors (1,663,988 bytes total), collection indices, primitive geometry, sizes and font-local glyph IDs. There are no compiler handles or borrowed font slices in that type. The tool drops the Page, evicts memoized entries, renders 1 → 4 → 1 and compares the raw first and last buffers exactly before loading any reference pixels. Embedded assets and allocator caches can remain resident.

| Scale | InkFacet | Absolute RGB difference | Overlay |
| --- | --- | --- | --- |
| 1 | [column](evidence/owned-1.png) | [difference](evidence/diff-1.png) | [overlay](evidence/overlay-1.png) |
| 4 | [column](evidence/owned-4.png) | [difference](evidence/diff-4.png) | [overlay](evidence/overlay-4.png) |

In the overlays red indicates excess official ink, cyan excess InkFacet ink. [Probe records](evidence/replay.txt) use inclusive full-page bounds at darkness ≥32/255 in seven fixed windows. The checks require ink in both images, at most one pixel per edge and summed absolute darkness error below 20% of official ink per window. This fixture-specific guard leaves margin over the measured maximum of 13.1% at 1× and 5.1% at 4×. Wider calibration and fault injection remain for M0c.

The 15 pt 弦 has larger differences along thin strokes at 1×. Typst 0.15.1 uses pixglyph for these small upright runs, while InkFacet fills unhinted outlines. At 4× the 26 pt title passes Typst's 100 px outline threshold and the 圆 window matches exactly. The root descends from its high origin, the bar matches exactly at both scales and each exponent sits 6.936 pt above its base. Tests compare selected IDs, sizes and ordered baselines to A1 within 0.0001 pt.
