# InkFacet · 墨棱

**One source, multiple editions.**
An open-source document rendering engine written in Rust.

[简体中文](README.zh-CN.md) · [Architecture](docs/architecture.md) · [Chapter validation](docs/chapter-validation.md) · [Desktop viewer](examples/viewer/README.md) · [Showcase provenance](docs/showcase.md) · [Roadmap](docs/roadmap.md) · [Release checklist](docs/release.md) · [Contribute](CONTRIBUTING.md)

[![CI](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml)
[![Dependencies](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml)

> **Latest release: [v0.2.0 Developer Preview](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0) (2026-12-30, Beijing).** Source only, published at 13:32:31 UTC+8. Chapter HTML/JSON input, `inspect`, paper/Web/EPUB delivery, JPEG, bounded dashed strokes and analytic gradients, and local Viewer editions and reading locations are included. No prebuilt application, installer, binary, registry package or container is distributed.

## Download v0.2.0 and build

- [Source archive — inkfacet-0.2.0-20261230-src.tar.gz](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/inkfacet-0.2.0-20261230-src.tar.gz) (6,632,652 bytes)
- [SHA256SUMS.txt](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/SHA256SUMS.txt)
- Tagged source commit: [`8d6bf588200ef9e0a7e1d51ae4e7b48f532cc2b5`](https://github.com/dongyaotalk/inkfacet/commit/8d6bf588200ef9e0a7e1d51ae4e7b48f532cc2b5)
- Archive SHA-256: `cf40681e39c89aa9487e51f7486cc2b78bb4bffe3fad56bd77be4284e35f0018`
- Exact tagged-commit CI (5 workflows, 7 jobs passed): [Linux/Windows CI](https://github.com/dongyaotalk/inkfacet/actions/runs/52684180987) · [Dependencies](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181037) · [Viewer](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181051) · [Fixed Typst fixtures](https://github.com/dongyaotalk/inkfacet/actions/runs/52684288850) · [macOS](https://github.com/dongyaotalk/inkfacet/actions/runs/52684294909)

Download both files to a fresh directory, verify before extraction, and enter the archive's single root. On Linux use `sha256sum -c SHA256SUMS.txt` in place of `shasum` if needed.

```sh
shasum -a 256 -c SHA256SUMS.txt
tar -xzf inkfacet-0.2.0-20261230-src.tar.gz
cd inkfacet-0.2.0
cargo run --locked -- --version
```

Expect `inkfacet 0.2.0`. Build from source with pinned Rust/Cargo 1.100.1 and a native linker; the first Cargo invocation retrieves missing dependencies and builds them. Sample fonts are bundled; the CLI needs no window toolkit. The archive is immutable and contains the frozen **pre-publication** documentation, so some archive text still says “unreleased candidate.” This website's post-release documentation differs from that archived record; the tag and bytes have not been changed. See the [release notes](docs/release-notes-0.2.0.md) and [verified release record](docs/release.md#v020-published-source-only-developer-preview-2026-12-30). For a Git checkout of the exact tag, use `git clone --branch v0.2.0 https://github.com/dongyaotalk/inkfacet.git`; current `main` may later contain newer work.

Run the chapter/build examples below from the extracted or cloned source root. Repository-specific checks that require Git metadata (`check-project.py`, `git diff --check` and `check.sh`) must use a Git checkout, not the unpacked archive. Choose a new output path on repeat runs; existing files and directories are protected.

## Start with a chapter

The shortest path through v0.2.0 takes one trusted chapter from an explicit HTML fragment or JSON envelope to three deliverables: a read-only structure check, a semantic offline HTML edition and print PNGs, and an optional EPUB 3.3 package. The public seven-section fixture in [examples/edition/chapter-html](examples/edition/chapter-html/README.md) is original project content under MIT OR Apache-2.0. It has 39 semantic anchors, three captioned tables and four image parts across three carriers.

![Two real 2-column InkFacet CLI renders of the public chapter.json fixture at 1.25x and 2x print scales. Each crop shows the same page-2 caption 表 2 上下片的复核图, the orange/red first part and the purple/teal continuation part, followed by their explanatory paragraph.](docs/images/inkfacet-chapter-print.png)

Both panels are crops of separate real CLI renders of `chapter.json` with `--columns 2`: the left at `--scale 1.25` (525 × 744 px pages) and the right at `--scale 2` (840 × 1190 px pages). The crop shows the page-2 right column with the table 2 caption, first part `b1.jpg` (orange corner/red band), continuation part `b2.jpg` (purple corner/teal band, no repeated caption) and the following paragraph. It is a comparison of two separate outputs, not a native book spread. Commands, crop offsets and hashes are recorded in [docs/showcase.md](docs/showcase.md).

![A real Chromium viewport at 390 by 844 CSS pixels with 150% Web type, showing the offline chapter HTML reflowed on a narrow screen: section 3.3 heading, two wrapped paragraphs, the caption 表 2 上下片的复核图, the orange/red first image, the purple/teal continuation image and the following paragraph.](docs/images/inkfacet-chapter-web.png)

The same public fixture in a real Chromium `161.0.8219.4` viewport at `390 × 844` CSS pixels, device scale factor 2, `150%` Web type (`24 px` body text). The page width stays `390` CSS pixels and the text reflows beside the caption and both ordered images. This is browser viewport emulation, not a physical phone. Provenance and measured geometry are in [docs/showcase.md](docs/showcase.md); the full browser, print, budget and reading-system matrix is in [docs/chapter-validation.md](docs/chapter-validation.md).

**A reading position survives a layout change.** In the native Mac viewer, the five-page, one-column JSON edition saves the selected character `记` in the sentence `先记下读数，再复核一次。`. After quitting and opening the equivalent HTML fixture in two columns (three pages), **Load location** highlights the same character, not just page 1. These are separate windows from the recorded v0.2.0 pre-release validation, not screenshots of the v0.1.0 archive.

| Save · JSON · 1 column | Restore after relaunch · HTML · 2 columns |
| --- | --- |
| ![Native viewer saves the highlighted 记 at node p303236, UTF-8 range 3 to 6, in the single-column chapter.](docs/images/inkfacet-chapter-viewer-single.png) | ![Fresh native viewer restores p303236, range 3 to 6, and highlights 记 in the left column of a different print layout.](docs/images/inkfacet-chapter-viewer-restored.png) |

[Open the full-size captures and reproduce the steps](docs/showcase.md#native-chapter-viewer-t441).

### 1. Inspect all three chapter carriers without writing files

```sh
cargo run --locked -- inspect examples/edition/chapter-html/chapter.html --input-format chapter-html --font-dir examples/chapter --body-font "InkFacet Chapter"
cargo run --locked -- inspect examples/edition/chapter-html/chapter.json --input-format chapter-json --font-dir examples/chapter --body-font "InkFacet Chapter"
cargo run --locked -- inspect examples/edition/chapter-html/multiline.txt --input-format chapter-json --allow-content-newlines --font-dir examples/chapter --body-font "InkFacet Chapter"
```

These three commands inspect the HTML fragment, strict JSON envelope and Content-only multiline JSON carrier. Each prints `structure: ok`, `levels: 3`, `sections: 7`, `nodes: 39`, `paragraphs: 29`, `groups: 3`, `references: 4`, `unique_resources: 4`, the seven-entry outline and the font summary `unique_chars=220 missing_chars=0` for the bundled static `InkFacet Chapter` face; the multiline carrier additionally reports `newline-warning: count=22 first=bytes 177..178` in the stdout inspection report. `inspect` creates no output files, fetches no network resources and prints no full chapter text. `--structure-only` opens no images or fonts and reports `assets=unchecked` and `fonts=unchecked`; missing or invalid assets are listed with group key, part ordinal and relative path.

### 2. Export HTML, print PNG and EPUB in one run

```sh
cargo run --locked -- edition examples/edition/chapter-html/chapter.json --input-format chapter-json --html target/chapter-edition.html --png target/chapter-edition.png --epub target/chapter-edition.epub --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN --epub-modified 2026-01-01T00:00:00Z --columns 2 --scale 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py target/chapter-edition.epub
```

One parse produces all three single-page outputs: self-contained offline HTML, one print PNG and a deterministic EPUB 3.3 package. The HTML embeds every table part as a data URL, so moving the HTML alone keeps the figures offline; fonts are not embedded, and browser typography depends on the device font stack when the bundled face is unavailable. The PNG is 840 × 1190 at the default `--scale 2`; `--scale 1.25` produces 525 × 744. `scripts/check-epub.py` independently checks the ZIP, XML, navigation and table-part closure. Strict HTML (`chapter.html` with `--input-format chapter-html`) and compatible multiline JSON (`multiline.txt` with `--input-format chapter-json --allow-content-newlines`) carry the same content; outputs are deterministic for the same metadata and options.

### 3. Select one physical page for print output

```sh
cargo run --locked -- edition examples/edition/chapter-html/chapter.json --input-format chapter-json --html target/chapter-page2.html --png target/chapter-page2.png --page 2 --columns 2 --scale 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

`--page 2` selects the second one-based physical page for the print PNG; the HTML remains the complete semantic edition. In the two-column fixture, page 2 contains table 2's caption, first part and continuation part. Omitting `--page` selects page 1. `--page` is rejected with `--book-dir`, which always exports every page in order.

### 4. Open the local chapter in the optional viewer

```sh
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml --features desktop -- --headless examples/edition/chapter-html/chapter.json --input-format chapter-json --font-dir examples/chapter --body-font "InkFacet Chapter"
```

The `desktop` feature links the same shared chapter preparation into the viewer's Local path; `--headless` exercises the local chapter entry without opening a window. Run the same command without `--headless` in a graphical session with OpenGL support for the Local tab's Contents, print-column, Web-scale, explicit export and save/load-location controls. Headless runs still check document glyph coverage; actual native window interaction is a separate environment-specific check. On post-v0.2.0 development main, the native Viewer uses a responsive workbench around the real page: a 48-point top bar, collapsible 240-point Contents/Search/Bookmarks navigation, a separate 280-point Paper/Web/UI-text/Diagnostics inspector, explicit Open and HTML-only Export panels, and a small-window returnable panel view. It uses eframe’s built-in basic UI fonts and official system-font fallback instead of registering example document subsets as UI fonts. An unresolved UI scalar is reported separately; install an authorized system font and reopen. Explicit document fonts and exports are unchanged. This does not change the published v0.2.0 archive.

### 5. Export the complete book directory and EPUB

```sh
cargo run --locked -- edition examples/edition/chapter-html/chapter.json --input-format chapter-json --book-dir target/chapter-book --epub publication.epub --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN --epub-modified 2026-01-01T00:00:00Z --columns 2 --scale 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py target/chapter-book/publication.epub
```

`target/chapter-book/` contains `index.html`, ordered fixed-width `page-0001.png` through `page-0003.png`, `publication.epub`, and finally `manifest.tsv`, the completion marker. With `--columns 1 --scale 1.25` the same fixture writes five 525 × 744 pages. `--book-dir` must be a new directory and cannot be combined with `--html`, `--png` or `--page`; `--max-pages` defaults to 256 (range 1–9999) and `--max-output-bytes` defaults to 268435456 bytes. EPUBCheck v5.4.0 and a Thorium Reader 3.5.1 smoke test are recorded separately in [chapter validation](docs/chapter-validation.md).

### Chapter input rules: fonts, assets and `data-src`

- **Explicit carrier.** `--input-format chapter-html|chapter-json` is required for chapter mode and is never guessed from a suffix; parse failures never fall back to another carrier. Markdown stays the default when `--input-format` is omitted or `--input-format markdown` is given. `--allow-content-newlines` is valid only with `chapter-json`; conflicting flags exit 2.
- **Static fonts only.** Chapter modes require paired `--font-dir DIR --body-font FAMILY`. Only static OTF/TTF/TTC/OTC faces in that explicit directory are scanned; system fonts and network packages are disabled. The coverage preflight checks `cmap` membership only, not shaping or layout, and the bundled `InkFacet Chapter` face is a limited subset. Supply your own static fonts for text outside its coverage.
- **Controlled image root.** Relative image paths resolve under the input file's parent by default, or under `--assets-dir DIR` when supplied. The fixture encodes each table part as an image with `data-src="tables/a.png"` inside an ordered `data-image="true"` wrapper (an empty `src=""` is allowed when `data-src` is non-empty; a conflicting pair or two empty sources fails). Paths must be safe relative spellings: absolute paths, URLs, backslash spellings, empty/dot/percent segments, symlinks, non-regular entries, case conflicts and the reserved `edition.typ` name are rejected. Static PNG and 8-bit baseline/progressive JPEG files are validated to their final chunk/scan; animations, embedded ICC profiles, media-type mismatches and truncated or trailing data fail. Every referenced asset is checked before compilation or publication, even if it is not on the selected print page; missing later parts fail with exit 3 and leave no new outputs.
- **JSON newlines.** Strict `chapter-json` rejects raw line breaks inside `Data.Data.Content`. `--allow-content-newlines` accepts raw LF or CRLF only inside that JSON string, normalizes each to LF and reports the count and first interval in `inspect` stdout and emits an `edition` warning on stderr, without changing rendered bytes. The committed `multiline.txt` fixture carries the compatible variant; `--allow-content-newlines` is not valid for `chapter-html`.

The chapter commands share the same parse, checked asset snapshot map and print compilation. Exit status is `2` for invalid or conflicting arguments, `3` for input, content, asset, font, compile, page-limit or import failures, `4` for render or output-byte budgets and `5` for protected targets or filesystem publication failures. See [the chapter fixture guide](examples/edition/chapter-html/README.md) for the three carriers, error examples and provenance.

## Command-line options and exit status

Run `cargo run --locked -- --help` for the authoritative help. The v0.2.0 options are:

| Group | Options | Meaning and defaults |
| --- | --- | --- |
| Commands | `render INPUT.typ OUTPUT.png`, `edition INPUT …`, `inspect INPUT …`, `demo OUTPUT.png`, `--help`, `--version` | Render one Typst page, export an edition, inspect a chapter read-only, draw the built-in demo or print help/version. |
| Shared | `--page N`, `--scale N`, `--font-dir DIR` | Physical page starting at 1 (default 1; rejected with `--book-dir`); pixels per point (`render`/`edition` default 2, `demo` 1); add static fonts from one directory. |
| Shared budgets | `--max-input-bytes N`, `--max-resource-bytes N`, `--max-pixels N`, `--max-work-bytes N` | Defaults: 67108864 source/local files/fonts; 134217728 copied fonts and decoded images; 16777216 pixels per page (also 64 MiB per surface); 134217728 live surfaces or target plus PNG buffers. |
| Edition | `--input-format FORMAT`, `--allow-content-newlines`, `--assets-dir DIR` | `markdown` (default), `chapter-html` or `chapter-json`; raw LF/CRLF inside JSON Content (chapter-json only); controlled chapter image root (default: input parent). |
| Edition outputs | `--html OUTPUT.html`, `--png OUTPUT.png`, `--columns 1\|2`, `--web-scale N`, `--body-font FAMILY` | Required single-page HTML and print PNG; print columns (default 1); Web type scale (default 1); override body/heading family. `--body-font` with `--font-dir` is required in chapter modes. |
| EPUB | `--epub OUTPUT.epub`, `--epub-id ID`, `--epub-language LANG`, `--epub-modified UTC`, `--epub-title TITLE` | Optional deterministic EPUB 3.3 output. ID, BCP 47 language and UTC `YYYY-MM-DDThh:mm:ssZ` time are required with `--epub`; title defaults to the first verified section title. |
| Book | `--book-dir NEWDIR`, `--epub publication.epub`, `--max-pages N`, `--max-output-bytes N` | New directory for `index.html`, ordered `page-NNNN.png`, optional `publication.epub` and final `manifest.tsv`. Page limit 1–9999 (default 256); cumulative output default 268435456 bytes. |
| Inspect | `--input-format chapter-html\|chapter-json`, `--allow-content-newlines`, `--assets-dir DIR`, `--structure-only`, `--font-dir DIR`, `--body-font FAMILY` | Read-only structure/assets/font preflight; no files, network or full-text output. `--structure-only` skips images and fonts; font flags are paired. |
| Exit | `0`, `2`, `3`, `4`, `5` | Success; invalid/conflicting arguments; input/content/asset/compile/page-limit/import failure; render or output-byte budget failure; output/filesystem failure. |

Supported chapter and Markdown content is deliberately restricted: chapter HTML uses sibling `section` landmarks (`h1`–`h3`), keyed paragraphs, figure groups with one caption `h4`, one empty placeholder `h4` and ordered `data-image="true"` wrappers; unknown visible elements, active markup, scripts, styles, event attributes, external links and unsafe asset paths are rejected. The exact profile and budgets are in [decision 0022](docs/decisions/0022-chapter-input.md), [decision 0024](docs/decisions/0024-chapter-assets.md) and [decision 0025](docs/decisions/0025-chapter-print.md). Typst import covers trusted static local projects within the documented subset; PDF, EPUB, LaTeX and arbitrary HTML/Markdown input, a general browser layout engine, GPU drawing and untrusted-document isolation are outside scope.

## Verify a Git checkout

```sh
cargo run --locked -- --help
cargo run --locked -- --version
python3 scripts/check-project.py
git diff --check
bash scripts/check.sh
```

`--version` prints `inkfacet 0.2.0` for the published v0.2.0 archive and this version of the workspace and `inkfacet 0.1.0` for the published v0.1.0 archive; compare `--help` and the Git commit to tell them apart; the version string alone does not identify a post-release commit. `check.sh` runs deterministic offline checks (including the chapter fixture, captured text/print layout and mobile/EPUB script tests) after dependencies are available. Browser and reading-system checks are optional and separate:

```sh
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p inkfacet-cli
CLI="$PWD/target/release/inkfacet"
python3 scripts/check-chapter.py --deterministic --cli "$CLI"
```

The full `scripts/check-chapter.py` run needs Playwright and its Chromium/WebKit browsers in `target/mobile-venv`, and optionally EPUBCheck (`INKFACET_EPUBCHECK` or the documented local path); missing runtimes exit 2 as reported gaps. The old mobile baseline is `scripts/check-mobile.py` with the same optional Playwright environment. Exact setup, results and unverified physical-device limits are in [mobile validation](docs/mobile-validation.md) and [chapter validation](docs/chapter-validation.md).

## Other working entry points

### Typst pages and the hand-built demo

```sh
cargo run --locked -- render examples/chord.typ target/chord.png
cargo run --locked -- render examples/chapter/chapter.typ target/lesson.png --font-dir examples/chapter --page 4
```

InkFacet compiles trusted local Typst projects, imports one physical page and draws it on the CPU with no intermediate PDF. The default `--scale 2` makes the 400 × 200 pt chord page 800 × 400; the five-page Chinese chapter page 4 is 833 × 1089 at 2×. `cargo run --locked -- demo target/demo.png` draws the original hand-built chord lesson. Outputs require new paths and a filesystem that supports hard links. Static outlines, native math, solid paths, bounded dashed/dotted strokes, analytic linear/radial shape fills, transforms, clips, transparent PNGs and unprofiled static 8-bit JPEGs are supported; system fonts and remote packages are disabled. See [Typst support and exit codes](docs/decisions/0008-phase-c.md), [dashed strokes](docs/decisions/0020-dashed-strokes.md) and [shape gradients](docs/decisions/0021-shape-gradients.md).

### Restricted Chinese Markdown editions

```sh
cargo run --locked -- edition examples/edition/chord-note.md --html target/chord-note.html --png target/chord-note.png --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

Markdown remains the default edition input. The same `edition` options, `--book-dir`, `--epub` and budgets work for explicit-ID restricted Markdown; PDF/EPUB/LaTeX input is not accepted. The two-section chord lesson and the six-section bridge lesson preserve their public fixtures and original five-page Typst reference. See [examples/edition/README.md](examples/edition/README.md), [examples/edition/bridge.md](examples/edition/bridge.md) and [formula and inline-math rules](docs/decisions/0016-inline-math.md). Long display formulas scroll inside their own `.formula` container; notes, references and formula figures are keyboard reachable. The real Chromium/WebKit 72-cell baseline is recorded in [mobile validation](docs/mobile-validation.md):

![Three real Chromium 390 by 844 CSS pixel viewport captures of offline HTML from bridge.md: Web type at 100% and 150% with readable Chinese text and MathML, plus the same 150% page with a long formula scrolled inside its own container while the page width stays 390 CSS pixels.](docs/images/inkfacet-mobile-web.png)

### Optional desktop viewer

```sh
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml -- --headless
```

The isolated [viewer example](examples/viewer/README.md) has its own lockfile. The command above runs the default headless demonstration (ten bounded views of the five-page chapter, no window). Building with `--features desktop` needs a graphical session with OpenGL support; it enables native navigation, pan/zoom, literal find, verified cluster selection and explicit Copy, the fixed image-free **Bridge editions** showcase, and the **Local** tab for trusted chapter HTML/JSON and restricted Markdown editions with paired static fonts. Both Bridge and Local tabs can explicitly save/load a verified paragraph location as a bounded local JSON record; no OCR, image-cell inference, external reader sync or automatic file operation is provided. The release-profile desktop capture below is from the published-viewer workflow; [docs/showcase.md](docs/showcase.md) records its provenance:

![InkFacet desktop viewer showing page 1 of 5 of the Chinese bridge lesson at 125% zoom, with 半径 in the Find field, 0 / 13 hits on 5 scanned pages with partial mapping, and real glyph highlights on the page.](docs/images/inkfacet-playground.png)

The fixed **Bridge editions** view switches one/two-column print layouts (five/four pages), resolves a strict quote bookmark across layouts and caches offline Web HTML at 100%/150%/200%:

![Side-by-side comparison of two separate InkFacet Viewer states of the public bridge lesson in Bridge editions: single-column print is 5 pages and two-column print is 4 pages, with the quote 把半径记成 r highlighted at two different page positions while the quote range stays [126..143].](docs/images/inkfacet-editions.png)

No prebuilt `.app`, installer or binary is distributed. Native Windows/Linux viewer UI, physical mobile devices, real pinch zoom and readers other than the recorded macOS Thorium smoke test remain unverified.

## Published v0.1.0 versus v0.2.0

| Area | Published v0.1.0 source archive (2026-12-28) | Published v0.2.0 source archive (2026-12-30) |
| --- | --- | --- |
| Typst render and demo | `render`, `demo`, PNG pages, solid paths, native math, PNG images | Adds static JPEG input, bounded dashed/dotted strokes and analytic shape gradients |
| Restricted Markdown edition | `edition` with HTML, one print PNG, `--book-dir` and budgets | Adds optional `--epub` and `publication.epub`; legacy Markdown output remains byte-identical |
| Chapter HTML/JSON | Not present; no `inspect`, `--input-format`, chapter model or chapter emitters | `inspect`, three-carrier chapter parsing, chapter HTML, print layout, EPUB navigation, single-page and book delivery |
| Desktop viewer | Typst chapter/chord preview, fixed Bridge showcase, search and selection | Adds explicit Local chapter HTML/JSON and Markdown editions, cached Web scales, explicit export and Save/Load location |
| Verification reports | Mobile Chromium/WebKit 72-cell baseline and earlier release evidence | Adds chapter 24-cell matrix, EPUBCheck 5.4.0, headless viewer RSS/cancellation and a macOS Thorium 3.5.1 smoke test |
| Version and artifacts | `0.1.0` source archive `inkfacet-0.1.0-20261228-src.tar.gz` plus `SHA256SUMS.txt` on the [v0.1.0 release](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.1.0) | `0.2.0` source archive [inkfacet-0.2.0-20261230-src.tar.gz](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/inkfacet-0.2.0-20261230-src.tar.gz) and [SHA256SUMS.txt](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/SHA256SUMS.txt) on the [v0.2.0 release](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0); no binary, installer or registry package |

Both versions are source-only Developer Previews. The [v0.1.0 archive and verification file](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.1.0) unpack to `inkfacet-0.1.0/`. Do not infer chapter, `inspect`, EPUB, JPEG, dashed/gradient or Local-viewer support from that historical archive; those features are part of v0.2.0. Refer to the [release record](docs/release.md#v020-published-source-only-developer-preview-2026-12-30) for the exact tagged commit, verification and unchanged-archive policy.

## Limits, fonts, privacy and release boundaries

- **Trusted local input only.** Typst compilation and the viewer are not a sandbox and have no execution timeout; do not open untrusted documents. Chapter input is a restricted, validated profile rather than a general HTML parser; unsupported markup, unknown attributes, external URLs and unsafe paths fail with typed errors. Report security issues through [SECURITY.md](SECURITY.md), never in a public issue with private material.
- **Fonts.** Only explicitly supplied static fonts are used; system font discovery, font downloads, variable fonts, color fonts, SVG/bitmap fonts and arbitrary font fallback are rejected or unsupported. The bundled sample fonts are renamed subsets of Noto Serif CJK SC Regular 2.003 under SIL OFL 1.1; see [THIRD_PARTY.md](THIRD_PARTY.md), [examples/chapter/OFL.txt](examples/chapter/OFL.txt) and [examples/fonts/OFL.txt](examples/fonts/OFL.txt). HTML embeds no fonts and falls back to the browser's local stack, while print uses the explicit font directory. `cmap` coverage is a membership check, not a shaping/layout guarantee.
- **Assets and outputs.** Images are validated static PNG or 8-bit baseline/progressive JPEG resources; animations, ICC profiles, SVG and embedded PDF are unsupported. HTML embeds the original image bytes as data URLs (including any image metadata), so treat an exported HTML like the source document. EPUB and HTML outputs contain the original images, notes and text; output files are created at new paths and may be partially present after forced termination or filesystem failure (multi-file publication is not crash-atomic). The manifest is the only completed-book marker; a directory without `manifest.tsv` is incomplete.
- **Browser, viewer and reader limits.** Chromium and WebKit observations are real desktop engines in emulated viewports, not physical iPhone/Android tests. The desktop viewer requires a graphical OpenGL session; native Windows/Linux viewer UI is unverified. The single real reading-system smoke test used Thorium Reader 3.5.1 on macOS for one TOC jump and table continuation; other readers, assistive technology and mobile reader apps are unverified. No portable performance guarantee is claimed.
- **Privacy.** Building, rendering, inspecting and testing perform no upload; browser validation serves the single local HTML file from `127.0.0.1` with non-exact requests aborted. Inspect prints structure and bounded diagnostics, never full chapter text, and error messages do not echo whole documents. Saved viewer location files stay local, are written only on explicit Save, use exclusive creation and warn that excerpts/context may contain sensitive text. The showcase images and fixtures in this repository are original public project material; no private document, filename, path, screenshot or conversation is included.
- **Release boundary.** v0.2.0 is a source-only Developer Preview. Tests and documentation do not authorize a future binary, tag, release, registry package or protection-rule change. See the [release checklist](docs/release.md) for the manual gate and historical evidence.

## Architecture and API entry points

[Architecture](docs/architecture.md) describes the page/scene boundary, Typst import, CPU rendering and edition pipeline. The workspace keeps each responsibility in a small crate:

- [scene](crates/scene/src/lib.rs) owns geometry, paint order, typed resource slots, target checks and errors; it contains no backends, UI or document compiler types.
- [render-cpu](crates/render-cpu/src/lib.rs) owns prepared pages, path conversion, clipping, static outlines, image sampling, raster pixels, PNG bytes, cooperative cancellation and generation-guarded reader sessions.
- [import-typst](crates/import-typst/src/lib.rs) owns trusted local project policy, Typst compilation, physical page selection, scene conversion, optional page text indexes and queries.
- [content](crates/content/src/lib.rs) owns restricted explicit-ID Chinese Markdown and the separate validated `ChapterDocument`, formula ASTs, print Typst, semantic HTML, chapter HTML/EPUB emitters, `LayoutMap` and `Bookmark` locators. It does not rasterize, parse HTML or read EPUB.
- [edition-input](crates/edition-input/src/lib.rs) is the workspace library for bounded chapter JSON-envelope/HTML input decoding, the restricted chapter HTML reader, controlled-root static PNG/JPEG snapshots and budgets, explicit static-font `cmap` preflight and staged chapter print compilation. `inspect` uses it read-only; `edition` uses it for chapter delivery.
- [cli](crates/cli/src/main.rs) owns command selection, arguments, exit status, the built-in demo, edition assets, read-only `inspect`, optional EPUB delivery, complete-book publication and streaming PNG output.

| Goal | Start here |
| --- | --- |
| Run the CLI | `cargo run --locked -- --help`, `--version`, or `demo target/demo.png`; inspect any output with `--help` rather than guessing options. |
| Inspect or export a chapter | Use the `inspect` and `edition --input-format chapter-html\|chapter-json` commands above; the profile is [decision 0022](docs/decisions/0022-chapter-input.md) and the fixture guide is [chapter-html/README.md](examples/edition/chapter-html/README.md). |
| Draw a Typst page from Rust | Build a [PageScene](crates/scene/src/lib.rs), call [render](crates/render-cpu/src/lib.rs) with a scale and optional region, or compile/import with [import-typst](crates/import-typst/src/lib.rs). |
| Pan, zoom and cancel | [Prepare](crates/render-cpu/src/prepare.rs) a snapshot once; use [CancelToken and Session](crates/render-cpu/src/session.rs) to cancel at tile boundaries and reject stale generations. |
| Read text on a page | `Document::page_size_pt`, `Document::page_text` and [text queries](crates/import-typst/src/text_query.rs) expose owned glyph clusters, search and selection quads; [page-text decision](docs/decisions/0017-page-text-index.md) records limits. |
| Save and recover a range | Use `LayoutMap::logical_text`, `Bookmark::from_layout_range` and strict resource/revision resolution; inline math names map as whole atoms. The viewer's explicit Save/Load location controls use the same verified projection rules. |
| Emit print, Web and EPUB | Use `inkfacet-content`: restricted Markdown `emit_typst`/`emit_html`/`emit_epub`, or validated chapter `emit_chapter_html`, `emit_chapter_typst` and `emit_chapter_epub`; see [chapter web tests](crates/content/tests/chapter_web.rs), [chapter print decision](docs/decisions/0025-chapter-print.md) and [EPUB decision 0019](docs/decisions/0019-epub3-edition.md). |
| Run browser or chapter acceptance | [check-mobile.py](scripts/check-mobile.py) and [check-chapter.py](scripts/check-chapter.py) stay outside production Cargo dependencies; reports are [mobile validation](docs/mobile-validation.md) and [chapter validation](docs/chapter-validation.md). |
| Open the optional viewer | [examples/viewer/README.md](examples/viewer/README.md) documents the native and `--headless` routes, fixed Bridge showcase, Local tab, memory bounds and export/location boundaries. |

## Performance and validation

Only measurements with a recorded baseline, platform and method are quoted here. CPU warm-frame numbers measure repeated renderer drawing on one stated machine; they are not application startup time and do not establish that InkFacet is generally faster than Typst.

[Long-page measurements](docs/decisions/0006-long-page.md) compare first draw, distant jumps and continuous zoom on a 512-row page. [Real-page checks](docs/decisions/0011-m0c.md) cover five Chinese pages, math, images and memory peaks; all 28 page/scale combinations reassembled exactly. After the [bounded glyph cache](docs/decisions/0012-glyph-cache.md), median repeated CPU drawing of the fourth page at 2× was 2.33 ms here versus 1.48 ms with the retained Typst page on one Intel Mac; cold draws, CLI timings and peak-memory trade-offs remain in the two reports.

[Chapter validation](docs/chapter-validation.md) records the pre-publication validation evidence for v0.2.0: 24 Chromium/WebKit cells (444 assertions), four print column/scale layouts, repeated-asset and 25-section long-chapter runs, exact/over input/page/output budgets, missing continuation-image failure, EPUBCheck v5.4.0 results for seven packages, headless viewer first/warm/jump/zoom timings, peak RSS, managed buffers and SIGTERM cancellation, and a separate macOS Thorium Reader 3.5.1 smoke test. [Mobile validation](docs/mobile-validation.md) records the 72-cell Chromium/WebKit baseline (1912 assertions); [showcase provenance](docs/showcase.md) records how every README capture was produced; [release checklist](docs/release.md) keeps the v0.1.0 historical rehearsals and current validation records separate.

## Roadmap, contributing, license and security

See the [roadmap](docs/roadmap.md) for milestones and engineering direction, the [release checklist](docs/release.md) for candidate and publication evidence, and the [v0.2.0 release notes](docs/release-notes-0.2.0.md). Version `0.2.0` is the latest published source-only Developer Preview. Later commits on `main` are identified by their own Git SHA and are not that archive.

### Versioning policy

- Stable releases and tags follow SemVer: Cargo `0.1.0` pairs with Git tag `v0.1.0`, and `0.2.0` with `v0.2.0`. During 0.x, incompatible changes use minor versions and compatible fixes use patch releases; complete API stability before 1.0 is not promised.
- Development snapshots use a valid SemVer prerelease such as `0.2.0-dev.YYYYMMDD.N`, where `YYYYMMDD` is the Asia/Shanghai build or snapshot date and `N` is a positive serial starting at 1 for that base version and day, without leading zeros. Snapshot tags, if separately authorized, may use `v0.2.0-dev.YYYYMMDD.N`. Published versions are never overwritten or reused; ordinary commits stay identified by Git SHA and do not automatically change versions or create date tags.
- Release titles use the formal SemVer and actual Beijing date, for example `InkFacet v0.2.0 · 2026-12-30`. Both published versions are source-only Developer Previews built from source with the pinned Rust toolchain and native linker; neither is an API-stability promise. Publication of later versions requires separate authorization.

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

Review Rust changes against the [four acceptance criteria](WORKFLOW.md#rust-acceptance). Check data flow, type boundaries and capability contracts. Verify resource cleanup and recovery after failures.

Keep secrets and private documents out of prompts. Review [data boundaries and task examples](docs/ai-workflow.md). Start with a [claimed Issue](WORKFLOW.md), then open one linked PR. Run checks with Bash and Python 3.10+ before submission.

```sh
cargo test --workspace --locked
bash scripts/check.sh
```

### License and security

Original work is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). The sample fonts use SIL OFL 1.1. See [third-party notices](THIRD_PARTY.md), [security reporting](SECURITY.md) and the [release checklist](docs/release.md).