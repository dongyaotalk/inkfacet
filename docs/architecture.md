# Architecture

A page knows where ink belongs. A renderer decides how to draw that ink at a requested scale. Reflow belongs to a layout engine upstream.

```text
render    Typst World → PagedDocument → physical page → importer ┐
demo      hand-positioned objects ──────────────────────────────┴─► PageScene
CPU       PageScene → PreparedPage → whole page, region or Session/View → Raster → PNG
content   restricted Chinese source → explicit-ID document tree ─┬─► print Typst → importer → PageScene
                                                                └─► semantic HTML + LayoutMap → Bookmark
Later     reader integration → viewport anchoring and interaction
```

| Directory | Owns | Keep outside |
| --- | --- | --- |
| [scene](../crates/scene/src/lib.rs) | Geometry, paint order, typed resource slots, target checks and errors | Backends, UI frameworks and document compiler types |
| [render-cpu](../crates/render-cpu/src/lib.rs) | Path conversion, clipping, static outlines, image sampling, raster pixels, PNG bytes, cooperative cancellation and generation-guarded reader sessions | File access, shaping, fallback fonts and layout |
| [import-typst](../crates/import-typst/src/lib.rs) | Local project policy, compilation, diagnostics, physical page selection and scene conversion | Rasterization and external exporters |
| [content](../crates/content/src/lib.rs) | Restricted Chinese document tree with explicit `ContentId`s, UTF-8 `SourceSpan`s, `Theme` and `LayoutProfile`, print-Typst and semantic-HTML emitters, `LayoutMap` and `Bookmark` locators | Rasterization, Typst compiler/page types, browser layout, viewport positioning and template engines |
| [cli](../crates/cli/src/main.rs) | Command selection, an optional built-in scene, arguments, exit status, edition assets, streaming PNG output and file publication | Backend-specific rendering behavior |

## Invariants

Coordinates are points from the top left, positive Y down. A positioned glyph references one font table entry and a font-local glyph ID. Its baseline is already positioned in the local group, or in page space at the root. The renderer flips the outline's Y axis once. The demo includes spaces and advances the pen upstream. A successfully drawn empty glyph is accepted only when the face maps U+0020 to that valid nonzero ID. Missing glyphs, invalid font resources and unsupported face formats have separate errors. To avoid silently changing visible glyphs, the prototype rejects entire faces advertising variable, color, SVG or embedded bitmap tables, even if a particular outline could be drawn. The demo's simple character mapping is only appropriate for its fixed repertoire.

The background and shape colors are straight sRGB RGBA. Image resources and render buffers use tightly packed premultiplied RGBA8. Alpha is unpremultiplied once by PNG encoding. Commands run in order. Child clips intersect ancestor coverage and expire on return. At most eight clip levels are supported. Positioned glyphs use a dedicated command; upright glyphs under a positive scale-translate transform and with a pixel bounding box of at most 128 px per side may draw from the bounded coverage-mask cache. Rotated, sheared, mirrored and oversized glyphs fall back to exact outline filling.

Each positive scaled dimension is rounded once with a minimum of one pixel. A region is a nonempty half-open rectangle in full-page device pixels. Only the selected target counts against `max_pixels`. The [fixed grid](decisions/0003-grid.md) subtracts each cell origin after scaling and copies only the requested intersection. Tile and mask memory is separate from the target.

The [CLI](decisions/0008-phase-c.md) streams straight RGBA rows into a temporary PNG file. The library also supports returning encoded bytes in memory. The CLI checks live raster surfaces and PNG buffers at separate stages.

The [content crate](../crates/content/src/lib.rs) requires an author-supplied, unique `ContentId` for every section, paragraph, note, figure and formula; identity is never derived from order or a text hash. `SourceSpan` values are exact half-open UTF-8 byte ranges in the original source, and references may target only section IDs in the same document. Author strings, labels, image paths and formula fallbacks are validated before emission and escaped separately for Typst string literals/content functions and for HTML text, attributes and CSS strings, so input cannot inject target syntax. `LayoutMap` records content nodes and edition anchors, not pixels; a `Bookmark` stores a content ID, an intra-element byte range and bounded local context, and resolution reports `Ambiguous` rather than silently choosing the first matching sentence. Callers that need physical placement attach pure-data `PageLocation` values (one-based physical page and top-left page-space point in pt) through `LayoutMap::with_page_locations` or `attach_page_locations`; `import-typst::Document::label_positions()` supplies those values without exposing Typst types, and Web nodes keep `page_location = None`.

## Typst boundary

[Compilation policy](decisions/0007-typst.md) defines the project root, explicit font set, fixed date and input limits.

The [page importer](../crates/import-typst/src/import.rs) reads the full selected Page and copies drawing commands and resource data. The caller may drop the document before drawing. Each group maps its local frame into its parent, including any clip. Links and tags are counted separately. Unsupported visible features return the physical page and a zero-based frame path. Official output appears only in [comparison tests](../crates/import-typst/tests/import.rs) and the [isolated reference tool](../tools/reference/README.md).

## Content editions

The [content crate](../crates/content/src/lib.rs) owns the restricted Chinese source model and produces two editions from the same explicit-ID document tree. It parses sections, paragraphs, notes, controlled relative image paths, restricted ASCII formulas with accessible text and intra-document section references; every element keeps its exact source byte span. Paragraphs and notes may also contain explicit `$...$` inline math lowered to owned, bounded `FormulaExpr` values. Inline math keeps its trimmed source, exact delimiter-inclusive UTF-8 span, validated AST and accessible name without requiring a separate global `ContentId`; escaped `\$`, ordinary currency text, references with `$` labels, malformed delimiters and double-dollar blocks follow the rules in [0016](decisions/0016-inline-math.md). `Theme` carries typography and colours, while `LayoutProfile` separates print sheets (one or two columns) from a Web viewport, and invalid configuration fails before emission.

[`emit_typst`](../crates/content/src/typst_emit.rs) produces print Typst with footnotes, figures, links and native math. [`emit_html`](../crates/content/src/html_emit.rs) produces semantic HTML with `<details>` notes, image alternatives and MathML. Block formulas keep `display="block"` with a visible readable fallback; inline formulas emit `$math$` without inner padding in Typst and `<math display="inline" aria-label="...">` in HTML, with CSS using the theme formula family at `1em` and attribute-escaped accessible names. Both derive output only from the AST and escape author text for each target. An HTML section keeps its author ID. Its `aria-labelledby` points to `_if_heading_` followed by that ID. Author IDs must start with an ASCII letter, so generated headings cannot shadow link targets or [bookmark anchors](../crates/content/src/locator.rs).

The [edition CLI](../crates/cli/src/edition.rs) reads each distinct relative image path once, validates the PNG through the final chunk and uses the same snapshot for Typst staging and Base64 encoding. It rejects symlinks and paths escaping the source directory, enforces the shared input and resource budgets before compilation, and builds in a temporary directory removed on exit. The library keeps `emit_html` for relative paths. `emit_html_with_pngs` requires an `ImagePath` to `EmbeddedPng` map, fixes the MIME prefix and checks the final UTF-8 byte count while writing. Missing entries fail. Each occurrence of an image contributes its full Base64 payload to the 128 MiB HTML cap. Decoding and file access stay in the CLI.

[Publication](../crates/cli/src/output.rs) retains open handles to the two synced temporary files. Separate hard links protect existing destinations. A failed second link triggers a best-effort identity check and rollback of the first. Check and unlink are separate operations. See [0015](decisions/0015-edition-delivery.md) for budgets, error reporting and crash limits.

The [formula parser](../crates/content/src/formula.rs) limits each trimmed ASCII expression to 16 KiB, 1,024 nodes and 32 root-to-leaf edges. It checks descent before recursion and propagates actual subtree height when constructing nodes, including left folds. Block and inline math share this parser, its validation walk and its budgets. Inline accessible names use normalized restricted syntax for simple leaves/scripts and an AST-derived Chinese reading for complex expressions; [`locator.rs`](../crates/content/src/locator.rs) projects text, reference labels and those accessible names in order into a paragraph or note's logical text so bookmarks remain content-level. Both emitters validate the public document before generating output. They check global ID uniqueness, section references and inline accessible names/sources/trees, then use a bounded iterative walk for each formula, checking token grammar, total leaf bytes, script slots, node count and depth. Invalid trees return `EditionError::InvalidDocument` with the failing source span.

Both targets use the same operand rules for precedence, associativity, signs and script bases. Explicit parentheses stay visible. Braces are transparent to these rules. Division uses a structural fraction, so `a / {b + c}` puts the entire sum in the denominator. See the [M1 decision record](decisions/0013-m1-editions.md) for the limits, examples and print checks.

PDF input, browser layout, reader integration, caching and acceleration each require their own evidence. See the [decision record](decisions/0001-scene.md).

## Phase A evidence

The [isolated tool](../tools/reference/README.md) compares retained Typst pages with an owned text column. Its imports point toward the production crates only. The CPU renderer exposes an optional `render_observed` callback at explicit target, tile and clip-mask requests. A rejected target produces no events. These events exclude allocator overhead, resources, backend scratch space and encoding. The [decision](decisions/0002-phase-a.md) records residual coverage differences, separate RSS measurements and when to reconsider full import.

## CPU snapshots

[PreparedPage](../crates/render-cpu/src/prepare.rs) resolves an immutable drawing list from validated inputs. It owns image pixels and font outlines. [Limits](../crates/render-cpu/src/lib.rs) default to 64 MiB per explicit raster surface and 128 MiB for active surfaces together, subject to the request's own target pixel limit. The working total includes the output, a 304 × 304 RGBA tile at most, mask stack, optional retained view pixels and bounded glyph coverage masks. Source data, prepared commands, other outstanding rasters, PNG buffers and backend internals are excluded. Explicit target, tile and clip-mask allocations are reported through `render_observed`; glyph cache masks are internal and do not emit surface events. Scaled page dimensions and mapped path coordinates must remain within 2²⁴ for integer device origins. CLI flags bound different scopes: `--max-input-bytes` covers the Markdown source, distinct referenced PNGs and added fonts, `--max-resource-bytes` covers decoded image RGBA by distinct path and imported page resources, and `--max-pixels`/`--max-work-bytes` feed the render and PNG-encoding checks. Compiler/parser memory, HTML/Base64 buffers and allocator overhead remain separate. See [B1](decisions/0004-prepared.md) for measured tradeoffs.

[Image sampling](decisions/0010-sampling.md) is a placement property. `Item::Image` keeps nearest-neighbor sampling. `Item::SmoothImage` filters the same premultiplied data. Both share the prepared source. Exhaustive matches on the experimental item enum must cover the new variant.

## Reader sessions and cancellation

`inkfacet_scene::Error::Cancelled` (`"render cancelled"`) is returned by cooperative cancellation. `CancelToken` is a lock-free cloneable `Arc<AtomicBool>`; optional cancellation is checked after full preflight and before `View::trim`, the `Target` observation and allocation. A pre-cancelled request emits no `Surface` events and leaves any existing view untouched. In the 256 px grid loop the token is checked at each cell boundary and again after the `Surface::Tile` observation before allocating the tile; completed tiles are copied and retained whole, so cancelling mid-render stops remaining tiles while keeping already-retained same-scale cells consistent and within `Limits`. See [0014](decisions/0014-reader-session.md).

[`Session`](../crates/render-cpu/src/session.rs) borrows one `PreparedPage` and owns a bounded `View` and the last committed `ActiveFrame` metadata. Each session numbers its own generations. `next_ticket()` cancels the previous token, advances the generation and allocates a fresh cancellation flag. The session, its `Ticket` clones and each resulting `Frame` share that flag. `Arc::ptr_eq` identifies the request even when two sessions share a page, generation and viewport.

Rendering checks the ticket's generation, flag identity and cancellation state before touching the view. A stale, foreign or cancelled ticket returns `Error::Cancelled` without evicting tiles or emitting `Surface` events. `commit` rechecks the ticket and verifies the frame's generation and flag identity before updating `ActiveFrame`. Rejection preserves the previous metadata. The caller owns the frame pixels. The identity check adds no pixel copies, threads, locks, dependencies or unsafe code.

## Local geometry

Each group maps local points to its parent by `(ax + cy + e, bx + dy + f)`. The page scale and tile translation apply last. Groups restore the incoming transform on return. Singular transforms and more than 32 nested groups fail. Clip depth is counted independently. The same nonzero or even-odd rule applies when a curve is painted or used as a mask. Quadratic and cubic segments use absolute local coordinates. Solid strokes have local widths, caps, joins and miter limits. Dashed strokes are outside this subset.

[Geometry tests](../crates/render-cpu/tests/geometry.rs) check the intersection of two transformed clips against hand-computed coordinates, transparent PNG samples after decoding to premultiplied pixels, curved strokes across cells and failure before target allocation.

[Long-page preflight](decisions/0006-long-page.md) builds a request-local bounds index for lists of at least 32 commands and their descendants. It retains paint order and skips disjoint subtrees before mask allocation. Its storage is linear in indexed commands and separate from surface limits.

[Glyph coverage masks](decisions/0012-glyph-cache.md) are keyed by font slot, glyph ID, effective device scale bits and a subpixel phase quantized to 1/16 px from full-page device coordinates. Integer anchors are not part of the key: masks store coverage relative to the quantized origin, so every tile origin and full-page render share the same pixels. A mask is charged its alpha bytes plus 128 bytes of entry metadata; the cache is capped by `min(free, 8 MiB)` where `free` excludes target, tile and mask-stack peaks and any retained view cells. `free == 0` clears the cache and uses direct outline filling. Active clip masks multiply premultiplied glyph coverage before source-over compositing.
