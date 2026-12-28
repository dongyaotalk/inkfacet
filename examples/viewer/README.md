# InkFacet viewer

Preview the [five-page chapter](../chapter/README.md) or the [chord diagram](../chord.typ). Both modes use the public import, scene and CPU crates. Neither writes a page file. The default build has no window toolkit.

**Developer Preview:** Version `0.1.0` is the first source-only release for the optional viewer and its public crates. Build it from source with the pinned Rust toolchain and native linker; the desktop feature also needs a graphical session with OpenGL support. No prebuilt `.app`, installer or binary is distributed. Stable releases follow SemVer (`0.1.0` with tag `v0.1.0`); future development snapshots, if separately authorized, use a valid prerelease such as `0.2.0-dev.YYYYMMDD.N`, where `YYYYMMDD` is the Asia/Shanghai date and `N` is a positive daily serial starting at 1 without leading zeros. APIs remain experimental, and the viewer keeps its trusted-local-input and fixed-Bridge-fixture boundaries below; it is not a general Markdown editor or an untrusted-document service.

## Showcase

![The real release-profile viewer on the bundled five-page Chinese bridge lesson at page 1 of 5 and 125% zoom, with 半径 in the Find field, 0 / 13 hits on 5 scanned pages with partial mapping, and real glyph highlights on the page.](../../docs/images/inkfacet-playground.png)

The actual viewer on the bundled five-page Chinese bridge lesson: page `1 / 5` at `125%`, `Find` set to `半径`, status `0 / 13 hits on 5 scanned pages | partial mapping`, and matching glyph clusters highlighted in place. No Copy action was used.

![Two separate captures of the viewer's Bridge editions mode: single-column print is 5 pages and two-column print is 4 pages, with the same quote 把半径记成 r highlighted at its projected page position in each layout.](../../docs/images/inkfacet-editions.png)

Two separate states of the embedded bridge lesson: `Print: 1 column` (five pages) and `Print: 2 columns` (four pages), with the same verified quote `把半径记成 r` highlighted at its projected position in each layout. The comparison is assembled from two independent captures, not a native dual-preview window; `Copy`, `Copy path`, `Export HTML` and `Open browser` were not invoked for these captures. The [showcase provenance](../../docs/showcase.md) records source hashes, UI states, exact processing and the real-browser capture of the portable Web edition.

## Run from the repository root

```sh
export CARGO_TARGET_DIR="$PWD/target/viewer"
V=examples/viewer/Cargo.toml
cargo run --locked --manifest-path "$V" -- --headless
cargo run --locked --manifest-path "$V" -- --headless examples/chord.typ
cargo run --locked --manifest-path "$V" -- --headless examples/chapter/chapter.typ --font-dir examples/chapter
cargo run --release --locked --manifest-path "$V" --features desktop
```

The default input and font directory are relative to the example manifest. For your own trusted project supply a local `.typ` entry point and optionally `--font-dir DIR`. The importer uses the entry's parent as project root and does not search system fonts. Compilation has no sandbox or hard memory ceiling. Do not open untrusted files.

### Desktop

Use a graphical session with OpenGL support. The optional `desktop` feature selects eframe, egui and Glow. Linux builds target X11. Only the presentation step needs a graphics context. To try a trusted project, append `-- path/to/main.typ --font-dir path/to/fonts` to the last command. The Local button retries that input. Select either built-in sample to recover from an error.

- Choose 从一段旧拱桥量出半径 or 圆与弦. The names use the bundled subsets. English controls use printable ASCII. Arbitrary diagnostic text can contain unsupported characters. The terminal also receives the error.
- Use Prev and Next or the left and right arrow keys. Page numbers count physical pages from one. Try both zoom presets on page four. Reset returns to one logical unit per page point. Fit width tracks the window width within the 5% to 800% zoom range.
- Drag the page or scroll to pan. Double-click to switch between 125% and 200% at the pointer. Pinch or use the platform zoom modifier with the wheel for finer control. At a pan limit a strip of paper stays accessible. Display density multiplies the logical zoom.
- Diagnostics shows the current crop, device scale, tile bytes, upload count, timing and page coordinates. Hide details collapses it. While a request is pending, previous pixels and coordinates are unavailable.
- Find searches the compiled document literally, case-sensitive. Back hit and Next hit cycle within returned hits; Enter moves to the next hit after input has lost focus. The status distinguishes scanning, zero results, budget truncation, partial geometry and errors. Clicking a hit centers its first fragment.
- Pan moves the page. Text uses point and endpoint drag selection; Box drag selects clusters intersecting the rectangle. Scroll still moves the page. Copy writes the current verified selection to the system clipboard. Cmd/Ctrl+C outside a focused text editor is also an explicit copy request. Geometry displays available cluster quads and baselines; selection and geometry redraw overlays without uploading the page texture.
- Page changes discard the current selection; switching documents clears queries and results. Search is confined to one physical page per match. Uncertain reading order, unverified soft wraps/clips, formula source and partial glyph/grapheme geometry are not inferred. Whole clusters may expand a selection. No editable text, OCR, or general cross-page text selection is provided.

### Bridge edition showcase

The desktop feature also includes a fixed proof-of-integration for the bundled, image-free [bridge lesson](../edition/bridge.md) through the **Bridge editions** button. The source is embedded with `include_str!` and parsed once through the public `inkfacet-content` API with the explicit `InkFacet Chapter` family from `examples/chapter`. It is validated as six sections, 35 author IDs, 18 inline formulas, five display formulas and no figures. Arbitrary Markdown, figures or asset-path resolution are outside this entry point; the original `.typ` chapter and chord paths remain unchanged, and `inkfacet edition --book-dir` remains the CLI route for trusted restricted Markdown such as `chord-note.md`.

- **Print 1 column / Print 2 columns** rebuild the generated Typst print edition only on an explicit print-layout change. The verified physical counts are five pages in one column and four in two columns. Switching discards the previous frame, text index, page number, coordinates and highlight before installing the new project. The active quote (`p-triangle`, “把半径记成 r”) stays as a content-level range and local context; the viewer resolves it strictly against the new layout and projects it through the new labels and logical fragments to real page geometry. **Re-locate quote** repeats this explicitly.
- Resolution failures are reported rather than hidden: a missing node, removed quote, ambiguous tied context or incomplete projection reports its reason, clears the verified highlight instead of guessing and never jumps to the first matching sentence (a failed layout compilation keeps the previous layout loaded). Tests cover a second occurrence in the same paragraph, insertion before the paragraph, no match, tied ambiguity and an atomic inline formula (“r 减 h” projects whole while “r 减” is rejected as partial).
- **Web 100% / Web 150% / Web 200%** switch among three precomputed offline HTML editions generated from the same parsed document and Web layout profile. Changing Web type reuses the cached HTML, never recompiles print layout and never changes the loaded print page texture.
- **HTML path**, **Export HTML**, **Copy path** and **Open browser** require explicit controls. The default path is `target/bridge-edition.html`. Export writes one complete HTML document within a 4 MiB budget to a new regular file, refusing an existing file, directory or symlink and never following links; a failure removes only a file created by that attempt and preserves foreign entries. Export clears if the selected Web scale changes. **Copy path** and **Open browser** act only on the current successful file whose recorded file identity still matches. Opening hands the local path as one direct argument to the platform default browser (`open`, `xdg-open` or `explorer.exe`) without a shell, embedded browser, upload, local HTTP server or automatic activity.

The optional desktop feature enables the pinned eframe clipboard feature. The default terminal example does not pull a GUI toolkit into its build. The worker retains at most five page indexes and 2 MiB accounted index bytes, with at most 1 MiB importer scratch and 128 KiB indexed text per page. The displayed index and a pending reply may hold shared snapshots outside those cache accounting totals. Each search is limited to 256 UTF-8 query bytes, 64 pages, 1 MiB scanned text, 128 hits, 2,048 pieces and 256 KiB accounted result bytes; the current page can remain shared while other pages are indexed. Cancellation is checked between pages; the ongoing index or page query can finish before the next job starts. Query data stay in memory and are not logged.


### Terminal

For each one-based physical page the example requests the top-left 512 × 512 device pixels at 1.25 and 2 px/pt. Smaller pages clip the window. Look for ten delivered frames for the default chapter. Each line gives the actual dimensions, the center mapped into page and logical coordinates, the page-local ticket generation and the retained view bytes. The final counters distinguish superseded pending jobs, cancellation signals, discarded replies and consumed frames. The sequential demonstration normally has zero replacements. Run the barrier tests below to exercise contention.

## Trace one request

1. [main.rs](src/main.rs) parses the project, submits a view and waits for the matching result. The terminal waits on the mailbox. The [native UI](src/app.rs) polls after processing input and is woken by the worker.
2. [viewport.rs](src/viewport.rs) converts a zero-based page index and page-relative logical edges. Multiply edges by the device pixel ratio, round the start down and end up, then intersect with the engine's rounded page dimensions. Only the intersection consumes the target budget.
3. [host.rs](src/host.rs) keeps one worker, one replaceable pending job and one completed result. The worker owns the compiled document, prepares one physical page and borrows it in a session until the page changes. A new project instance, input revision or layout revision triggers compilation. Change the revision explicitly when inputs change. The probe does not watch files.
4. A new intent cancels any registered ticket. The worker checks identity again when registering and before delivery. A receiver must present the exact request key, including the worker, open project, revisions, sequence, page, viewport and pixel limit. It receives owned tightly packed premultiplied RGBA8 only after successful commit. Closing discards pending work and replies, cancels the active ticket and joins the worker. Compilation and import can finish before shutdown returns.

5. [texture.rs](src/texture.rs) checks the dimensions and byte length before copying the exact premultiplied colors to egui. A matching texture can be updated in place. A size change releases the old handle.

The view retains at most 2 MiB of tiles. The terminal's target cap is 262,144 pixels (1 MiB RGBA). The desktop caps each raster at 8,388,608 pixels (32 MiB). A page texture also has a 4096 px edge cap and must fit the backend limit. A large crop can require reducing the window size or zoom. CPU defaults also apply. These bounds exclude the compiler, prepared data, outstanding consumer buffers and allocator overhead. See [measurements and tradeoffs](../../docs/decisions/viewer-example.md).

## Reproduce the checks

```sh
export CARGO_TARGET_DIR="$PWD/target/viewer"
V=examples/viewer/Cargo.toml
cargo fmt --manifest-path "$V" --all -- --check
cargo clippy --manifest-path "$V" --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path "$V" --locked
cargo build --manifest-path "$V" --locked --features desktop
cargo test --manifest-path "$V" --locked --all-features
cargo test --manifest-path "$V" --locked compare_direct_and_queued -- --nocapture --test-threads=1
cargo test --manifest-path "$V" --locked replacement_before_and_after_registration -- --nocapture
cargo deny --manifest-path "$V" --locked --all-features --config examples/viewer/deny.toml check
```

Use cargo-deny 0.22.2 for parity with the pinned [viewer workflow](../../.github/workflows/viewer.yml). The example has its own lockfile and mirrors the root Typst compatibility patch. Root workspace checks do not run the example. The Linux workflow builds the desktop feature and checks both modes without opening a native window. The viewer policy mirrors the root file with [three version-specific exceptions](../../THIRD_PARTY.md).

The all-features tests also cover the bridge showcase: fixture counts and three Web editions, five-page to four-page layout switching and old-state disposal, strict range and context recovery after insertion, tied ambiguity without a jump, atomic formula projection, no-overwrite export failures and mid-switch cleanup, and isolated copy/browser-handoff checks. The default-feature tests keep the worker checks; the edition module is compiled only by the desktop feature. The tests compare every byte in 48 off-grid windows against whole-page draws, check transparent and half-alpha samples, force late replies and test pixel limits, device scale, navigation and shutdown. Timings are diagnostics with no speed threshold.

For paired timings, build the release binary with the desktop feature, then run these commands from the same graphical session.

```sh
export CARGO_TARGET_DIR="$PWD/target/viewer"
V=examples/viewer/Cargo.toml
cargo build --release --locked --manifest-path "$V" --features desktop
"$CARGO_TARGET_DIR/release/inkfacet-viewer" --headless --measure
"$CARGO_TARGET_DIR/release/inkfacet-viewer" --measure
```

The second run opens a window and closes after the last measured submission. Both request chapter page 4 at 2 device px/pt with alternating 512 × 512 crops. Compare the fingerprints and counts, then the stage timings. Total starts at host submission and ends at receipt or texture submission. It excludes physical display latency. See the [decision record](../../docs/decisions/viewer-example.md) for the measurements and a separate replacement burst.
