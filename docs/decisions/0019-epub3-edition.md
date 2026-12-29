# 0019 · Deterministic EPUB 3.3 content edition

**Status** · Accepted

## Problem and constraints

The verified Chinese lesson already has an explicit-ID document tree, stable IDs, offline image resources, structured inline and display mathematics and two emitters (print Typst and semantic HTML). A reflowable EPUB edition should preserve those semantics, navigation, links, notes, figure alternatives and content-level bookmarks without introducing a second authoring source.

The content crate must stay free of external production dependencies and `#![forbid(unsafe_code)]`. EPUB output must be deterministic: publication metadata comes from the caller (identifier, title, BCP 47 language and a validated UTC `dcterms:modified`; the host clock is never read), ZIP timestamps are fixed, and identical inputs produce byte-identical packages. The package must conform to the OCF layout with an exact stored `mimetype` first, a container document, OPF 3.0 manifest/spine/navigation metadata and well-formed XHTML5 with MathML; malformed or conflicting resources are rejected rather than silently skipped. Only approved static PNG resources are supported in this step; JPEG belongs to T29, CLI EPUB output is delivered by T28 below, and EPUB reading/importing is outside the scope.

## Alternatives and evidence

- **Reuse the semantic HTML document and wrap it in an archive.** HTML output is not XML: void elements are unclosed, it lacks the OPF/nav/container documents, namespace declarations and the manifest `mathml` property required when MathML is present, and its anchors are document-local rather than readable-system URIs. Renaming a few tags would not satisfy XHTML5/XML parsing or the EPUB content model. The chosen implementation instead serializes XML from the typed document and reuses the existing MathML lowering from `html_emit.rs`.
- **Use an external ZIP/XML crate.** This would add production dependencies to `inkfacet-content`, violating its zero-dependency and no-unsafe constraints and changing the locked dependency graph. A minimal standard-library stored ZIP writer with fixed headers and checked ZIP32 arithmetic is sufficient for a controlled memory-resident package of this size.
- **Store arbitrary files or use a general ZIP API.** This risks unbounded paths, duplicate entries, nondeterministic metadata, compression differences and ZIP64 ambiguity. The writer in `crates/content/src/epub_zip.rs` accepts only controlled relative entry names, stored entries, fixed DOS time `1980-01-01 00:00:00`, zero flags/extra fields and checked ZIP32 limits. It rejects duplicate or case-conflicting paths, unsafe names, an absent/incorrect first `mimetype`, and archives beyond the 16-bit entry or 32-bit byte/offset limits. It uses the standard IEEE CRC-32 polynomial with known vectors (`""` → `0`, `"123456789"` → `0xCBF43926`, `"hello"` → `0x3610A686`).

Evidence on macOS 15.8.5 x86_64 (8 GB Intel Mac) with Rust/Cargo 1.100.1, in the repository root:

```text
export CARGO_BUILD_JOBS=1
cargo test --locked -p inkfacet-content --test epub
```

result: 7 passed, 0 failed. The integration tests cover deterministic byte equality, ZIP headers/central directory/CRC-32, all expected archive entries, XML well-formedness and escaping, metadata validation, invalid/duplicate/dangling documents, missing/extra/duplicate/case-conflicting/malformed resources, static-PNG rejection of empty/GIF/JPEG/corrupt/truncated input, safe image paths, the complete 6-section/24-paragraph/18-inline/5-display bridge fixture with all 35 IDs, inline-only MathML manifest declaration, and bookmarks across print single/two-column, Web 100%/150% and EPUB layouts with insertion and ambiguity.

```text
cargo test --locked -p inkfacet-content
```

result: 73 passed, 0 failed (2 library unit tests, 8 bridge, 27 editions, 7 epub, 21 parse, 8 text_locations).

The public example and independent standard-library checker were exercised from a fresh temporary directory, with two identical generations compared byte-for-byte:

```text
cargo run --locked -p inkfacet-content --example epub -- --help
python3 scripts/check-epub.py --help
cargo run --locked -p inkfacet-content --example epub -- examples/edition/chord-note.md /tmp/inkfacet-t27-samples/chord-note.epub --identifier urn:inkfacet:example:chord-note --title '弦课：弦的中点与弦长' --language zh-CN --modified 2026-12-28T00:00:00Z
cargo run --locked -p inkfacet-content --example epub -- examples/edition/chord-note.md /tmp/inkfacet-t27-samples/chord-note-2.epub --identifier urn:inkfacet:example:chord-note --title '弦课：弦的中点与弦长' --language zh-CN --modified 2026-12-28T00:00:00Z
cmp /tmp/inkfacet-t27-samples/chord-note.epub /tmp/inkfacet-t27-samples/chord-note-2.epub
cargo run --locked -p inkfacet-content --example epub -- examples/edition/bridge.md /tmp/inkfacet-t27-samples/bridge.epub --identifier urn:inkfacet:example:bridge --title '桥课：弦长与弓高' --language zh-CN --modified 2026-12-28T00:00:00Z
cargo run --locked -p inkfacet-content --example epub -- examples/edition/bridge.md /tmp/inkfacet-t27-samples/bridge-2.epub --identifier urn:inkfacet:example:bridge --title '桥课：弦长与弓高' --language zh-CN --modified 2026-12-28T00:00:00Z
cmp /tmp/inkfacet-t27-samples/bridge.epub /tmp/inkfacet-t27-samples/bridge-2.epub
python3 scripts/check-epub.py /tmp/inkfacet-t27-samples/chord-note.epub /tmp/inkfacet-t27-samples/bridge.epub
```

Observed: both `cmp` comparisons returned 0 (identical bytes); chord-note is 7,160 bytes, 6 ZIP entries, 2 sections, 1 image and 1 block MathML, SHA-256 `4f4c4f4ed7fe91cecd0bb1ccb5ba09c853004b9fc20be18382c3d2acaa8cb153`; bridge is 19,774 bytes, 5 ZIP entries, 6 sections, 0 images, 18 inline and 5 block MathML, SHA-256 `3510b3911031d03569d0a3aec91834ffc32f504d73a9736d61deaf561f3337f6`. The checker verified ZIP CRC via `testzip` and manual header/CRC checks, first-entry `mimetype` fields and exact bytes, stored/fixed metadata, duplicate/unsafe names, XML well-formedness without entities, OPF metadata/manifest/spine, resource closure, namespace usage, unique IDs, image sources/alt text, MathML declarations and navigation targets.

Real external validation used the official EPUBCheck v5.4.0 distribution (`/tmp/inkfacet-t27-tools/epubcheck-5.4.0/epubcheck.jar`, downloaded from `https://github.com/w3c/epubcheck/releases/download/v5.4.0/epubcheck-5.4.0.zip`, SHA-256 `33350c61038e71dfb3d45a76aed04bf5481e6d5500cb780f6e98db8bbd15a28c`, Java OpenJDK 27.0.1.1):

```text
java -jar /tmp/inkfacet-t27-tools/epubcheck-5.4.0/epubcheck.jar --version
java -jar /tmp/inkfacet-t27-tools/epubcheck-5.4.0/epubcheck.jar /tmp/inkfacet-t27-samples/chord-note.epub
java -jar /tmp/inkfacet-t27-tools/epubcheck-5.4.0/epubcheck.jar /tmp/inkfacet-t27-samples/bridge.epub
```

Observed: version output `EPUBCheck v5.4.0`; each package produced `Validating using EPUB version 3.4 rules.`, `No errors or warnings detected.` and `Messages: 0 fatals / 0 errors / 0 warnings / 0 infos`, with exit status 0. (The package declares OPF `version="3.0"`, the EPUB 3.3 package version; this is the exact rule-set label printed by EPUBCheck v5.4.0.)

Final repository checks on the same tree:

```text
bash scripts/check.sh
CARGO_TARGET_DIR="$PWD/target/reference" cargo test --locked --manifest-path tools/reference/Cargo.toml
```

`scripts/check.sh` passed all 11 script unit tests, workspace formatting, clippy with warnings denied, the full workspace test suite, the release build, CLI smoke/edition/book checks and `check-project.py` (690 local links, 12 fixture digests and README command parity). The isolated reference suite passed 8 tests. With `CARGO_TARGET_DIR="$PWD/target/viewer"` and `V=examples/viewer/Cargo.toml`, `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features` (33 passed) and `cargo run --locked -- --headless` (10 views delivered) all passed. No workflow files or Cargo manifests changed, so `actionlint` was not required.

## CLI integration and three-format delivery (T28)

The CLI reuses the T27 emitter without changing the content crate API: `inkfacet edition` accepts `--epub OUTPUT.epub` together with required `--epub-id`, ASCII BCP 47 `--epub-language` and strict UTC `--epub-modified YYYY-MM-DDThh:mm:ssZ` (optional `--epub-title` defaults to the first verified section title). EPUB metadata without `--epub` is rejected, metadata and destination paths are validated before compilation, and commands without `--epub` keep their previous arguments, exit codes and byte-identical HTML/PNG output at 1.25× and 2×. The single-page CLI preflights all requested destinations, parses and validates the source and images once, compiles once, then calls `emit_epub` with the same verified assets converted to sorted `EpubResource::png` entries and the base theme (independent of `--web-scale`). It stages and syncs all requested temporary files before linking HTML, PNG and optional EPUB sequentially; on an ordinary later failure it verifies identity and unlinks earlier owned outputs in reverse order, preserving foreign replacements and reporting cleanup failures. Hard-link unsupported, replaced targets and a third destination preempted after staging are covered by unit tests; multi-file publication is not crash-atomic. In `--book-dir` mode, `--epub` accepts only the single relative filename `publication.epub`; the archive counts against `--max-output-bytes` and manifest reservation, is published and verified before the final `manifest.tsv`, and is recorded as `epub_file`/`epub_bytes`.

Evidence on macOS 15.8.5 x86_64 (8 GB Intel Mac) with Rust/Cargo 1.100.1 and `export CARGO_BUILD_JOBS=1`:

```text
cargo test --locked -p inkfacet-cli --test edition
cargo test --locked -p inkfacet-cli --test book
cargo test --locked -p inkfacet-content --test epub
bash scripts/check.sh
```

Observed: edition 16 passed, book 10 passed, content EPUB 7 passed; `scripts/check.sh` passed 11 script unit tests, formatting, workspace clippy with warnings denied, 215 workspace tests (including 18 CLI unit tests covering hard-link unsupported, third-destination races, replaced targets and rollback failures), release build, CLI smoke including the one-source three-output sample and `check-epub.py`, and `check-project.py`. The isolated reference suite passed 8 tests; the optional viewer passed formatting, clippy, 33 tests and a 10-view headless run. No workflow files or manifests changed, so `actionlint` was not required.

The two CLI-generated samples were written to a fresh `/tmp/inkfacet-t28-samples` directory:

```text
target/release/inkfacet edition examples/edition/chord-note.md --html /tmp/inkfacet-t28-samples/chord-note.html --png /tmp/inkfacet-t28-samples/chord-note.png --epub /tmp/inkfacet-t28-samples/chord-note.epub --epub-id urn:inkfacet:example:chord-note --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
target/release/inkfacet edition examples/edition/bridge.md --html /tmp/inkfacet-t28-samples/bridge.html --png /tmp/inkfacet-t28-samples/bridge.png --epub /tmp/inkfacet-t28-samples/bridge.epub --epub-id urn:inkfacet:example:bridge --epub-title '桥课：弦长与弓高' --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py /tmp/inkfacet-t28-samples/chord-note.epub /tmp/inkfacet-t28-samples/bridge.epub
```

Observed: chord-note is HTML 4,708 bytes, 840 × 1190 PNG 159,419 bytes and EPUB 7,136 bytes (6 entries, 2 sections, 1 image, 0 inline / 1 block MathML; SHA-256 `cf5079adde5ebb02ab05984849f5a7213bd924452f02e8a9db5e6fa6136cef7f`); bridge is HTML 15,937 bytes, 840 × 1190 PNG 225,943 bytes and EPUB 19,774 bytes (5 entries, 6 sections, 0 images, 18 inline / 5 block MathML; SHA-256 `8ee5c8595ce62d9931fe1b1a4f273aebd49c75f89e2887300660b2f0c1159542`). A second CLI run with the same inputs and metadata was byte-identical for all three outputs in both samples (`cmp` exit 0). The CLI edition tests additionally verify the stored `mimetype` first entry, OPF/nav/XHTML namespaces and links, exact source PNG bytes embedded in the EPUB, all 35 bridge author IDs, 18 inline and 5 block formulas, and parity with HTML IDs. A four-page `--book-dir` bridge export with `--epub publication.epub` produced `manifest.tsv` containing `epub_file publication.epub` and `epub_bytes 19804` with the EPUB published before the manifest; `check-epub.py` passed that archive (5 entries, 6 sections, 18 inline / 5 block MathML).

Real external validation reused the recorded T27 EPUBCheck v5.4.0 distribution and Java OpenJDK 27.0.1.1:

```text
java -jar /tmp/inkfacet-t27-tools/epubcheck-5.4.0/epubcheck.jar /tmp/inkfacet-t28-samples/chord-note.epub
java -jar /tmp/inkfacet-t27-tools/epubcheck-5.4.0/epubcheck.jar /tmp/inkfacet-t28-samples/bridge.epub
java -jar /tmp/inkfacet-t27-tools/epubcheck-5.4.0/epubcheck.jar /tmp/inkfacet-t28-samples/bridge-book/publication.epub
```

Observed: each package reported `Validating using EPUB version 3.4 rules.`, `No errors or warnings detected.` and `Messages: 0 fatals / 0 errors / 0 warnings / 0 infos` with exit status 0. (The OPF still declares `version="3.0"`, the EPUB 3.3 package version; the 3.4 label is EPUBCheck's rule-set label.) This is structural validation, not a physical reading-system test. EPUBCheck remains an optional external tool and is not a dependency of `scripts/check.sh` or Cargo; the default offline check uses only the standard-library `scripts/check-epub.py`.

## Decision and consequences

- **Public API.** `crates/content/src/epub_emit.rs` exports `EpubMetadata`, `EpubResource`, `EpubEdition` and `emit_epub(document, metadata, theme, resources)`. Metadata fields are non-empty strings without leading/trailing whitespace; language is a bounded ASCII BCP 47 tag; `modified` is a real calendar UTC timestamp `YYYY-MM-DDThh:mm:ssZ` including leap-year validation. `EpubResource::new(path, media_type, bytes)` accepts only `image/png` and validates the complete static PNG signature, IHDR fields, chunk bounds, CRC-32, IEND and absence of APNG `acTL`/`fcTL`/`fdAT` and `iCCP` chunks; `EpubResource::png(path, bytes)` is the convenience constructor. Resources are keyed by controlled `ImagePath`, must match referenced figures exactly once (extra, missing, duplicate and case-insensitive conflicts fail), and repeated references share one archive entry.
- **Deterministic package.** Entries are written in fixed order: `mimetype`, `META-INF/container.xml`, `EPUB/package.opf`, `EPUB/nav.xhtml`, `EPUB/content.xhtml`, then `EPUB/images/<path>` sorted by path. Every entry is stored, has zero flags/extra/comment and DOS timestamp 1980-01-01 00:00:00; `mimetype` is local offset 0 with exact 20-byte content and no newline. All length, offset, count and total-size calculations use checked arithmetic and reject ZIP32 overflow. XML and XHTML are generated from the document tree with author-string escaping, XML character validation, unique author IDs preserved as both `id` and `data-content-id`, escaped internal links, `<details>` notes, image alt/captions, full MathML (inline and block) with `aria-label` and readable formula fallbacks.
- **Navigation, OPF and layout.** `package.opf` declares `version="3.0"`, a unique `pub-id`, `dc:identifier`, `dc:title`, `dc:language`, exactly one `dcterms:modified`, a `nav` manifest item, spine content item and `properties="mathml"` whenever any inline or display formula exists. `nav.xhtml` uses `epub:type="toc"` and links every section as `content.xhtml#<id>`. `EditionKind::Epub3`, `LayoutProfile::Epub` and anchors `EPUB/content.xhtml#<id>` extend `LayoutMap` and `Bookmark` resolution without changing print or Web anchors; the tests cover `p-close`, an inner range, insertion and ambiguous fallback across all three editions.
- **Example and checker.** `crates/content/examples/epub.rs` uses only `std` and the content crate, requires all four metadata flags, reads referenced static PNGs relative to the input, writes a new output exclusively and never reads the clock. `scripts/check-epub.py` uses only `zipfile`, `ElementTree`, `struct` and `zlib` for independent structural verification; it is not a replacement for EPUBCheck. Outputs were temporary and not added to the repository.
- **Boundaries and reconsideration.** This original T27 step added no CLI EPUB option, readable EPUB renderer/reader, importer, JPEG support, network fetching, font embedding, EPUB Accessibility certification or general-purpose ZIP reader/compression; T28 adds the optional CLI flags on the same API above. Unknown future XHTML/JS/CSS reading-system features, real device testing or image formats outside static PNG should be evaluated in T29 or separate decisions. Removing the new API/example/script, CLI integration and decision record restores the prior source tree; no existing tag, release, version, lockfile or dependency changes.

## T29 addendum: unprofiled static JPEG
The CLI validates all snapshots before compiling, including assets not visible on the chosen print page; a .png suffix cannot make JPEG bytes a PNG or vice versa. JPEGs are not recompressed: EPUB keeps the original .jpg/.jpeg name and bytes with `image/jpeg`, so EXIF remains available to reading systems. HTML uses the same snapshot and media type. The content-only PNG example and existing PNG construction/HTML APIs remain valid; the mixed HTML API and the JPEG resource constructor accept a prevalidated host input. Content has no new codec dependency. This is not a claim of universal EXIF support in all e-readers.

## T39 addendum: hierarchical chapter navigation and image groups

`emit_chapter_epub(chapter, metadata, theme, resources)` extends the deterministic EPUB 3.3 emitter to validated `ChapterDocument` values without changing the legacy `emit_epub` API or its flat packages. It reuses the fixed stored ZIP writer, caller-supplied `EpubMetadata`, typed static PNG/JPEG `EpubResource` validation, XML character checks and escaping, and the single `content.xhtml` spine document. `nav.xhtml` contains exactly one `epub:type="toc"` navigation whose nested `ol`/`li` tree mirrors the chapter parent hierarchy in preorder, with links to `content.xhtml#<section-id>` and labels matching each section heading. `content.xhtml` nests sections and emits `h1`/`h2`/`h3` by section level, paragraphs through the existing inline serializer, and one `figure` with one non-empty `figcaption` for each logical image table. Table parts are ordered relative `images/<path>` links (no Web data URIs), single-part alternatives equal the table caption, and multi-part alternatives are `"<caption> 第 N 片"`; repeated references to one path keep one archive entry and every display occurrence. Mixed PNG/JPEG resources retain their typed manifest media, and `properties="mathml"` appears only when chapter inline math exists. `LayoutMap::from_chapter` retains one `EditionKind::Epub3` anchor per section, paragraph or image table and no part nodes.

`scripts/check-epub.py` independently checks nested toc depth, link order and heading labels against content section nesting and heading levels; unique IDs and fragments; manifest/spine closure and duplicate resources; MIME signatures and CRC; and table figure caption count, declared part count, ordered alternative names and relative image sources. Legacy flat packages remain accepted by the same checker.

Local evidence on macOS x86_64 with Rust/Cargo 1.100.1 and `CARGO_BUILD_JOBS=1`:

```text
cargo test --locked -p inkfacet-content --test chapter_epub --test epub
cargo test --locked -p inkfacet-edition-input --test chapter_delivery
python3 -m unittest discover -s scripts/tests -p test_chapter_epub.py
python3 scripts/check-epub.py --help
bash scripts/check.sh
CARGO_TARGET_DIR="$PWD/target/reference" cargo test --locked --manifest-path tools/reference/Cargo.toml
```

Observed with `CARGO_BUILD_JOBS=1` and low-priority serial execution: content EPUB 3 passed (legacy EPUB 8 passed), edition-input chapter delivery 4 passed, checker unit tests 8 passed, and `--help` exited 0. The `inkfacet-edition-input` fixture test generated the 7-section chapter package twice with fixed metadata; the files were byte-identical (`cmp` exit 0), and the standard-library checker reported `PASS ...: 13788 bytes, 9 entries, 7 sections, 4 images, 0 inline / 0 block MathML` with 3 table groups and 4 ordered parts; SHA-256 `176cee0be8752f88bb3911bad276ab21c0dca20c30b5f0fd34fc52a491de13d0`. The fixture test also changed Web type size and print-column profiles for their respective HTML/print editions and verified unchanged EPUB bytes under fixed metadata. Full local completion checks passed: `scripts/check.sh` ran 31 Python tests, workspace formatting, warning-denied workspace Clippy, all workspace test targets plus one doctest, the release build, CLI smoke checks and `check-project.py` (887 local links, 20 fixture digests and README command parity); fixed reference tests passed 10/10; viewer workflow commands in the independent `target/viewer` directory passed formatting, warning-denied Clippy, the desktop-feature build, 33 all-features tests, 17 default-feature tests and `--headless` (10 delivered frames). External EPUBCheck v5.4.0 and a reading system were **not** rerun for this chapter entry; the T27/T28 EPUBCheck records above apply only to their legacy `emit_epub` samples. Formal chapter CLI delivery and full external EPUBCheck/reading-system revalidation remain for T40/T43. This step adds no CLI flag, Cargo dependency, lockfile change, tag or release.

## T43 addendum: external chapter validation and real reading-system smoke

T43 reran external EPUBCheck and a real reading system against the chapter edition
without changing the emitter, archive layout, manifest, navigation or content rules.

- **External validator:** EPUBCheck v5.4.0 under OpenJDK 27.0.1.1 validated seven
  chapter packages emitted by the T43 checks: the carrier EPUB (13796 bytes),
  all four print column/scale EPUBs (byte-identical 13796 bytes), the repeated-asset
  EPUB (12788 bytes) and the long-chapter EPUB (36599 bytes). All exited 0 with
  `Validating using EPUB version 3.4 rules.`, `No errors or warnings detected.` and
  `Messages: 0 fatals / 0 errors / 0 warnings / 0 infos`. The extracted
  `epubcheck-5.4.0/epubcheck.jar` SHA-256 is
  `2146665a124998dc6c908010ffe0d09dc4f4c8014f2c8fd6a1aa11f64c40ac93`; the
  distribution ZIP hash recorded in the T27 record above is
  `33350c61038e71dfb3d45a76aed04bf5481e6d5500cb780f6e98db8bbd15a28c`.
- **Independent structure checks:** `scripts/check-epub.py` and the independent
  zip/XML/semantic parser in `scripts/check-chapter.py` passed the same packages:
  9 entries for the standard package (7 entries repeated), 7/25 sections, 4/4/2
  unique images for carrier/repeated/long, nested TOC order matching section hierarchy,
  caption/part order, relative image references and matching body semantics. These
  checks are separate from EPUBCheck and remain available without Java.
- **Real reading system:** Thorium Reader 3.5.1 on macOS imported and opened a fresh
  2-column 1.25× chapter EPUB. The nested navigation pane exposed the seven section
  entries; activating `3.3 核对三组表图` jumped to `content.xhtml#s3038` (progress
  60%). The next page showed the table 2 caption and both continuation parts in order:
  orange corner/red band (`tables/b1.jpg`) followed by purple corner/teal band
  (`tables/b2.jpg`), with no missing-image placeholder; the table 3 caption and image
  followed. This is a desktop Thorium smoke test only, not a claim about all reading
  systems or mobile devices.
- **Commands and report:** the external checks are part of `scripts/check-chapter.py`
  full mode; deterministic structure checks run in `scripts/check.sh` without
  Playwright, Java or EPUBCheck. Full environment, package hashes, outputs and
  separated measurements are recorded in [chapter validation](../chapter-validation.md).
  No dependency, lockfile, release, tag or protection rule changes are included.
