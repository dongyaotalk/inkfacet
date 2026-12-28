# 0019 · Deterministic EPUB 3.3 content edition

**Status** · Accepted

## Problem and constraints

The verified Chinese lesson already has an explicit-ID document tree, stable IDs, offline image resources, structured inline and display mathematics and two emitters (print Typst and semantic HTML). A reflowable EPUB edition should preserve those semantics, navigation, links, notes, figure alternatives and content-level bookmarks without introducing a second authoring source.

The content crate must stay free of external production dependencies and `#![forbid(unsafe_code)]`. EPUB output must be deterministic: publication metadata comes from the caller (identifier, title, BCP 47 language and a validated UTC `dcterms:modified`; the host clock is never read), ZIP timestamps are fixed, and identical inputs produce byte-identical packages. The package must conform to the OCF layout with an exact stored `mimetype` first, a container document, OPF 3.0 manifest/spine/navigation metadata and well-formed XHTML5 with MathML; malformed or conflicting resources are rejected rather than silently skipped. Only approved static PNG resources are supported in this step; JPEG belongs to T29, CLI EPUB output belongs to T28, and EPUB reading/importing is outside the scope.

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

## Decision and consequences

- **Public API.** `crates/content/src/epub_emit.rs` exports `EpubMetadata`, `EpubResource`, `EpubEdition` and `emit_epub(document, metadata, theme, resources)`. Metadata fields are non-empty strings without leading/trailing whitespace; language is a bounded ASCII BCP 47 tag; `modified` is a real calendar UTC timestamp `YYYY-MM-DDThh:mm:ssZ` including leap-year validation. `EpubResource::new(path, media_type, bytes)` accepts only `image/png` and validates the complete static PNG signature, IHDR fields, chunk bounds, CRC-32, IEND and absence of APNG `acTL`/`fcTL`/`fdAT` and `iCCP` chunks; `EpubResource::png(path, bytes)` is the convenience constructor. Resources are keyed by controlled `ImagePath`, must match referenced figures exactly once (extra, missing, duplicate and case-insensitive conflicts fail), and repeated references share one archive entry.
- **Deterministic package.** Entries are written in fixed order: `mimetype`, `META-INF/container.xml`, `EPUB/package.opf`, `EPUB/nav.xhtml`, `EPUB/content.xhtml`, then `EPUB/images/<path>` sorted by path. Every entry is stored, has zero flags/extra/comment and DOS timestamp 1980-01-01 00:00:00; `mimetype` is local offset 0 with exact 20-byte content and no newline. All length, offset, count and total-size calculations use checked arithmetic and reject ZIP32 overflow. XML and XHTML are generated from the document tree with author-string escaping, XML character validation, unique author IDs preserved as both `id` and `data-content-id`, escaped internal links, `<details>` notes, image alt/captions, full MathML (inline and block) with `aria-label` and readable formula fallbacks.
- **Navigation, OPF and layout.** `package.opf` declares `version="3.0"`, a unique `pub-id`, `dc:identifier`, `dc:title`, `dc:language`, exactly one `dcterms:modified`, a `nav` manifest item, spine content item and `properties="mathml"` whenever any inline or display formula exists. `nav.xhtml` uses `epub:type="toc"` and links every section as `content.xhtml#<id>`. `EditionKind::Epub3`, `LayoutProfile::Epub` and anchors `EPUB/content.xhtml#<id>` extend `LayoutMap` and `Bookmark` resolution without changing print or Web anchors; the tests cover `p-close`, an inner range, insertion and ambiguous fallback across all three editions.
- **Example and checker.** `crates/content/examples/epub.rs` uses only `std` and the content crate, requires all four metadata flags, reads referenced static PNGs relative to the input, writes a new output exclusively and never reads the clock. `scripts/check-epub.py` uses only `zipfile`, `ElementTree`, `struct` and `zlib` for independent structural verification; it is not a replacement for EPUBCheck. Outputs were temporary and not added to the repository.
- **Boundaries and reconsideration.** This step adds no CLI EPUB option, readable EPUB renderer/reader, importer, JPEG support, network fetching, font embedding, EPUB Accessibility certification or general-purpose ZIP reader/compression. Unknown future XHTML/JS/CSS reading-system features, real device testing or image formats outside static PNG should be evaluated in T28/T29 or separate decisions. Removing the new API/example/script and decision record restores the prior source tree; no existing tag, release, version, lockfile or dependency changes.
