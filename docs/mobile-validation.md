# Mobile browser validation

The semantic HTML editions were measured in real Chromium and WebKit engines at
narrow viewport widths and enlarged Web type scales. The final run passed
**72/72 cells** and **1912/1912 assertions** across the two engines with exit
status 0.

This report records desktop browser viewport emulation on one Intel Mac. No
physical phone was attached or tested: **iOS Safari and Android Chrome remain
unverified**, and Playwright WebKit is a desktop engine simulation, not an
iPhone test.

## Environment

- Date: 2026-12-27.
- Host: 8 GB Intel Mac (`x86_64`), macOS 15.8.5, Python 3.14.7.
- Browser tooling: Playwright 1.66.1 installed in an isolated
  `target/mobile-venv` virtual environment, with Playwright's Chromium
  161.0.8219.4 and WebKit 27.2 builds. Tooling and downloaded browsers live
  outside Cargo and are not production dependencies.
- Emulation: viewport at device pixel ratio 1, locale `zh-CN`, mobile-sized
  widths 320, 375, 390 and 430 CSS pixels with an 800 CSS pixel height.
  Desktop control: 1280 × 900 CSS pixels at DPR 1.
- Font environment (CoreText, verified at run time): `InkFacet Chapter` absent,
  `New Computer Modern Math` absent; `Songti SC`, `STSong`, `PingFang SC`,
  `Hiragino Sans GB`, `Noto Serif CJK SC` and `Arial Unicode MS` present.
  The HTML CSS references `"InkFacet Chapter", serif` for prose but embeds no
  webfont, so every base cell exercises actual system-font fallback.
- Requests: HTML is written by the real `inkfacet edition` CLI into an exclusive
  temporary directory, served only from `127.0.0.1`, and browser routes abort
  every non-loopback request and record a failure if any occurs. Nothing is
  uploaded.

## Reproduce

Run from the repository root. The commands below are the full local sequence;
the browser matrix uses the debug CLI build.

```sh
python3 -m venv target/mobile-venv
target/mobile-venv/bin/python -m pip install playwright
target/mobile-venv/bin/playwright install chromium
target/mobile-venv/bin/playwright install webkit
CARGO_BUILD_JOBS=1 cargo build --locked -p inkfacet-cli
target/mobile-venv/bin/python scripts/check-mobile.py
```

`target/mobile-venv/bin/python scripts/check-mobile.py --help` lists options:
`--cli`, `--engine {chromium,webkit,both}`, `--timeout-ms` and
`--keep-artifacts`. Missing the CLI or Playwright exits non-zero with setup
guidance. Default runs use a temporary directory and remove it on exit;
`--keep-artifacts` keeps generated HTML and screenshots and prints their path.
The script exits non-zero when any cell or assertion fails.

The focused Rust checks and full repository checks used for this change:

```sh
CARGO_BUILD_JOBS=1 cargo test --locked -p inkfacet-content
CARGO_BUILD_JOBS=1 cargo test --locked -p inkfacet-cli --test edition
CARGO_BUILD_JOBS=1 bash scripts/check.sh
CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR="$PWD/target/reference" cargo test --locked --manifest-path tools/reference/Cargo.toml
```

## What the matrix exercises

`scripts/check-mobile.py` lowers the formatter work in the browser by keeping
each cell's assertions in one page evaluation, and runs each engine
sequentially: Chromium finishes and closes before WebKit starts. Per-cell pages
and browser contexts are closed promptly.

The script generates the public fixtures through the CLI:

- `examples/edition/chord-note.md` and `examples/edition/bridge.md` at Web
  scales 1, 1.5 and 2 (`--columns 2 --font-dir examples/chapter --body-font
  "InkFacet Chapter"`).
- Two no-font controls derived from the CLI HTML by replacing the two
  `font-family: "InkFacet Chapter", serif` declarations with `serif`. The print
  compiler requires a supplied font for the restricted Chinese source, so this
  deterministic stylesheet control isolates the browser fallback path from the
  named family; base cells already run with the named family absent on the
  host.
- One synthetic long block formula (32-term addition) compiled from a
  temporary restricted Markdown source, both at 320 and 1280 CSS pixels, to
  verify that a much wider formula scrolls locally without widening the page.

Before browser cells, the script checks the T25 `--book-dir` regression:
`bridge.md` at 150% in a new book directory produces a four-page manifest and
an `index.html` of 15937 bytes (SHA-256 prefix `37cda6c3311c`) that is
byte-for-byte equal to the same-options single-page HTML, with
`page-0001.png` through `page-0004.png` present. This keeps T25's interface
and output intact.

Each cell waits for `document.fonts.ready` and image `decode()`, blocks
external requests, and asserts:

- Document and body/Main do not overflow horizontally:
  `documentElement.scrollWidth <= clientWidth + 1`, with no uncontained
  overflowing elements outside local `.formula` scroll containers.
- No content is hidden, clipped, transformed, zoomed or shrunk: no
  `display: none`, `visibility: hidden`, `overflow: hidden` on formulas,
  `text-overflow: ellipsis`, `clip`, transform or zoom; computed font sizes
  equal the expected 12/20/10 pt × scale values.
- Short lesson expectations: one image with `naturalWidth = 12` and non-zero
  layout size, zero inline and one block formula, one formula fallback, the
  section heading and `aria-labelledby` reference. Bridge expectations: six
  section headings, 24 paragraphs, 18 inline math elements and five block math
  elements with five visible fallbacks, zero images.
- Every `id` is unique, every section's `aria-labelledby` resolves, every
  intra-document link target exists, and `details` notes toggle by click and
  by keyboard Tab + Enter.
- Every `.formula` figure uses `overflow-x: auto` or `scroll`, is focusable,
  and exposes its first leaf at `scrollLeft = 0` and its last leaf after
  scrolling to the end without moving the document horizontally. Formula
  glyph sizes do not shrink at the scroll extrema.
- Keyboard progression reaches the formula and the section-reference links in
  both engines; Enter on a reference changes the location hash to the target
  section and the target is visible. In `chord-note`, clean Tab order includes
  the first reference link, the note summary, the formula figure and the second
  reference link; Enter toggles the note and follows the references.
- Visible characters are checked for missing glyphs with a canvas sentinel
  comparison against U+10FFFF, alongside a MathML character sweep. This is
  evidence of rendered ink, not merely a CSS family name.

## Results: 48 base cells

Every base cell passed: 2 engines × 2 inputs × 4 widths × 3 scales = 48
cells. In the tables below
each entry is `status; doc scrollWidth/clientWidth; overflowing formulas/max
local scrollWidth/clientWidth`. `doc` equals viewport width in every cell;
formula overflow is inside the local scroll container only.

### Chromium 161.0.8219.4

| Input | Width | 100% | 150% | 200% |
| --- | --- | --- | --- | --- |
| chord-note | 320 | PASS; 320/320; 0/1, 277/277 | PASS; 320/320; 0/1, 277/277 | PASS; 320/320; 0/1, 277/277 |
| chord-note | 375 | PASS; 375/375; 0/1, 332/332 | PASS; 375/375; 0/1, 332/332 | PASS; 375/375; 0/1, 332/332 |
| chord-note | 390 | PASS; 390/390; 0/1, 347/347 | PASS; 390/390; 0/1, 347/347 | PASS; 390/390; 0/1, 347/347 |
| chord-note | 430 | PASS; 430/430; 0/1, 387/387 | PASS; 430/430; 0/1, 387/387 | PASS; 430/430; 0/1, 387/387 |
| bridge | 320 | PASS; 320/320; 0/5, 277/277 | PASS; 320/320; 4/5, 367/277 | PASS; 320/320; 5/5, 478/277 |
| bridge | 375 | PASS; 375/375; 0/5, 332/332 | PASS; 375/375; 2/5, 367/332 | PASS; 375/375; 4/5, 478/332 |
| bridge | 390 | PASS; 390/390; 0/5, 347/347 | PASS; 390/390; 1/5, 367/347 | PASS; 390/390; 4/5, 478/347 |
| bridge | 430 | PASS; 430/430; 0/5, 387/387 | PASS; 430/430; 0/5, 387/387 | PASS; 430/430; 2/5, 478/387 |

Chromium bridge cells report 18 inline math elements, 19 distinct MathML
characters in the glyph sweep, 452 visible prose characters and 3/3 logical
ranges; chord cells report 131 visible prose characters, 7 MathML characters
and 5/5 Unicode range probes per cell. At 320 CSS pixels and 200% type the
representative viewport screenshot was a valid 71028-byte PNG for chord-note
and 72715 bytes for bridge.

### WebKit 27.2

| Input | Width | 100% | 150% | 200% |
| --- | --- | --- | --- | --- |
| chord-note | 320 | PASS; 320/320; 0/1, 277/277 | PASS; 320/320; 0/1, 277/277 | PASS; 320/320; 0/1, 277/277 |
| chord-note | 375 | PASS; 375/375; 0/1, 332/332 | PASS; 375/375; 0/1, 332/332 | PASS; 375/375; 0/1, 332/332 |
| chord-note | 390 | PASS; 390/390; 0/1, 347/347 | PASS; 390/390; 0/1, 347/347 | PASS; 390/390; 0/1, 347/347 |
| chord-note | 430 | PASS; 430/430; 0/1, 387/387 | PASS; 430/430; 0/1, 387/387 | PASS; 430/430; 0/1, 387/387 |
| bridge | 320 | PASS; 320/320; 1/5, 291/277 | PASS; 320/320; 4/5, 420/277 | PASS; 320/320; 5/5, 550/277 |
| bridge | 375 | PASS; 375/375; 0/5, 332/332 | PASS; 375/375; 2/5, 420/332 | PASS; 375/375; 4/5, 550/332 |
| bridge | 390 | PASS; 390/390; 0/5, 347/347 | PASS; 390/390; 2/5, 420/347 | PASS; 390/390; 4/5, 550/347 |
| bridge | 430 | PASS; 430/430; 0/5, 387/387 | PASS; 430/430; 1/5, 420/387 | PASS; 430/430; 3/5, 550/387 |

WebKit tests the same 18 inline math elements, 19 MathML characters, 452
prose characters, 3/3 logical ranges, 131 chord characters and 5/5 Unicode
probes. At 320 CSS pixels and 200% the representative screenshots were valid
85651-byte and 87749-byte PNGs. All WebKit cells passed. WebKit's wider local
formula scroll widths (up to 550 CSS px against 277–387 CSS px containers) are
contained by the local formula scroller and never widen the document.

## Controls, font fallback and missing glyphs

The additional 24 cells (12 desktop, 8 no-font, 4 long-formula) all passed:

- **Desktop 1280 × 900, both engines, both inputs, all three scales (12/12):**
  document width 1280/1280, no formula overflow (max local scroll 677/677),
  all headings/math/images/interactions pass. This checks that the mobile
  guard does not regress desktop layout.
- **No-font controls at 320 and 390 CSS pixels, 200%, both engines and inputs
  (8/8):** all document widths stay equal to the viewport; chord overflow is
  0/1; bridge local overflow is 5/5 at 320 and 4/5 at 390 with max scroll
  478/277 (Chromium) and 550/277/347 (WebKit); all glyph sweeps report no
  missing characters. This confirms behavior when the custom family name is
  removed entirely as well as when it is merely absent from the host.
- **Long-formula controls at 320 and 1280 CSS pixels, 200%, both engines
  (4/4):** the single formula scrolls locally at 1611/277 and 1611/677 in
  Chromium, and 1726/277 and 1726/677 in WebKit; document width remains 320
  or 1280. First and last leaves are reachable by horizontal scrolling and
  remain visible at each end.

Font fallback was verified with rendered evidence rather than CSS names:

- CoreText checked the host for `InkFacet Chapter` (absent) and available
  Chinese fallback families (present, listed above).
- Chromium CDP `CSS.getPlatformFontsForNode` reported paragraph glyphs from
  `Songti SC` (`STSongti-SC-Regular`, `custom: false`) and formula glyphs from
  `STIX Two Math` (`STIXTwoMath-Regular`, `custom: false`) for both fixtures.
- `document.fonts.check("12px 'InkFacet Chapter'")` returned true on this host
  even though the family is absent; the script therefore treats it only as an
  observation and does not use it as proof of font availability.
- Canvas ink signatures for every visible prose and MathML character were
  compared with the missing-glyph sentinel (U+10FFFF). No missing-glyph
  signature was found: chord 131 prose + 7 math characters; bridge 452 prose
  + 19 math characters; long formula 29 prose + 33 math characters; 5/5
  Unicode probes per chord cell.
- WebKit has no CDP equivalent in this setup, so its fallback evidence is the
  CoreText host inventory, canvas glyph checks against the sentinel and valid
  rendered screenshots at 320 × 800 @2x.

## Logical text, DOM ranges and UTF-8 to UTF-16 offsets

The browser-side logical flattening walks Text nodes, section-reference labels
and MathML elements as atomic units: it uses each `<math>` element's
`aria-label` and does not descend into MathML children. This matches the
content crate's logical-text projection and avoids double-counting internal
formula nodes.

- Bridge logical paragraphs were checked in both engines. `p-triangle`,
  `p-error` and `p-samples` contain Chinese formula readings such as `r 减 h`,
  `点 O、点 M、点 B`, `0 小于 e 小于 h`, `x_i` and `y_i` in order, without the
  raw MathML leaf text being repeated. Ranges spanning math elements returned
  non-empty `Range.getClientRects` rectangles inside the paragraph and the
  horizontal viewport; they covered 2, 2 and 3 math elements respectively.
  The 18 inline math elements are present as atomic logical segments.
- In `chord-note`, the repeated sentence `先求半弦长，再求弦长。` occurs in
  `p-open` and `p-close`. The script confirms two ranges with real client
  rectangles, inserts a new paragraph before `p-close` and confirms the same
  sample maps to the two correct nodes (with `p-close` moved down and no
  duplicate IDs or document overflow), then increases body font size by 1.5×
  live and confirms the ranges still resolve with taller rectangles and no
  overflow.
- A probe paragraph containing Chinese, a supplementary-plane emoji, a
  combining acute accent and the repeated sentence verifies UTF-8 byte ranges
  map to UTF-16 DOM offsets: `中文` bytes 0–6 -> UTF-16 0–2, `😀` bytes 6–10
  -> UTF-16 2–4, `e\u0301` bytes 10–13 -> UTF-16 4–6, and the repeated
  sentence bytes 25–58 -> UTF-16 10–21 (the full probe is 58 UTF-8 bytes and
  21 UTF-16 code units). Five ranges produce non-empty client rectangles in
  every chord cell for both engines.

## Interaction and T25 boundary

All details notes, section links and formula figures passed click and keyboard
checks in Chromium and WebKit. The clean Tab order in the chord lesson reaches
`a#sec-formula`, `summary`, `figure#eq-chord`, then `a#sec-chord`; Enter opens
and closes the note and activates both links to their matching section anchors.
The bridge lesson's five formula figures are reachable in document order via
Tab, and the long-formula figure is keyboard-reachable too. Formula figures
and section links carry explicit `tabindex="0"` so WebKit/Safari's default
keyboard navigation does not skip them.

The T25 `--book-dir` check in the same run confirms its interface and
single-compilation outputs are unchanged: four pages, final `manifest.tsv`,
`index.html` equal to the single-page HTML, and no changes to the book
pipeline. Existing `bridge` print tests still compile and draw both one- and
two-column editions at 1.25× and 2× and preserve five-page single-column and
four-page two-column pagination, so the Web CSS change does not alter the
paper pipeline. The only production HTML change for T26 is local formula
scrolling, `width: max-content; min-width: 100%; max-width: none` on
`.formula math`, and explicit keyboard focusability for formula figures and
reference links.

## Verification outcomes and limitations

Final run (sequential engines, `CARGO_BUILD_JOBS=1` throughout):

- Chromium: 36/36 cells, 18.9 s; WebKit: 36/36 cells, 30.6 s; total 72/72
  cells and 1912/1912 assertions, exit 0.
- `cargo test --locked -p inkfacet-content`: 64 tests passed (editions 27,
  bridge 8, parse 21, text_locations 8), 0 failed.
- `cargo test --locked -p inkfacet-cli --test edition`: 13 passed, 0 failed.
- `bash scripts/check.sh`: exit 0 (workspace Rust tests, Clippy, format,
  release build, CLI samples, Python 11 tests, 595 local links, 12 fixture
  digests and README command parity).
- `CARGO_TARGET_DIR="$PWD/target/reference" cargo test --locked --manifest-path
  tools/reference/Cargo.toml`: 8 passed, 0 failed.

Not verified or intentionally bounded:

- **Physical devices:** no connected iPhone/iOS Safari or Android Chrome device
  was available. Viewport emulation at DPR 1 is not a physical-device or
  high-DPI claim; real iOS/Android behavior remains unverified.
- **Real user zoom gestures and page zoom:** the matrix uses CLI Web scales and
  a live CSS font-size increase; it does not simulate browser pinch zoom or
  OS dynamic-type settings.
- **Fonts on other hosts:** fallback was measured with this Mac's CoreText
  fonts; a device without CJK fonts would need its own fallback check.
- **Screenshots and generated HTML:** they stay in the temporary directory;
  none are committed. `--keep-artifacts` is available for local inspection.
- **Scope:** T25's book exporter, the print Typst pipeline, viewer, GUI-04,
  T27 and releases are outside this validation and were not changed or
  reimplemented.

## T43 rerun on 2026-12-30

T43 reran the unchanged mobile baseline against the current release CLI
(`target/release/inkfacet`, SHA-256
`9de72f9038db7f7e6cf08a29d0db987df878a25bbd98edbd4630c78089908769`) on the same
macOS 15.8.5 x86_64 host, Python 3.14.7, Playwright 1.66.1, Chromium
161.0.8219.4 and WebKit 27.2. Command:

```sh
CLI="$PWD/target/release/inkfacet"
target/mobile-venv/bin/python scripts/check-mobile.py --cli "$CLI"
```

| Group | Cells | Chromium cells/checks | WebKit cells/checks | Result |
| --- | ---: | --- | --- | --- |
| base (chord-note + bridge) | 48 | 24 / 650 | 24 / 650 | all PASS |
| desktop | 12 | 6 / 162 | 6 / 162 | all PASS |
| nofont | 8 | 4 / 108 | 4 / 108 | all PASS |
| long long-formula | 4 | 2 / 36 | 2 / 36 | all PASS |
| **Total** | **72** | **36 / 956** | **36 / 956** | **72/72 cells, 1912/1912 assertions, exit 0** |

T25 book-dir regression remains PASS (`bridge@150%` `index.html` 15937 bytes,
SHA-256 prefix `37cda6c3311c`, equals single-page HTML `True`, 4 pages). The
historical T26/T41 measurements above are preserved as the earlier baseline;
the new T43 chapter browser matrix is reported separately in [chapter
validation](chapter-validation.md). Physical devices, real pinch zoom and
non-macOS fonts remain unverified as listed above; this rerun does not change
those limits.