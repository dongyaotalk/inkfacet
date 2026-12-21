# 0008 · Export a physical Typst page from the CLI

**Status** · Integrated for M0b

## Decision

Use the same [local compiler and importer](0007-typst.md) that a Rust application can call. The CLI compiles the document, imports the selected page and drops the document. It then checks target dimensions, prepares the scene, drops the scene and draws. A [streaming encoder](../../crates/cli/src/output.rs) consumes the raster one row at a time. The library still offers in-memory PNG encoding. Neither path sends a page through PDF or the official renderer.

## Supported inputs

| Area | Accepted | Limits |
| --- | --- | --- |
| Project | Trusted entry file and local resources, one physical page starting at 1 | Fixed date, no system font lookup or package downloads. No bleed. |
| Text and math | Static outline fonts and positioned glyph runs, including native math | Missing glyphs, unknown families, stroked text and color, bitmap or variable fonts fail. |
| Geometry | Solid process colors, lines, curves, fills, strokes, affine groups and clips | No gradients, spot colors, tiling or dashed strokes. Links and tags are counted without drawing. |
| Images | Ordinary static PNG with alpha, [automatic, smooth and pixelated sampling](0010-sampling.md) | No animation, ICC profiles, other raster formats, SVG or embedded PDF. |

The [CLI tests](../../crates/cli/tests/render.rs) cover repeated page numbers, transparent pixels, decoded output, invalid inputs, limits and output protection. Diagnostics go to stderr. Direct literal image calls include the asset name when the source span identifies the call. The CLI returns 0 on success, 2 for arguments, 3 for input, fonts, compilation, page selection or import, 4 for target, buffer preflight or drawing failures and 5 for encoding or filesystem errors.

## Output contract and trade-offs

Create a new temporary file beside the destination. Finish PNG and synchronize the file before creating a hard link at the requested name. This prevents a concurrent creator from losing its file. Ordinary errors remove the temporary file. A failed cleanup produces a warning. Filesystems without hard links reject publication. Process termination can leave temporary files and directory durability across power loss is untested.

A full-image copy for alpha conversion and a second encoded vector would increase peak memory. The CLI checks the target, four RGBA scanlines (conversion plus three filter rows in png 0.18.1) and a 4096-byte chunk against `--max-work-bytes`. Drawing checks live surfaces against that budget separately. A single surface is limited to 64 MiB. Compiler caches, decoded input, scene storage, outlines, compression internals and allocator overhead are outside these checks. Revisit row accounting on encoder upgrades.

## Evidence and next steps

From the repository root with fresh output paths, run

```sh
cargo test --workspace --locked --test render --bin inkfacet
cargo test --workspace --locked --test import
cargo build --locked --release -p inkfacet-cli
for n in 1 2 4; do
  /usr/bin/time -l target/release/inkfacet render examples/chord.typ "target/chord-$n.png" --scale "$n"
done
```

One local process per scale on macOS x86_64 with Rust 1.100.1, using the [original sample](../../examples/README.md). The final column is the peak resident set reported by macOS for a single run, including compilation of the document. The encoding column is calculated from dimensions.

| px/pt | Target pixels | PNG stage managed bytes | Peak RSS bytes |
| --- | --- | ---: | ---: |
| 1 | 400 × 200 | 330496 | 12566528 |
| 2 | 800 × 400 | 1296896 | 12746752 |
| 4 | 1600 × 800 | 5149696 | 18370560 |

Decoded CLI pixels matched the in-memory renderer at all three scales locally. [Independent comparisons](../../crates/import-typst/tests/import.rs) exercise glyph baselines and eight page regions. Differences remain around small text and the enlarged marker. This table describes the original C3 measurements before D2. The [synthetic long page](0006-long-page.md) measures CPU redraws separately. Measure imported long documents, add deliberate damage tests and review parser support before widening the trust boundary.

To withdraw this entry point, remove the CLI's importer dependency and render command together. The demo, scene and CPU drawing APIs do not require Typst.
