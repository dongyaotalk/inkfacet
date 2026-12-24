# Architecture

A page knows where ink belongs. A renderer decides how to draw that ink at a requested scale. Reflow belongs to a layout engine upstream.

```text
render    Typst World → PagedDocument → physical page → importer ┐
demo      hand-positioned objects ──────────────────────────────┴─► PageScene
CPU       PageScene → PreparedPage → whole page or region → Raster → PNG
Later       structured source → templates → fixed layout or semantic HTML
```

| Directory | Owns | Keep outside |
| --- | --- | --- |
| [scene](../crates/scene/src/lib.rs) | Geometry, paint order, typed resource slots, target checks and errors | Backends, UI frameworks and document compiler types |
| [render-cpu](../crates/render-cpu/src/lib.rs) | Path conversion, clipping, static outlines, image sampling, raster pixels and PNG bytes | File access, shaping, fallback fonts and layout |
| [import-typst](../crates/import-typst/src/lib.rs) | Local project policy, compilation, diagnostics, physical page selection and scene conversion | Rasterization and external exporters |
| [cli](../crates/cli/src/main.rs) | Command selection, an optional built-in scene, arguments, exit status and streaming PNG output | Backend-specific rendering behavior |

## Invariants

Coordinates are points from the top left, positive Y down. A positioned glyph references one font table entry and a font-local glyph ID. Its baseline is already positioned in the local group, or in page space at the root. The renderer flips the outline's Y axis once. The demo includes spaces and advances the pen upstream. A successfully drawn empty glyph is accepted only when the face maps U+0020 to that valid nonzero ID. Missing glyphs, invalid font resources and unsupported face formats have separate errors. To avoid silently changing visible glyphs, the prototype rejects entire faces advertising variable, color, SVG or embedded bitmap tables, even if a particular outline could be drawn. The demo's simple character mapping is only appropriate for its fixed repertoire.

The background and shape colors are straight sRGB RGBA. Image resources and render buffers use tightly packed premultiplied RGBA8. Alpha is unpremultiplied once by PNG encoding. Commands run in order. Child clips intersect ancestor coverage and expire on return. At most eight clip levels are supported. Positioned glyphs use a dedicated command; upright glyphs under a positive scale-translate transform and with a pixel bounding box of at most 128 px per side may draw from the bounded coverage-mask cache. Rotated, sheared, mirrored and oversized glyphs fall back to exact outline filling.

Each positive scaled dimension is rounded once with a minimum of one pixel. A region is a nonempty half-open rectangle in full-page device pixels. Only the selected target counts against `max_pixels`. The [fixed grid](decisions/0003-grid.md) subtracts each cell origin after scaling and copies only the requested intersection. Tile and mask memory is separate from the target.

The [CLI](decisions/0008-phase-c.md) streams straight RGBA rows into a temporary PNG file. The library also supports returning encoded bytes in memory. The CLI checks live raster surfaces and PNG buffers at separate stages.

## Typst boundary

[Compilation policy](decisions/0007-typst.md) defines the project root, explicit font set, fixed date and input limits.

The [page importer](../crates/import-typst/src/import.rs) reads the full selected Page and copies drawing commands and resource data. The caller may drop the document before drawing. Each group maps its local frame into its parent, including any clip. Links and tags are counted separately. Unsupported visible features return the physical page and a zero-based frame path. Official output appears only in [comparison tests](../crates/import-typst/tests/import.rs) and the [isolated reference tool](../tools/reference/README.md).

A future reflowable edition needs stable content identifiers and source-to-layout mappings. It cannot be derived reliably from raster output. PDF input, browser layout, reader integration, caching and acceleration each require their own evidence. See the [decision record](decisions/0001-scene.md).

## Phase A evidence

The [isolated tool](../tools/reference/README.md) compares retained Typst pages with an owned text column. Its imports point toward the production crates only. The CPU renderer exposes an optional `render_observed` callback at explicit target, tile and clip-mask requests. A rejected target produces no events. These events exclude allocator overhead, resources, backend scratch space and encoding. The [decision](decisions/0002-phase-a.md) records residual coverage differences, separate RSS measurements and when to reconsider full import.

## CPU snapshots

[PreparedPage](../crates/render-cpu/src/prepare.rs) resolves an immutable drawing list from validated inputs. It owns image pixels and font outlines. [Limits](../crates/render-cpu/src/lib.rs) default to 64 MiB per explicit raster surface and 128 MiB for active surfaces together, subject to the request's own target pixel limit. The working total includes the output, a 304 × 304 RGBA tile at most, mask stack, optional retained view pixels and bounded glyph coverage masks. Source data, prepared commands, other outstanding rasters, PNG buffers and backend internals are excluded. Explicit target, tile and clip-mask allocations are reported through `render_observed`; glyph cache masks are internal and do not emit surface events. Scaled page dimensions and mapped path coordinates must remain within 2²⁴ for integer device origins. See [B1](decisions/0004-prepared.md) for measured tradeoffs.

[Image sampling](decisions/0010-sampling.md) is a placement property. `Item::Image` keeps nearest-neighbor sampling. `Item::SmoothImage` filters the same premultiplied data. Both share the prepared source. Exhaustive matches on the experimental item enum must cover the new variant.

## Local geometry

Each group maps local points to its parent by `(ax + cy + e, bx + dy + f)`. The page scale and tile translation apply last. Groups restore the incoming transform on return. Singular transforms and more than 32 nested groups fail. Clip depth is counted independently. The same nonzero or even-odd rule applies when a curve is painted or used as a mask. Quadratic and cubic segments use absolute local coordinates. Solid strokes have local widths, caps, joins and miter limits. Dashed strokes are outside this subset.

[Geometry tests](../crates/render-cpu/tests/geometry.rs) check the intersection of two transformed clips against hand-computed coordinates, transparent PNG samples after decoding to premultiplied pixels, curved strokes across cells and failure before target allocation.

[Long-page preflight](decisions/0006-long-page.md) builds a request-local bounds index for lists of at least 32 commands and their descendants. It retains paint order and skips disjoint subtrees before mask allocation. Its storage is linear in indexed commands and separate from surface limits.

[Glyph coverage masks](decisions/0012-glyph-cache.md) are keyed by font slot, glyph ID, effective device scale bits and a subpixel phase quantized to 1/16 px from full-page device coordinates. Integer anchors are not part of the key: masks store coverage relative to the quantized origin, so every tile origin and full-page render share the same pixels. A mask is charged its alpha bytes plus 128 bytes of entry metadata; the cache is capped by `min(free, 8 MiB)` where `free` excludes target, tile and mask-stack peaks and any retained view cells. `free == 0` clears the cache and uses direct outline filling. Active clip masks multiply premultiplied glyph coverage before source-over compositing.
