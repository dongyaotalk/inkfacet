# 圆与弦 · Independent Typst comparison

This is a fixed-input experiment with its own [lockfile](Cargo.lock). The CLI compiles Typst locally. Only this experiment links the official rasterizer and optional heap probe. Use the trusted samples in this repository. The root dependency policy covers the production workspace. See the [separate notices](../../THIRD_PARTY.md) before redistributing tools.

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

## A3 · Local surfaces and the retained Page alternative

The same run writes [per-layer results](evidence/viewport.txt). Compare the [small viewport](evidence/small.png), [large viewport](evidence/large.png) and [panned viewport](evidence/pan.png). Two original half-point lines intersect, two 36 pt sample glyphs cross the window edges and a four-colour premultiplied image crosses a circular clip. The [implementation](src/viewport.rs) generates all inputs from primitives and the A1 CJK face. Production drawing still uses the existing CPU renderer.

For the 192 pt square, compare the central 128 pt at 1.25 and 2 px/pt with the same region of a full render. Repeat with 8 and 24 device pixels of padding per side. The [1.25× difference](evidence/crop-diff.png) shows the unpadded composite. For the 4096 pt square use the same objects translated by 2000 pt per axis, checking against the small full render at 4× with the translation removed. The second viewport moves by (48,32) pixels. Red and green quadrants and an excluded sample have independent coordinate checks.

For official comparisons, retain A1's Page, repeat the full render and put its original frame at a negative offset in a new hard frame. Keep the resolved page background. Test the A2 column and a 48 pt diagram square starting at (318,98), crossing the image, circle and chord. See the [2× diagram difference](evidence/window-diff.png). Both A3 difference images amplify absolute RGB errors by 16 with saturation. Raw counts use unamplified premultiplied pixels. The edge count includes the outermost pixel ring. Max is the largest channel difference. Simple rectangles, flat backgrounds and repeated full renders require equality. A coarse guard rejects ≥3% changed pixels, a channel delta above 64 or any alpha change on the remaining cases. The observed maxima were 2.29% and 64. Passing this guard does not establish seamless tiling.

### Reproduce the timing samples

From the repository root on macOS or Linux with Bash and /usr/bin/time, run the following with an unused output name. The tool is built before timing.

```sh
mkdir -p target
bash tools/reference/measure.sh > target/trial.tsv
```

[Raw measurements](evidence/measurements.tsv) use the A1 Mac, Intel Core i7-8700B, 8 GiB, release profile and RAYON_NUM_THREADS=1. Each row is a new process. Peak RSS covers the lifetime including compilation, any coexistence of page and copied fonts, encoding and all repetitions. It does not isolate the peak of each stage. The [measurement code](src/measure.rs) starts timing after argument parsing. Inputs are embedded. Compile includes building the World. Setup is owned extraction or hand construction. Drop includes memo eviction. Total ends at first in-memory PNG, excluding process launch and disk I/O. Cold results and totals are medians of five, in milliseconds.

| Route | Compile | Setup | Drop | First draw | PNG | Total | Median peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| full | 20.222 | 0 | 0 | 3.282 | 3.378 | 26.755 | 19.422 |
| window | 18.516 | 0 | 0 | 1.439 | 3.401 | 23.301 | 13.117 |
| owned | 20.389 | 3.095 | 0.158 | 3.450 | 3.623 | 29.558 | 14.930 |
| large | 0 | 0.050 | 0 | 3.080 | 5.034 | 8.165 | 5.945 |

Full includes cropping. Window includes constructing the translated frame. Owned draws only the A2 subset. These three return the same 224 × 150 pt region with a first draw at 2×. Large uses the independent 512 px viewport and a fixed 4× scale. Each series gets five warm-ups and 50 timed redraws per process, without PNG. Pool each column's 250 comma-separated nanosecond values per route. Divide the median and the 238th sorted value (nearest-rank P95) by one million for milliseconds.

| Route | Fixed median / P95 | Zoom median / P95 |
| --- | ---: | ---: |
| full | 0.750 / 1.532 | 0.963 / 7.801 |
| window | 0.191 / 0.250 | 0.201 / 1.350 |
| owned | 2.328 / 3.294 | 2.376 / 5.850 |
| large | 1.842 / 2.918 | 2.146 / 4.285 |

Fixed repeats 2× and zoom cycles 1, 2, 4, 2. For large these columns instead repeat the first origin and alternate the two origins. Its slowest panning sample was 78.187 ms. No latency guarantee follows from this single-host trial. See the [phase decision](../../docs/decisions/0002-phase-a.md).

## B0 · Same-page reassembly

The A sections above document historical measurements at commit 3a466fd. The current command enforces exact equality on the small scene and on the 464 × 480 overlapping pixels after panning. The large-versus-small comparison translates all objects by 8,000 device pixels on a different page, changing their alignment with the grid. See [B0 records](evidence/b-grid.txt) and [the allocation tradeoff](../../docs/decisions/0003-grid.md). Run `cargo test --locked -p inkfacet-render-cpu --test seams` in the root workspace to check four asymmetric pieces and line continuity.

## B1 · Redraw costs

The measurement script now also runs prepared text and two optional views, with a 4 MiB per-view retention ceiling. The large baseline uses a prepared hand-built scene. Compare [raw rows](evidence/b-perf.tsv) with [cold and warm statistics](../../docs/decisions/0004-prepared.md). The route labels are owned (one-shot text), prepared (text redraw), view (text reuse), large (large redraw) and pan (large reuse). Full and window remain independent controls.

## B3 · Hand-built acceptance

The A2 extraction now passes all 44 positioned glyphs to the renderer, including seven spaces. The isolated replay tests also position a separate combining acute above a Latin letter using the same pinned Libertinus face. The production workspace uses only the bundled subset for its [formula and error tests](../../crates/render-cpu/tests/text.rs).

From the repository root, use a fresh output directory. The combined text report concatenates viewport and replay results in that order. Compare it to [the final report](evidence/b-final.txt). The [release samples](evidence/b-final.tsv) use the B1 routes and A3 statistics. See [phase B](../../docs/decisions/0005-phase-b.md) for interpretation.

```sh
cargo test --locked -p inkfacet-render-cpu --test text
cargo test --locked --manifest-path tools/reference/Cargo.toml replay::
cargo run --release --locked --manifest-path tools/reference/Cargo.toml -- target/b-check
cat target/b-check/viewport.txt target/b-check/replay.txt
bash tools/reference/measure.sh > target/b-times.tsv
```

## M0c · Full pages, real text and working memory

From the repository root, with new output directories, a release-capable Rust toolchain and Python 3.12 on macOS or Linux, run

```sh
export CARGO_TARGET_DIR="$PWD/target/reference"
cargo run --locked --release --manifest-path tools/reference/Cargo.toml -- --compare-m0c target/m0c-images
python3 tools/reference/m0c.py target/m0c-times
python3 tools/reference/m0c.py --summarize tools/reference/evidence/m0c.tsv target/recomputed.tsv
diff -u tools/reference/evidence/m0c-summary.tsv target/recomputed.tsv
```

The [comparison](src/compare.rs) draws the same compiled physical page with typst-render and the production importer/CPU. It checks four regions against the InkFacet full page separately. [Measurements](m0c.py) use five independent trials per route and sequence. Each normal process runs once with /usr/bin/time (GNU time on Linux). A separate build enables [peak_alloc 0.3.0](https://crates.io/crates/peak_alloc) under MIT. It changes reallocation behaviour, so its timings are discarded. Both builds use a single Rayon thread. The optional probe has no dependency path from the CLI.

- [Raw rows](evidence/m0c.tsv) contain point and initial pixel dimensions, copied resource bytes, glyph counts and peak explicit surfaces on the first draw. Zero in these three fields on the official routes means uninstrumented. Heap and RSS columns are bytes. The Rust harness uses nanoseconds for timings.
- [Stage and batch summary](evidence/m0c-summary.tsv) uses medians across five processes. Each total includes one local read and compilation, import where applicable, snapshot construction, document release and the first N draws. Each draw drops its target. PNG timing is a separate in-memory encode at the starting scale after all draws. The optional CLI columns measure the actual default export with streaming encoding, synchronization and publication including process launch and the time wrapper.
- Each batch has 20 draws. Five additional warmups precede 50 samples. Pool 250 warm samples per sequence for median and nearest-rank P95. Fixed is 2 px/pt. Zoom repeats 2, 1, 4, 2. The scrolling chapter uses 1.25 in place of 1 to retain 512 px width. Giant uses 4 only.
- Official and owned draw the full lesson. Crop, window and region produce the same 224 × 150 pt column by full raster then crop, shifted upstream frame, or direct prepared view. Chapter and official-chapter draw physical page 4 of 5. Scroll replaces the chapter page declaration and footer with a single auto-height page and alternates between its top and bottom. Giant draws the center of the 4096 pt second plate page.
- Heap columns include the compile peak, absolute setup peak while holding both representations, retained heap and a ps RSS snapshot after dropping the document and evicting memoized computations. The official path keeps a cloned Page. Each heap series reports extra peak live bytes above the start of that draw, including returned pixels. `max_extra_B` spans the initial batch and sampled warm draws. The plain build records the process high-water RSS for the entire sequence. Do not subtract values across these processes.

See the [acceptance report](../../docs/decisions/0011-m0c.md) for interpretation, remaining limitations and independent imagery. The [input and evidence digests](evidence/m0c-inputs.sha256) are checked from this directory. The reference workspace now uses the same citationberg pin as the production workspace.

## Glyph fill profile

From the repository root, with a fresh output directory and a release build:

```sh
export CARGO_TARGET_DIR="$PWD/target/reference"
cargo run --locked --release --manifest-path tools/reference/Cargo.toml -- --profile-glyphs target/glyph-profile
```

This read-only command writes `glyph-profile.tsv` with one row for each fixture
(`chord.typ`, physical page 4 of `examples/chapter/chapter.typ`, and the
2618-glyph scrolling chapter derived like `m0c.py`) and each scale (1, 1.25, 2
and 4 px/pt). It does not modify production crates, `examples/` or `evidence/`.
The scrolling source is compiled from a temporary file removed after
compilation.

The TSV columns are:

- `width_px`, `height_px`: full-page target dimensions.
- `commands`: prepared-style draw commands, including groups and clips and one
  fill per non-empty glyph. `glyphs` counts positioned glyph entries including
  spaces; `glyph_fills` counts glyphs that produce an outline fill (for example
  `chord` has 44 entries and 37 fills).
- `tiles`: full-page cells on the 256 px grid with a 24 px margin.
- `tile_invocations`: sum over glyph fills and tile surfaces whose bounds pass
  the renderer's ±1 px draw cull. Glyphs near a tile edge can therefore be
  rasterized in more than one tile.
- `unique_keys`: unique `(font_slot, glyph_id, sx_bits, sy_bits)` keys among
  drawn glyphs, where `sx_bits` and `sy_bits` are the absolute effective
  scale factors in `f32` bits.
- `unique_q4`, `unique_q8`: unique mask keys after adding the fractional part
  of the full-page device-space baseline quantized to 4 and 8 bins per axis.
- `hit_base_pct`, `hit_q4_pct`, `hit_q8_pct`:
  `(1 - unique / tile_invocations) * 100`.
- `mask_bytes_base`, `mask_bytes_q4`, `mask_bytes_q8`: sum of tight
  single-channel `u8` bounding boxes, `(ceil(right) - floor(left)) *
  (ceil(bottom) - floor(top))`, over the corresponding unique masks. Glyph
  boxes use the typst font glyph bounding box scaled by the scene size.
- `index_*`, `glyph_*`, `nonglyph_*`, `copy_*`, `total_*`: nanosecond median
  and nearest-rank P95 after 5 warm-ups and 50 samples of full-page renders.
  `total` times the production `PreparedPage::render`; `index` times a local
  traversal mirroring the bounds index; `glyph` subtracts a no-glyph render and
  the index delta from `total`; `nonglyph` subtracts an empty render and its
  index from the no-glyph render; `copy` times the tile-core row copies into a
  full-page buffer. Compilation, import, preparation and PNG encoding are
  outside these numbers. Timings are host-specific; use `--release`.
