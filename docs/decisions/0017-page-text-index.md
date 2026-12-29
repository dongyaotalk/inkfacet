# 0017 · Physical page text and glyph clusters

**Status** · Accepted for the experimental Rust importer

## Problem and constraints

A block containing 拱桥 exposes one label at (36, 36) pt. Its two glyphs start 12 pt apart. A single point cannot distinguish them. Dividing the block width by a character count also fails on the Libertinus Serif ligature in `office`, where one glyph covers bytes `1..4`. A reader needs layout evidence after the compiler has been dropped. The CPU renderer needs neither full text nor a new traversal.

## Decision and consequences

Keep an optional [side table](../../crates/import-typst/src/text_index.rs) in the Typst importer. `Document::page_size_pt(n)` reads metadata only. `page_text(n)` and `page_text_with_limits(n, limits)` extract one physical page. Page numbers start at one. The returned `PageText` owns its data and a private identity token allocated lazily on the first index request. Ordinary import and rendering do no indexing. A caller holding several pages must use `validate_next` for each consecutive pair. `same_location` compares two fragment indices within one compilation. A fresh compilation, even of the same input at the same path, has a distinct identity. These checks never establish coverage between markers.

### Interpreting the evidence

| Evidence | Available | Boundary |
| --- | --- | --- |
| Text | `text()` contains shaped item text in physical traversal order. Runs record local and page UTF-8 ranges, item paint ordinal, cluster and glyph slices. | Typst 0.15.1 glyph ranges address a `TextItem`. Its `span` carries separate source metadata. Neither gives Markdown byte offsets. |
| Reading | Within an item retain logical byte order and each glyph's original ordinal. Observe a block, heading or paragraph start as a page-local flow ID. Adjacent style changes share a baseline and touching pens within 0.01 pt. | Reverse or mixed order, inserted groups, placed content and math need separate interpretation. The index makes no global natural-order claim. |
| Boundaries | `next` distinguishes adjacency, observed line change, block transition, possible column return, unknown and end. A downward step over 1 pt in one known flow is line evidence. An upward and rightward jump over 1 pt on each axis suggests a column change. | One synthetic LF separates non-adjacent items. Use the run slices to recover the exact item strings. An LF cannot distinguish a hard break from wrapping. Preserve a terminal hyphen and report uncertainty about its origin. |
| Clusters | A linear sweep after in-place ordering unions overlapping byte ranges and extended graphemes, including a combining sequence across adjacent styles. Touching independent ranges stay separate. Two runs can share a cluster. | Missing glyphs, empty ranges or gaps reduce coverage. `mapped` addresses byte coverage only. An unsupported band has no single quad. Per-glyph evidence remains available. |
| Geometry | Top-left origin, pt, positive Y down. Apply (x offset, negative y offset) to the pen and advance by (x advance, negative y advance), all scaled by font size. Compose parent × group placement × local transform. | Local upper/lower and left/right names survive rotation. A quad follows the advance and font ascender/descender. Space can have a band without ink. |
| Ink | Transform all four corners of the unscaled static glyph bounds after one Y flip. Union the resulting envelopes. | Bounds can include control points and blank areas. Only the renderer resolves actual coverage, clips, alpha and occlusion. Stroked or variable text has no supported ink estimate. Images and vector paths add no text. |
| Labels | The tag stack pairs matching Locations and checks a unique label against the compiled introspector. A paired range records only the text enclosed by those events. | Empty, broken, detached, footnote-marker or split-cluster scopes do not supply a verified range. A start or end alone retains its boundary. An interior page may have neither. Never extrapolate from the nearest anchor. |

Inspect `coverage()` together with each run, cluster and fragment. A valid page can have incomplete evidence. Invalid byte ranges, non-finite or singular geometry, page errors, allocation failure and exceeded limits fail the request. No partial index is returned after a failure.

### Allocation limits

Defaults per page are 32 nested groups (also a hard ceiling), 100,000 frame items, 50,000 runs, 500,000 glyphs, 500,000 clusters, 50,000 tag events, 8 MiB of text including separators, 128 MiB for the index and 8 MiB of scratch. All limits apply together. Growth uses checked arithmetic and fallible reservations. `usage()` gives observed counts and charges. `accounted_bytes()` includes the page value, copied label bytes and the full requested size of each successive text and vector buffer, including replaced buffers. Scratch charges the growing tag stack separately. Sorting is in place. These conservative totals exclude the shared identity allocation, call stack, allocator overhead, compiler, font-library internals, scene and raster. They do not predict RSS.

## Alternatives and evidence

The [tests](../../crates/import-typst/tests/text_index.rs) compare tag points, the page index and original scene commands. Reproduce from the repository root with `cargo test --locked -p inkfacet-import-typst --test text_index -- --nocapture` and `cargo test --locked -p inkfacet-import-typst --lib`. Observed on macOS 15.8.5 x86_64 with Rust 1.100.1 and the locked public fonts on 2026-12-27.

- A 420 × 595 pt page with 36 pt margins and 12 pt InkFacet Chapter produced a group containing Start(left), a child with 拱桥, 测量 and 弦长, then the matching End. The note's events enclosed the superscript 1. Its body appeared later in a group with a logical parent, before Start(right) at x = 216.96 pt. A 45-line block had Start(long) on page 1 and only End(long) on page 2. Reusing the name or text in another compilation failed identity validation.
- For an additional local experiment, the [bridge fixture](../../examples/edition/bridge.md) was emitted with the same theme and one/two-column profiles as the [bridge tests](../../crates/content/tests/bridge.rs). Indexing the five and four physical pages found paired `p-question` in both. Single-column `p-triangle` had a missing end on page 1 and missing start on page 2. Two columns kept it together. The per-page index charge ranged from 215,547 to 535,226 bytes over those nine pages.
- Comparing the separately imported scene before and after extraction gave identical RGBA bytes at 1.25 and 2 px/pt on all six original pages and the nested transform test. The maximum per-axis baseline difference was 0.0000305 pt. Isolated glyph tests retained the original commands and transforms, removed other objects and measured the nonzero alpha bounds. For 圆, 测, two radicals and a rotated A the maximum absolute edge errors were 0.7676 and 0.7968 device pixels respectively. A space had no painted pixels at either scale. These are object-level consistency tests. Independent Typst reference checks remain separate.

These measurements predate the additional equation evidence described below.

| Original page | Runs | Glyphs / clusters | UTF-8 bytes | Index charge (B) | Scratch (B) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Chord | 17 | 44 / 44 | 121 | 35,069 | 192 |
| Chapter 1 | 48 | 669 / 669 | 2,022 | 423,963 | 448 |
| Chapter 2 | 87 | 528 / 528 | 1,595 | 468,075 | 448 |
| Chapter 3 | 57 | 581 / 581 | 1,760 | 446,958 | 448 |
| Chapter 4 | 54 | 610 / 610 | 1,852 | 388,559 | 448 |
| Chapter 5 | 11 | 270 / 270 | 813 | 218,030 | 192 |

Keeping text in every scene would impose storage on drawing-only clients. Revisit the side table if measured page workloads exceed its limits or verified reading order requires additional upstream evidence. Callers can drop the index and continue using page import and point anchors. The query layer below consumes the index. The viewer owns interaction and display.

## Reader queries and verified projection

### Find, select and copy

[Page queries](../../crates/import-typst/src/text_query.rs) use physical-page UTF-8 offsets. Literal matching is case sensitive, left to right and non-overlapping, with no normalization or trimming. An empty query has no hits. Spaces are searchable. A match can cross adjacent styles. A line change also needs contiguous glyph offsets in the same non-detached Typst span, below saturation. With no known flow, a soft wrap also requires consecutive paint ordinals and a return to the left. Discard only that synthetic separator while matching. Break the chain at unknown transitions, hyphenation candidates, columns, separate blocks and page boundaries. Direction, clipping and incomplete mappings can leave gaps. Check `coverage_gap` even on a batch with hits.

A `SearchMatch` retains the original page byte envelope, including any intervening soft separators. Its selection contains the text to copy and page fragments with cluster and page ranges. Check `belongs_to` before displaying on a new page. `fragments` rejects invalid UTF-8 or partial extended graphemes. A match for `fi` inside `office` has bytes `2..4` and expands to the whole `ffi` glyph at `1..4` with `ExpandedToCluster`. A space keeps its advance. Touching bands with the same direction merge. Distinct lines and disjoint bands retain separate quads. Copy omits proven soft wraps and separates other supported line and block changes with LF. Unknown transitions across selected clusters return `Unavailable`.

Point tests invert the local axes, including top and left edges and excluding bottom and right. A blank point returns no hit. Overlapping hits report ambiguity. Rectangle selection requires finite coordinates and positive intersection area on all separating axes. Endpoints are inclusive, can be reversed and must belong to the same page and layout. These queries use selection geometry. They do not test opacity or occlusion.

### Work and result bounds

`Document::search` indexes one page at a time in physical order. Use the same text and the returned `resume` cursor for the next batch. Page queries resume through `PageText::search_from`. Reusing a cursor with a different query, mode, page or layout fails. Preserve batch order for forward and backward navigation. Cancellation is cooperative between pages, groups of runs and candidate hits. Retry a cancelled batch from its input cursor. An index build already in progress can finish before cancellation is observed.

Default limits are 4,096 query bytes, 64 pages, 16 MiB of scanned page text, 512 hits, 4,096 fragments and 1 MiB of returned payload per operation. Scan charges whole pages, including a page being resumed. Projection also charges logical text and bounds the label by the query limit. Result bytes count copied text plus match and fragment record sizes. Allocation overhead, spare capacity, temporary run strings and wrap offsets are outside this payload budget. The page index has its own limits. A resume cursor signals truncation, including when the first page or result cannot fit. Increase that budget before retrying an empty truncated batch. Invalid input, cancellation and selection budget failures return errors.

### Logical anchors

1. Persist the resource and logical revision with the bookmark. `Bookmark::from_range` captures the exact nonempty UTF-8 slice and up to 24 characters on each side. The older quote constructor still chooses the first occurrence. `resolve_strict` checks the same stable node. An unchanged revision requires the saved quote and contexts at the original range. After edits, compare all occurrences including overlaps by matching prefix and suffix length, without a bonus for the old offset. A tie is `Ambiguous`. A missing node or quote is `Missing`.
2. For a controlled print edition use `emit_typst_indexed`. It writes escaped native `math.equation` alternatives for inline math. The ordinary emitter remains available. The host supplies a unique resource and revision pair to `Document::with_revision` before obtaining pages. Keys are assertions by the host. The independent compilation identity rejects mixed snapshots even if both keys are identical.
3. Convert `logical_text` into a `Passage` with plain text, link display text and atomic math ranges. Supply consecutive pages containing both label boundaries. Projection checks the paired location and the full ordered text, including all intermediate pages. It requires exact plain bytes and matching enclosed alternatives. The name `r 减 h` corresponds to three math runs. Only its entire range maps. The returned bands cover shaped text, with no inferred area for fraction bars or other vector decorations. Missing tags, interleaved material, rewritten whitespace or unsupported geometry can make a passage unavailable. Keep element-level point anchors separate.

### Explicit local reading locations

`LayoutNode.parts` records the ordered logical spans of a paragraph or note (and one span for other nodes) so callers do not reconstruct logical text from page evidence. `LayoutMap::logical_text(node_id)` returns that exact text, and `Bookmark::from_layout_range(layout, node_id, range)` validates a nonempty UTF-8 range against it; image-table captions and parts still belong to one `Figure` node and create no part anchors. The desktop viewer's [`location.rs`](../../examples/viewer/src/location.rs) uses these content APIs with the live physical selection: capture requires one page, one complete cluster range, matching copied text and a candidate range whose `Passage::project` result exactly matches the selected page bytes, cluster range and quads. This verified back-projection avoids page numbers, coordinates and first-substring matches. Resolution checks the saved resource identity first, then uses `Bookmark::resolve_strict`'s same-revision or uniquely edited candidate and requires exact projection on the active layout; failures report a reason and return no jump geometry.

The local record is a bounded versioned JSON file (at most 64 KiB) carrying resource/revision identities, node ID, UTF-8 half-open range, quote and bounded context, never page geometry, directory paths or logs. Exclusive creation refuses existing paths and symlinks; loading checks regular-file identity and strict JSON fields. Files are exported or loaded only by an explicit user action, and the UI warns that excerpt/context may contain sensitive text. The identity derivation is by the host from the validated layout/content (local editions use a layout-independent structure/content digest; the fixed bridge uses its fixed keys); it is not a claim of synchronization with an external reader or an EPUB reader. Captions/image tables are unsupported whole-group anchors, inline formulas only map as whole atomic names, and text in raster images is never inferred.

### Regression evidence

Run `cargo test --locked -p inkfacet-content --test text_locations -- --nocapture` and the importer tests above. With the locked fonts on Intel macOS 15.8.5 the [content tests](../../crates/content/tests/text_locations.rs) recovered the second quote at `30..45`, then `54..69` after insertion while the old range still matched. A 6,435-byte paragraph mapped across three pages in 75 bands. The bridge kept its labels, five single-column and four double-column pages and identical RGBA at both scales. Changing one character of the second quote changed 140 and 282 pixels at 1.25 and 2 px/pt. All differences lay inside its projected band. The adjacent character and blank corner had zero differences.

The importer tests round the full target once, intersect floor/ceil band edges with that grid, and compare local renders with full-page crops. Independent original commands for 圆 on the chord page produced 443 and 985 covered pixels, and 木 on chapter page four produced 71 and 158. Their adjacent and corner crops contained no isolated glyph ink. The index now charges native equation records and copied alternatives, with the additional open-tag state charged to scratch. On those two pages the index charged 35,157 and 388,887 bytes respectively.
