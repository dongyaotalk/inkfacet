# Release showcase captures

This page records how the project-front-page captures were made and how to reproduce them. The v0.1.0 release captures and the T44 chapter captures are actual captures of the release-profile desktop viewer, real Chromium renderings or real CLI output. No AI-generated imagery, redrawn UI, phone frame or third-party product screenshot is used; the chapter print comparison is two separate CLI renders, not a native book spread.

## Capture environment and repository baseline

- Capture date: 2026-12-28 (CST, UTC+8).
- Repository baseline: `cd30accca41ab0ae0235bfd3a209f5f2a6b4ba06` (`origin/main`, R01 merged). The product source is unchanged from the R01 candidate `a7e67217233e232946eb5525e55d1308164404f0`; this task changes documentation and these three PNG captures only.
- Host: Intel Mac, `x86_64`, macOS 15.8.5 (build `24H350`). `rustc 1.100.1`, `cargo 1.100.1`. Local runs used `CARGO_BUILD_JOBS=1`.
- Desktop viewer: `inkfacet-viewer 0.1.0-dev`, release profile with `--features desktop` (eframe 0.38.1, egui and Glow). Existing release binary: `target/viewer/release/inkfacet-viewer`, 55,086,704 bytes, SHA-256 `616e220bf5c4e71d29a25c849b864cc36f92291584bad8bf31aec1bd57c7e95a`.
- Web browser environment: Playwright 1.66.1 from `target/mobile-venv`; Chromium `161.0.8219.4` and WebKit `27.2`; offline `file://` pages, no upload and no network requests.
- Image tooling: macOS `screencapture` (`-x -o -l <window>`), ImageMagick 7.1.2-39, and the Playwright screenshot API. All final files were stripped and saved as 8-bit PNG without metadata.

### Public inputs

| Public input | SHA-256 |
| --- | --- |
| [examples/chapter/chapter.typ](../examples/chapter/chapter.typ) | `d816ea75c2679d8fead35c250ee0709d482fab03cf806bcb8c04fc038cbd76b5` |
| [examples/chapter/InkFacetChapter.otf](../examples/chapter/InkFacetChapter.otf) | `6e91571452320041ceab063e4324df2b2b1ba1f282218789f7698395ba3c63a4` |
| [examples/fonts/InkFacetSample.otf](../examples/fonts/InkFacetSample.otf) | `fdc80abd0cefbaa74f1dd411bad7d853a75e6a129d5f5a395a45b79e39997eeb` |
| [examples/edition/bridge.md](../examples/edition/bridge.md) | `304ee1150fc5a6af69de61f9b940c96bf39a1657195f1e0e51594d8b49091309` |

The sample text, bridge lesson, geometry and UI are original InkFacet project content. The bundled `InkFacet Chapter` and `InkFacet Sample` fonts are renamed subsets of Noto Serif CJK SC Regular 2.003 under SIL OFL 1.1; see [examples/chapter/OFL.txt](../examples/chapter/OFL.txt), [examples/fonts/OFL.txt](../examples/fonts/OFL.txt) and [THIRD_PARTY.md](../THIRD_PARTY.md). The captures are project documentation distributed under the same [MIT](../LICENSE-MIT) OR [Apache-2.0](../LICENSE-APACHE) terms as the repository.

## Desktop viewer capture workflow

From the repository root, this is the applicable launch command for the real release-profile desktop viewer:

```sh
CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --release --locked --manifest-path examples/viewer/Cargo.toml --features desktop
```

The command reused the existing release build and printed the initial frame (`page 1/5 zoom 1.2500 upload 1 1042 x 1259 px at (0, 0) | DPR 2`). The first launch ran the existing `target/viewer/release/inkfacet-viewer` binary directly. The desktop-control tool only discovers application bundles, so that process was ended and a byte-identical copy of the executable (same SHA-256) was launched from an ignored `target/`-only `.app` wrapper for window control and capture. The running window was then targeted directly with macOS `screencapture`. Window captures include only the application window and its own UI; no desktop, other app, notification, personal document, path, token or clipboard content is visible. In the desktop states below, `Copy`, `Copy path`, `Export HTML` and `Open browser` were not clicked and the clipboard was not read or written.

Raw target-window captures were 1840 × 1696 pixels (920 × 848 points at Retina 2×). Each was cropped to remove the 52-pixel macOS title bar (and its capture indicator), flattened over `#eef2f4`, and processed as described per image.

### 1. Playground and text search — `docs/images/inkfacet-playground.png`

![InkFacet desktop viewer showing page 1 of 5 of the Chinese bridge lesson at 125% zoom, with 半径 in the Find field, 0 / 13 hits on 5 scanned pages with partial mapping, and real glyph highlights on the page.](images/inkfacet-playground.png)

- Reproduce in the viewer: choose the bundled `从一段旧拱桥量出半径` sample (the original five-page Chinese Typst chapter), keep page `1 / 5` and zoom `125%`, open `Pan`, click the `Find` field and type `半径`. The live state reads `0 / 13 hits on 5 scanned pages | partial mapping` and paints real glyph-cluster highlights on the visible occurrences, including the title.
- Capture: real viewer window on 2026-12-28 11:07 CST. The page is 1 / 5 at 125.0%; the status bar shows the find result above. No selection or Copy action was triggered.
- Processing and output: 52-pixel top crop, alpha flattened to opaque, no rescale, lossless 8-bit PNG. Final size 1840 × 1644 pixels, 413,230 bytes, SHA-256 `d8c776cbf23b6620a508615eee67c03ba68d031fb785d274af0e7aed5037572c`.

### 2. One source, two print layouts — `docs/images/inkfacet-editions.png`

![Side-by-side comparison of two separate InkFacet Viewer states of the public bridge lesson in Bridge editions: single-column print is 5 pages and two-column print is 4 pages, with the quote 把半径记成 r highlighted at two different page positions while the quote range stays [126..143].](images/inkfacet-editions.png)

- Reproduce in the viewer: open `Bridge editions` from the bundled image-free [bridge lesson](../examples/edition/bridge.md) (six sections, 35 author IDs, 18 inline formulas and five display formulas). Capture state A with `Print: 1 column` active: page `1 / 5`, status `Bridge edition: 1 column, 5 pages`, quote `quote "把半径记成 r" [126..143] verified p-triangle p1 (192.0, 494.2) 2 frags`. Then select `Print: 2 columns` and capture state B: page `1 / 4`, status `Bridge edition: 2 columns, 4 pages`, quote `quote "把半径记成 r" [126..143] verified p-triangle p1 (241.0, 416.4) 2 frags`. Both states remain at 125% zoom and `Web 100%`; the quote text, range and bookmark identity stay the same while the projected page geometry and highlight position move.
- These are two separate real window captures from the same viewer session and public source, not two panes in one window and not a claim that the viewer has a native dual-preview layout. The single-column capture was taken after switching back from the two-column state (`print compiles 3, layout generation 3`); the two-column capture records `print compiles 2, layout generation 2`. The HTML path shown is the relative default `target/bridge-edition.html`; export/copy/open controls were not used.
- Processing and output: both target-window captures (1840 × 1696) were cropped 52 pixels from the top, flattened and resized to 1100 pixels wide, then placed side by side on `#eef2f4` with labels and a footer stating that they are two separate viewer states. Final size 2296 × 1159 pixels, 718,413 bytes, SHA-256 `597d2cb6f1053d2a12f8f2edb605b435cdb1a844189cdd9c2c940ad1065357b1`.

### 3. Portable Web edition in a narrow real browser — `docs/images/inkfacet-mobile-web.png`

![Browser viewport emulation at 390 by 844 CSS pixels in Chromium 161: three real captures of offline HTML from bridge.md, showing Web type at 100% and 150% with readable Chinese text and MathML, plus the same 150% page with a long formula scrolled horizontally inside its own container while the page width stays 390 CSS pixels.](images/inkfacet-mobile-web.png)

- Reproduce the HTML inputs with the real CLI from the public [bridge source](../examples/edition/bridge.md):

```sh
CARGO_BUILD_JOBS=1 cargo run --locked -- edition examples/edition/bridge.md --html target/showcase-web100.html --png target/showcase-web100.png --columns 1 --web-scale 1 --font-dir examples/chapter --body-font "InkFacet Chapter"
CARGO_BUILD_JOBS=1 cargo run --locked -- edition examples/edition/bridge.md --html target/showcase-web150.html --png target/showcase-web150.png --columns 1 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

- The captured HTML outputs were 15,937 bytes each: 100% Web type SHA-256 `58daf70af2eadeaf4ca1769df2d3f7472cb3118615c25b52ae940928ae53e87a`; 150% Web type SHA-256 `37cda6c3311cfa4ca4a992421eca4c883a057c7dd6eceae7e3575b0883d35b1d`. Both emitted the same 840 × 1190 print page PNG (207,162 bytes, SHA-256 `dce061234404ca06d15b3a0ef5216fea21db7090778cbe29ecf28dc61104b56b`), confirming that Web type scaling does not alter the print output.
- Browser setup: viewport `390 × 844` CSS pixels, device scale factor 2 (physical screenshots 780 × 1688), locale `zh-CN`, headless Chromium `161.0.8219.4` via Playwright 1.66.1, `file://` offline only. Each page made exactly one request (the local HTML file); there were no external requests or uploads. This is browser viewport emulation: no phone frame or mobile OS UI was added, and this is not a physical iPhone/Android test.
- Verified measurements in both real engines: 23 MathML elements (18 inline, 5 block); page `clientWidth` and `scrollWidth` both 390 CSS pixels. Chromium body sizes are 16 px at 100% and 24 px at 150%; at 150% the longest formula `#eq-error` has a 347 px container with 367 px content, and the right panel captures it at maximum local `scrollLeft = 20`. WebKit `27.2` also opened both offline files with 23 MathML elements, page width 390 / 390, and longer local overflow at 150% (`#eq-error` 347 / 420, `#eq-height` 347 / 374). The 100% and 150% centered panels both anchor at `#eq-pythagoras`; the right panel anchors near `#eq-error` at 150% and scrolls its container to the right end.
- Processing and output: three 780 × 1688 browser viewport screenshots were resized to 440 pixels wide, flattened and placed side by side on `#eef2f4` with the explicit browser/viewport banner, per-panel labels and a footer boundary statement. Final size 1408 × 1146 pixels, 769,564 bytes, SHA-256 `5d642a8ac37e871911a2a4fb707ff5c7522cf57bab77be1d0252efbe30477617`.

## T44 chapter showcase captures

Capture date: 2026-12-30 (CST, UTC+8). Repository code baseline:
`9388619929ca13bbf90157dcef7aa5998aac76f3` (`origin/main` after T43); the T44
change is documentation and these two PNG captures only, with no production code
or fixture change. Host: Intel Mac `x86_64`, macOS 15.8.5 (`24H350`), fixed Rust
`1.100.1` (`rustc 1.100.1`, `cargo 1.100.1`). Release CLI:
`target/release/inkfacet`, 47,495,896 bytes, SHA-256
`9de72f9038db7f7e6cf08a29d0db987df878a25bbd98edbd4630c78089908769`.
ImageMagick 7.1.2-39 performed only crop/compose/strip operations; Playwright
1.66.1 supplied headless Chromium `161.0.8219.4`.

Public inputs are the original fixture files under
[examples/edition/chapter-html](../examples/edition/chapter-html/README.md), all
project-original content under MIT OR Apache-2.0: `chapter.json` (5651 bytes,
SHA-256 `5f4048c26711794e49171cff2657fd3db634885a19d3c4aeade432f1e3b17020`),
`chapter.html` (5245 bytes, SHA-256
`475770f5ba69aade2f5090cbd66d96ed2a986fac4b4163a210d8575c14105e84`), and the
four original table images `tables/a.png`, `tables/b1.jpg`, `tables/b2.jpg` and
`tables/c.png` whose hashes are registered in
[scripts/check-project.py](../scripts/check-project.py). No private document,
path or screenshot is used.

### 1. Real caption and continuation at two print scales — `docs/images/inkfacet-chapter-print.png`

![Two real 2-column InkFacet CLI renders of the public chapter.json fixture at 1.25x and 2x print scales, each cropped to page 2's right column showing the table 2 caption, first part, continuation and following paragraph.](images/inkfacet-chapter-print.png)

- Reproduce from the repository root with new book directories (the T44 run used
  ignored `target/t44-work/`):

```sh
target/release/inkfacet edition examples/edition/chapter-html/chapter.json --input-format chapter-json --book-dir target/t44-work/c2-s125 --columns 2 --scale 1.25 --font-dir examples/chapter --body-font "InkFacet Chapter"
target/release/inkfacet edition examples/edition/chapter-html/chapter.json --input-format chapter-json --book-dir target/t44-work/c2-s2 --columns 2 --scale 2 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

- Both books have 3 pages. Their `index.html` files are 9853 bytes with SHA-256
  `bb3b907234824ddcc1d491d951d1e76a0a4e6cf834bd1aa7f3641e717f19779e`. The source
  page 2 files are `page-0002.png` at 525 × 744, 68,511 bytes, SHA-256
  `1a842033c9b4f7cca80d1fc8497411481783ca1e9fd503754032f18bc1487a05`
  (1.25×) and 840 × 1190, 123,067 bytes, SHA-256
  `c790fec8f4b7bc9458b96ddfca70db18cd729623f66138b97f099a0c1824f0c9`
  (2×). Page 2 shows the caption `表 2 上下片的复核图`, first part `b1.jpg`
  (orange corner/red band), continuation part `b2.jpg` (purple corner/teal band,
  no repeated caption) and the following paragraph on both scales. Sample pixels
  in the 2× page confirm the orange `[242,153,0]`, red `[179,38,29]` and purple
  `[122,31,162]` table markers.
- Processing: exact native-pixel crops without rescaling: 1.25× crop
  `252 × 410 + 260 + 25` (SHA-256
  `6e092a7d1e6150c1721c42489d5227524f1a99de4e5e1d959939b263aeedd67f`) and 2×
  crop `416 × 656 + 416 + 40` (SHA-256
  `cf2ee59cf95ce39dfa9ef77a33b40f0ed1e89ea1b814711dd6cb7b1c96150c99`). The
  crops are placed on a `742 × 800` `#eef2f4` canvas with a 1-pixel `#c8d2d8`
  border, English Arial labels and footer, then stripped to an 8-bit RGB PNG:
  42,548 bytes, SHA-256
  `a76abf6715891e047570b16621991fa5e533f4fab26e7974445b0f668f5400f8`.
- This is a side-by-side comparison of two separate CLI outputs with explicit
  labels; it is not a native two-page spread, not a photo of a printed book, and
  not a claim that the viewer has a dual-print window.

### 2. Narrow-screen reflow in a real browser — `docs/images/inkfacet-chapter-web.png`

![Real Chromium viewport at 390 by 844 CSS pixels and 150% Web type showing the offline chapter HTML reflowed with the table 2 caption and both ordered images.](images/inkfacet-chapter-web.png)

- Generate the offline HTML from the same fixture with one new pair of outputs:

```sh
target/release/inkfacet edition examples/edition/chapter-html/chapter.json --input-format chapter-json --html target/t44-work/chapter-web.html --png target/t44-work/chapter-web.png --columns 2 --scale 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

- Input HTML: 9853 bytes, SHA-256
  `ebbd03c64cbf6cb55de9557a56cac74cb0eb3de4e4b24b105cb5832e035d5510`
  (the same document at `--web-scale 1`, used by the print-book `index.html`
  with no `--web-scale`, differs only in CSS type sizes). Its print PNG is
  840 × 1190, 177,723 bytes, SHA-256
  `2ee756fa8eb92052255b95216a67616c39588d3cce9082cff52adf3cccf3124b`.
- Playwright 1.66.1 launched headless Chromium `161.0.8219.4` with viewport
  `390 × 844` CSS px, device scale factor 2, locale `zh-CN`, and opened the HTML
  as an offline `file://` URL. After `document.querySelector('#s3038').scrollIntoView()`
  and `window.scrollBy(0, -16)`, `page.screenshot()` produced the viewport
  capture at 780 × 1688 physical pixels. Measured values: `scrollWidth=390`
  (no whole-document horizontal overflow), `scrollHeight=5253`, body
  `font-size: 24px`, figure width `350px`, caption box height `35px`, first
  image `128 × 80` CSS px and continuation image `128 × 96` CSS px, both
  preserving natural proportions. The visible screenshot shows section `3.3 核对三组表图`,
  wrapped paragraphs, `表 2 上下片的复核图`, the orange/red first part, the
  purple/teal continuation and the following paragraph.
- Processing: strip and save as 8-bit RGB PNG without changing pixels: 186,657
  bytes, SHA-256
  `926cf15e0c0f00c47078edf187c41b263b6ad4fbcf6e9322e7aec5e0e9ec4915`.
  This is browser viewport emulation, not a physical phone, tablet or mobile OS
  screenshot; no phone frame or browser chrome was added.

## Privacy and provenance checklist

- Only project-original fixtures and the project's own application UI appear; no third-party materials or generated Logo were added.
- Captures contain no desktop background, chat, notification, personal document, user path, credential or clipboard data. The only path-like text is the product's relative output path `target/bridge-edition.html`.
- All captures were taken from actual running software and checked at final size for clear Chinese glyphs, formulas, controls, highlights and annotations before being added to the repository.
- See [mobile browser validation](mobile-validation.md) and [scripts/check-mobile.py](../scripts/check-mobile.py) for the full Chromium/WebKit matrix and its physical-device boundary.