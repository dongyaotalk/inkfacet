# Chapter edition validation

T43 (`chapter-edition-validation`) adds an independent acceptance layer around the public
seven-section chapter fixture. It checks the rendered data model and three input carriers,
four print layouts at both scales, repeated and long chapters, near/over-limit failures,
real Chromium and WebKit reflow, viewer headless resource bounds, external EPUBCheck
results and one real desktop reading-system smoke test.

The check is test tooling only. Playwright, EPUBCheck, Java, the viewer and desktop
reading systems are not production dependencies; `scripts/check-chapter.py
--deterministic` needs only Python and the release CLI and is the mode wired into
`scripts/check.sh`. The full mode records missing runtimes as gaps and exits `2` rather
than reporting a pass.

## Evidence layers and limits

| Layer | Tool and evidence | What it establishes | Limit |
| --- | --- | --- | --- |
| Structure and carriers | `scripts/check-chapter.py --deterministic`, `scripts/check-epub.py`, independent Python HTML/zip/XML parsers, fixture tests | Source hashes, byte-identical HTML/PNG/EPUB across three inputs, 39 anchors, outline parents, normalized body, caption/part order, embedded image bytes, EPUB navigation and print geometry, budgets and protected targets | No browser layout or reading system; assets in inspect are checked by the edition path |
| Real browsers (emulated viewports) | Chromium 161.0.8219.4 and WebKit 27.2 through Playwright 1.66.1, 24 cells | Reflow at 320/375/390/430 CSS px and 100/150/200% Web type, offline asset loading, overflow/clipping, image decode and pixel markers, font fallback, DOM Range UTF-16 offsets and keyboard anchor jumps | Desktop engines in emulated viewports, not physical phones or Safari/Chrome UI chrome |
| InkFacet desktop viewer | Release desktop-feature viewer headless, `examples/viewer` build/tests | First/warm frame, jump/zoom latency, RSS, managed-buffer caps, Stats and SIGTERM cancellation | T43 has no native InkFacet window click-through; historical native-window evidence is in [viewer example](decisions/viewer-example.md) |
| External validator | EPUBCheck v5.4.0 / Java 27.0.1.1 on seven emitted chapter EPUBs | External conformance result with actual version and output | Optional tool; not required by `scripts/check.sh`; not a real reader |
| Real reading system | Thorium Reader 3.5.1 on macOS | TOC navigation to `#s3038`, nested hierarchy and visible second table continuation part | One desktop reader on macOS; no mobile reader, Windows/Linux reader or screen-reader audit |
| Prior mobile baseline | `scripts/check-mobile.py` rerun in [mobile validation](mobile-validation.md) | Existing 72-cell mobile matrix remained green | Separate table; not merged into the new 24-cell chapter matrix |

## Environment and inputs

Measured on 2026-12-30 on macOS 15.8.5 (24H350, x86_64, Macmini8,1, Intel Core
i7-8700B, 8 GiB RAM), Python 3.14.7, fixed Rust toolchain
`1.100.1-x86_64-apple-darwin` (`rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1
(3acc79c0c 2026-11-05)`). Release CLI SHA-256:
`9de72f9038db7f7e6cf08a29d0db987df878a25bbd98edbd4630c78089908769`.
External EPUBCheck v5.4.0 (`epubcheck.jar` SHA-256
`2146665a124998dc6c908010ffe0d09dc4f4c8014f2c8fd6a1aa11f64c40ac93`; the distribution
ZIP hash recorded in [decision 0019](decisions/0019-epub3-edition.md) is
`33350c61038e71dfb3d45a76aed04bf5481e6d5500cb780f6e98db8bbd15a28c`) ran under
OpenJDK 27.0.1.1 (Homebrew build 27.0.1.1). Chromium reported 161.0.8219.4 and WebKit
27.2 through Playwright 1.66.1.

All fixtures are the original public fixtures under
`examples/edition/chapter-html/`; no private document or generated scratch output is
committed. Recorded baseline:

| Input | Bytes | Dimensions | SHA-256 |
| --- | ---: | --- | --- |
| `chapter.html` | 5245 | 66 lines, 3327 code points | `475770f5ba69aade2f5090cbd66d96ed2a986fac4b4163a210d8575c14105e84` |
| `chapter.json` | 5651 | JSON envelope | `5f4048c26711794e49171cff2657fd3db634885a19d3c4aeade432f1e3b17020` |
| `multiline.txt` | 5629 | multiline text | `6c7fa339be49a1f142abff48810e25b7d8890abc2a8ceb0009b6b06b40bc5e0d` |
| `expected.json` | — | semantic expectation | `ae3acaabc42da620cc5c367b9d220dd0fb923e1f0e680117737d24c2aa11acbc` |
| `tables/a.png` | 180 | 96×64 | `197b70a24aa3f3784d8e230b61dfa819635444138091dfb59455d6ad619b1b84` |
| `tables/b1.jpg` | 428 | 128×80 | `88810067d18ba63e9164eddeb2968d663455fac88854ee46d0457aef29471f2c` |
| `tables/b2.jpg` | 449 | 128×96 | `6898b1481c384c10ee6564f8dbb38b1eb4f8f5c739e0175df99f7e69713bcf91` |
| `tables/c.png` | 161 | 80×64 | `a309c97d34116dd3be1f98411d17253c9067a02e42816e4f11f57d31e1f70dc7` |

The fixture has 7 sections, 29 paragraphs, 3 table groups, 4 image parts and 39
semantic anchors; outline parent indexes are `[null, 0, 0, 2, 2, 2, 0]`.

### Reproduce

Run from the repository root with the repository toolchain. The full command accepts
`--report PATH` for the machine-readable record (used locally in the ignored directory
`target/t43-evidence/`); omitting it keeps the same checks and stdout report.

```sh
export PATH="/usr/local/Cellar/rustup/1.29.4/bin:$PATH"
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p inkfacet-cli
CLI="$PWD/target/release/inkfacet"
python3 -m unittest discover -s scripts/tests -p test_chapter_delivery.py
python3 scripts/check-chapter.py --deterministic --cli "$CLI"
target/mobile-venv/bin/python scripts/check-chapter.py --cli "$CLI"
target/mobile-venv/bin/python scripts/check-mobile.py --cli "$CLI"
bash scripts/check.sh
```

The browser path needs Playwright and its Chromium/WebKit caches in
`target/mobile-venv`; EPUBCheck is discovered from the `INKFACET_EPUBCHECK`
environment variable (or the local tool directory
`/tmp/inkfacet-t27-tools/epubcheck-5.4.0/epubcheck.jar`). The desktop viewer
measurements use `target/viewer/release/inkfacet-viewer` built with
`CARGO_TARGET_DIR="$PWD/target/viewer" cargo build --release --manifest-path
examples/viewer/Cargo.toml --locked --features desktop`.

## Structure, carriers and print layouts

### Three input carriers and independent parsers

`chapter.html`, `chapter.json` (`--input-format chapter-json`) and `multiline.txt`
produce byte-identical generated HTML, page PNG and EPUB:

- HTML 9853 bytes, file SHA `bb3b907234824ddcc1d491d951d1e76a0a4e6cf834bd1aa7f3641e717f19779e`,
  normalized body SHA `fd24a52da5276f18927eeeae2c7cc2802da5dd31741321b378a404e459ccfee0`.
- First page PNG 49379 bytes, 525×744, SHA
  `0c472e1fbe0a0bd07ac686ad012cbe871217166ebb57eefdeefcdfa39720df3f`.
- EPUB 13796 bytes, 9 entries, SHA
  `2966d5da934f06bc76ffe75c108f628160047fdc69381f5b8cab38b2094252d4`.
- Multiline parsing emits `count=22 first=bytes 177..178` newline warnings without
  changing the rendered bytes.

Independent HTML and zip/XML checks (not the generator's assertions) confirm 39 anchors,
7 sections, 29 paragraphs, 3 groups, 4 parts and 4 unique images; title
`1 量一块圆石板上的弦`; outline parents `[null, 0, 0, 2, 2, 2, 0]`; caption-before-image
order and alt text; data-URL image bytes equal the source PNG/JPEG files; no script or
external CSS; nested EPUB navigation, manifest closure, 4 image entries and matching
content semantics. `scripts/check-epub.py validate_package` also passes on the
packages; `scripts/check-epub.py` itself is unchanged.

### Print columns and scales

All four combinations validate book fields, page count, per-page PNG dimensions and
decode, `manifest.tsv`, and byte equality of `index.html` and `publication.epub` with the
single-page output; `--page 1` bytes equal the first book page.

| Columns | Scale | Pages | Target PNG | Book total bytes | Ebook bytes |
| ---: | ---: | ---: | --- | ---: | ---: |
| 1 | 1.25 | 5 | 525×744 | 221268 | 13796 |
| 1 | 2.0 | 5 | 840×1190 | 370009 | 13796 |
| 2 | 1.25 | 3 | 525×744 | 224259 | 13796 |
| 2 | 2.0 | 3 | 840×1190 | 384120 | 13796 |

### Repeated assets, long chapter and negative controls

- **Repeated assets:** rewrite both `b2.jpg` parts to `b1.jpg` and both `c.png` parts to
  `a.png`. The four image occurrences use 2 unique resources; HTML has 2 unique images,
  EPUB has 7 entries and 2 image entries (12788 bytes, SHA
  `22a5a615810abf5f6678197f69a19251de29c81172af5e91a9697501c480fc68`), and the
  2-column 1.25× book has 3 pages.
- **Long chapter:** clone the non-root sections 4 times (root once), retaining one
  source section plus 4×6 = 24 cloned sections. The source has 25 sections, 150 anchors,
  113 paragraphs, 12 groups, 16 parts and 4 unique images; body SHA
  `53bc4e7d0e8aec4f38a143bb8de2aa1b3e40c4ebd572ab1ce445a8bfd0b91eb0`. Generated
  HTML is 35698 bytes; EPUB is 36599 bytes, 9 entries, SHA
  `00ae953e644f97d20b9b53213db1adee488261513cbce8b4f0378e060d9ac9cb`; 2-column
  1.25× book is 9 pages. Independent checks and EPUBCheck pass.
- **Missing continuation image:** copy the four fixture images except `tables/b2.jpg`
  into a fresh assets tree. `edition` exits 3 with
  `inkfacet: figure image "tables/b2.jpg": No such file or directory (os error 2)`
  and creates no HTML/PNG/EPUB output. `inspect --structure-only` exits 0; full
  `inspect` exits 3 and reports `missing: group="024" part=2 path="tables/b2.jpg"`.

Minimal missing-image reproduction (expects exit 3 and no outputs):

```sh
work=$(mktemp -d)
mkdir -p "$work/assets/tables" "$work/out"
cp examples/edition/chapter-html/tables/a.png \
   examples/edition/chapter-html/tables/b1.jpg \
   examples/edition/chapter-html/tables/c.png "$work/assets/tables/"
set +e
target/release/inkfacet edition examples/edition/chapter-html/chapter.json \
  --input-format chapter-json --assets-dir "$work/assets" \
  --html "$work/out/chapter.html" --png "$work/out/chapter.png" \
  --epub "$work/out/chapter.epub" --epub-id urn:inkfacet:chapter-demo \
  --epub-language zh-CN --epub-modified 2026-01-01T00:00:00Z \
  --font-dir examples/chapter --body-font "InkFacet Chapter"
echo "exit=$?"   # 3: figure image "tables/b2.jpg": No such file or directory
test ! -e "$work/out/chapter.html" && test ! -e "$work/out/chapter.png" \
  && test ! -e "$work/out/chapter.epub"
```

### Limits, over-limit failures and protected targets

| Control | Passing side | Failure side | Message / state |
| --- | --- | --- | --- |
| Input limit | 8192 bytes, exit 0 | 8191 remaining, exit 3 | `input ...: 8192 bytes exceed --max-input-bytes (8191 remaining)` |
| Source boundary | 5651-byte `chapter.json`, exit 0 | over limit, exit 3 | no output accepted beyond limit |
| Page limit | 5 pages, exit 0 | `--max-pages 4`, exit 3 | `document has 5 pages, --max-pages limit is 4` |
| Output limit | exact budget 221346 bytes, exit 0 | budget 221345 bytes, exit 4 | `page 5: output bytes exceed --max-output-bytes limit of 221345 bytes`; no book directory |
| Existing book directory | baseline snapshot unchanged | exit 5 | `book directory ... already exists`; sentinel files untouched |
| Existing single output | baseline snapshot unchanged | exit 5 | `output ... already exists`; no companion files created |

The output-budget probe binary-searches the smallest passing budget for the five-page
book; the file sum is 221268 bytes and the extra 78 bytes are the conservative manifest
reservation. The minimal over-limit reproduction is the same print command with
`--max-output-bytes 221345` and a fresh `--book-dir`; the command exits 4 without
creating the directory. On a failed check `scripts/check-chapter.py` retains its
temporary work directory and writes `repro.txt`; a passing run removes it unless
`--keep-artifacts` is given.

## Real browser matrix (emulation, not physical devices)

Chromium (12 cells) and WebKit (12 cells) ran 320, 375, 390 and 430 CSS px wide viewports
(800 px tall, DPR 1, `zh-CN`) at Web type scale 1.0, 1.5 and 2.0. Each generated HTML
was moved to a separate directory and served only from `127.0.0.1`; every non-exact
network request was aborted, while data/blob URLs were allowed. All 24 cells passed
(444 assertions: 228 Chromium, 216 WebKit).

Per-cell assertions check anchor IDs/order, nested navigation links, paragraphs,
captions/parts, title; no horizontal overflow or clipped visible boxes; vertical scroll
to the bottom and back to the top; `img.decode()`, natural dimensions and Canvas pixel
markers (PNG tolerance 0, JPEG tolerance 24; observed max diff 0 in Chromium and 1 in
WebKit); computed font size/family and no tofu glyphs; Chromium CDP platform-font
fallback (`Songti SC`, PostScript `STSongti-SC-Regular`, 67 glyphs, `custom: false`)
and WebKit computed fallback; DOM Range rectangles for the repeated sentence using
UTF-16 offsets, plus an emoji surrogate and combining-mark probe; and keyboard focus
order plus Enter anchor jump. Chromium uses `Tab`; WebKit uses `Alt+Tab` to exercise
link focus under macOS WebKit's default link-only tab behavior. All link focus orders
and the `#s3038` target jump passed.

Reflow scroll heights (CSS px):

| Width | Scale | Chromium height | WebKit height |
| ---: | ---: | ---: | ---: |
| 320 | 1.0 | 3588 | 3587 |
| 320 | 1.5 | 6135 | 6135 |
| 320 | 2.0 | 10037 | 10037 |
| 375 | 1.0 | 3364 | 3363 |
| 375 | 1.5 | 5547 | 5547 |
| 375 | 2.0 | 8247 | 8246 |
| 390 | 1.0 | 3336 | 3335 |
| 390 | 1.5 | 5253 | 5253 |
| 390 | 2.0 | 8144 | 8143 |
| 430 | 1.0 | 3280 | 3279 |
| 430 | 1.5 | 4949 | 4949 |
| 430 | 2.0 | 7248 | 7247 |

Scroll height grows monotonically with scale in both engines; document width equals
viewport width in every cell. These are emulated browser engines, not a physical phone
or an app WebView.

## Desktop viewer headless measurements

The release desktop-feature viewer (`target/viewer/release/inkfacet-viewer`, 55,809,304
bytes, SHA-256
`bdfd8a6ce79ec1d60b74a5882bcbb58815f523b17318550a06d55f75bc84e5ef`) ran headless with
one column at 1.25 scale. Timings are wall-clock milliseconds from the measurement run;
RSS is peak RSS (`/usr/bin/time -l` on macOS); managed buffers are reported by the
viewer's memory line.

| Variant | Pages | Input bytes | Host read median (bytes) | Inspect ms / RSS MiB | Single compile ms / RSS MiB | Book ms / RSS MiB | Last-page `--page` ms / RSS MiB |
| --- | ---: | ---: | --- | --- | --- | --- | --- |
| normal | 5 | 5651 | 1.571 (172908) | 73.259 / 2.95 | 224.959 / 14.47 | 533.098 / 15.02 | 302.287 / 14.60 |
| repeated | 4 | 5245 | 1.347 (171892) | 68.742 / 2.79 | 251.882 / 14.50 | 448.973 / 14.90 | 196.870 / 14.43 |
| long | 17 | 20404 | 0.329 (187661) | 64.598 / 3.19 | 277.295 / 17.06 | 1479.334 / 18.27 | 236.391 / 16.85 |

Host read measures the input plus referenced image assets and font files (median of
five samples). Single compile is one page at 1 column/1.25 scale; book is the full
multi-page export including the EPUB.

| Variant | Viewer pages | Snapshots | First frame ms | Warm median / max ms | Page jump median ms | Zoom switch median ms | Viewer wall ms / RSS MiB |
| --- | ---: | ---: | ---: | --- | ---: | ---: | --- |
| normal | 5 | 4 | 36.660 | 22.295 / 28.867 | 24.586 | 21.363 | 454.533 / 15.99 |
| repeated | 4 | 2 | 26.142 | 21.053 / 27.445 | 24.140 | 17.834 | 278.947 / 15.98 |
| long | 17 | 4 | 20.323 | 20.094 / 24.394 | 21.103 | 18.739 | 818.653 / 19.17 |

All sequential viewer probes report `peak_pending/peak_active/peak_ready = 1`,
`replacements = cancellations = discarded = discarded_text = 0`, `peak_output =
1,048,576` bytes (≤ 1 MiB), `peak_retained = 1,364,224` bytes (≤ 2 MiB), and delivered
10/8/34 frames for normal/repeated/long. Managed-buffer lines are:

- normal: `project 13176 / 201326592 B; HTML 29559 / 12582912 B; glyph cap 8388608 B; tiles 0 / 2097152 B`
- repeated: `project 12160 / 201326592 B; HTML 29547 / 12582912 B; glyph cap 8388608 B; tiles 0 / 2097152 B`
- long: `project 43556 / 201326592 B; HTML 107094 / 12582912 B; glyph cap 8388608 B; tiles 0 / 2097152 B`

Cancellation controls send SIGTERM to an in-flight long-chapter process (the script
unblocks and resets the child signal mask): the viewer reports first frame seen, cancels
at 169.472 ms with 4.502 ms cancel latency, exits `-15`, and does not complete its
818.653 ms run; book export is terminated at 116.659 ms with exit `-15` and leaves
neither the book directory nor `manifest.tsv`. These are headless desktop-binary
measurements; no native InkFacet window interaction was performed in T43.

## External EPUBCheck and independent EPUB validation

EPUBCheck v5.4.0 validated seven packages: the carrier EPUB, all four print combinations,
the repeated-asset EPUB and the long-chapter EPUB. Every package exited 0 and reported:

```text
Validating using EPUB version 3.4 rules.
No errors or warnings detected.
Messages: 0 fatals / 0 errors / 0 warnings / 0 infos
```

The EPUBCheck check is separate from the independent Python zip/XML/semantic checks
above; neither replaces the other. Exact jar path, SHA-256, version and per-package
stdout/stderr are retained in the ignored `target/t43-evidence/full-report.json` for
this run; the script prints gaps and returns incomplete if EPUBCheck is unavailable.

## Real reading-system smoke test

A fresh chapter EPUB was generated from the public fixture into the ignored
`target/t43-evidence/reading-smoke/chapter-book/publication.epub` using one column,
1.25 scale and fixed metadata (`urn:inkfacet:chapter-validation`, `zh-CN`,
`2026-01-01T00:00:00Z`). It was imported and opened in Thorium Reader 3.5.1 on macOS
(observed through computer-use; no shell input injection, no screenshot committed):

- The library card showed title `1 量一块圆石板上的弦`, tag `EPUB`, tag `中文`, and
  opened to `content.xhtml`.
- The navigation pane displayed the seven-step nested TOC (`1` through `4`, with
  `3.1`, `3.2`, `3.3` under `3`). Clicking `3.3 核对三组表图` changed the reader to
  `content.xhtml#s3038` and showed section 3.3 in the main pane (progress 60%).
- The next page displayed the caption `表 2 上下片的复核图`, the first table image
  (orange corner/red band, `tables/b1.jpg`), then the second continuation image
  (purple corner/teal band, `tables/b2.jpg`); no missing-image placeholder appeared.
  The following `表 3` caption and red/yellow image were also visible.

This is one real desktop reading system, not a claim about all readers. Mobile reading
systems, Windows/Linux readers, app WebViews and assistive-technology navigation remain
unverified.

## Verification summary

The full local run passed: structure/carriers/print/controls/long chapter deterministic
sections, 24/24 browser cells (444 assertions), 7/7 EPUBCheck packages with 0
fatals/errors/warnings, viewer measurements and both cancellation controls. The old
mobile baseline rerun passed 72/72 cells (1912 assertions) and is recorded separately in
[mobile validation](mobile-validation.md). Full test/build results for this change are
also listed in [release notes](release.md); real-device and unverified-reader gaps
remain as stated above.

## T44 documentation capture verification

On 2026-12-30 (CST) the documentation pass was checked on code baseline
`9388619929ca13bbf90157dcef7aa5998aac76f3` (T44 changes only READMEs, docs,
example notes, two images and `scripts/check-project.py`). The release CLI used
for the negative and capture checks was 47,495,896 bytes with SHA-256
`9de72f9038db7f7e6cf08a29d0db987df878a25bbd98edbd4630c78089908769`; the
browser capture used Playwright 1.66.1 Chromium 161.0.8219.4. Full commands,
hashes and crop geometry are in [showcase provenance](showcase.md).

- **Title and first image.** Parsing the generated offline HTML for the public
  fixture gives `h1` = `1 量一块圆石板上的弦`; the first `figcaption` is
  `表 1 测点与弦线`, matching the first image `alt` (`表 1 测点与弦线`) with
  `data-source-kind="table"` and `data-source-path="tables/a.png"`. The 2×
  `page-0001.png` contains the expected green/blue table marker colors
  (`#1E8E3E`: 2,916 pixels; `#1A73E8`: 13,360 pixels), and visual inspection
  confirms the image precedes its accompanying paragraph.
- **Caption and continuation.** The print comparison is cropped from real
  `--columns 2` output at 1.25× and 2×: page 2 shows `表 2 上下片的复核图` once,
  followed by the first part `b1.jpg` (orange corner/red band, sampled
  `srgba(242,153,0,1)` and `srgba(179,38,29,1)`) and the continuation
  `b2.jpg` (purple corner/teal band, sampled `srgba(122,31,162,1)`) with the
  same caption not repeated, then the following paragraph. No image is missing
  or reordered in either scale.
- **Narrow-screen reflow.** Offline HTML generated at `--web-scale 1.5` was
  opened from `file://` in real Chromium at 390 × 844 CSS px, DPR 2, locale
  `zh-CN`. Measured `scrollWidth=390`, `scrollHeight=5253`, body
  `font-size=24px`, figure width `350px`, caption box height `35px`, first
  image `128 × 80` CSS px and continuation image `128 × 96` CSS px; the capture
  is browser viewport emulation, not a physical mobile device.
- **Illegal input.** Injecting `<script>alert(1)</script>` after the public
  HTML fragment and running `inspect --input-format chapter-html
  --structure-only` exits 3 with
  `inkfacet: content …: active or embedded markup is forbidden`; passing
  `--allow-content-newlines` with `--input-format chapter-html` exits 2 with
  `--allow-content-newlines is only valid with --input-format chapter-json`;
  `inspect` on `multiline.txt` as strict `chapter-json` exits 3 with
  `raw line break is not accepted in this JSON string at byte 177`. No output
  files are created for any of these failures.
- **Missing continuation image.** Copying only `a.png`, `b1.jpg` and `c.png`
  into a controlled `--assets-dir` leaves `tables/b2.jpg` absent. Full
  `inspect` exits 3 and reports
  `missing: group="024" part=2 path="tables/b2.jpg"` with
  `diagnostics: total=1 missing=1 shown=1 omitted=0`; `edition` exits 3 with
  `inkfacet: figure image "tables/b2.jpg": No such file or directory (os error 2)`
  and leaves the new output directory empty. Structure-only `inspect` still
  exits 0 by design because it skips assets.
- **Fresh README checkout.** A fresh copy without `target/` was staged from the
  working tree and every `sh` block in `README.md` was executed from its root
  with bash `-euo pipefail`. The exact block results are recorded in the
  verification section of [release rehearsal](release.md#t44-documentation-rehearsal):
  inspect, HTML, JSON, book/EPUB, Typst, Markdown, headless viewer, deterministic
  chapter check and the full `scripts/check.sh` block all exit 0; HTML/PNG
  carrier outputs compare byte-identical and the generated outputs have the
  hashes recorded below.

## T44.1 supplemental acceptance: native location and local policy

**Native result.** On 2026-12-30 (UTC+8) at baseline `46c6f04f891c5bd567c92e98164a0fed75db61e2`, the actual release-profile Intel macOS viewer saved `记` from the public JSON chapter as `p303236 [3..6]` in the single-column layout (5 pages). A live switch to two columns (3 pages) re-resolved it. After closing the viewer, a new process opened the equivalent HTML fixture, initially without a saved location; an explicit **Load location** in the two-column layout restored the same logical range and highlighted the character, not merely the page. [Window captures, inputs, commands and hashes](showcase.md#native-chapter-viewer-t441) separate these stages. Current-main evidence only: no Linux/Windows native UI, physical mobile device, pinch gesture or other reading system was exercised here. T43's original scope remains unchanged.

**Local policy result.** On that same Mac, the installed Intel `cargo-deny 0.22.2` binary (SHA-256 `b532624c81b08b3da5cee7e3fd54f260c758febb51c511d00db871bc065f0b01`) was invoked directly. With the pinned Rust toolchain available on PATH, the actual equivalent commands from the repository root were:

```sh
"$HOME/.cargo/bin/cargo-deny" --version
"$HOME/.cargo/bin/cargo-deny" --locked --all-features check
"$HOME/.cargo/bin/cargo-deny" --manifest-path examples/viewer/Cargo.toml --locked --all-features --config examples/viewer/deny.toml check
```

Both checks exited **0**, ending in `advisories ok, bans ok, licenses ok, sources ok`. They were not warning-free: the root reported 9 duplicate-version warnings and the Viewer 29. RustSec database revision: `68db7fdd9c65f5d46021dca513da4ed7bc3771a7`. Each of the three existing Viewer-only exceptions occurred exactly once: `libloading@0.8.9` (ISC), `clipboard-win@5.5.1` (BSL-1.0) and `error-code@3.4.1` (BSL-1.0). Removing exactly those three lines reproduced root `deny.toml` byte-for-byte. The unchanged [Viewer workflow](../.github/workflows/viewer.yml) contains the equivalent mirror check. This is a dated dependency-policy outcome, not a blanket security assurance; no policy, lockfile, dependency, CI or release was changed.
