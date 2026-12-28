# Release showcase captures

This page records how the three project-front-page captures were made and how to reproduce them. Every image is an actual capture of the release-profile desktop viewer or a real Chromium rendering of the portable Web edition. No AI-generated imagery, redrawn UI, phone frame or third-party product screenshot is used.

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

## Privacy and provenance checklist

- Only project-original fixtures and the project's own application UI appear; no third-party materials or generated Logo were added.
- Captures contain no desktop background, chat, notification, personal document, user path, credential or clipboard data. The only path-like text is the product's relative output path `target/bridge-edition.html`.
- All captures were taken from actual running software and checked at final size for clear Chinese glyphs, formulas, controls, highlights and annotations before being added to the repository.
- See [mobile browser validation](mobile-validation.md) and [scripts/check-mobile.py](../scripts/check-mobile.py) for the full Chromium/WebKit matrix and its physical-device boundary.