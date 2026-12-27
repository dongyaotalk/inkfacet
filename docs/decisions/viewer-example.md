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
