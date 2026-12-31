# Viewer example · Owning a bounded page loop

**Status** · Accepted for the isolated [terminal and desktop example](../../examples/viewer/README.md)

## Problem and constraints

[Reader sessions](0014-reader-session.md) reject stale or foreign tickets and frames within the renderer. The receiver has another decision after commit. A frame committed for page 1 can arrive after a new session has started on page 2. Both may have generation 1. A barrier after commit reproduced acceptance of the wrong page with a generation-only comparison. Two separate workers sharing the same open project can also start with an identical request sequence.

A sample client should make these boundaries visible without changing rendering, spawning a thread per frame, requiring a window toolkit in a terminal build or publishing a new API. Only public Rust entry points and trusted local fixtures are used.

## Alternatives and evidence

A direct call requires little coordination and suits a synchronous export. It occupies the caller through compilation and drawing. A worker with a FIFO would keep stale requests alive behind a slow compilation. We use a single worker with replaceable pending and completed slots. Request replacement can cancel an active render while compilation, import and preparation are interruptible only at the host's boundaries.

Local observation on 2026-12-27, macOS 15.8.5 x86_64, Intel i7-8700B, Rust 1.100.1, unoptimized test profile. The example used the public API at base `2404264`. From the repository root run the following commands after building the example.

```sh
export CARGO_TARGET_DIR="$PWD/target/viewer"
V=examples/viewer/Cargo.toml
cargo test --manifest-path "$V" --locked compare_direct_and_queued -- --nocapture --test-threads=1
cargo test --manifest-path "$V" --locked -- --nocapture
cargo run --manifest-path "$V" --locked -- --headless
/usr/bin/time -l "$CARGO_TARGET_DIR/debug/inkfacet-viewer" --headless
```

Both paths used chapter page 4, 2 px/pt, device origin (200, 200), a 256 × 256 target and 2 MiB view capacity. Each took a first sample, ten warm-ups and 100 sequential timed draws. The test compares premultiplied bytes outside each timed interval. The queued interval spans submission through consumer receipt. The median averages the middle pair and P95 is the 95th sorted value.

| Path | Warm median | Warm P95 |
|---|---:|---:|
| Direct session | 334.342 µs | 353.936 µs |
| Worker round trip | 316.191 µs | 349.635 µs |

Direct compilation and preparation took 173.414 ms and its first draw took 64.861 ms. The worker's first reply including compilation took 103.164 ms after the direct case in the same process. Shared warm state, scheduling and test order prevent a cold-start or speed ranking. The worker reported 111 deliveries, peak output 262,144 bytes and peak retained tiles 1,364,224 bytes. A separate process running the default chapter from page 1 reported 338.669 ms to first receipt, 10 deliveries, peak output 1,048,576 bytes and maximum RSS 26,812,416 bytes. No window upload or presentation was measured.

- Across the five chapter pages and the chord diagram at 1.25 and 2 px/pt, four off-grid windows per page and scale matched 27,018,760 bytes of full-page output with zero differences. These are internal consistency checks. Independent Typst fixtures remain separate.
- Pausing the first request just before or just after ticket registration and submitting six replacements yielded five pending replacements, one cancellation, one discarded reply and one delivery in each case. Peak active, pending and completed counts were one each. No obsolete result reached the consumer.
- Tests also cover a committed late frame on page change and reopening, a stale error, a full reply slot at close, two hosts with the same project and the same first request, foreign renderer tickets, alpha conversion, invalid pages and one pixel below the required budget.

## Decision and consequences

Keep the example in its own unpublished workspace. Its dependencies point inward to the production crates. Changes to path dependencies can require rechecking the example lockfile. The [workflow](../../.github/workflows/viewer.yml) checks the [example policy](../../examples/viewer/deny.toml) against the root policy. The only additional permission covers ISC for [libloading 0.8.9](../../THIRD_PARTY.md).

The worker scopes a session inside its prepared page and the page inside its document. The caller owns the input and layout revision counters. A fresh open gets a distinct identity even for the same path. The mailbox checks a complete key at registration, publication and receipt. It holds no lock across rendering. The ready slot contains an owned image or an error. Receiver-held buffers have independent lifetimes.

Reconsider the approach if an application needs multiple simultaneous visible pages, if worker shutdown must preempt compilation, or if measured interaction costs exceed its budget. Such changes need evidence for the new memory and cancellation contract. The direct call remains available. Removing the example, its workflow and related documentation leaves both production and reference builds unchanged.

## Optional desktop presentation

A terminal probe can test cancellation and bitwise equality. To exercise pointer coordinates, real display density, repaint scheduling and texture replacement we also need a native surface. Select eframe 0.38.1 with egui via its re-export, Glow and X11, without default features. This supplies window events and a texture presenter with no extra document rendering backend. A wgpu presenter would require a separate compatibility and resource study. Revisit the choice for a host without OpenGL or when measured texture transfer dominates. We have no head-to-head backend measurement.

The UI processes page, sample, pan and zoom changes before polling. Completed work triggers a wake outside the worker lock. The blocking terminal receiver and nonblocking UI use the same complete-key check. A new page clears the request, handle and hit coordinates. The first reply can establish dimensions for a new centered or fitted crop. Only a current reply with matching clipped bounds reaches the texture adapter.

One job can be active with one replaceable pending key. The worker hands off one owned raster through the ready slot. The UI consumes and drops it before polling again. Each page raster and ColorImage is bounded at 32 MiB. The UI submits at most one page image per repaint and holds one page handle, reusing it at the same dimensions. A changed size releases the old handle before loading another. Backend deletion can lag until the paint pass finishes. Driver storage, fonts, transient upload buffers, compilation, prepared scenes and allocator overhead are outside these per-image limits. Shutdown invalidates slots and joins the worker. An ongoing compile or import can delay exit.

## Desktop evidence on 2026-12-27

Local macOS 15.8.5 x86_64, Intel i7-8700B, 8 GB RAM, Intel UHD Graphics 630, DPR 2, Glow with a reported maximum edge of 16,384 px, Rust 1.100.1. The baseline at `ae11dd6` delivered ten terminal views. It had a blocking receiver and no native presenter. The new polling tests cover a queued old page and an identical physical region at a different DPR.

### Native window

The [viewer commands](../../examples/viewer/README.md) use the repository's original fonts and samples. For native automation the test runner put the same executable (verified by `cmp`) in a temporary macOS application bundle. No bundle or installer ships here.

- With a missing local entry the debug window showed an error. Selecting the chapter recovered. The first inspection found missing micro signs in diagnostics. The panel now prints milliseconds using ASCII and has a regression assertion.
- In the release window, three successive right arrows reached 4/5. At 125% the Chinese text, radical over the mean squared residuals, summation limits and page-four footer were legible. Dragging and double-clicking at the formula enlarged it to 200%. Fast down/up/down scrolling moved the crop. Fit width followed a resize from 1760 to 1366 device pixels of paper width. Reset returned to 100%. Prev and Next showed pages 3 and 4.
- The separate chord sample showed 1/1 with navigation disabled. Double-clicking its orange PNG center mark at 125% kept it under the pointer at 200%. A minimized and raised window retained the reset diagram and accepted switching back to the lesson and turning a page. Geometry tests bound anchor drift to one device pixel at DPR 1, 1.25 and 2, including a fractional zoom and margins.
- The interactive process recorded 73 uploads, 4 pending replacements, 14 cancellation signals, 56 dropped replies and 94 successful receipts, including geometry discovery. Counters can overlap. Maximum RSS was 139,120,640 bytes. Closing released the handle, joined the worker and exited successfully. macOS also logged an IMK wake-up diagnostic on exit. No other physical DPR, display transition, operating system, GPU or touch device was exercised interactively.

### Paired timings

Run the two release measurement commands in the [viewer guide](../../examples/viewer/README.md) under `/usr/bin/time -l`, terminal then window, five times. Both modes use the same desktop-enabled binary, chapter page 4, 2 device px/pt, origins (112, 152) and (113, 152) alternating, 512 × 512 px, 2 MiB cache. Each process made a first request, ten warm-ups and 100 timed requests. All ten processes delivered 111 frames with the same raster fingerprint `ff298d5965c5edca` and zero replacements, cancellations or dropped replies. Each window submitted exactly 111 images. An earlier run exposed a final repaint after close. The measurement loop now stops issuing requests at completion.

The first pair's 100 warm observations follow in milliseconds. The median averages sorted values 50 and 51. P95 uses value 95. Total includes wake and delivery time. It ends when the terminal receives the frame or egui accepts the texture update. Pixel fingerprinting follows timing. There is no scan-out timestamp.

| Stage | Terminal median | Terminal P95 | Window median | Window P95 |
|---|---:|---:|---:|---:|
| Submission to worker | 0.0259 | 0.0694 | 0.0547 | 1.0480 |
| Worker preparation | 0.0012 | 0.0033 | 0.0032 | 0.0074 |
| CPU draw and commit | 2.4087 | 4.8653 | 3.7228 | 6.7370 |
| Premultiplied copy | — | — | 1.5984 | 2.7636 |
| Texture submission | — | — | 0.0142 | 0.0384 |
| Total | 2.4744 | 5.4967 | 21.0174 | 50.1811 |

Across five process starts, first request median/P95 was 184.614/335.846 ms for the terminal and 229.225/403.947 ms for the window. Native launch through first submission was 1.331/1.815 s. With five observations the nearest-rank P95 is the maximum. Peak RSS across the runs was 19,271,680 and 82,255,872 bytes respectively. The largest raster was 1,048,576 bytes, with one same-sized color copy for presentation and up to 2,074,368 bytes retained in the CPU view. Timing depends on host load, cache state and event scheduling.

A separate burst test paused before and after ticket registration. In each case six superseding requests produced five pending replacements, one cancellation, one discarded reply and one delivery. Active, pending and ready counts peaked at one each. The UI test consumes egui texture deltas to verify no upload for hover or diagnostics, and release of the old handle on page change. Premultiplied half-red, transparent black and low-alpha edge bytes are checked directly, including blending over black and white.

## Text interaction

Adding a second renderer or reconstructing glyph advances in the host would
separate visual and text coordinates. Instead, the optional desktop host
shares the existing worker and gives text its own latest/pending/completed
slots. The compiled document owns a five-page LRU bounded to 2 MiB of
accounted index storage. A request is accepted only after presentation of
a matching physical page, keyed by worker, project identity, revisions,
physical page and a monotonically increasing serial. A completed query is
checked both at publication and consumption; replacing the same literal is
still a new query. A barrier after text calculation reproduces late results.
The active query checks cancellation between each page index and query; a
single bounded importer call is not interruptible by the host.

Selections and diagnostics use the public importer evidence only. Physical
quads, not character widths, project through the same outward-rounded
viewport mapping as the raster. The page texture is clipped before drawing
the overlay; point hits apply the inverse mapping. At pan offset
(-73.25, -114.75), naive page-unit coordinates showed 70.5 device pixels
of error; corrected 125%/200% tests at simulated DPR 1/2 report 0 pixels.
Interacting with text does not submit another CPU raster or page texture.
Search results are bounded and disclose incomplete mapping and truncation.
The host does not promise exact reconstruction of unsupported geometry,
OCR, editable text, or logical positions across document revisions.

Initial native-window observation on an Intel Mac (macOS 15.8.5, DPR 2):
Pinyin composition of `banjing` showed underlined preedit; Space committed
“半径” and found 13 verified matches on five pages with partial coverage.
At 125%, the first match lay over the title; at 200%, backward wrap
navigated to the fifth page's last match. Dragging that pair enabled
the explicit Copy button. The first Copy attempt did not change the
system clipboard: the previous eframe feature set omitted its clipboard
backend, retaining text only inside the application. The maintainer
expanded the claimed implementation task to enable the pinned eframe
clipboard feature and audit the additional cross-platform dependencies.
The BSL-1.0 approval is narrowly scoped to two exact Windows clipboard
dependencies in the isolated viewer; the root dependency policy is
unchanged. The CI guard verifies each approved exception exactly once
and byte-compares the remainder against the root policy.

The locked clipboard-enabled viewer's unoptimized test run (Intel Mac
under substantial concurrent system load) passed all 23 tests. The
chapter page-four phrase “木工在样板上” was found once; reverse endpoint,
single-character, rectangle and empty-corner selections use the public API.
A later query on “测量手记” hit all five pages. The controlled Unicode
test preserves ligatures and spaces, rejects a partial combining grapheme,
and reports truncation at the 128-hit budget. The texture-delta test
selects a real cluster, enables geometry and performs additional repaints
without increasing the page upload count.

| Public fixture | First index + search | Repeat query | Retained index bytes | Cumulative index builds |
|---|---:|---:|---:|---:|
| chapter, 5 pages | 1694.343 ms | 0.228 ms | 1,948,225 | 5 |
| chord, 1 page | 18.277 ms | 0.027 ms | 35,157 | 1 |

These single-run observations include on-demand index creation, not
compilation or scan-out time. They are resource/correctness diagnostics,
not an optimized latency target. The cache remains bounded and reused
for the repeat query; large documents can evict pages.

After enabling and auditing the system clipboard backend, the rebuilt
locked desktop window rendered page 1 at DPR 2 and 125% (1042 × 1259
device pixels). The operator selected the public lesson title's “半径”
and explicitly clicked Copy. The system pasteboard change count increased
exactly once and the resulting string matched both characters exactly.
No prior clipboard content was inspected or altered before the authorized
copy. This copy check used the new unoptimized build; the earlier
release window supplied the actual Pinyin and two-zoom observations.

Closing that same window exited normally: its final status reported
one page texture upload, two raster deliveries (including initial geometry
discovery), released page handle and joined worker; there were no raster or
text discards in this selection-only interaction. This confirms the real
selection/copy did not upload another page texture in this run.

The final clipboard-enabled optimized binary also launched through
`cargo run --release --locked --manifest-path examples/viewer/Cargo.toml --features desktop`
(using an isolated native bundle runner for macOS). With the repaired
light search toolbar, real Pinyin input again found the 13 “半径” hits,
the 125% title highlight aligned, and at 200% backward wrap reached
the final hit on page five. Clicking a single character enabled Copy;
clicking blank paper reported “No text here” and disabled Copy.
The authorized clipboard check was not repeated. The window normally
closed, released its page handle and joined the worker; five deliveries
and three texture uploads included zooming and page navigation. The
bundled subset fonts do not cover arbitrary IME candidate glyphs:
the page-four exact-phrase and cluster evidence are verified by the
public-document tests; the native IME demonstration uses the verified
short phrase above. No native Windows/Linux UI run is claimed.

## Bridge edition showcase on 2026-12-27

The desktop example also owns a fixed integration demonstration for the bundled, image-free [bridge lesson](../../examples/edition/bridge.md). It embeds the source with `include_str!` and parses it once through `inkfacet-content`, using the explicit `InkFacet Chapter` family from `examples/chapter`. The fixture is checked as six sections, 35 author IDs, 18 inline formulas, five display formulas and no figures. There is no Markdown file picker, asset resolver or image path in this entry point; the original `.typ` chapter and chord projects remain unchanged and `inkfacet edition --book-dir` remains the CLI route for trusted restricted Markdown with images.

Print layout is compiled only on an explicit one-column/two-column change, producing five or four physical pages. Generated Typst is written to a private temporary directory created with a unique component and exclusive file creation; the shared generated handle removes only files whose identity still matches before attempting to remove its empty directory. A layout change replaces the previous prepared document, and the UI clears the old texture handle, text index, page number, coordinates and highlight before installing the new project. A content-level bookmark keeps its verified byte range and bounded context, resolves strictly against the new layout and projects through numbered labels and logical plain/atomic fragments into page-space quads. The default quote is `p-triangle` “把半径记成 r”; it resolves to two fragments in both layouts with different real geometry (one column page 1 at `(192.0, 494.2)` pt; two columns page 1 at `(241.0, 416.4)` pt). A missing node/quote, tied context, stale revision or partial atomic formula returns an explicit error and never falls back to the first similar sentence. Tests cover a second occurrence in the same paragraph, insertion before the paragraph, stale/missing ranges, tied ambiguity, and whole versus partial `r 减 h` atomic projection.

The three Web editions use the same parsed document and `LayoutProfile::web(720)` at scales 1, 1.5 and 2. They are validated for 35 author IDs plus six heading IDs, six sections, 18 inline and five display MathML objects, five readable formula fallbacks, theme colours `#172d38` and `#9b432d`, explicit font family and absence of images, scripts, external URLs, embedded fonts or CSS URLs. Switching Web scale only selects the cached edition: it does not call the print compiler, replace the prepared layout, clear the quote or touch the page texture.

Export is an explicit action. It checks the 4 MiB budget, rejects an existing path, directory or symlink without following it, creates one new regular file exclusively, syncs it, and records its file identity. A mid-export source or scale change removes only that owned file; pre-existing and concurrently replaced foreign files remain untouched. Copy-path and default-browser handoff require the recorded identity of the current successful file. The browser command is invoked directly with the path as one argument (`open`, `xdg-open` or `explorer.exe`) and no shell, embedded browser, upload, local server or automatic opening.

### Showcase evidence

Local macOS 15.8.5 x86_64, Intel i7-8700B, 8 GB RAM, DPR 2, Rust 1.100.1. A release rebuild with the existing `target/viewer` cache took 1m 07s at system load 7.50 (1-minute average); no clean was run. The rebuilt executable was launched with the documented `cargo run --release --locked --manifest-path examples/viewer/Cargo.toml --features desktop` command, whose log reported the first 1.25× 1042 × 1259 page submission; for native window automation the controller selected a temporary test bundle containing the same executable (verified with `cmp`).

- The real release window first showed the bundled chapter at 1/5. Selecting Bridge editions produced the initial single-column view: 1/5, five pages, parse 1, 35 labels, 6 sections / 35 IDs / 18 inline / 5 display, print compiles 1, layout generation 1, and the quote highlight drawn over the real fragment quads.
- Print 2 columns changed to 1/4 with print compiles 2 and layout generation 2; the same quote reported its new `(241.0, 416.4)` pt geometry and two fragments. Switching back to 1 column returned to 1/5 with `(192.0, 494.2)` pt and generation 3. Web 150% and 200% reported the cached 15,937-byte edition and that print layout and page were unchanged (compiles 2, generation 2); Web 100% kept the same counts. Re-locate quote explicitly reported the verified `126..143` range on page 1 with two fragments without recompiling.
- At 200% zoom, after scrolling, both columns and the highlighted quote were legible on the four-page layout; at 125% the one-column highlighted quote was legible on the five-page layout. After the export checks, selecting the chapter and pressing Next three times reached 4/5; returning to Bridge editions kept parse 1 and increased only print compiles/generation to 4, showing that the fixed source is parsed once.
- Export HTML wrote `bridge-web-100.html`, `bridge-web-150.html` and `bridge-web-200.html` at 15,937 bytes each. Re-running Export HTML against the existing 100% path reported `Export failed: export path already exists or is a symlink`; the existing SHA-256 `58daf70a…` and size stayed unchanged. The exported 100/150/200 files had SHA-256 prefixes `58daf70a`, `37cda6c3` and `c37475c5`, byte-identical to fresh `inkfacet edition ... --columns 2 --web-scale 1/1.5/2 --font-dir examples/chapter --body-font "InkFacet Chapter"` outputs. Copy path and Open browser were not clicked in the real window (the former avoids touching the system clipboard without separate authorization, and the latter avoids opening an unrelated browser session); their enabled state after export and disabled state before export were observed, and the isolated unit test verifies the egui copy command and direct handoff program/argument. Closing the window reported `24 uploads, page handle released, worker joined`, with 34 delivered frames, 1 cancellation and 2 discarded replies.
- The GUI-exported HTML files were opened directly from `file://` in offline Chromium 161.0.8219.4 and WebKit 27.2 contexts (6 cells, 204 assertions): all had 35 author IDs, 6 sections, 18 inline and 5 display formulas, body/heading colours `rgb(23, 45, 56)` / `rgb(155, 67, 45)`, computed body sizes 16/24/32 px, heading sizes 26.67/40/53.33 px, zero external requests, and reflowed without document overflow at 320/390/720 CSS px with local formula scrolling where needed. These WebKit runs are desktop-engine emulation, not physical iOS/Android validation.
- `target/mobile-venv/bin/python scripts/check-mobile.py` re-ran the complete T26 matrix: Chromium 36/36 cells (44.1 s), WebKit 36/36 cells (75.6 s), 72/72 cells and 1912/1912 assertions passed, including the T25 `--book-dir` bridge regression. Physical devices remain unverified. Separately, `inkfacet edition examples/edition/chord-note.md --book-dir … --columns 2` produced a 4,708-byte `index.html`; moving that HTML away from the directory and opening it offline in Chromium and WebKit still decoded its embedded PNG (12 × 12, 17 IDs, no overflow or external requests). The desktop showcase itself still accepts no images or arbitrary Markdown.
- Local commands passed: `cargo test --manifest-path examples/viewer/Cargo.toml --locked` (17 tests), `cargo test --manifest-path examples/viewer/Cargo.toml --locked --all-features` (33 tests), viewer `cargo fmt --check`, viewer Clippy with `--all-targets --all-features -- -D warnings`, viewer headless run (10 frames at 1.25×/2×), `cargo test --locked -p inkfacet-content --test bridge` (8 tests), `cargo test --locked -p inkfacet-cli --test book` (8 tests), `bash scripts/check.sh`, reference workspace `cargo test --locked --manifest-path tools/reference/Cargo.toml` (8 tests), and the viewer dependency policy with cargo-deny 0.22.2 (`advisories ok, bans ok, licenses ok, sources ok`) after the exact three-exception mirror check. The default headless build does not compile the desktop-only showcase dependency.

Remaining boundaries: no native Windows/Linux UI run or physical mobile run was performed, and browser/server launch automation beyond the unit-level handoff inspection remains a desktop-manual action. The showcase is a demonstration of one fixed public fixture, not a release artifact or a general document reader.


## Local chapter and Markdown editions on 2026-12-29

T41 extends the optional desktop viewer to open trusted local edition inputs through the same shared preparation library as the CLI, without adding a WebView, a second HTML parser or a production dependency edge from the core workspace. A new `#[cfg(feature = "desktop")]` module in [`examples/viewer/src/project.rs`](../../examples/viewer/src/project.rs) selects an explicit `--input-format markdown|chapter-html|chapter-json` with paired `--font-dir DIR --body-font FAMILY`; chapter carriers also accept `--assets-dir DIR` and `chapter-json` accepts `--allow-content-newlines`. Non-`.typ` inputs are rejected unless the format is explicit, and non-desktop builds still compile the legacy `.typ` terminal path but return a clear error for local-edition flags. Legacy `.typ`, default chapter/chord, `--headless` and `--measure` commands keep their old semantics; the fixed bridge showcase keeps its embedded fixture and five/four-page assertions. With `desktop`, window mode and `--headless` both use the new entry.

Chapters are read once through `load_chapter_file`; one `AssetLoader` canonicalizes the controlled resource root and snapshots every PNG/JPEG reference; print layouts reuse `compile_chapter_print_from_snapshots` with the same snapshots and paired static fonts. Restricted Markdown mirrors CLI preparation: shared parser, bounded asset snapshots, `emit_typst`, bounded generated Typst and sorted snapshots under an exclusive staging directory, then shared compilation with the explicit font directory and resource identity. Source text, image snapshots and warnings are held once per active edition in a prepared layout. Three offline Web snapshots (100%, 150%, 200%) are emitted from that parsed document and snapshot map with per-edition 4 MiB budgets (12 MiB total cached HTML), embedding each image at most once per cached document. Selecting Web type reuses or generates a cache entry and never calls the print compiler, replaces the print layout, invalidates the page texture or clears the text selection; it clears only an exported-file handle. Selecting a print column swaps in a new prepared document identity, increments layout generation and print compile counts, and clears the old page texture, text index, coordinates, search query/results and selection before requesting the next frame. A failed column compile or font failure leaves the previous prepared layout, pages, texture and export available and reports the diagnostic. Replaced host requests are checked by the complete worker/project/input/revision/layout/page/view key, and late frames are discarded.

The Local tab shows the real first heading, real physical page count, warnings and diagnostics instead of the fixed bridge counts. Its scrollable Contents tree is indented by heading level and jumps through shared `PageLocation` labels; an entry absent from the layout is reported without moving. Print 1 column/2 columns reuse snapshots. Web 100%/150%/200% select cached offline HTML, whose current byte size and budget appear beside the selector. Explicit Export HTML uses the same exclusive 4 MiB new-file rule as the bridge path (`write_html_export` shared by both entries), refuses existing paths, directories and symlinks, and records file identity; Copy path and Open browser are enabled only for that recorded identity and browser handoff passes one path argument directly without a shell, upload, local server or automatic activity. Changing layout, Web scale or Local state clears the handle; no export, copy or browser action happens implicitly. Memory diagnostics report four separate bounds: active project bytes (source, snapshots and generated Typst against input + resource budgets), cached HTML snapshots (three 4 MiB budgets), the renderer's 8 MiB glyph-mask cache hard cap, and retained tile bytes against the existing 2 MiB view cache. These are accounting diagnostics, not a process RSS ceiling. At T41 the viewer did not search system fonts; the checked static Chinese UI font directory, family and glyph coverage for fixed UI strings plus the document title produced a persistent banner when unavailable. This is a historical v0.2.0 behavior, superseded for the native UI by T49.1 below (document font policy remains unchanged).

### Local edition evidence

Local macOS 15.8.5 (24H350) x86_64, Intel i7-8700B, 8 GB RAM, rustc/cargo 1.100.1 pinned by `rust-toolchain.toml`; serial low-priority runs (`CARGO_BUILD_JOBS=1`, `RUST_TEST_THREADS=1`, `nice -n 10`) reused the existing `target` caches without cleaning. Viewer `cargo fmt --check`, Clippy with `--all-targets --all-features -- -D warnings`, desktop build, `cargo test --locked --all-features` (41 passed), default `cargo test --locked` (17 passed), default `--headless` (10 delivered frames) and local `--headless` commands succeeded. The chapter-json command printed the real title `1 量一块圆石板上的弦`, 5 pages, 1 column, 5,651 source bytes, 4 image snapshots, 39 layout anchors, cached Web 100/150/200% of 9,853 bytes each with print compiles 1, and memory `project 13176 / 201326592 B; HTML 29559 / 12582912 B; glyph cap 8388608 B; tiles 0 / 2097152 B`, then 10 frames. The chapter-html command reported 5,245 source bytes and the same 5 pages/39 anchors; the `chord-note.md` command reported title `第一节 弦的中点`, 2 pages, 1,636 source bytes, 1 image snapshot, 17 anchors, 4,708-byte Web editions and 4 frames.

`project::tests::measured_regions_match_same_document_at_two_scales` compared the same compiled chapter-json document at 1.25× and 2× for all 5 one-column and 3 two-column pages, 32 first-screen/visible regions in total, against full-page raster draws with identical 420×595 pt layout, fonts, web scale, clip and pixels: every region matched byte-for-byte with zero cancellations. Other new project tests cover all three carriers, real titles/outlines/pages, strict JSON newline rejection and compatibility warnings, missing images, bad/unknown fonts, snapshot reuse across column switches, failure retention, Web cache/identity invalidation, four memory bounds and missing Chinese UI glyph diagnostics. `app::tests::local_edition_interaction_jumps_scales_exports_fails_and_keeps_previous_layout` drives the window-free egui `Reader`: it verifies initial 5 pages, text indexing/selection/query, Contents jump clears old texture/text/query/requests, Web 150% leaves print layout/texture/selection intact and clears export, explicit export and invalidation on Web change, successful two-column switch (3 pages), deleted-font single-column switch failure retains the 3-page two-column layout/texture, and Web 200%/export/last Contents entry plus `on_exit` still work.

Repository gates passed on the same content: `cargo test --locked -p inkfacet-cli --test chapter` (6 passed), `bash scripts/check.sh`, reference workspace `cargo test --locked --manifest-path tools/reference/Cargo.toml` (10 passed), `actionlint .github/workflows/*.yml`, viewer policy exact three-exception mirror check and `cargo-deny 0.22.2 check` under `examples/viewer/deny.toml` (`advisories ok, bans ok, licenses ok, sources ok`), and `python3 scripts/check-project.py` after staging the new source path.

Native macOS window interaction used the debug desktop executable through a temporary `.app` wrapper (outside the repository diff) bound and driven with the computer-operator controller; no shell input injection was used. The window title was `1 量一块圆石板上的弦`; it showed 1/5, 5 pages, 5,651 source B, 4 images and the real Contents tree. Clicking entries jumped to `3 复核半径与跨度` on page 1 at `(36.0, 515.3)` pt and `3.1 读出圆上的弧与弦` on page 2 at `(36.0, 111.2)` pt with the previous texture released. Right-arrow navigation reached page 3, showing table 2's caption `表 2 上下片的复核图` and image part, then page 4 showing its continuation image part. The 200% control enlarged the page and a drag panned it. Selecting 2 columns produced 1/3 with 3 pages, print compiles 2 and layout generation 2 and dropped the previous texture; Web 150% reported 9,853 bytes, HTML cache 19,706 bytes, print compiles 2/generation 2 unchanged and export cleared. Export HTML wrote `target/local-edition.html` (9,853 bytes; 4 `data:image/` payloads, no script or HTTP references) and enabled Copy path/Open browser; repeating Export on the same path was rejected (`export path already exists or is a symlink`) while the 3-page layout stayed displayed and usable; switching back to one column then produced 1/5, 5 pages, print compiles 3/generation 3 and reset the old texture/export. Closing the window exited normally.

Boundaries: the native run clicked chapter-json and did not click Copy path/Open browser, did not separately click a failing column compilation (the deleted-font failure-retention path is covered by the window-free egui test), and did not reopen the exported file in a browser this run; the exported HTML was inspected directly for self-containment and embedded images. No native Windows/Linux UI or physical mobile run is claimed, and this is still an optional integration example on trusted local inputs, not a general editor or release artifact.

## T43 headless chapter measurements on 2026-12-30

T43 did not change viewer source. It reran the required viewer gates in the independent `target/viewer` directory on macOS 15.8.5 x86_64 with fixed Rust/Cargo 1.100.1: `cargo fmt --all -- --check` exit 0; warning-denied `cargo clippy --locked --all-targets --all-features` exit 0; `cargo build --locked --features desktop` exit 0; `cargo test --locked --all-features` 47 passed; `cargo test --locked` 17 passed; `cargo run --locked -- --headless` exit 0 with 10 delivered frames. The separate release desktop build (`cargo build --release --locked --features desktop`) also exited 0 and produced `target/viewer/release/inkfacet-viewer` (55,809,304 bytes, SHA-256 `bdfd8a6ce79ec1d60b74a5882bcbb58815f523b17318550a06d55f75bc84e5ef`).

The new `scripts/check-chapter.py` measured headless local chapter editions at both 1.25× and 2× scale (5 frames per scale for the standard book, 10 total; retained bytes 1,338,528 at 1.25× and 1,364,224 at 2×):

- **normal** (5 pages, 1 column): first frame 36.660 ms, warm median/max 22.295/28.867 ms, page-jump median 24.586 ms, zoom-switch median 21.363 ms, wall 454.533 ms, peak RSS 15.99 MiB; Stats peak output 1,048,576 B, peak retained 1,364,224 B, delivered 10, zero replacements/cancellations/discarded; managed buffers `project 13176 / 201326592 B; HTML 29559 / 12582912 B; glyph cap 8388608 B; tiles 0 / 2097152 B`.
- **repeated assets** (4 pages): first frame 26.142 ms, warm median/max 21.053/27.445 ms, jump median 24.140 ms, zoom-switch median 17.834 ms, wall 278.947 ms, RSS 15.98 MiB, delivered 8, peak output/retained within the same caps; managed buffers `project 12160 / 201326592 B; HTML 29547 / 12582912 B; glyph cap 8388608 B; tiles 0 / 2097152 B`.
- **long chapter** (17 pages): first frame 20.323 ms, warm median/max 20.094/24.394 ms, jump median 21.103 ms, zoom-switch median 18.739 ms, wall 818.653 ms, RSS 19.17 MiB, delivered 34, zero replacements/cancellations/discarded; managed buffers `project 43556 / 201326592 B; HTML 107094 / 12582912 B; glyph cap 8388608 B; tiles 0 / 2097152 B`.

All three variants report `peak_pending/peak_active/peak_ready = 1`, `peak_output = 1,048,576` B and `peak_retained = 1,364,224` B. SIGTERM cancellation of the long-chapter viewer after first frame terminated with exit `-15` at 169.472 ms (4.502 ms after signal); long book export terminated at 116.659 ms with neither `book_dir` nor `manifest.tsv`. Full separated measurements, including CLI RSS, are in [chapter validation](../../docs/chapter-validation.md). T43 did not repeat the T41 native macOS window click-through or run Windows/Linux native UI; those boundaries remain as recorded above, and `cargo-deny` is not installed locally so the viewer dependency policy's exact three-exception mirror was checked locally while the actual `cargo-deny` run is left to CI.


## T49.1: Native UI fonts are a separate host concern

The T49 baseline reproduced the same U+91CE heading failure at the first heading and only at the twelfth outline item. Both documents used independent explicit body fonts, and their paper glyphs were valid. The old UI title preflight could not diagnose the later outline case; a valid document could have unreadable navigation. Keep that baseline and its original synthetic samples in [the layout recipe contract](../layout-recipes.md#native-viewer-inputs-deterministic-generation).

The optional desktop path now selects eframe 0.38.1 `system_fonts` plus `default_fonts` with the existing three features and `default-features = false`. Native eframe registers its own `SystemFontProvider`; no project font registration overrides the defaults. The upstream provider uses background initial enumeration and synchronously waits at first unresolved glyph lookup if not ready. Thus a missing scalar check after actual egui layout uses the same family resolution instead of treating initial discovery as a permanent failure. The official provider manages its own file enumeration, caches and font fallback; no custom scanner, resolver, extra queue or user override is added. Its per-file/face/cached-byte statistics are not promised here.

Diagnose actually painted controls from the egui paint list and per-section `FontId` after layout, including title/controls, visible outline entries, search input and results, location/export paths, bookmark and error messages, and the diagnostics overlay. The checked scalar repertoire is not a guarantee about grapheme clusters, shaping or cross-platform glyph shapes, and a clipped label may have more text than its visible part. Skip controls/whitespace and recognized sequence components. Bound diagnostic work to 4,096 scalars per frame and retained distinct misses to 64 per category; these are **diagnostic** bounds only, not limits on egui's atlas or the OS provider. Only category and missing codepoint, never source text or a font file path, are reported. A persistent ASCII summary and bounded hover details retain observations from the current window even after scrolling away; installation of an appropriate authorized system font and reopening is the recovery path. No extra provider initialization occurs in terminal/headless invocations, and the native title bar remains an OS concern. The maintainer amended the acceptance sequence in Issue #151: actual Mac native-window evidence and all applicable CI remain mandatory for this task, while the Windows and Linux native positive cases and Linux no-CJK→install→reopen native negative are deferred to the v0.3.0 T62 release freeze. See the [explicit release-gate debt](../layout-recipes.md#t491-candidate-evidence-desktop-host-fonts); these three cases are not counted as passes. The document's independent explicit static-font coverage, text/locate/copy semantics, print and export are unchanged by this interface decision.


## T49.2 native workbench around the real page

The Viewer example stays an experimental native eframe/egui/Glow host over the existing engine; it is not a new compiler, a second render path or a WebView reader. T49.2 separates the native window into a small testable workspace layout/state module (`examples/viewer/src/workspace.rs`) and the existing `Reader` host. Page content, viewport requests, content/layout revisions and UI-only state remain separate:

- **Geometry:** `TOP_BAR_HEIGHT` is 48 logical points, `STATUS_BAR_HEIGHT` is 32, left navigation is 240 points, right inspector 280 points and canvas padding 16 points per side on a 4-point grid with 1-point borders. Wide (≥1200) may open both sides; medium (900–1199) defaults to left only with at most one side; narrow (<900) defaults closed. If a side would reduce net canvas width below 560 points, an independent returnable panel view opens instead of squeezing the paper; canvas input is disabled until Return/Esc. At 1440×900 both sides leave 888 points net canvas width and 788 points net height; at 920×820 left-only leaves 648 points width and 708 points height.
- **Canvas and DPR:** the real page is drawn by the existing host/texture pipeline. Fit width divides net logical width by real page width; fit page takes the smaller axis; zoom stays bounded to 5%–800% and the existing pixel limits precede allocation. The platform DPR converts once when requesting device pixels. Pan/zoom switches to free mode and preserves the page; panel toggles preserve page, location and selection; texture release and single-pass rendering remain the host's responsibility. The paper surface is painted light in both themes and never theme-inverted.
- **Navigation and search:** Contents uses the real outline/labels already produced by the Local and Bridge editions. Long titles are capped at two wrapped lines and can be read in full via hover or the selected-title row; jumps select and scroll the item into view. Search is the existing bounded interaction scanner, not a second index; text/box selection, explicit Copy, hit navigation, zero-hit/truncated states, IME guard and location save/load remain shared with the existing modules. Each left tab owns an independent scroll id.
- **Inspector:** Paper, Web, UI & text and Diagnostics are separate sections. System UI font diagnostics still come from the T49.1 provider-backed egui context; no new font discovery, bundled assets or document-font UI registration were added. A single comment marks where T56 status and T57 `recipe_panel` can attach without creating placeholder controls.
- **Open/replace lifecycle:** `OpenForm` maps to the same `LocalEditionOptions::validate` and `LocalEdition::new`/Typst compilation as the CLI. A single `OpenWorker` owns one active preparation and at most one replaceable pending request; generation IDs discard stale completions. Success atomically installs the prepared project/layout and resets page/text/outline/selection/export state. Failure retains the prior book and marks the state Failed with an explicit recovery; an invalid form never replaces a pending job. Closing the modal clears stale text focus so shortcuts work again.
- **Export boundary:** Local/Bridge expose only checked HTML output; Typst/raw-paper targets explain the absence of Web/EPUB capability and show no fake export action. Export panels target an explicit path and display capability, layout generation, bytes and success/failure. Existing-path refusal is preserved; prior export handles are cleared when the target layout, Web profile or document changes so a stale export can never look current; a failed attempt preserves the old verified handle only for the same live target. No HTML preview or EPUB export was added.
- **Theme and input:** Light #FAF9F6/#252625/#B63A22 and dark #202220/#F2F0EA/#FF957B use vermilion only for current state/primary action. System/Light/Dark preferences are explicit; egui visual presets follow the resolved palette. Focus rings and text labels accompany controls; Tab/Shift+Tab use egui traversal; Cmd/Ctrl+O/F/0 and Esc restore focus. Editing or IME composition blocks page-key and Copy interception, and modal views disable background interaction.
- **Host reuse and tests:** Typst Open prepares one compiled `Arc<CompiledDocument>` and hands it to the existing host worker (`Source::Prepared`) so page/zoom/panel/theme changes reuse the same compiled document session; Bridge/Local keep their existing prepared layout and Web caches. `Host`/`Viewport`/`Texture`/`Interaction` were extended only where the workbench needed file-open plumbing, outline/location labels and stale-export clearing. The new workspace unit tests cover bounded one-active/one-pending workers, responsive geometry, the 16-cell geometry/theme/DPR table, small-window detached recovery, theme/DPR transition, keyboard/IME/Copy guards, focus cleanup and failed-open retention.

**Platform scope:** local Mac real-window captures and automated checks verify the Mac candidate. Windows/DirectWrite native, Linux/X11 native and Linux no-CJK→install→reopen remain **deferred, not tested**, and still block v0.3.0 under the maintainer's T49.1/T62 sequencing amendment recorded in #151 and #153. T49.2 does not modify CI, dependency licenses, fonts or release tags.
