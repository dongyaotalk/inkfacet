# Layout recipes v1: specification and v0.2.0 control

**Status:** accepted data contract, not a supported input format. The typed pure-value model and validated target projections were implemented in `inkfacet-content` by T50, but wire JSON decoding/encoding, CLI/Viewer integration and recipe persistence remain unimplemented. The only new machine-readable files are [Reading](../examples/edition/recipes/reading-v1.json) and [Compact](../examples/edition/recipes/compact-v1.json). Do not pass them to the v0.2.0 chapter JSON reader. Future checkpoints in this document are requirements, not completed features.

## Ownership and invariants

Today [Theme and LayoutProfile](../crates/content/src/lib.rs) carry programmatic typography and print/Web/EPUB choices. Markdown produces a Document; the restricted HTML and two JSON carriers produce a ChapterDocument. Neither model needs replacing. In the intended path the host freezes bytes/explicit body font and image assets, the content layer resolves pure values, and each emitter projects them. The renderer rasterizes an already laid out page. Reflow may change coordinates/page count, never source order, IDs, links, heading hierarchy, math/alternatives, images, logical UTF-8 ranges or the identity of a quoted occurrence. Print placement is not a cross-backend bookmark. Do not apply these recipes to arbitrary .typ, PDF or LaTeX inputs.

With **no recipe**, preserve v0.2.0 defaults and output bytes. A recipe is resolved in three layers: immutable built-in base → explicit author fields → *explicit* caller overrides; a missing CLI flag is not an override. Validate the file first, then resolved cross-field constraints. Keep paper raster density, paper layout, Web zoom and EPUB reader preference independent. A file ID is not a content ID.

## Wire grammar, units and errors

UTF-8 JSON, one root object, at most 65,536 raw bytes, depth 8 (root = 1), 96 keys total and 256 UTF-8 bytes per decoded string. Require schema_version (integer literal 1), id (1–64 ASCII bytes, first [a-z], rest [a-z0-9-]) and base (exactly builtin:reading@1 or builtin:compact@1). Built-ins are values, not files to resolve recursively. Only the optional objects/fields below are legal. No string interpolation, file lookup, scripts, URLs, paths, additional JSON values or arbitrary CSS. Reject unknown/duplicate keys after escape decoding, including id versus its escaped spelling; reject null/booleans, arrays, signed, fractional or exponential numbers, invalid UTF-8, overflow or unsupported schema version. Fail closed; identify the field and byte position if available, without echoing private content.

| Optional leaves, in canonical order | Integer bounds | Reading / Compact |
| --- | --- | --- |
| roles.body.size_cpt | 800–2400 | 1200 / 1050 |
| roles.body.first_line_cem | 0–400 | 200 / 150 |
| roles.body.space_after_cem | 0–300 | 65 / 40 |
| roles.heading.size_cpt | 900–4000 | 1800 / 1600 |
| roles.caption.size_cpt | 700–2000 | 950 / 850 |
| print.page_w_cpt, print.page_h_cpt | each 10000–120000 | both 42000 × 59500 |
| print.margin_cpt | 100–20000 | 3600 / 2700 |
| print.columns | 1 or 2 | 1 / 2 |
| web.measure_em | 20–80 whole body em | 36 / 44 |

One cpt is exactly 0.01 typographic point; one cem is 0.01 body em. Canonical UTF-8 without BOM: schema_version, id, base, roles, print, web; inside objects use table order, two-space indentation, LF, exactly one trailing newline. Persist **only explicit author values**, including zero and explicit defaults; reset removes that override; omit empty optional objects. Do not persist runtime overrides, device/font paths or book content. Decode→save→decode→save identical bytes. Accept limits inclusively and test N/N+1 independently (tightened test limits can exercise unreachable depth/key caps). Preflight before writing: impossible geometry, missing assets/glyphs and semantic loss are hard errors, not soft unsupported values. Never partly publish on error.

## Projections

Let B = resolved body, H = resolved heading, C = caption, all in cpt. Use checked wide arithmetic, rounding positive rationals to nearest cpt, ties upward. h1=H; h2=round((2H+B)/3); h3=round((H+2B)/3). Require h1>h2>h3≥B after rounding. E.g. B=1200, H=1500 gives 1500/1400/1300; H=B fails. Markdown's one heading level uses H. C affects only image/table-group captions, once per group. Footnote body and display-math description use round(5B/6); math follows its surrounding text, retaining native script scaling. No caption, footnote, heading or formula inherits body indentation or added paragraph spacing. Keep repeats distinguishable by ID/range/context; failure to uniquely relocate must not highlight a substitute.

| Target | Effective contract | Explicit non-goal |
| --- | --- | --- |
| Paper | Width/height minus twice margin; subtract the pinned real 4% printable-width gutter for two columns, then divide by column count. Require positive height and at least one fullwidth body glyph after first-line indent. Verify actual column frames after compile; every image part at least 48 × 32 pt. One caption sticks to first part, continuations only between parts. Paragraph leading 0.75 em; only between adjacent ordinary paragraphs add space_after_cem/100 em once, not at a column/page start. Test two plain paragraphs containing 圆: zero extra/indent keeps normal baseline separation at 1.25× and 2×. | Raster scale is not typesetting scale; do not reduce text or drop figures to fake a fit. |
| Web | Body = (B/1200) × web_scale rem; derived roles use child/body ratios, never nested multiple magnification. width:100%; box-sizing:border-box; max-width: measure_em in local body em, with two internal 1.25rem paddings. Keep at least one fullwidth character on first line, normal line height at zero added spacing and no forced paper columns. A long formula can scroll locally, not the page. | No fixed paper geometry. At 16px root and 100%, outer wide widths must be 576/616/585 CSS px for Reading/Compact/Custom, ±1. |
| EPUB | Retain reader-relative 100% body and ratios to the resolved B. Emit class/roles, relative em dimensions, semantics/navigation, MathML/alternatives and correct ID targets; use derived roles once. A reading system may override author suggestions. | No pt/px font-size, fixed columns, !important, device pagination guarantee or promise to sync another reader's bookmark. |

Report each target/field in canonical field order: **target / field / requested / effective / status / source / reason**. Exact = engine-controlled and verifiable; Advisory = materialized author advice, reader can override; NotApplicable = no such geometry in this target; Unsupported = valid intention cannot be represented, with reason and next action. E.g. print/print.columns/2/2/Exact/file/two physical columns; EPUB/print.columns/2/none/NotApplicable/file/reflow reader owns columns. A too-small second image part must identify target, group key, part index, required/available size and an actionable alternative such as one column. A Web-only or paper-only setting must not perturb EPUB bytes with the same fixed metadata. Structural text, assets and meaningful labels cannot silently degrade. Geometry overflow, wrong schema, unknown keys or invalid values produce errors, not report rows masking a failure.

## Independent verification after implementation

- A = public chapter in three carriers. Freeze A → Reading, Compact, Custom before seeing B. The independent author of B receives only the supported grammar, allowed codepoint list, redistributable public image sources and truth requirements (hierarchy, roles, alt text, assets, repeated quote + UTF-8 range). Do not hand over A, expected page counts or a template to modify. Freeze B source, assets and independent semantic truth by digest **before** testing it. No B is authored or shipped by T49. Preserve any failing B as regression evidence; after fixing, commission a *fresh* blind B, do not silently tailor the old one.
- Use the same unmodified three recipe files on both books and all three targets: 2 × 3 × 3 = 18 cells. Verify independent sequence/identity/visible geometry, capabilities, results and limits in every cell, not merely successful exits. Custom must later be **saved by real Viewer**, id my-handout, base builtin:reading@1, exact explicit leaves: body 1125 cpt, first line 175 cem, added spacing 0 cem, Web 39 em. Paper columns and other fields inherit; no third implementation/file in this task.
- Browser: Chromium + WebKit × 320/375/390/430 CSS px × Web 100/150/200% × three recipes × two books = **144** narrow cases. At 960/1440 CSS px, root 16 px, 100% = **24 additional** wide cases. Measure outer width, effective line length, wraps, normal line spacing, local math scroll and page overflow. Remove max-width temporarily and prove the negative control actually fails. These are browser cases, not physical phones or native Viewer tests.
- Preserve old controls: [original Markdown editions](../examples/edition/README.md), [chapter truth](../examples/edition/chapter-html/expected.json), [single-compile book output](decisions/0018-complete-edition.md), [EPUB](decisions/0019-epub3-edition.md), [chapter verification](chapter-validation.md). These are no-recipe bytes, **not** golden new Reading or Compact pages.

## Frozen old-path replay

Source-only v0.2.0 tag peels to `8d6bf588200ef9e0a7e1d51ae4e7b48f532cc2b5`; accepted T48/main base `f0ccd8e33503732f020c236f927bfc76e2dee991` differs in 12 Markdown files only. Tag archive: 6,632,652 bytes, SHA-256 `cf40681e39c89aa9487e51f7486cc2b78bb4bffe3fad56bd77be4284e35f0018`. Standalone release CLI used here: SHA-256 `60e6cc1a5c16f92cf4b126e89aa42f2af04e5dd1900f9b8afa93a1a976c106fb`, identical to the freeze binary. Desktop release executable used here: `bdfd8a6ce79ec1d60b74a5882bcbb58815f523b17318550a06d55f75bc84e5ef`. Environment: Intel x86_64 Mac, 8 GiB, macOS 15.8.5 (24H350); pinned Rust 1.100.1; serial, low-priority, offline application execution. Numbers are environment-specific.

For each column count 1 and 2, use **fresh** book directories. Every run renders the *whole* book, not a thumbnail. The three Book A carriers use the same assets; strict and compatibility JSON are separate. Long keeps the public root section once and repeats the six subordinate sections four times via `make_long_html(source, LONG_COPIES)` in [the chapter verifier](../scripts/check-chapter.py) and the public chapter assets. Markdown uses its source directory by default. Both column runs use identical metadata and raster/Web scales. Example for A:

```sh
out=$(mktemp -d)
target/release/inkfacet edition examples/edition/chapter-html/chapter.html \
  --input-format chapter-html --book-dir "$out/A1" --columns 1 --scale 1.25 \
  --web-scale 1 --font-dir examples/chapter --body-font 'InkFacet Chapter' \
  --epub publication.epub --epub-id urn:inkfacet:chapter-validation \
  --epub-language zh-CN --epub-modified 2026-01-01T00:00:00Z
python3 scripts/check-chapter.py --deterministic --cli "$PWD/target/release/inkfacet"
```

For chapter.json change format to chapter-json; multiline.txt additionally needs `--allow-content-newlines` (22 raw newlines deliberately warned). For bridge.md / chord-note.md use `--input-format markdown`. For the long HTML use `--assets-dir examples/edition/chapter-html`. With no flags supplying a recipe, HTML/EPUB bytes stay column-independent. Exact whole-tree signature below: SHA-256 of UTF-8 lines `<sha256(file)>␠␠<basename>LF` for **all** direct files, sorted lexicographically by basename; includes every page PNG, HTML, EPUB and manifest. The three carriers match not just these hashes but every file.

| Input | Old columns | Pages | Total bytes | Tree SHA-256 |
| --- | ---: | ---: | ---: | --- |
| A-html | 1 | 5 | 221268 | `11e5f6da2895128743577f23b2407d42fe33e6cd5cca0a96847ad008d2a4a0a2` |
| A-html | 2 | 3 | 224259 | `d0e059b759406ddfc6d7c2cece1a723a88d9fd294c8ec190f43b9009f86a4a66` |
| bridge | 1 | 5 | 494864 | `2978cad25112d9febab402ab379432a320fbc8b49e070a42a5f8cfe281cdc208` |
| bridge | 2 | 4 | 521933 | `1480fe3f9f2f3ff30305ca36220aec46231e6262efef9b834974d709ee713615` |
| chord | 1 | 2 | 117622 | `149f6e0000259b68f5da5556e518a00f4347882985b5df8a230eea8e1a15391f` |
| chord | 2 | 1 | 100007 | `9bdb7aa64bd3592baf3875085fedc607a9845d410e212461b33863b7ac680c45` |
| long | 1 | 17 | 806587 | `696b88e5e7483410a2243072e9f7e0587af2973cbddf176ecd210ff192ecbc9c` |
| long | 2 | 9 | 812856 | `8daeac34e18e25858d3dfa4e83f03b52b42c0e44bcf7460e4022a8bc7054525e` |

A: independently check 7 headings, 29 paragraphs, 3 image groups, 4 parts, 39 anchors and ordered image bytes. Long: 25 headings, 113 paragraphs, 12 groups, 16 references, 150 anchors. The independent deterministic suite covers all three carriers, print at both scales, repeated assets, boundary/protected destinations and the deterministic long book. Bridge must preserve 18 inline and five display math expressions with descriptions; Chord must retain the note, figure/alt, section link and duplicate sentence with distinct paragraph IDs. No external EPUB reader or browser result is inferred from HTML parsing or ZIP validation.

### Native Viewer inputs: deterministic generation

These are **original UI probes, not Book B**. No real book, screenshot or third-party font bytes are part of the fixture tree. Run the following from the repository root with Python 3 and a fresh working directory in `OUT`; keep the non-ASCII path. The three printed digests identify exact bytes. Because the first contents entry supplies the document title, independent “title-only” missing-glyph testing later requires injection at the UI boundary. The mixed-body edits are confined to prose; only the nominated heading contains 野. No source must be altered merely to let a glyph test pass.

```python
import hashlib, json, os
from pathlib import Path
out = Path(os.environ["OUT"]) / "原创"
out.mkdir(parents=True, exist_ok=True)
for name in ("S", "M-first", "M-last"):
    sections = []
    for i in range(1, 13):
        level = 1 if i == 1 else 2 if i in (2, 5, 8, 11) else 3
        title = f"{i:02} " + ("圆上两点与纸面方格之间的距离" if i in (1, 4, 8, 12) else "读数")
        if (name, i) in (("M-first", 1), ("M-last", 12)):
            title += " 野"
        text = "在方格中找到两个点，量出距离，再在纸面记下读数。"
        if name != "S":
            text += " 读數與記錄，Grid A-12。"
        repeated = "先看方格，再写读数。"
        h = f'<h{level} class="Chapter">{title}</h{level}>'
        for j, p in enumerate((text*2, repeated, text, repeated), 1):
            h += f'<p id="{i*100+j}" anchor="">{p}</p>'
        sections.append(f'<div class="ChapterWrap Content" data-id="{i}">{h}</div>')
    meta = {"Code":200,"Error":None,"IsMult":False,"Data":{"Data":{
        "Content":"\n".join(sections),"CataParaCount":0}}}
    buf = (json.dumps(meta, ensure_ascii=False, separators=(",",":"))+"\n").encode()
    (out/(name+".json")).write_bytes(buf)
    print(name, len(buf), hashlib.sha256(buf).hexdigest())
```

Export the actual public font repertoire (not a promise about OS fallback):

```sh
python3 -B -c 'import sys; sys.path.insert(0,"scripts/tests"); import test_chapter_fixture as f; c=f.font_codepoints(f.FONT_PATH); print(len(c),sum(0x4e00<=x<=0x9fff for x in c)); print("".join(map(chr,sorted(c))))'
```

The bundled cmap has 531 codepoints / 431 basic CJK; the public chapter uses 220 distinct visible characters. S uses 42; M uses 53; 數、與、記、野、錄 are absent from the subset. Document body in M uses an expressly supplied static Noto Serif CJK SC Regular (local file digest `2a2eae2628df83556c54018c41e20fa532c1b862c5256ae8b3f23feb918d12ca`), with **all** M characters checked before use. No system or document font is imported into the repository.

```sh
target/viewer/release/inkfacet-viewer "$OUT/原创/S.json" --input-format chapter-json \
  --font-dir examples/chapter --body-font "InkFacet Chapter"
# Repeat with M-first.json and M-last.json: --font-dir "$AUTHORIZED_FONT_DIR"
# --body-font "Noto Serif CJK SC". Add --headless before the input for host probes.
```

| Input | Bytes | SHA-256 | Default pages | Prepared→first delivered frame (ms, single probe) | Headless peak RSS (bytes) |
| --- | ---: | --- | ---: | ---: | ---: |
| S | 6115 | `4ffeaad3f91007ff8645b18e569210ffa85c1c2bff371ac29754eaf9896ddcfa` | 3 | 7.370 | 14782464 |
| M-first | 7235 | `8431967b2a5e79b01fddaccc442448129845396bba88c05f71c928c836e11536` | 4 | 18.439 | 68272128 |
| M-last | 7235 | `1778dfcc6f8ffcdcc24468bfae9b061492ffba8beb4040b338a5bd248a9a1b35` | 4 | 18.346 | 63795200 |

Each has 12 headings, 48 paragraphs and 60 anchors. Headless delivered both 1.25 and 2 px/pt crops for every page; Web 100/150/200% kept print compile count at 1. These are not window-open/physical-display timings. Keep `U+20000` separate: UI injection may exercise a missing UI glyph; a genuinely unsupported document-body character must still fail document preflight. No T49 host code alters fonts or startup checks.

### Native observations (not simulated)

Six local window-only screenshots of the synthetic probes were retained outside Git. Screenshots can contain host paths even with synthetic prose. No screenshots, local file names from other software, or font bytes are distributed. The table reports estimated content geometry from the screenshots (± a few points), not widget telemetry. Intel Mac, original light theme, DPR 2; exclude the 28 pt native title bar in the denominators.

| S content window | Physical window screenshot | Observed usable canvas | Contents / interaction |
| --- | --- | --- | --- |
| 1440 × 900 pt | 2880 × 1856 px | starts near physical y=1031; ~1440 × 412.5 pt | Four of twelve entries initially visible, canvas initially left after resize. Diagnostics accessible. |
| 920 × 820 pt | 1840 × 1696 px | starts near physical y=1068; ~920 × 314 pt | Entries 1–4 in ~127 pt. Navigation plus export, location and diagnostics share the top area. |
| 690 × 360 pt | 1380 × 776 px | no visible paper canvas | First entry visible; title and rightmost controls clipped. This is a reproduced defect, not a pass for the proposed redesign. |

On S, column switch kept 3 pages but advanced print compiles 1→2 and generation 1→2; parse count remained 1. Web 150% and Next left print compiles/generation unchanged. Its **actual exported HTML** was 9,665 bytes, byte-identical to the CLI with matching scale. Outline item 04 jumped to page 1, (217.0,56.7) pt; searching 读数 found 68 matches across 3 pages. Clicking the character 到 in Text mode enabled Copy. Save wrote a 292-byte record for p313031 [15..18); after changing columns and navigating to page 2, Load restored page 1 and that exact occurrence. A drag-created selection, copy-to-system-clipboard and cold-relaunch restoration were not independently confirmed in this T49 GUI trial. Old diagnostics showed CPU/Glow, DPR 2 and, at one recorded state, a 1050 × 787 pixel draw viewport.

M-first: macOS title bar and printed page show 野, but the egui title/first outline display tofu and the old warning names U+91CE. M-last: startup shows no warning; scrolling to item 12 shows a square there. Clicking it goes to page 4/4 at (36,189) pt; the page draws 野 correctly. Thus fixing only the startup warning text or embedding the current first heading again would not solve the bug. Negative body probe: insert U+20000 in the first paragraph of S while retaining the public subset; the CLI rejects it with owner paragraph 101 (p313031), and publishes no target book.

**Raster control:** below are SHA-256 values for a fixed physical square from (36,36) through (164,164) pt on each page, in physical page order, concatenating unresampled raw RGBA8 bytes. At 1.25 px/pt: crop 160×160 at (45,45); at 2 px/pt: crop 256×256 at (72,72). A separate, unmodified Viewer test on public Book A (measured_regions_match_same_document_at_two_scales) compared 32 host-provided crops against the corresponding whole-page pixel rows and passed at both scales and both column counts. These hashes are normalized **CLI** raster samples, not screenshots. The release headless Viewer separately delivered both device scales; it does not expose raw local-frame digests on stdout. The final screen/texture was not asserted byte-identical to the CLI on S/M. Do not compare the two scales directly against each other.

| Input / columns | Pages | ROI SHA-256 at 1.25 px/pt | ROI SHA-256 at 2 px/pt |
| --- | ---: | --- | --- |
| S / 1 | 3 | `c6abc284bec2b26b2bcae45427188cbe49133e6a442060d8873beb975d535c31` | `418ae5594003b79b553ad8f1375a4370dfd38d477d2734edb2fc69c31fde01e7` |
| S / 2 | 3 | `2388c88523085723804fc256f0bc658e13c3db67fad44078fe01ab7e55167293` | `eec3adb670e171b6b165c799491cc822a7241cf99b6e99dfa5d885e93b4c23bc` |
| M-first / 1 | 4 | `90f226fbd5992caab9d187972b641b9649e53189b3faf115c2f2e83c0e015ba4` | `167b107d26342e33fd7ca06c68ee6344b0a102c489bd13a76051ca0a5c259bd1` |
| M-first / 2 | 3 | `edb020592967a8fb63fe21ffe6fae7d4eb0250bd7ef843630289af6d9100eff8` | `1675805eab77d2044527769b502d9bff6ca5021dd26ab28e5bef03a6c81e67cb` |
| M-last / 1 | 4 | `90f226fbd5992caab9d187972b641b9649e53189b3faf115c2f2e83c0e015ba4` | `167b107d26342e33fd7ca06c68ee6344b0a102c489bd13a76051ca0a5c259bd1` |
| M-last / 2 | 3 | `edb020592967a8fb63fe21ffe6fae7d4eb0250bd7ef843630289af6d9100eff8` | `1675805eab77d2044527769b502d9bff6ca5021dd26ab28e5bef03a6c81e67cb` |

**Before the model (T50), two separate gates:**

1. **T49.1 host fonts.** Test the framework's default UI fonts plus official system fallback, without replacing author-bound paper/CLI fonts or relying on the chapter subset for dynamic UI text. No custom GUI font manager, download, or scan of arbitrary fonts. Confirm actual coverage for the title *and* the last visible outline item, mixed scripts and no false silent replacement; retain bounded actionable diagnostics. Three normal native environments with installed target CJK (macOS, Windows, Linux/X11) plus two controlled negatives (Linux without the CJK font, then install/reopen; a test-only disabled official fallback). Document-font rejection stays separate; independently exercise title-only and supplemental-plane UI injections. Compare input/semantic/PNG/HTML/EPUB identities, cold/warm time to first readable contents, scrolling, idle use, peak RSS and zero document recompiles from UI-only actions. If the official path fails with installed fonts, stop and present evidence before introducing another provider. No upstream cache count/size is promised. No change or multi-OS result here.
2. **T49.2 native workspace.** Top toolbar, collapsible searchable outline on the left, real paper canvas in the center, optional right-side inspector and separate export action; preserve keyboard focus, anchors and errors. For 1440×900 and 920×820 × light/dark × 1/2 columns × DPR 1/2 = 16 cells; at least 8 real native screenshot reviews across sizes/themes/columns, others labelled simulated if applicable. Also test fractional 1.25× and 690×360. With both panels at wide size or only left at medium, available canvas width ≥880/640 pt respectively; available height ≥80% of content height. Assert actual rects, hit targets/focus, independent export, accessible recoverable errors, and zero paper recompiles from navigation/panel/text-only operations. Replay late duplicate quote → Save → column switch → reload + Restore; test Web-only changes and stale-result rejection. No screenshots of private work. Rerun after recipe widgets land; do not trade layout correctness for a prettier demo.

### Performance decision rule (fix before implementation)

Each row is a distinct workload; use the same host, input hash, font, executable profile, page count, outputs and scale. Run five new processes first (**not** disk-cache eviction). Then twice: three untimed-for-scoring warmups, twenty scored new processes with warm OS cache. Use a fresh output directory for each whole-book run; no reused output/early exit; independently validate every produced file against the oracle after stopping the clock. Measure host monotonic wall time around /usr/bin/time -l and the child CLI; maximum resident set size from that tool (Darwin bytes). This is end-to-end CLI latency and includes process creation, layout, raster and writes. It is **not** compile time or an in-process warm frame. No concurrent managed build; machine not an isolated laboratory, load averages about 1.6–1.8 across 12 hardware threads. Keep units and command/cache state with raw values. No claim of portability to another OS.

For each *separate* wall/RSS metric use two warm-round medians m1,m2; b=(m1+m2)/2, r=abs(m1-m2)/b. Threshold = b×(1+max(0.15,2r)); nearest-rank p95 for n=20 is sorted item 19. If absent/nonpositive, remeasure; unresolved gap blocks that metric. If an equal-workload candidate exceeds the threshold, repeat the same protocol once; a second overrun blocks. Do not use old one-column numbers to fail a denser new layout; publish its page count, bytes, wall time and budget separately. A recipe path is comparable only after its layout/work/bytes are shown equivalent.

T55–T57 host instrumentation contract: opt-in INKFACET_RECIPE_METRICS=1 writes bounded JSON lines to stderr prefixed `inkfacet.metrics `; monotonic milliseconds for read, parse, recipe resolve/project, compile, export and actual call counts. Also record open→first **matching** delivered frame and prepare→first frame separately from texture/display, request generation, active/pending peaks and stale commits. No text, quotes, paths or instrumentation by default. Web-only print recompiles = 0; stale commits = 0; at most 1 active + 1 pending; one whole-book compile. Old binaries did not expose isolated compilation, launch-to-first-correct-physical-frame, UI font-cache hits, exact window-idle cost, or a theme switch; do not infer them from CLI totals. Current samples are controls, not a v0.3 speedup claim.

Warm columns: round 1 median/p95, round 2 median/p95, threshold. Latency shown in ms, RSS in MiB (2²⁰ bytes). Cold columns report the median of five separate launches.

| Workload / columns | Cold wall / RSS | Warm wall R1 | R2 | Wall ceiling | Warm RSS R1 | R2 | RSS ceiling |
| --- | --- | --- | --- | ---: | --- | --- | ---: |
| A-html / 1 | 313.451 / 14.277 | 271.429/275.205 | 272.119/309.416 | 312.540 | 14.193/14.387 | 14.129/14.383 | 16.285 |
| A-html / 2 | 204.099 / 14.188 | 203.499/205.550 | 203.209/207.455 | 233.857 | 14.318/14.520 | 14.229/14.473 | 16.414 |
| bridge / 1 | 309.546 / 17.094 | 304.505/331.787 | 308.136/367.286 | 352.269 | 17.094/17.574 | 16.893/17.383 | 19.542 |
| bridge / 2 | 306.489 / 17.250 | 289.396/336.571 | 288.113/320.770 | 332.068 | 17.143/17.629 | 17.104/17.582 | 19.692 |
| chord / 1 | 157.980 / 15.012 | 155.604/162.555 | 157.248/167.834 | 179.890 | 15.018/15.145 | 15.041/15.195 | 17.284 |
| chord / 2 | 127.331 / 16.277 | 127.412/146.822 | 125.453/128.276 | 145.397 | 16.289/16.391 | 16.275/16.359 | 18.725 |
| long / 1 | 779.526 / 17.109 | 759.130/771.144 | 755.474/760.490 | 870.897 | 17.020/17.598 | 16.988/17.320 | 19.554 |
| long / 2 | 481.382 / 17.121 | 481.053/496.982 | 481.270/495.933 | 553.336 | 17.014/17.848 | 17.127/17.770 | 19.631 |

<details><summary>Raw samples: wall milliseconds / peak RSS bytes in execution order</summary>

```text
A-html 1 cold 352.835/15032320 313.451/15081472 321.091/14770176 269.856/14970880 272.685/14712832
A-html 1 prime1 274.606/14684160 286.127/15024128 348.161/15122432
A-html 1 round1 278.724/15024128 272.358/14614528 269.626/14974976 270.462/14962688 270.144/15048704 268.942/14999552 271.339/14798848 271.092/14688256 272.135/14823424 271.519/14934016 271.623/15085568 273.813/14798848 275.205/14831616 271.795/14606336 270.550/14946304 271.712/14811136 268.244/14700544 271.932/14704640 270.237/14934016 270.962/15212544
A-html 1 prime2 270.598/14770176 266.769/14827520 268.344/14790656
A-html 1 round2 268.772/15097856 273.200/15060992 309.416/14888960 353.929/14790656 277.212/15007744 275.368/14737408 271.829/14729216 273.663/14483456 274.380/15065088 269.835/14966784 269.156/14757888 271.751/14831616 270.080/14483456 272.333/14876672 268.380/14581760 283.359/14798848 271.905/14544896 268.308/14778368 273.667/14991360 270.759/15081472
A-html 2 cold 207.984/14876672 199.494/15306752 204.183/15282176 204.099/14790656 202.277/14729216
A-html 2 prime1 202.557/15241216 204.344/14938112 201.463/14770176
A-html 2 round1 205.183/15085568 203.712/14643200 202.287/15380480 203.487/15208448 202.357/14794752 203.038/14807040 203.664/14921728 203.511/14946304 205.271/15106048 205.272/15015936 202.185/15011840 205.550/15044608 200.236/14987264 203.561/14626816 206.665/14708736 202.995/15224832 203.132/15056896 204.137/15044608 200.138/14786560 203.452/15081472
A-html 2 prime2 203.540/14995456 218.392/14929920 199.338/15183872
A-html 2 round2 223.376/15196160 207.455/15089664 201.494/14974976 202.376/14712832 202.163/14835712 203.691/14880768 202.262/14696448 202.366/15028224 201.930/14774272 202.642/14389248 201.127/15052800 202.170/14921728 203.597/14938112 203.700/14532608 203.236/15175680 203.888/14917632 203.799/14835712 204.822/15147008 203.183/15142912 205.414/14725120
bridge 1 cold 321.880/18034688 307.781/17620992 306.396/18255872 309.546/17801216 312.942/17924096
bridge 1 prime1 341.186/17555456 379.696/17936384 380.776/18022400
bridge 1 round1 310.013/17293312 313.735/17682432 311.201/17936384 301.654/17977344 305.129/17911808 301.976/18427904 298.702/18202624 307.427/18001920 307.307/17629184 331.787/18669568 304.701/17911808 306.297/18231296 301.055/18280448 304.310/18255872 302.945/17711104 370.745/17883136 304.054/17743872 302.761/17539072 303.378/17297408 302.899/17936384
bridge 1 prime2 300.453/18317312 308.777/17686528 320.493/17854464
bridge 1 round2 367.286/18083840 308.254/18182144 307.898/18227200 304.492/17698816 307.290/17559552 309.329/17321984 309.356/17494016 302.711/17485824 368.964/17866752 308.018/17674240 308.265/17346560 304.815/17899520 301.470/17727488 314.600/17895424 310.981/17547264 300.192/17657856 312.005/17895424 305.400/17895424 301.608/18280448 317.474/17637376
bridge 2 cold 288.368/18010112 304.332/18391040 324.297/17895424 360.129/18087936 306.489/18685952
bridge 2 prime1 300.207/18477056 286.655/17965056 289.397/18006016
bridge 2 round1 286.314/17960960 291.268/17489920 291.636/17698816 292.798/17711104 289.321/17776640 286.729/17506304 289.471/18554880 285.021/17715200 291.139/18038784 284.060/17747968 284.590/17989632 321.739/18448384 383.990/18120704 329.652/18313216 336.571/17833984 297.708/18001920 285.124/18300928 285.768/18485248 284.808/17911808 287.786/18157568
bridge 2 prime2 293.261/16945152 285.174/17752064 291.921/18366464
bridge 2 round2 290.861/17723392 292.263/18014208 288.536/17637376 283.669/17850368 285.755/18436096 288.004/18325504 281.258/17461248 285.597/17649664 284.874/17874944 289.590/17924096 302.911/17489920 373.516/17965056 320.770/17584128 288.730/18321408 289.493/17354752 285.158/18132992 287.450/18636800 287.129/18104320 284.804/17944576 288.222/18214912
chord 1 cold 168.270/15564800 155.590/15822848 183.292/15740928 156.764/15855616 157.980/15540224
chord 1 prime1 155.722/15667200 156.465/15835136 156.410/15560704
chord 1 round1 155.293/15638528 155.688/15470592 156.815/15822848 156.800/15626240 162.555/15921152 154.443/15781888 155.521/15749120 155.834/15720448 155.828/15745024 156.792/15650816 154.151/15384576 151.119/15638528 153.199/15831040 153.692/15843328 151.179/15777792 155.117/15872000 176.747/15560704 155.478/15831040 155.749/15880192 155.802/15646720
chord 1 prime2 155.634/15605760 156.291/15847424 152.113/15667200
chord 1 round2 152.499/15798272 156.674/15933440 156.042/15855616 157.623/15863808 154.941/15605760 156.872/15933440 162.071/15757312 153.481/15810560 158.508/15835136 161.014/15630336 167.834/15851520 159.800/15613952 155.100/15626240 161.124/15515648 168.435/15785984 165.308/15630336 157.989/15695872 155.162/15831040 156.607/15523840 155.973/15724544
chord 2 cold 127.331/17068032 127.067/17055744 127.561/17154048 124.634/17244160 130.117/16969728
chord 2 prime1 126.903/16887808 127.720/17100800 198.130/17281024
chord 2 round1 154.897/17195008 128.765/16887808 146.822/17186816 128.238/17117184 136.899/17182720 130.504/17178624 133.522/16998400 133.775/17084416 127.501/17096704 126.260/17059840 126.839/17076224 123.930/16855040 126.033/17104896 121.545/16928768 123.230/16998400 127.323/17149952 124.300/17035264 122.464/17068032 126.250/16990208 129.443/17088512
chord 2 prime2 121.745/16850944 121.300/17022976 123.123/17092608
chord 2 round2 123.154/17055744 123.280/17055744 125.357/17047552 128.276/16965632 125.581/16928768 125.955/17199104 123.161/16879616 125.998/17092608 125.196/17154048 125.355/17068032 128.109/17113088 127.549/17072128 125.280/17051648 124.429/17076224 146.293/16797696 124.491/17121280 125.998/17063936 124.148/17080320 127.511/16732160 125.548/17072128
long 1 cold 771.030/17506304 818.670/18018304 779.526/17719296 782.832/17940480 773.816/18669568
long 1 prime1 772.067/18071552 755.915/17469440 760.255/18116608
long 1 round1 771.144/18055168 761.251/17367040 761.655/17301504 752.257/18030592 753.504/17514496 756.269/17608704 756.509/17616896 770.732/17846272 762.681/17965056 763.053/17620992 755.482/18382848 751.251/18006016 766.591/18452480 752.394/17752064 757.009/17715200 774.458/18321408 755.530/17846272 770.917/17203200 761.505/18509824 749.913/18055168
long 1 prime2 752.469/18079744 754.455/17371136 762.893/18386944
long 1 round2 755.541/17215488 754.768/18112512 758.132/18235392 752.038/17723392 755.593/17928192 753.233/17752064 755.419/18075648 764.097/17870848 755.528/17555456 757.103/17514496 760.240/17993728 759.042/17428480 758.912/18161664 755.028/17928192 753.216/17301504 760.490/17944576 755.195/17854464 754.382/17698816 755.263/17772544 750.069/17256448
long 2 cold 489.394/17858560 479.766/18219008 484.828/18128896 479.155/17952768 481.382/17870848
long 2 prime1 527.974/18124800 493.860/18554880 489.191/17526784
long 2 round1 479.223/18198528 478.607/16900096 481.776/18309120 479.274/17047552 478.189/17596416 497.785/18411520 479.492/17981440 481.338/17612800 485.274/17768448 478.502/17956864 478.383/18829312 481.728/17862656 481.186/17481728 479.261/17313792 475.569/18427904 487.955/18042880 480.921/17432576 482.520/17702912 496.827/18714624 496.982/17817600
long 2 prime2 509.329/17195008 516.167/18378752 483.156/17014784
long 2 round2 477.420/18092032 488.788/18534400 484.503/17899520 502.903/18870272 495.933/18632704 477.466/17268736 477.228/17870848 481.285/17907712 482.432/18329600 481.314/17571840 478.591/18288640 481.255/17936384 482.159/18108416 477.268/18386944 477.645/18116608 479.652/17596416 481.822/17514496 479.446/16781312 484.497/17833984 477.091/17981440
```

</details>


## T49.1 candidate evidence: desktop host fonts

The T49 control above is preserved. T49.1 switches only the native host UI to eframe's official system-font provider and built-in basic defaults; the authored document's explicit font source is not the UI font source. See the [Viewer decision](decisions/viewer-example.md#t491-native-ui-fonts-are-a-separate-host-concern). The candidate uses the same release profile as the T49 baseline, pinned Rust/Cargo 1.100.1, Intel Core i7-8700B (12 logical CPUs, 8 GiB), macOS 15.8.5 and the three exact original probes/digests above. No system font bytes, real textbook or screenshots are added to the repository. The release executables were 55,809,304 bytes (T49 control) and 57,018,368 bytes (candidate), an increase of 1,209,064 bytes (2.17%); this is the executable size, not a font cache or installer size.

**Actual native Mac startup measurements:** launch the old and candidate release executables as fresh processes in otherwise identical independent app bundles, directly from a graphical session, with the same explicit body fonts, default one-column layout, DPR 2 and 920 × 820 pt content area (920 × 848 pt including the title bar). Alternate old/new processes; after each matching first texture submission, confirm the exact PID owns an actual on-screen native window and capture the requested local-only witness images. Close only each created process; collect its Darwin peak RSS from `wait4`. The five fresh process launches are not disk-cache-evicted runs; then twice three unscored warmups and twenty scored fresh launches with warm OS cache. There are 312 measured native launches including six 3-second idle probes; 306 startup runs (30 fresh, 36 warmup, 240 scored warm). Initial six old/new smoke windows are separate. The existing `launch to submission` log is the tool's monotonic first **matching texture submission** measurement, not physical display or the exact instant every glyph becomes readable. S/M screenshots show the actual native directory and paper; the old M-first directory cannot become fully readable because of its reproduced missing glyph. Captures after submission are upper-bound witnesses, not continuous screen-readiness sampling. The first fresh-process window capture completed at these spawn-to-capture bounds (old→new): S 855→1095 ms, M-first 958→1004 ms, M-last 984→1027 ms. Old/new UI font metrics change the raster viewport, so these are end-to-end native UI measurements at the same window size, not pure paper engine speedups on an identical raster workload.

For each metric, baseline `b` is the average of the two old warm medians, the ceiling is `b × (1 + max(0.15, 2r))` using the frozen relative round-noise rule. Cells below give medians (p95 in parentheses), milliseconds or MiB. The candidate's average of its two warm medians stays inside all corresponding native startup and RSS ceilings. An independent spawn-to-log observation also stayed within them, including launch overhead and the bounded polling interval.

| Probe / metric | Fresh old → new | Old R1; R2 | New R1; R2 | Warm avg old → new | Ceiling | Δ |
| --- | --- | --- | --- | --- | --- | --- |
| S: launch to submission (ms) | 505.45 → 579.27 | 511.77 (538.36); 516.25 (579.14) | 552.83 (569.89); 555.39 (612.50) | 514.01 → 554.11 | 591.11 | +7.80% |
| S: spawn to first submission log (ms) | 538.18 → 605.17 | 537.41 (562.32); 542.94 (641.40) | 579.92 (600.78); 581.03 (641.45) | 540.17 → 580.48 | 621.20 | +7.46% |
| S: peak RSS (MiB) | 80.25 → 83.04 | 80.22 (80.55); 80.41 (80.65) | 82.83 (83.21); 83.04 (84.97) | 80.31 → 82.94 | 92.36 | +3.26% |
| M-first: launch to submission (ms) | 594.86 → 618.52 | 569.98 (587.85); 573.71 (629.32) | 623.93 (644.87); 615.36 (635.57) | 571.84 → 619.64 | 657.62 | +8.36% |
| M-first: spawn to first submission log (ms) | 613.96 → 643.18 | 595.77 (612.77); 595.89 (650.16) | 644.43 (674.37); 639.21 (660.97) | 595.83 → 641.82 | 685.20 | +7.72% |
| M-first: peak RSS (MiB) | 128.94 → 132.08 | 127.41 (129.43); 127.49 (129.41) | 130.74 (132.46); 130.44 (132.24) | 127.45 → 130.59 | 146.57 | +2.46% |
| M-last: launch to submission (ms) | 569.41 → 616.66 | 574.37 (592.76); 578.89 (643.22) | 624.79 (684.76); 619.67 (677.49) | 576.63 → 622.23 | 663.12 | +7.91% |
| M-last: spawn to first submission log (ms) | 593.67 → 637.45 | 605.08 (630.86); 601.99 (670.33) | 647.56 (710.94); 646.83 (708.33) | 603.53 → 647.20 | 694.06 | +7.23% |
| M-last: peak RSS (MiB) | 127.69 → 131.62 | 127.49 (129.57); 127.55 (129.61) | 130.31 (132.03); 130.30 (131.89) | 127.52 → 130.30 | 146.65 | +2.18% |

At the initial same-window page, the recorded viewport dimensions were as follows: the old actual crop was 1,050 × 588 px for S/M-last and 1,050 × 535 px for M-first (extra warning); the candidate was 1,050 × 675 px for all three. The paper scale stayed 1.25 and DPR 2. The idle probe samples process CPU consumption over three seconds after settling; all six increments were below the `ps` time-display precision (reported 0.00%), not a guarantee of zero work. Idle resident memory (old → new, MiB): S 80.13→83.14; M-first 127.61→130.61; M-last 129.71→129.87; the three sampled idle intervals are not long-duration profiling. The OS font provider's per-face enumeration/cache statistics remain unobserved. No new UI missing diagnostic appeared in any of the 156 new benchmark native executions or the three initial new smoke windows (159 total). On the native Mac M-first smoke window the system title bar, in-window chapter heading and first Contents entry all rendered 野; the serif printed page also rendered it. The top-title/tool-control collision is an existing layout defect reserved for T49.2.

**Platform gate:** macOS window evidence is distinct from headless checks. There is no accessible Windows desktop for the DirectWrite case. The available Debian 13 x86_64 cloud has authorized Noto CJK fonts and Mesa software rendering, but an actual isolated Xorg startup fails its listening-socket creation; AF_UNIX is unavailable even with approved access. An isolated fontconfig-only fixture can enumerate zero U+91CE CJK faces before and matching CJK faces after enabling the installed font, but that does not prove a native X11 Viewer window. The Linux normal window and the no-CJK-then-install native window negative are therefore unverified. The deterministic test-only provider-disabled egui context checks actual visible UI galleys with ASCII notices, U+91CE/U+20000, clipped labels, and limited diagnostics; this is a windowless test, not a native Linux or Windows result. These gaps must not be counted as passes or waived by ordinary compile/headless CI. **Acceptance sequence amendment after T49:** the maintainer explicitly chose Mac actual-window evidence plus all applicable CI for T49.1 merge, and deferred the three non-Mac native-window cells. This changes their timing, not the v0.3.0 release acceptance standard. The [claimed Issue #151](https://github.com/dongyaotalk/inkfacet/issues/151) records the amendment; no branch protection, CI, dependency policy or acceptance result was relabeled. T49.2 remains a separate authorized task.

| T62 release-gate debt, retained from the original 3+2 matrix | Status at T49.1 | Required evidence before T62 can issue release GO |
| --- | --- | --- |
| Windows / DirectWrite native positive | **DEFERRED — NOT TESTED** | A real native Viewer window with authorized installed CJK fonts opens S/M-first/M-last; confirm actual displayed title, item 12, mixed scripts, location, and unchanged paper/export. |
| Linux / X11 native positive | **DEFERRED — NOT TESTED** | Same native-window positive checks on Linux X11 with authorized installed CJK fonts; record actual X server/session (physical or virtual), DPR, effective coverage and system-title differences. |
| Linux / X11 no-CJK → install → reopen negative A | **DEFERRED — NOT TESTED** | Run native M in a minimal font environment without CJK; verify ASCII unresolved-glyph notice and preserved document semantics; install authorized system CJK fonts via the OS, reopen the identical input, verify actual display. |

These are mandatory release blockers, not optional future nice-to-haves. T62 must explicitly link reproducible evidence and exact tested candidate identity for **all three** before release GO; no compile-only, headless, fontconfig-only or simulated result can satisfy them. If a provider or platform lacks coverage, document failure and stop release; a changed policy requires separate maintainer authorization.


**Independent document and tool controls (candidate):** the old and new release headless S/M-first/M-last reports agree exactly after excluding the variable first-frame elapsed line (same 3/4/4 pages, 60 anchors, Web byte counts, one print compile and both device scales for every page); the U+20000 document-font failure remains identical with the same subset font. No headless UI missing diagnostics or provider initialization was observed. Replaying all three original S/M probes under both column counts and both scales with the baseline Web 150% yielded the same twelve physical ROI digests and corresponding HTML hashes from T49. Replaying the six original CLI inputs (three Book A carriers, Bridge, Chord, long) at both column counts reproduced all twelve complete trees including PNGs, HTML, EPUB and completion manifests byte-for-byte. The independent EPUB ZIP/XML/anchor checks passed for the chapter cases. These are independent CLI/host controls; they do not purport to read native-screen texture bytes. The same `measured_regions_match_same_document_at_two_scales` Viewer test verifies 32 equal host-vs-whole-page crops.

The pinned local Viewer checks passed: 17/17 default and 47/47 all-feature tests, warning-denied Clippy, `cargo fmt --check`, desktop release build, and terminal/headless entrypoints for legacy Typst, chapter JSON, chapter HTML and Markdown (10, 10, 10 and 4 frames). `cargo tree --locked` on the default graph has no system-font provider; the desktop graph has it. The lock adds 18 packages and changes five existing dependency-edge sets, without removing or upgrading a previous package; highest declared new MSRV 1.96 (one package does not declare an MSRV). The maintainer-approved exact `epaint_default_fonts@0.38.1` license exception in the isolated Viewer policy permits OFL-1.1 and Ubuntu-font-1.0; cargo-deny 0.22.2 passed advisories, bans, licenses and sources. The root `scripts/check.sh` passed 342 Rust tests, 51 Python tests and the deterministic chapter replay; the project check found 1041 local links, 26 fixture digests and README command parity. No production crate or root lock changed. Ordinary browser/EPUB reading-system validation was not rerun (only deterministic ZIP/XML and bytes were checked). macOS manual hosted workflow has not yet been run on the topic head; it is still a mandatory T49.1 merge check. Windows/Linux native-window tests remain unrun and are tracked above as explicit T62 release blockers under the maintainer-approved sequencing amendment. A separate **actual Mac native interaction** on candidate M-last at 920 × 820 pt content, DPR 2, confirmed the later outline entry (12) directly renders 野; no UI missing warning appeared. Continuous scroll to item 12 and click to the same verified location (page 4/4, 36.0,189.0 pt) preserved parse/print-compile/generation 1/1/1. Scroll→capture and click→capture upper bounds were 1,751 and 831 ms, respectively, including interaction/screenshot tooling; these are not actual frame times. The search field accepted 野, found/highlighted the sole match on the four pages, and did not recompile. Selecting the heading for a body-only saved location correctly produced a readable refusal; selecting 與 in the body wrote a 331-byte location with a Unicode filename, node `p31323031`, UTF-8 range `[79,82)`. Switching to two columns caused exactly one print recompile (2/2 compile/generation), moving the location to page 3/3. Navigating away and loading restored the same logical range and highlighted the same character. Web 150% and explicit export kept compile/generation 2/2; the actual export with 野 in its filename was 10,791 bytes, SHA-256 `5bd4aa1abfbd73cb007f397e61cf2743ea44a76e115eeb43163bcc3956f47d3d`, equal to the T49 CLI HTML oracle. The final native screenshot shows the item 12 label, restored highlight, Unicode export status and correct counts. Captures and generated files stay local; no raw paths, screenshots or font data are published. System Clipboard transfer and cold relaunch were not separately exercised in this native trial; windowless copy/location tests remain distinct evidence. This fulfils the amended Mac interaction acceptance without changing the Viewer layout.

## T49.2 native workbench and long-chapter evidence

T49.2 keeps the same native eframe/egui/Glow Viewer, shared engine, explicit body-font path and verified locations, and reorganizes the window around the real paper page. The [claimed Issue #153](https://github.com/dongyaotalk/inkfacet/issues/153) records task ID `viewer-workspace`, branch `feat/viewer-workspace`, the 15-file write scope and the unchanged acceptance sequencing: Mac real-window evidence plus all applicable CI gate T49.2; the T49.1 Windows/DirectWrite, Linux/X11 and Linux no-CJK→install→reopen native cells remain deferred T62 v0.3.0 release gates and are not counted as passes. The candidate is based on main `e5a9bfab28d0e6cb987ecc10a853d4085e022297`; the worktree uses 12 of the authorized 15 paths (11 changed paths including the new `examples/viewer/src/workspace.rs`, plus this evidence section). No production crate, font asset, dependency version, lockfile, CI policy or release tag changed.

**Final local checks on the candidate:**

- `cargo fmt --manifest-path examples/viewer/Cargo.toml --all -- --check`: pass.
- `cargo test --locked --manifest-path examples/viewer/Cargo.toml`: 17 passed; `--all-features`: 63 passed (including the 16 geometry/theme/DPR cases, small-window recovery, keyboard/IME/Copy guards, open-worker stale-result bounds, failed-open retention, location restore and no-recompile presentation changes).
- `cargo clippy --locked --manifest-path examples/viewer/Cargo.toml --all-targets --all-features -- -D warnings`: pass.
- Terminal/headless entrypoints passed for legacy Typst, chapter-json, chapter-html and Markdown (10, 10, 10 and 4 delivered frames; one print compile each; chapter-json and chapter-html 1 column/5 pages/9853 Web bytes at 100/150/200%; Markdown 1 column/2 pages/4708 bytes).
- `cargo build --release --locked --manifest-path examples/viewer/Cargo.toml --features desktop`: pass; release executable 57,195,792 bytes, matching all native captures below.
- `cargo-deny` 0.22.2 at the trusted local path with `examples/viewer/deny.toml`: advisories, bans, licenses and sources ok. No policy or license list changed.
- `python3 scripts/check-project.py`: 1042 local links, 26 fixture digests and README command parity pass. `git diff --check` pass. The full workspace `scripts/check.sh` passed: 342 Rust tests, 51 Python tests, workspace Clippy/fmt, release build, deterministic CLI/chapter replay and the final project check. This task changes no workspace crate.

**16-cell geometry and native real-window matrix.** The workspace unit table covers 1440×900 and 920×820 × light/dark × one/two print columns × simulated egui DPR 1×/2× (16 cells), asserting real panel rectangles, net canvas size, paper bounds, hit targets and focus/keyboard recovery. This simulated egui pixel-ratio table is reported separately from physical Retina DPR 2. The fresh 1.25× viewport test covers fractional device scaling. On the actual Mac (2560×1440 logical display, Retina DPR 2), the release candidate produced 15 local-only native captures: the eight required matrix cells, plus inspector open, 690×360 detached and collapsed views, M-first, M-last with restored location, isolated companion B, and a failed missing-glyph open. Screenshot pixel sizes confirm physical DPR 2: 2880×1856 for 1440×900 content, 1840×1696 for 920×820 content, and 1380×776 for 690×360 content. All captures stay outside the repository; no private paths, text or font bytes are committed.

| Native review item | Actual observed result |
| --- | --- |
| 1440×900 S, light/dark, one/two columns | 12-entry outline with two-line long titles and visible real page numbers; paper stays light in dark theme; top bar/left/right layout as specified; columns 1→2 changes compile/generation and revision while page count remains 3; theme and panel toggles do not recompile. 888×788 net canvas at two panels. |
| 920×820 S, light/dark, one/two columns | Default left-only navigation; 648×708 net canvas; compact top bar keeps Open, page, zoom and Export, with secondary controls in the text More menu. One/two-column switch increments print compile once; theme change keeps compile count; Fit width (145–154% depending on open panel) and Fit page (119%) recompute zoom without recompiling; paper remains centered when panels/window change canvas extent. |
| 690×360 | Opening a panel while it would leave less than 560 points net canvas produces a full-height independent view with Return to page instead of squeezing the paper; Return restores the canvas and preserves the page/anchor; fresh narrow startup defaults both panels closed. The detached view and collapsed canvas were captured at DPR 2. |
| Search and selection (920) | Search accepted Chinese input `先看方格，再写读数。`, reported 24 hits across 3 scanned pages, stepped to 1/24, and reported 0/0 hits for `不存在` while keeping Back/Next disabled. Text-mode glyph selection and Copy put `先` on the system clipboard; the selection/highlight overlay did not recompile. |
| Location save/restore and column/relaunch | Saved S location `p393032 [0..3]` on page 3 (230-byte local record with excerpt/private-context warning); after closing and relaunching S, Load location restored and highlighted the same fragment. M-last loaded the T49.1 `野-location.json` (`p31323031 [79..82]`, quote `與`) from a Unicode path and restored/highlighted it on page 4/4. |
| M-first / M-last and missing-glyph negative | M-first title, selected outline row and body rendered `野`, Traditional/Latin text and the 12-section outline (4 pages, 0 host warnings). M-last loaded with `野` in the last outline entry and 4 pages. Opening M-last in S with only the public `InkFacet Chapter` subset failed clearly with missing glyph U+6578 `數` owned by paragraph `101` (`p313031`), kept the existing S book, its page and location intact, and offered retry/choose another target; the negative is a document preflight rejection, not a UI font failure. |
| Export | S exported offline HTML (9665 bytes) to an explicit external path; panel showed Local/chapter-json, revision, 1 column/3 pages, Web 100%, print compiles and success identity; copying the path worked; a second export to the same path was refused without hiding the first success. No HTML preview, embedded browser or EPUB export exists; Copy path/Open browser require the verified current file identity; changing columns, Web scale or target clears stale export state. |
| Isolated companion B | A separate synthetic local probe (B-ONLY-TOKEN text, valid chapter-json anchors, Unicode directory name) opened as Companion Volume B, 4 pages, 1 column, 2-entry outline and its own title/export/location identity, with no carried-over S outline, search hits or location. (This external probe was corrected for the chapter-json required anchor attribute and single level-one root before the run; it is not Book B and is not in the repository.) |

**What was and was not exercised natively.** The native trial verified real desktop rendering, theme/palette, paper centering, panel/column geometry, keyboard Esc closing, Chinese search, glyph selection/Copy, location save/reload, M/B content and the missing-glyph open failure. Stale-open worker races, rapid repeated opens, simulated 1.25× egui DPR, IME preedit guards, stale-export clearing, unsupported-input export explanations, copy/open handoff guards and the full 16-cell table are covered by the 63 automated tests rather than a separate manual GUI script; the previous 312-launch performance experiment was deliberately not repeated, and no cold full rebuild of unchanged crates was performed. No native Windows/Linux window was available or attempted; those three cells stay T62 release-gate debt. No browser/EPUB reading-system validation or repository release action was performed.

## T50 typed layout intent and target projections

T50 implements the pure-value v1 model in `inkfacet-content` for [claimed Issue #155](https://github.com/dongyaotalk/inkfacet/issues/155) (`typed-layout-intent`, branch `feat/typed-layout-intent`, based on T49.2 main `7871c6d5ba6e7d1be52d3356bf7936b3806818f2`). The six allowed write paths are `crates/content/src/lib.rs`, `crates/content/src/recipe.rs`, `crates/content/src/recipe/resolve.rs`, `crates/content/src/recipe/capability.rs`, `crates/content/tests/recipe_model.rs` and this document. No dependency, `Cargo.toml`/`Cargo.lock`, font asset, JSON example, fixture or emitter output changed. The existing `Theme`, `LayoutProfile` and emitter entry points remain the no-recipe compatibility path; no UI font path, system font discovery, viewport state, I/O, clock, CSS parser or Typst dependency enters the recipe model.

**Value model and resolution.** `LayoutRecipe` carries schema 1, a validated layout `RecipeId`, one of the immutable frozen `BuiltinVersion::{ReadingV1, CompactV1}` bases and optional authored integer fields; `RecipeOverrides` is the explicit caller layer. `resolve_recipe`, `resolve_recipe_with_defaults` and `resolve_builtin` validate authored ranges before overlaying overrides, so a valid override cannot mask an invalid authored field, then validate resolved ranges, heading order, positive paper area, column first-line fit, Web first-line fit and checked wide arithmetic before building any target plan. Missing fields inherit with `ValueSource::Builtin`, explicit zero or equal-to-builtin fields remain `ValueSource::Authored` with `requested = Some(...)`, overrides are `ValueSource::Override`, and resetting returns the field to inheritance. Hard errors are `RecipeError { field, source, kind }`, never report rows.

`ResolvedRoles` derives `h1 = H`, `h2 = round((2H + B) / 3)`, `h3 = round((H + 2B) / 3)` with positive half-up rounding and rejects collapsed order after rounding. `C` affects only caption roles; note body and standalone display-math description use `round(5B / 6)`; math baseline queries follow the surrounding text role (standalone display math uses the body base); all non-body roles have zero first-line indent and added paragraph spacing. `Document::recipe_roles` and `ChapterDocument::recipe_roles` select only roles actually present (Markdown has one heading level and optional caption/note/formula roles; chapters use their real h1/h2/h3 and image-table caption roles without fabricating notes or formulas). `PrintPlan`, `WebPlan` and `EpubPlan` expose exact reduced ratios for printable area, two-column gutter/column width, first-line indent/remaining width and relative role sizes (Reading/Compact/Custom outer Web widths 576/616/585 px at 16px root and 100%; in-memory Custom `my-handout` overrides only body 1125 cpt, first line 175 cem, added spacing 0 and Web 39 em, inheriting Reading paper columns and the rest). Each target has a canonical `DrawingKey` built only from its schema and effective target-relevant values, never from recipe id, source, provenance, whole-file digest or process-local hashing (`print|schema=1|...`, `web|schema=1|...`, `EPUB|schema=1|...`); `LayoutIdentity` adds recipe id/base/target explicitly and is distinct from content IDs.

**Report and capability projections.** `ResolvedRecipe::report()` always emits 30 rows in target order `print`, `web`, `EPUB` and canonical field order, each serializing as `target/field/requested/effective/status/source/reason` (for example `print/print.columns/2/2/Exact/file/two physical columns` and `EPUB/print.columns/2/none/NotApplicable/file/reflow reader owns columns`). Print role/geometry rows are `Exact` except print/Web-measure `NotApplicable`; Web role/measure rows are `Exact` except print geometry `NotApplicable`; EPUB role/indent/spacing rows are `Advisory` and print geometry/Web measure are `NotApplicable`. `ProjectionStatus::Unsupported` is returned by `target_capability` for valid non-goals with a reason and next action (device pagination on Web/EPUB and cross-reader bookmark sync on all targets), while invalid values, collapsed headings, impossible geometry and arithmetic overflow are hard errors.

**Verification on the T50 working tree** (`CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1`, pinned Rust/Cargo 1.100.1, `CARGO_TARGET_DIR="$PWD/target"`, low-priority serial runs):

- `cargo test --locked -p inkfacet-content --test recipe_model`: 14 passed, 0 failed, exit 0. Covers immutable built-ins, id grammar, every field's inclusive bounds and adjacent rejection, authored-before-override validation, missing/zero/equal/reset/override provenance, heading rounding and collapse, independent caption/note/body/math scopes, exact paper/Web geometry and fit boundaries, Reading/Compact/Custom inheritance and target isolation, provenance-invariant drawing keys, fixed report order/statuses/unsupported capabilities, real document/chapter roles and unchanged legacy entry points.
- `cargo test --locked -p inkfacet-content --test editions`: 28 passed, 0 failed, exit 0 (existing emitter regression unchanged).
- `rustup run 1.100.1 cargo fmt --all -- --check`: exit 0. `git diff --check` and `git diff --cached --check`: exit 0.
- `nice -n 10 bash scripts/check.sh`: exit 0; 51 Python tests, workspace fmt, warning-denied Clippy, 356 Rust tests (0 failed, including the 14 new `recipe_model` and 28 `editions`), release build, deterministic CLI/chapter replay and `python3 scripts/check-project.py` (1042 local links, 26 fixture digests and README command parity). The local test binaries emitted a non-fatal toolchain `rust-objcopy` debug-strip warning because the sandbox runtime lacks `libLLVM.dylib`; every test target still built and passed. No fixture digest was modified or regenerated.

**Limits and deferred work.** This task does not implement a JSON wire reader/writer (including wire byte/depth/key limits or exact error byte positions), recipe persistence/T57 saving, CLI/Viewer wiring, emitter projection changes, image-part fit validation, Book B/three saved recipes, the 18-cell matrix or the 144+24 browser cases; the in-memory Custom recipe is never written to disk. No browser/EPUB reading-system or native window check was rerun, no release/tag/CI/branch-protection action was taken, and the three T62 native release gates (Windows/DirectWrite positive, Linux/X11 positive, Linux no-CJK-to-install negative) remain deferred and are not counted as passes.
