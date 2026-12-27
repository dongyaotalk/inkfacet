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

| Original page | Runs | Glyphs / clusters | UTF-8 bytes | Index charge (B) | Scratch (B) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Chord | 17 | 44 / 44 | 121 | 35,069 | 192 |
| Chapter 1 | 48 | 669 / 669 | 2,022 | 423,963 | 448 |
| Chapter 2 | 87 | 528 / 528 | 1,595 | 468,075 | 448 |
| Chapter 3 | 57 | 581 / 581 | 1,760 | 446,958 | 448 |
| Chapter 4 | 54 | 610 / 610 | 1,852 | 388,559 | 448 |
| Chapter 5 | 11 | 270 / 270 | 813 | 218,030 | 192 |

Keeping text in every scene would impose storage on drawing-only clients. Revisit the side table if measured page workloads exceed its limits or verified reading order requires additional upstream evidence. Callers can drop the index and continue using page import and point anchors. Search, logical-source projection and UI behavior remain separate.
