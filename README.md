# InkFacet · 墨棱

**One source, multiple editions.**
An open-source document rendering engine written in Rust.

[简体中文](README.zh-CN.md) · [Architecture](docs/architecture.md) · [Desktop viewer](examples/viewer/README.md) · [Showcase](docs/showcase.md) · [Roadmap](docs/roadmap.md) · [Release checklist](docs/release.md) · [Contribute](CONTRIBUTING.md)

[![CI](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml)
[![Dependencies](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml)

> **Developer preview:** InkFacet `0.1.0` is the first source-only developer preview. The Rust interfaces, CLI and output remain experimental; APIs are not stable and the limitations below still apply. No prebuilt binaries or registry packages are published.

## Real desktop viewer

![InkFacet desktop viewer showing page 1 of 5 of the Chinese bridge lesson at 125% zoom, with 半径 in the Find field, 0 / 13 hits on 5 scanned pages with partial mapping, and real glyph highlights on the page.](docs/images/inkfacet-playground.png)

This is the actual release-profile build of the [standalone desktop viewer](examples/viewer/README.md), not a mockup. It shows page `1 / 5` of the bundled original Chinese bridge lesson at `125%`, with `半径` entered in `Find`, the real status `0 / 13 hits on 5 scanned pages | partial mapping`, and matching glyph clusters highlighted on the page. The full window, page controls, search controls and diagnostics entry remain visible. No Copy action was used. Capture conditions, hashes and processing are recorded in [docs/showcase.md](docs/showcase.md).

## What InkFacet is

**InkFacet turns a Typst page into a PNG and lets readers draw just the visible part of a page.** Use the CLI for a preview, illustration or exporting both a semantic HTML page and a print PNG from one restricted Markdown source. Use the Rust library to keep the layout and redraw a region as the reader pans or zooms.

The current implementation is an experimental document rendering engine, not only a Typst-to-PNG converter:

- **Standalone CPU rendering core.** It validates scenes, clips painted items, rasterizes static outlines, solid paths, bounded dashed/dotted strokes, analytic linear/radial shape fills and images on the CPU, and supports prepared snapshots, bounded region redraws, a bounded glyph coverage cache, generation-guarded reader sessions and cooperative cancellation at tile boundaries.
- **Faithful Typst pages within a documented subset.** Trusted local Typst projects are compiled and imported as real positioned text, native math, solid paths, bounded dashed/dotted strokes, analytic linear/radial shape fills, transforms, clips, transparent PNGs and unprofiled static JPEGs, then rendered directly to a PNG with no intermediate PDF.
- **Three delivery formats from one restricted Chinese source.** `inkfacet edition` parses one explicit-ID Markdown document by default, or one validated chapter HTML/JSON document when `--input-format chapter-html|chapter-json` is given, into a shared content tree and emits a print Typst edition (PNG), a semantic, offline-readable HTML edition (including MathML or embedded chapter figures) and, optionally, a deterministic reflowable EPUB 3.3 package from the same verified assets. Changing the column count or Web text size does not load a different source document.
- **Whole-document publication with explicit budgets.** Single-compilation `--book-dir` export writes an HTML index, fixed-width page PNGs, an optional `publication.epub` and a final completion manifest under page-count and cumulative-byte limits, with input, resource, pixel and working-memory budgets enforced before work expands.
- **Reader text interactions.** Physical pages expose verified glyph clusters for literal find, bounded hit navigation, point and rectangle selection, geometry diagnostics and content-level bookmarks that are recovered across print-layout and Web-type changes without silently jumping to a lookalike.

### A Typst page rendered directly to PNG

InkFacet rendered this image directly from [a short geometry lesson](examples/chord.typ). Typst positions the text and math. InkFacet draws the glyphs, paths and images on the CPU. A reader can zoom in on the square root without moving the diagram or generating an intermediate PDF.

![Circle and chord. A Chinese explanation and the chord length formula appear beside a circle, radius and chord.](examples/chord.png)

## One source, multiple editions

One explicit-ID document is parsed once. Its print edition and Web edition come from the same content tree: switching print columns changes layout rather than the source, and changing Web type resizes the same semantic document.

![Side-by-side comparison of two separate InkFacet Viewer states of the public bridge lesson in Bridge editions: single-column print is 5 pages and two-column print is 4 pages, with the quote 把半径记成 r highlighted at two different page positions while the quote range stays [126..143].](docs/images/inkfacet-editions.png)

The **Bridge editions** view in the desktop example demonstrates this on the bundled image-free [bridge lesson](examples/edition/bridge.md). The verified print edition has six sections, 35 author IDs, 18 inline formulas and five display formulas. `Print: 1 column` compiles to five physical pages; `Print: 2 columns` compiles to four. The active quote keeps the same text and range `把半径记成 r` (`[126..143]`, node `p-triangle`) and resolves strictly on the new layout, while its projected page geometry moves from `(192.0, 494.2)` to `(241.0, 416.4)` with two fragments in each layout. The image compares two separate viewer states, not a native dual-preview window.

![Three real Chromium 390 by 844 CSS pixel viewport captures of offline HTML from bridge.md: Web type at 100% and 150% with readable Chinese text and MathML, plus the same 150% page with a long formula scrolled inside its own container while the page width stays 390 CSS pixels.](docs/images/inkfacet-mobile-web.png)

The portable Web edition is also generated from the same source. `Web 100%`, `Web 150%` and `Web 200%` switch among precomputed offline HTML editions without recompiling the print layout or changing the source content. The real-browser captures above use Chromium `161.0.8219.4` at a `390 × 844` CSS-pixel viewport: 100% and 150% Web type show the semantic page and readable MathML, and the right panel shows a long formula scrolling inside its own 347-pixel container (367 pixels of content at 150%) while the page stays 390 CSS pixels wide. This is browser viewport emulation, not a physical-phone test; see [mobile browser validation](docs/mobile-validation.md) and [showcase provenance](docs/showcase.md).

## Quick start

Install [Rust](https://rustup.rs/) and a native linker. The [toolchain](rust-toolchain.toml) is pinned. The first build downloads and compiles Typst and other dependencies. Sample fonts are bundled. The CLI needs no window toolkit. The optional desktop viewer is built from source and needs a graphical session with OpenGL support; no prebuilt `.app` or DMG is distributed or implied.

To build from the v0.1.0 source release, download `inkfacet-0.1.0-20261228-src.tar.gz` and `SHA256SUMS.txt` from the [GitHub Release](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.1.0), verify the archive with `sha256sum -c SHA256SUMS.txt` (or `shasum -a 256 -c SHA256SUMS.txt` on macOS), extract its single `inkfacet-0.1.0/` directory and run the commands below from that directory. This is a source-only Developer Preview; no prebuilt application, installer or registry package is published.

### Build and render from the CLI

```sh
git clone https://github.com/dongyaotalk/inkfacet.git
cd inkfacet
cargo run --locked -- render examples/chord.typ chord.png
cargo run --locked -- render examples/chord.typ chord-4x.png --page 1 --scale 4
```

Open the two PNGs in the current directory. At the default 2 pixels per point the 400 × 200 pt page gives the 800 × 400 image above. The second command produces 1600 × 800 pixels. Use an output directory on a filesystem that supports hard links. Choose new filenames for repeat runs. Existing files are protected.

#### Try your own document

Replace `examples/chord.typ` with a trusted local entry file. Its parent directory is the project root. InkFacet compiles the document and exports one physical page without bleed.

| Option | Meaning and defaults |
| --- | --- |
| `--page`, `--scale` | Start at physical page 1 regardless of printed numbering. Fractional scales work. The default scale is 2 for `render` and `edition`, and 1 for `demo`. |
| `--font-dir` | Add static fonts from one directory. The Chinese sample font has very limited coverage. For your own text, supply fonts and set the family in the source. |
| `--max-input-bytes`, `--max-resource-bytes` | Project files and extra fonts share 64 MiB (67108864 bytes) by default. Imported font and image copies share 128 MiB (134217728 bytes). Pass both limits in bytes. |
| `--max-pixels`, `--max-work-bytes` | Defaults are 16777216 pixels and 128 MiB (134217728 bytes) of working buffers, with a fixed 64 MiB per surface. Compilation and decoding have separate costs. |

The importer handles static outlines, native math, solid paths, bounded dashed/dotted strokes, analytic linear/radial shape fills, transforms, clips, transparent PNGs and unprofiled static JPEGs. Ordinary PNGs use bilinear enlargement and area reduction along aligned axes. Select `scaling: "pixelated"` in Typst for nearest-neighbor sampling. System fonts and remote packages are disabled. Unsupported gradient types/mixing spaces, unsupported dash patterns, color or variable fonts, SVG and embedded PDF return errors. See [support and exit codes](docs/decisions/0008-phase-c.md). Bounded shape dashes on current main support odd/even intervals, signed phase, round/square dots and caps/joins (see [decision 0020](docs/decisions/0020-dashed-strokes.md)); invalid or excessive geometry returns an error before allocating a target. This is post-v0.1.0 work. Current main also supports self/parent-relative continuous shape fills with linear and verified radial geometry, sRGB and bounded Oklab conversion, including transparent stops. Rendering is analytic within each viewport, not a container texture. Conic, sharp/discontinuous, resolved spot-color, text/stroke/background gradients and offset radial focal disks in Typst remain errors; see [decision 0021](docs/decisions/0021-shape-gradients.md).

[Try a five-page Chinese chapter](examples/chapter/README.md) with fractions, radicals and sums. Open page four with `cargo run --locked -- render examples/chapter/chapter.typ target/lesson.png --font-dir examples/chapter --page 4`.

### Export both editions from one source

`inkfacet edition` exports reflowable HTML and a PNG of one physical page from restricted Chinese Markdown by default, and also accepts validated chapter HTML or JSON with an explicit `--input-format chapter-html|chapter-json`. It can add a deterministic EPUB 3.3 package from the same parse and verified image set. Use `--columns 1|2` for print, `--web-scale` for Web type and `--body-font` with `--font-dir` for both. Page, scale, pixel and working-buffer options match `render`. `--input-format markdown` selects the default explicitly; chapter inputs require paired `--font-dir DIR --body-font FAMILY`, accept `--assets-dir DIR` for a controlled image root (default: the input parent), and allow `--allow-content-newlines` only with `chapter-json`. Chapter exports use one parse, one checked asset snapshot and one print compilation, then deliver standalone HTML with embedded figures, print PNG(s) and an optional chapter EPUB. Input format is never guessed and parse failure never switches carriers; exit status 2 is invalid/conflicting arguments, 3 input, resource, font, compile, page-limit or import failures, 4 render/output budgets and 5 protected targets or filesystem failures.

`--html OUTPUT.html` and `--png OUTPUT.png` are required and must be distinct new `.html` and `.png` files; `--columns` accepts only `1` or `2`, and every numeric option must be positive. `--web-scale` scales Web type; when matching fonts are supplied with `--font-dir`, `--body-font` overrides both print and Web body and heading families. Add `--epub OUTPUT.epub` with `--epub-id ID`, `--epub-language LANG` and `--epub-modified YYYY-MM-DDThh:mm:ssZ` to request the third output; `--epub-title TITLE` is optional and otherwise uses the first verified section title. The EPUB destination must be a new `.epub` file distinct from the input and other outputs, and metadata is validated before compilation. Without `--epub`, commands, exit codes and outputs remain unchanged; supplying EPUB metadata without `--epub` is rejected.

Keep figures such as `images/mark.png` under the source directory. The CLI checks every referenced static PNG or JPEG, including those outside the selected print page. It rejects symlinks, URLs, animations and embedded ICC profiles. You can move the HTML alone and still see the figures offline. The original image bytes, including metadata, travel with it. Fonts remain separate. JPEG input accepts 8-bit baseline or progressive grayscale and three-component RGB/YCbCr (.jpg/.jpeg); CMYK/YCCK, ICC, multi-picture and unsupported frames are rejected. The CLI preflights dimensions before decoding each distinct asset. Resource limits bound image copies, not total Typst or decoder memory.

- The Markdown file, distinct image paths and extra fonts share `--max-input-bytes`. The CLI checks the sum of width × height × 4 per distinct path against `--max-resource-bytes`. Importing the selected page still has its own check against that limit.
- The complete HTML is capped at 128 MiB. Each reference adds its full Base64 payload again.
- Choose two or three new paths on filesystems that support hard links. The CLI syncs every requested temporary file, then links HTML, PNG and the optional EPUB in that order. If a later link fails, it removes earlier outputs only after verifying they still match the original open handles, preserving and reporting any replacement or cleanup failure. Other writers, forced exit or power loss can leave partial results; multi-file publication is not crash-atomic. See [edition delivery](docs/decisions/0015-edition-delivery.md) and [EPUB editions](docs/decisions/0019-epub3-edition.md).

#### Export every print page

Add `--book-dir NEWDIR` to export every physical print page and the portable HTML from one compilation. It cannot be combined with `--html`, `--png` or an explicit `--page`; `--columns`, `--web-scale`, `--body-font`, `--font-dir`, `--scale` and the shared budgets keep their meaning. `NEWDIR` must be a new directory without `..` or a trailing path separator. The CLI parses and compiles the source once, then imports, renders and streams physical pages 1, 2, … in order, releasing each page before the next. It writes `index.html` (the same HTML as single-page mode), fixed-width `page-0001.png` … files, an optional `publication.epub` when `--epub publication.epub` is requested with the same metadata flags, and finally `manifest.tsv`.

- `--max-pages N` bounds the physical page count. The default is 256 and the accepted range is 1 to 9999, matching four-digit fixed-width names that sort in page order. Exceeding the limit fails with exit status 3 before creating `NEWDIR`.
- `--max-output-bytes N` bounds the cumulative bytes of `index.html`, all page PNGs, an optional `publication.epub` and `manifest.tsv` in bytes. The default is 268435456 (256 MiB). The manifest reservation is counted before writing, streaming stops when a page would exceed the limit, and the run fails with exit status 4.
- `manifest.tsv` is a UTF-8, tab-separated version 1 manifest with `format_version`, `page_count`, `index_file`, `index_bytes`, optional `epub_file publication.epub` and `epub_bytes` lines when EPUB output is present, the column header `page`, `file`, `width_px`, `height_px`, `scale`, `bytes` and one row per physical page recording actual dimensions, scale and written bytes. The EPUB is written and verified before the final manifest; the manifest is published last without overwriting an existing file and is the completion marker: a directory without a valid manifest is incomplete.
- Exit status 2 reports invalid or conflicting arguments, 3 input, content, asset, compile, page-limit or import failures, 4 render or output-byte budget failures and 5 output or filesystem failures, including an existing directory, file or symlink. On failure the CLI removes only files still matching this run's open handles, preserves and reports foreign entries, and removes the directory only when it is empty. A forced exit can leave a directory without `manifest.tsv`; treat it as incomplete, inspect it, move or delete it yourself and rerun into a new directory. Multi-file publication is not crash-atomic. See [complete edition delivery](docs/decisions/0018-complete-edition.md).

#### Inspect chapter HTML or JSON without writing outputs

`inkfacet inspect INPUT --input-format chapter-html|chapter-json` is a read-only preflight for the restricted chapter profile. It prints the outline and structure counts first, then validates every referenced static PNG or JPEG under the input's parent directory (or `--assets-dir DIR`), sharing one snapshot per unique relative path while charging each HTML occurrence against the 128 MiB payload cap. Unsafe paths, symlinks, case conflicts, animations, ICC profiles, media mismatches and over-budget files are rejected before rendering or publication. Missing or invalid assets are listed once with group key, part ordinal and relative path, followed by `diagnostics: total=... missing=... shown=... omitted=...` (at most 64 rows are shown while the total stays visible), and the command exits 3 without creating outputs. `--structure-only` opens no images or fonts and reports `assets=unchecked` and `fonts=unchecked`. Paired `--font-dir DIR --body-font FAMILY` runs an explicit static-font `cmap` coverage preflight with no system fallback; it is not shaping or layout proof and reports missing code points with owning node metadata, exiting 3 when coverage is insufficient. `--allow-content-newlines` is valid only with `chapter-json`, and conflicting flags exit 2. Inspect never fetches network resources, creates files or prints full chapter text; `--max-input-bytes` and `--max-resource-bytes` match the edition budgets. `inkfacet edition` uses the same format values through `--input-format markdown|chapter-html|chapter-json` (default `markdown`) and the same checked snapshots for its three carriers; see the next section.

```sh
cargo run --locked -- inspect examples/edition/chapter-html/chapter.html --input-format chapter-html --font-dir examples/chapter --body-font "InkFacet Chapter"
```

#### Deliver chapter HTML or JSON through edition

`inkfacet edition INPUT --input-format chapter-html|chapter-json` reuses the shared chapter reader, controlled asset snapshots and font preflight, then delivers the same three carriers in single-page mode (`--html OUTPUT.html`, `--png OUTPUT.png`, optional `--epub OUTPUT.epub`) or complete-book mode (`--book-dir NEWDIR`, optional `--epub publication.epub`, final `manifest.tsv`). One parse, one checked asset snapshot and one print compilation serve every output; missing later assets are rejected before compilation or publication. HTML embeds every figure and remains readable when moved alone. Strict JSON, opt-in Content-only raw newlines (`--allow-content-newlines`, chapter-json only) and raw HTML are explicit carriers, never guessed. The `--font-dir`/`--body-font` pair is required for chapter modes; `--assets-dir DIR` replaces the default input-parent image root; conflicting flags or output paths exit 2, source/resource/font/compile/page/import failures exit 3, render/output budgets exit 4 and protected targets or filesystem publication failures exit 5. See [the chapter fixture commands and error examples](examples/edition/chapter-html/README.md).

```sh
cargo run --locked -- edition examples/edition/chapter-html/chapter.json --input-format chapter-json --book-dir target/chapter-book --epub publication.epub --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN --epub-modified 2026-01-01T00:00:00Z --columns 2 --scale 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py target/chapter-book/publication.epub
```

#### Emit a reflowable EPUB 3.3 edition

The content crate emits deterministic reflowable EPUB 3.3 packages with `emit_epub`, and `inkfacet edition --epub OUTPUT.epub` delivers the same package from the CLI. It uses the same explicit-ID document tree, caller-supplied `EpubMetadata` (identifier, title, BCP 47 language and UTC `dcterms:modified`; the clock is never consulted) and validated static PNG or JPEG `EpubResource` values shared with the other outputs. The package places the exact stored `mimetype` first, fixes ZIP timestamps and metadata, writes `package.opf`, `nav.xhtml` and `content.xhtml` with XHTML5 and MathML (including inline math), preserves author IDs, links, notes and figure alternatives, and adds `EditionKind::Epub3` layout anchors for bookmark recovery. The content crate also exports `emit_chapter_epub` for a validated `ChapterDocument`: it keeps one single-spine `content.xhtml`, mirrors parent-child sections as nested `nav.xhtml` toc lists and `h1`–`h3` headings, and emits one figure with one caption per image-table group whose ordered parts use relative `images/<path>` links, typed PNG/JPEG media, caption or `第 N 片` alternatives and one shared archive entry for repeated paths. The independent checker validates nested navigation depth/order/labels, heading levels, unique IDs/fragments, manifest closure, MIME/CRC and table part count/order while still accepting legacy flat packages. Chapter CLI delivery is available through `inkfacet edition --input-format chapter-html|chapter-json` above; the T43 chapter validation report records fresh external EPUBCheck v5.4.0 results and a real Thorium reading-system smoke test, while other readers and devices remain unverified. SVG, remote images, APNG and ICC profiles are rejected. No EPUB reader or importer is included. See [decision 0019](docs/decisions/0019-epub3-edition.md) and the independent [check-epub.py](scripts/check-epub.py) checker.

```sh
cargo run --locked -p inkfacet-content --example epub -- \
  examples/edition/chord-note.md target/chord-note.epub \
  --identifier urn:inkfacet:example:chord-note \
  --title "弦课：弦的中点与弦长" \
  --language zh-CN \
  --modified 2026-12-28T00:00:00Z
```

The CLI can write print PNG, Web HTML and EPUB together from one parse; choose new output filenames for every run:

```sh
cargo run --locked -- edition examples/edition/chord-note.md --html target/triple.html --png target/triple.png --epub target/triple.epub --epub-id urn:inkfacet:example:chord-note --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

In `--book-dir` mode, pass `--epub publication.epub` with the same metadata flags to add the EPUB inside the new directory; it is validated and recorded in `manifest.tsv` before the manifest is published. The example and library writer remain useful directly from Rust, and `python3 scripts/check-epub.py target/triple.epub` independently checks the package without adding a Cargo dependency.

#### Formulas, inline math and IDs

Write a display formula as `$$ a / {b + c} $$ {#ratio alt="a divided by the sum of b and c"}`. Both editions show the full sum below a fraction bar. Parentheses stay visible. Braces group terms, so `{a + b}^2` prints as `(a + b)²`. Each trimmed expression accepts up to 16 KiB of ASCII, 1,024 syntax tree nodes and 32 edges from root to leaf. See the [formula rules and examples](docs/decisions/0013-m1-editions.md).

Write inline math inside a paragraph or note with single dollars, for example `把弦长记成 $L$，把弓高记成 $h$。`. Typst receives native inline math while HTML receives `<math display="inline">` with an escaped accessible name. References are recognized first, so `$` inside a link label stays text; `\$` writes a literal dollar, and ordinary amounts such as `$5 与 $10 元` stay text. Double-dollar math remains block-only. Simple expressions use normalized names such as `x_i` and `x_i^2`, while complex expressions use an AST-derived Chinese reading such as `r 减 h`. Inline math adds no global IDs; bookmark logical text includes the accessible names and stays stable across single/two-column print, 100%/150% Web type and inserted paragraphs. The grammar also supports same-operator relation chains (such as `0 < e < h`), explicit application `apply(y, x)`, bounded summation `sum(i, 1, n, ...)` and point sequences `points(O, M, B)`; multiplication must be explicit `*`, while mixed relations, arbitrary functions and LaTeX/Typst passthrough are rejected. Try the complete [six-section bridge lesson](examples/edition/bridge.md), which preserves the original 18 inline expressions and five display equations. See [inline math rules](docs/decisions/0016-inline-math.md).

Use a unique ID starting with an ASCII letter for each section and block. Links point to section IDs. HTML keeps author IDs such as `intro` and `intro-title` unchanged and reserves `_if_heading_` for generated heading IDs.

Try the [two-section chord lesson](examples/edition/README.md) from the repository root. The source, marker and print font are included.

```sh
cargo run --locked -- edition examples/edition/chord-note.md --html target/chord-note.html --png target/chord-note.png --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

Open `target/chord-note.html` and follow the link to the second section to see why the chord measures 8 cm. Expand the measurement note in the first section. In `target/chord-note.png` the same note appears as a footnote beneath the two columns. Choose two new filenames to run the command again.

Export every print page of the five-page bridge lesson in two columns into a new directory:

```sh
cargo run --locked -- edition examples/edition/bridge.md --book-dir target/bridge-book --columns 2 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

The new directory holds `index.html`, `page-0001.png` through `page-0004.png` and the final `manifest.tsv`; with `--columns 1 --scale 1.25` the same command writes five 525 × 744 pages. Add `--epub publication.epub --epub-id urn:inkfacet:example:bridge --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z` to place a deterministic EPUB in the same directory and record its size in the manifest, or choose a new directory for each run:

```sh
cargo run --locked -- edition examples/edition/bridge.md --book-dir target/bridge-book-epub --epub publication.epub --epub-id urn:inkfacet:example:bridge --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z --columns 2 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

#### Validate mobile layouts in real browsers

Long formulas in the HTML editions scroll locally without widening the page, and notes, references and formula figures work by keyboard as well as pointer. An optional [check-mobile.py](scripts/check-mobile.py) script uses an isolated Playwright environment outside Cargo and temporary local files (no uploads) to measure [chord-note](examples/edition/README.md) and [bridge](examples/edition/bridge.md) at 320, 375, 390 and 430 CSS pixels and 100/150/200% Web type in Chromium and WebKit, plus desktop, no-font and long-formula controls; it also checks the T25 `--book-dir` output. Downloading browsers is only needed for this optional script, not `scripts/check.sh`.

```sh
python3 -m venv target/mobile-venv
target/mobile-venv/bin/python -m pip install playwright
target/mobile-venv/bin/playwright install chromium
target/mobile-venv/bin/playwright install webkit
CARGO_BUILD_JOBS=1 cargo build --locked -p inkfacet-cli
target/mobile-venv/bin/python scripts/check-mobile.py
```

The [mobile validation report](docs/mobile-validation.md) records the environment, full matrix, actual glyph/fallback evidence, DOM range results and the boundary that WebKit simulation is not a physical iPhone test. Use `--help` for options such as `--engine` and `--keep-artifacts`.

#### Validate chapter editions across layouts and readers

The optional [check-chapter.py](scripts/check-chapter.py) script accepts `--cli PATH` and is independent of production dependencies. Its deterministic mode checks the public chapter fixture's three carriers, 39 anchors, outline, body, table captions/order, embedded images, independent EPUB structure, four print column/scale layouts, repeated assets, a generated long chapter, near/over input, page and output budgets, missing continuation image failure and protected targets; `scripts/check.sh` runs this mode without network, browser or Java. Full mode adds real Chromium and WebKit cells (320/375/390/430 CSS px × 100/150/200% Web type), offline asset loading, reflow, image pixels, keyboard/DOM Range behavior, external EPUBCheck when available, viewer headless measurements/RSS/cancellation, and Thorium reading-system smoke evidence recorded separately from emulation. Missing runtimes are reported as gaps (exit 2), not passes.

```sh
CLI="$PWD/target/release/inkfacet"
python3 scripts/check-chapter.py --deterministic --cli "$CLI"
target/mobile-venv/bin/python scripts/check-chapter.py --cli "$CLI"
```

The [chapter validation report](docs/chapter-validation.md) keeps structural, browser-emulation, desktop-viewer, validator and real reading-system observations in separate layers, with reproducible missing-image and over-limit failures and explicit unverified limits.

### Launch the optional desktop viewer

The [standalone Rust example](examples/viewer/README.md) uses the same CPU renderer in two modes. The first command prints ten bounded views of the five-page chapter without opening a window. The second opens the chapter in a native egui window. Turn to page 4, try 125% and 200%, then drag and zoom around a point. Switch to 圆与弦 for the diagram. Glow presents the pixels. The CLI has no window dependencies. Search in the native Find field, step through bounded hits, then choose Text or Box to select verified clusters and explicitly Copy. Geometry is a diagnostic overlay; the example does not perform OCR. The desktop window also has a fixed **Bridge editions** showcase for the bundled bridge lesson: switch one/two-column print layouts (five/four pages), recover the quote through a strict range bookmark and inspect its projected page geometry, choose 100/150/200% offline Web type, and explicitly export a bounded new HTML file, copy its local path or hand it to the default browser without a shell. The fixed bridge entry still accepts only its embedded image-free fixture; separate trusted local chapter HTML/JSON and restricted Markdown editions (for example `chapter.json` and `chord-note.md` with images and explicit static fonts) use the optional `desktop` build's same entry and shared preparation library as the CLI. Their **Local** tab offers a real Contents tree jump, one/two-column print switching with snapshot reuse and old-layout fallback on failure, Web 100/150/200% without recompiling print, explicit bounded offline HTML export with identity-checked copy/browser handoff, stale-frame/text/selection invalidation, four memory bounds and an explicit Chinese UI font diagnostic. Both Bridge and Local tabs also offer explicit **Location path**, **Save location** and **Load location** controls for one verified single-page paragraph selection, storing a versioned 64 KiB-bounded local JSON record without page geometry; restore requires unique strict resolution and exact projection on column changes or relaunch and rejects stale, missing, ambiguous, wrong-resource or unsupported selections without jumping. Location files stay local, require explicit action and warn that excerpts/context may be sensitive. The legacy `.typ` paths remain unchanged.

```sh
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml -- --headless
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --release --locked --manifest-path examples/viewer/Cargo.toml --features desktop
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml --features desktop -- --headless examples/edition/chapter-html/chapter.json --input-format chapter-json --font-dir examples/chapter --body-font "InkFacet Chapter"
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml --features desktop -- examples/edition/chord-note.md --input-format markdown --font-dir examples/chapter --body-font "InkFacet Chapter"
```

Use a graphical session with OpenGL support for the desktop command; the optional `desktop` feature selects eframe, egui and Glow and enables the platform clipboard feature. The [viewer README](examples/viewer/README.md) documents the full controls, search and selection limits, bounded cancellation and geometry diagnostics.

## Architecture and entry points

[Architecture](docs/architecture.md) describes the page/scene boundary, Typst import, CPU rendering and edition pipeline. The workspace keeps each responsibility in a small crate:

- [scene](crates/scene/src/lib.rs) owns geometry, paint order, typed resource slots, target checks and errors; it contains no backends, UI or document compiler types.
- [render-cpu](crates/render-cpu/src/lib.rs) owns prepared pages, path conversion, clipping, static outlines, image sampling, raster pixels, PNG bytes, cooperative cancellation and generation-guarded reader sessions; layout and shaping stay outside it.
- [import-typst](crates/import-typst/src/lib.rs) owns trusted local project policy, Typst compilation, physical page selection, scene conversion and the optional page text index and queries.
- [content](crates/content/src/lib.rs) owns the restricted explicit-ID Chinese content model, the separate validated hierarchical [ChapterDocument](crates/content/src/chapter.rs) view, bounded formula ASTs, legacy Markdown print-Typst, chapter print-Typst (`emit_chapter_typst`), semantic-HTML, chapter-HTML and EPUB 3.3 emitters, `LayoutMap` data and `Bookmark` locators; browser layout, HTML parsing and EPUB reading stay outside it.
- [edition-input](crates/edition-input/src/lib.rs) is an unreleased library for bounded chapter input reading and host assets: strict JSON envelopes, opt-in raw LF/CRLF only inside `Data.Data.Content` with LF normalization and a count/first-interval warning, explicit raw UTF-8 HTML fragments, a restricted chapter HTML tokenizer/reader with one-pass entity normalization producing the shared `ChapterDocument`, shared `load_chapter_file`/`AssetLoader` host helpers for controlled-root static PNG/JPEG snapshots and budgets (using already locked `png 0.18.1`, `skrifa 0.50.0`, `zune-core 0.5.5` and `zune-jpeg 0.5.17`), explicit static-font `cmap` coverage preflight with no system fallback (`check_font_coverage`), and staged chapter print compilation (`compile_chapter_print`) that validates geometry, compiles through the pinned `inkfacet-import-typst` path with an explicit font directory, cleans its temporary project and attaches physical `PageLocation` values. A compact `SourceMap` maps decoded HTML bytes to raw source bytes and typed errors report decoded HTML and raw-input byte spans without echoing bodies. `inkfacet inspect` uses these helpers read-only; the content crate's chapter HTML emitter consumes the shared model and validated snapshots via `emit_chapter_html`, and chapter print uses `emit_chapter_typst` plus `compile_chapter_print_from_snapshots` from one checked snapshot map. `inkfacet edition` exposes explicit `--input-format markdown|chapter-html|chapter-json` (default `markdown`) and uses this shared chapter pipeline for single-page and book delivery.
- [cli](crates/cli/src/main.rs) owns command selection, arguments and exit status, the built-in demo scene, edition assets, the read-only chapter `inspect` preflight, optional EPUB delivery, the complete-edition book pipeline, streaming PNG output and file publication.

The [viewer](examples/viewer/README.md) is a separate, optional Rust example built on these public crates, with its own lockfile and `desktop` feature; it is not a core dependency of the renderer or CLI. With `desktop` it also uses the shared `inkfacet-edition-input` preparation library for trusted local chapter HTML/JSON and restricted Markdown editions, including checked images, fonts, print layouts and cached offline Web editions. Root workspace checks do not run the example; its Linux workflow builds the desktop feature, exercises both modes without opening a native window, runs the local chapter-json, chapter-html and Markdown headless paths, and watches the shared edition-input and public edition-fixture paths.

### Choose an entry point

| Goal | Start here |
| --- | --- |
| Explore the CLI | Run `cargo run --locked -- --help` for options, `cargo run --locked -- --version` for the version, or `cargo run --locked -- demo circle.png` for the [hand-built scene](examples/README.md). |
| Inspect chapter HTML or JSON | Run `cargo run --locked -- inspect INPUT --input-format FORMAT` (`chapter-html` or `chapter-json`); it prints structure, checks static PNG/JPEG assets under a controlled root and optionally preflights paired static-font `cmap` coverage without writing outputs or fetching network resources. |
| Draw a page from Rust | Build a [PageScene](crates/scene/src/lib.rs) with positioned static glyphs, paths, clips and premultiplied images. Call [render](crates/render-cpu/src/lib.rs) with a scale and optional region. |
| Pan and zoom | Prepare a [snapshot](crates/render-cpu/src/prepare.rs) once, drop the input and request new views. A [bounded view](crates/render-cpu/tests/prepared.rs) can reuse visible tiles at the same scale. |
| Cancel obsolete work | Use [CancelToken and Session](crates/render-cpu/src/session.rs) to cancel at tile boundaries and reject stale-generation renders or commits. A pre-cancelled request emits no surface events and leaves the view untouched; completed same-scale tiles stay consistent within `Limits`. |
| Import a Typst page in Rust | [Compile](crates/import-typst/src/lib.rs) a trusted project, then call [Document::import](crates/import-typst/src/import.rs) with a one-based physical page. The [complete sample](examples/chord.typ) includes native math, paths and a transparent PNG. `Document::label_positions()` exposes 1-based physical page and top-left point locations as pure data for content anchors. |
| Inspect text on a physical page | `Document::page_size_pt(n)` reads the page extent. `Document::page_text(n)` returns [owned text and glyph clusters](docs/decisions/0017-page-text-index.md) with selection quads, optional ink bounds and label evidence. Check `coverage()` and run boundaries before using the text. Page byte ranges are local to that layout. |
| Find and copy text | [Page queries](crates/import-typst/src/text_query.rs) return complete glyph clusters and page-space quads. Use `PageText::search`, `hit_test`, `select_rect` and `select_between`. For multiple pages check `Document::search` results for a resume cursor and coverage gaps. Literal matches stay on one page. |
| Save a range | Use `Bookmark::from_range` and `resolve_strict` with a stable ID and resource/revision keys. For labeled paragraphs use `emit_typst_indexed` and [verify the complete text](crates/content/tests/text_locations.rs) before drawing highlights. `LayoutMap::logical_text` and `Bookmark::from_layout_range` expose verified layout ranges, and the optional viewer's explicit local **Save location**/**Load location** controls persist one verified paragraph selection as a bounded local JSON record with unique strict layout projection and no OCR or external reader sync. Inline math names map only as a whole. |
| Emit print, Web and EPUB editions with `inkfacet-content` | Parse a [restricted Chinese document](crates/content/src/lib.rs) whose elements carry explicit IDs; block and [inline](docs/decisions/0016-inline-math.md) formulas parse to bounded ASTs with visible precedence grouping. Emit print Typst, semantic HTML or a deterministic [EPUB 3.3 package](docs/decisions/0019-epub3-edition.md) with target-specific escaping, optionally attach pure-data `PageLocation` anchors from the Typst importer through `LayoutMap`, then recover a [bookmark](crates/content/src/locator.rs) across column, font-size, layout and insertion changes. Locators stay content-level; browser layout and EPUB reading remain outside this crate. |
| Validate mobile layouts | Run [check-mobile.py](scripts/check-mobile.py) in an optional Playwright environment to measure Chromium and WebKit at 320–430 CSS px and 100/150/200% Web type; see [mobile validation](docs/mobile-validation.md). |
| Read chapter input in Rust | The unreleased [inkfacet-edition-input](crates/edition-input/src/lib.rs) exposes `decode`/`decode_with_limits`, `parse_chapter`/`parse_chapter_with_limits` with `InputFormat::JsonStrict`, `InputFormat::JsonContentNewlines` and `InputFormat::HtmlFragment`, plus `load_chapter_file`, `AssetLoader` and `check_font_coverage` for controlled-root static PNG/JPEG snapshots, budgets and explicit static-font `cmap` preflight. Defaults include 64 MiB source, 16 MiB decoded content, 32 MiB span map, JSON depth 32 and HTML depth 16/token and text budgets; duplicate keys, unknown visible elements, unsafe markup, ambiguous image sources, symlinks, media mismatches and over-budget assets are rejected, while typed errors report reasons and spans without echoing input. `inkfacet inspect` exposes the read-only checks, and `inkfacet-content`'s `emit_chapter_html`, `emit_chapter_typst` and `emit_chapter_epub` consume `ChapterDocument` plus caller-validated values; `inkfacet edition --input-format chapter-html|chapter-json` reuses these host helpers and one checked asset snapshot for HTML, PNG and EPUB delivery. |
| Model chapter structure in Rust | The validated [ChapterDocument](crates/content/src/chapter.rs) represents level 1–3 sections with parent pointers, ordered paragraphs and image tables with one caption and ordered parts. Raw keys map reversibly to `s`/`p`/`t` hex content IDs, one `walk()` traversal drives 39 fixture nodes (7 sections, 29 paragraphs, 3 tables), `image_references()` lists table parts, and [chapter tests](crates/content/tests/chapter_model.rs) prove hierarchy, duplicate/span checks, continuation stability, layout mapping and bookmark recovery. The [chapter HTML reader tests](crates/edition-input/tests/chapter_html.rs) parse all three fixture carriers into this model, `inkfacet inspect` reports its structure and bounded assets read-only, and [chapter web tests](crates/content/tests/chapter_web.rs) plus [chapter delivery tests](crates/edition-input/tests/chapter_delivery.rs) cover the chapter HTML emitter; `inkfacet edition` consumes this model through its chapter modes; see [decision 0023](docs/decisions/0023-chapter-model.md). |
| Emit offline chapter HTML in Rust | `inkfacet-content` exposes `emit_chapter_html` for a validated `ChapterDocument`: it emits nested `section` landmarks and a nested navigable `nav` table of contents with `h1`–`h3`, one `figure` per image-table group with one caption before ordered `img` parts, escaped text/attributes/paths, single-part caption alternatives and multi-part ` 第 N 片` alternatives, `data-source-kind="table"` plus an `aria-description` that a raster table cannot convey cells (never a fabricated ARIA data table), `Theme`-driven CSS and bounded responsive images. It reuses `HtmlBuffer`, `EmbeddedImage`, and `LayoutMap::from_chapter`, charges every repeated Base64 occurrence against the HTML byte limit, fails on missing or mismatched media, preserves one-to-one DOM anchors and keeps the portable output offline when moved. See [chapter web tests](crates/content/tests/chapter_web.rs) and [chapter delivery tests](crates/edition-input/tests/chapter_delivery.rs). |
| Lay out a Chinese chapter for print in Rust | `inkfacet-content::emit_chapter_typst` emits two-em-indented CJK paragraphs, literal-numbered `h1`–`h3` headings, one top caption bound to the first non-breakable image-table part and ordered non-breakable continuation blocks with single `ContentId` labels on the existing `420 × 595 pt` print profile (one or two columns). Images use supplied pixel geometry and `fit: "contain"`; missing/invalid geometry or a part below `48 pt × 32 pt` returns a typed error naming table, part and path. `inkfacet-edition-input::compile_chapter_print` validates snapshots, preflights explicit static-font `cmap` coverage, compiles through the pinned Typst importer with a clean-on-exit temporary project, rejects warnings and returns `CompiledChapterPrint::located_layout()` with physical `PageLocation` values while preserving chapter anchors. See [decision 0025](docs/decisions/0025-chapter-print.md), [chapter print tests](crates/content/tests/chapter_print.rs) and [edition-input chapter print tests](crates/edition-input/tests/chapter_print.rs); CLI chapter modes compile through the snapshot-sharing `compile_chapter_print_from_snapshots` path. |

**Why draw a region?** A 16,384 × 16,384 RGBA8 page takes 1 GiB. A [512 × 512 viewport](crates/render-cpu/tests/raster.rs) needs a 1 MiB output. Temporary tiles, masks, source data and encoding cost extra. See [measurements and limits](docs/decisions/0005-phase-b.md).

## Performance and validation

Only measurements with a recorded baseline, platform and method are quoted here. The CPU warm-frame numbers below measure repeated renderer drawing on one stated machine; they are not application startup time and do not establish that InkFacet is generally faster than Typst.

[Long-page measurements](docs/decisions/0006-long-page.md) compare first draw, distant jumps and continuous zoom on a 512-row page.

[Real-page checks](docs/decisions/0011-m0c.md) cover five Chinese pages, math, images and memory peaks. All 28 page/scale combinations reassembled exactly. After the [bounded glyph cache](docs/decisions/0012-glyph-cache.md), median repeated CPU drawing of the fourth page at 2× was 2.33 ms here versus 1.48 ms with the retained Typst page on one Intel Mac; cold draws, CLI timings and peak-memory trade-offs remain in the two reports.

The [release checklist](docs/release.md) records the v0.1 developer-candidate clean-tree rehearsal, the R01 acceptance evidence, its Linux/macOS/Reference results and the v0.1.0 source-only release record. [Mobile browser validation](docs/mobile-validation.md) records real Chromium and WebKit measurements and their emulation boundary; [showcase provenance](docs/showcase.md) records how the README captures were produced.

## Current capabilities and limitations

- Supported document features are static outlines, native math, solid paths, bounded dashed/dotted strokes, analytic linear/radial shape fills, transforms, clips, transparent PNGs and unprofiled static JPEGs for trusted Typst projects; supported Chinese sources are restricted explicit-ID Markdown with sections, paragraphs, notes, controlled relative PNG/JPEG figures, inline/display formula ASTs and intra-document section references. System fonts and remote packages are disabled. Unsupported gradient types/mixing spaces, unsupported dash patterns, color or variable fonts, SVG and embedded PDF are rejected with errors. See [support and exit codes](docs/decisions/0008-phase-c.md).
- The desktop viewer is a diagnostic viewer and an optional integration example, not a general editor or WebView. Its fixed **Bridge editions** demo accepts only the embedded image-free bridge fixture; trusted local chapter HTML/JSON and restricted Markdown (such as `chord-note.md`) are opened explicitly through the shared preparation library with paired static fonts and checked assets. It does not parse HTML itself or open untrusted files.
- PDF and EPUB import, general LaTeX import, GPU rendering, a general browser layout engine inside the library and variable or color fonts are outside the current scope. EPUB output accepts controlled static PNG or supported JPEG resources; multi-file CLI publication is not crash-atomic and the Rust interfaces remain experimental.
- Current main includes the unreleased `inkfacet-edition-input` library for bounded chapter JSON-envelope and raw-HTML-fragment input decoding, its restricted chapter HTML reader, shared controlled-root asset/font host helpers, the shared `ChapterDocument` model in `inkfacet-content`, its offline chapter HTML emitter (`emit_chapter_html`, with nested TOC, single-caption split image tables, embedded validated assets and `LayoutMap` anchors), its chapter print layout path (`emit_chapter_typst` plus snapshot-sharing `compile_chapter_print_from_snapshots`, with literal-numbered headings, bound table captions, safe continuation-part pagination, explicit geometry errors and located `LayoutMap` anchors), and its chapter EPUB emitter (`emit_chapter_epub`); `inkfacet inspect` and `inkfacet edition --input-format chapter-html|chapter-json` use these chapter helpers for single-page and book delivery.
- Compilation and the viewer operate on trusted local inputs: Typst compilation has no sandbox or hard memory ceiling, and the viewer must not open untrusted files. InkFacet is not a service for untrusted documents.
- Browser validation runs real Chromium and WebKit engines under viewport emulation at narrow widths and several Web type sizes. It does not claim verification on a physical iPhone or Android device; see [mobile validation](docs/mobile-validation.md).

## Roadmap, contributing, license and security

See the [roadmap](docs/roadmap.md) for milestones and engineering direction, and the [release checklist](docs/release.md) for candidate evidence and release records. Version `0.1.0` is an initial source-only Developer Preview; no binaries or registry packages are distributed.

### Versioning policy

- Stable releases and tags follow SemVer: Cargo version `0.1.0` pairs with Git tag `v0.1.0`. During 0.x, incompatible changes use minor versions and compatible fixes use patch releases; complete API stability before 1.0 is not promised.
- Development snapshots use a valid SemVer prerelease such as `0.2.0-dev.YYYYMMDD.N`, where `YYYYMMDD` is the Asia/Shanghai build or snapshot date and `N` is a positive serial starting at 1 for that base version and day, without leading zeros. Snapshot tags, if separately authorized, may use `v0.2.0-dev.YYYYMMDD.N`. Published versions are never overwritten or reused; ordinary commits stay identified by Git SHA and do not automatically change versions or create date tags.
- Release titles use the formal SemVer and actual Beijing release date, for example `InkFacet v0.1.0 · 2026-12-28`. The v0.1.0 release is a source-only Developer Preview built from source with the pinned Rust toolchain and native linker; it is not an API-stability promise.

### Contribute with or without AI

**Building, rendering and testing require no model account.** For coding assistance, choose a client and configure the model and credentials in that client. The repository supplies shared instructions and an optional DeepSeek launcher.

| Coding tool or model | Project entry point |
| --- | --- |
| OpenAI Codex | [AGENTS.md](AGENTS.md) |
| Claude Code · Claude | [CLAUDE.md](CLAUDE.md) |
| Gemini CLI · Gemini | [GEMINI.md](GEMINI.md) |
| GitHub Copilot · Cursor | [Copilot](.github/copilot-instructions.md) · [Cursor](.cursor/rules/inkfacet.mdc) |
| DeepSeek via Claude Code | [Session launcher and offline check](DEEPSEEK.md) |
| Other clients or local models | Supply [the same instructions](AGENTS.md) in the session. |

Keep secrets and private documents out of prompts. Review [data boundaries and task examples](docs/ai-workflow.md). Start with a [claimed Issue](WORKFLOW.md), then open one linked PR. Run the checks with Bash and Python 3.10+ before submission.

```sh
cargo test --workspace --locked
bash scripts/check.sh
```

### License and security

Original work is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). The [sample font](examples/fonts/README.md) uses SIL OFL 1.1. See [third-party notices](THIRD_PARTY.md), [security reporting](SECURITY.md) and the [release checklist](docs/release.md).