# Release checklist

This is a manual review procedure. A merge, CI success or an agent handoff does not authorize publication.

- [ ] Confirm the [issue-first workflow](../WORKFLOW.md) and required checks for each included change.
- [ ] Verify the milestone gates in the [roadmap](roadmap.md) against a fresh clone. Record the exact revision and toolchain.
- [ ] Run `bash scripts/check.sh` and inspect Linux, macOS, Windows and dependency checks for that revision. Re-run the README commands. Verify the CLI and help output match both READMEs.
- [ ] Inspect unexpected changes to pixels, supported features and failure behavior. Record architecture, operating system, peak memory methodology and unresolved issues.
- [ ] Confirm ownership, package and repository names, version, changelog, artifact contents, fixture licenses, font notices and dependency license texts. Review the entire tracked tree for credentials and private material.
- [ ] Verify the private security contact and the permissions of any delivery job. Keep signing material outside the repository.
- [ ] Obtain explicit release approval before creating a tag, release, public binary or registry upload. This workspace has `publish = false` and no release job.
- [ ] If distribution is approved, publish only reviewed artifacts with SHA-256 checksums and notices. Download and exercise them independently. For a regression, document affected versions and issue a corrective release without rewriting published history.

## v0.1 candidate clean-tree rehearsal

On 2026-12-25, revision `ed37831208386d3c1f5db8e7df41160ca2a65ebe` was exercised from fresh `git archive` exports on macOS 15.8.5 (build 24H350), `Darwin x86_64`, Intel Core i7-8700B at 3.20 GHz. Toolchain: `rustc 1.100.1 (20ddd0171 2026-11-25)` and `cargo 1.100.1 (3acc79c0c 2026-11-05)` (Homebrew builds, host `x86_64-apple-darwin`, LLVM 23.1.8), matching the `rust-toolchain.toml` channel; `rustup` is not installed on this host. Python 3.14.7 and actionlint 1.7.12 were used. This was a local rehearsal only: no Git tag, GitHub Release or registry upload was created.

The production-only export was the complete tracked tree with `tools/` removed (108 files), no `.git` directory and no untracked files. The complete tracked archive (157 files, including `tools/`) was used only to isolate the test-fixture dependency described below. Both temporary directories were removed afterwards. All Cargo commands below ran with `CARGO_NET_OFFLINE=true` against the already populated local Cargo cache, including the pinned `citationberg` Git checkout.

Verified items:

- `cargo build --workspace --release --locked` passed in the production-only export (release build finished in 8m 01s).
- `cargo test --workspace --locked` passed in the complete tracked archive: 21 test/doc-test suites, 70 passed, 0 failed, 0 ignored. In the production-only export, `cargo test --workspace --locked --exclude inkfacet-import-typst` passed 15 suites and 50 tests with the same zero failures.
- README commands ran in the production-only export: `--version` printed `inkfacet 0.1.0-dev`; `--help` matched the documented options; `render examples/chord.typ chord.png` produced 800 × 400; `render examples/chord.typ chord-4x.png --page 1 --scale 4` produced 1600 × 800; `render examples/chapter/chapter.typ target/lesson.png --font-dir examples/chapter --page 4` produced 833 × 1089; and `demo circle.png` produced 960 × 540.
- Negative CLI cases all failed without creating their new output file: page 2 of the one-page lesson exited 3 with `physical page 2 outside 1..=1`; `--max-pixels 319999` exited 4 with `target needs 320000 pixels, limit is 319999`; `--max-work-bytes 1000000` exited 4 with `PNG encoding needs 1296896 bytes, limit is 1000000`. Rendering onto a pre-existing sentinel file exited 5 with `output existing.png already exists` and left its SHA-256 unchanged.
- `actionlint .github/workflows/*.yml` passed on this checkout.
- Workspace metadata keeps version `0.1.0-dev`, `MIT OR Apache-2.0`, repository `https://github.com/dongyaotalk/inkfacet` and `publish = false`; all four workspace crates inherit the publish restriction. `Cargo.toml` still patches `citationberg` to the `typst/citationberg` commit `06a591e2f237d25e1dfdedac3f3d1494c496c52d` until upstream includes typst/citationberg#44; `Cargo.lock` records the same Git source and `deny.toml` allows only that Git URL.
- `THIRD_PARTY.md` records the provenance of the reduced Noto Serif CJK font subsets, the original artwork, the reference images and the Rust/Typst dependencies. Both font subsets retain OFL 1.1 notices (`examples/fonts/OFL.txt`, `examples/chapter/OFL.txt`), and the project licenses `LICENSE-MIT` and `LICENSE-APACHE` are tracked. `SECURITY.md` routes reports through GitHub private vulnerability reporting, and the repository contains no release or delivery workflow.
- A tracked-tree scan of all 157 files found no personal filesystem paths, private keys, access tokens, password assignments, suspicious secret filenames or binary executables. `DEEPSEEK.md` mentions API keys only as guidance to supply your own outside the checkout.

Locally skipped or blocked checks, and remaining risks:

- Full workspace tests cannot compile from a `tools/`-free export as written: `crates/import-typst/tests/import.rs` uses `include_str!("../../../tools/reference/evidence/manifest.txt")` and loads `tools/reference/evidence/official-{s}.png` at runtime. The production-only `cargo test --workspace --locked` failed at that `include_str!`, while the complete archive passed. Until this test fixture dependency is removed or made optional, a production-only source archive does not run the entire workspace test suite.
- `cargo deny check` was not run locally because `cargo-deny` is not installed; the repository `Dependencies` workflow enforces `deny.toml` in CI.
- The offline build used a warm Cargo cache. A cold clone still requires network access to crates.io and the `citationberg` Git revision; removal of the patch should re-verify the lockfile and build.
- No distribution binaries, SHA-256 artifact checks, signing material, installed-artifact exercises or notice bundle were produced. `THIRD_PARTY.md` notes that a distributing binary requires collecting complete copyright and license texts from the exact linked crates in addition to font notices; that collection remains outstanding before any release.
- Only local macOS x86_64 was exercised in this rehearsal. Windows, macOS arm64, cold-cache builds, untrusted-input isolation, forced-termination recovery and power-loss behaviour remain unverified here; the earlier Linux x86_64 evidence in this file covers a different host and revision.

## M0c evidence matrix

The rows below identify the checks run for this development snapshot. The [measurement report](decisions/0011-m0c.md) describes the exact inputs and limits. Candidate review and publication remain separate decisions.

| Case | Observed result | Reproduction or source |
| --- | --- | --- |
| T01 | Blank backgrounds, transparency and half-point rounding passed | [Prepared pages](../crates/render-cpu/tests/prepared.rs) |
| T02 | Rotated intersecting clips and following sibling passed | [Typst importer](../crates/import-typst/tests/import.rs), [geometry](../crates/render-cpu/tests/geometry.rs) |
| T03 | Transparent edges, holes, fine strokes and compositing passed | [Geometry](../crates/render-cpu/tests/geometry.rs), [sampling](../crates/render-cpu/tests/sampling.rs) |
| T04 | Positioned Chinese, Latin, spaces, glyph identity and origin checks passed. Combining marks and nonzero vertical advances use constructed positions | [Chapter](../crates/import-typst/tests/chapter.rs), [column](../tools/reference/src/replay.rs), [blank glyphs](../crates/render-cpu/tests/text.rs) |
| T05 | Fraction, radical, upper and lower limits, superscript and delimiter windows passed | [Hand placement](../crates/render-cpu/tests/text.rs), [actual plate](../examples/chapter/plate.typ), [chapter tests](../crates/import-typst/tests/chapter.rs) |
| T06 | Independent 1→4→1 redraws had identical endpoints | [Owned import](../crates/import-typst/tests/import.rs) |
| T07 | Invalid geometry, resource indices, depth and budget checks passed before relevant target allocations | [Preflight](../crates/render-cpu/tests/prepared.rs), [geometry](../crates/render-cpu/tests/geometry.rs), [raster](../crates/render-cpu/tests/raster.rs) |
| T08 | Physical selection, repeated logical numbers and link/tag accounting passed | [Compiler](../crates/import-typst/tests/compile.rs), [import](../crates/import-typst/tests/import.rs) |
| T09 | Bad paths, forbidden packages, invalid images, missing fonts and syntax diagnostics passed | [Compiler](../crates/import-typst/tests/compile.rs), [CLI](../crates/cli/tests/render.rs) |
| T10 | Rejected gradients, embedded PDF and a disposable color-table font | [Unsupported objects](../crates/import-typst/tests/import.rs) |
| T11 | Four-way reconstruction, odd edges, fractional origins, text and translucent content passed | [Seams](../crates/render-cpu/tests/seams.rs), [measurements](../tools/reference/evidence/m0c-compare.tsv) |
| T12 | Rejected the 1 GiB target. The 512² view passed at 1510656 managed bytes and failed one byte below | [Imported large page](../crates/import-typst/tests/chapter.rs) |
| T13 | Decoding, existing and invalid targets, late destination, injected encoder and write failures passed | [CLI](../crates/cli/tests/render.rs), [publication](../crates/cli/src/output.rs) |
| T14 | Fixed lesson at 1, 2 and 4 px/pt passed the regional limits. Small-text and filter differences remain | [Eight windows](../crates/import-typst/tests/import.rs), [live comparison](../tools/reference/src/compare.rs) |
| T15 | Correct baseline and each of the four isolated scene mutations triggered exactly the expected outcome | [Fault detectors](../crates/import-typst/tests/chapter.rs) |
| T16 | Offline production-only export from tracked files, CLI dependency inspection, cold draws and warm runs passed locally | [Measurement procedure](../tools/reference/README.md), [raw rows](../tools/reference/evidence/m0c.tsv) |
| T17 | Linux x86_64 reproduction matched manifest, selected faces, glyph IDs, baselines and object counts; all 28 page seams were 0 and the M0c comparison matched macOS byte-for-byte | [Cross-platform reproduction](../tools/reference/README.md#cross-platform-reproduction) |

Local validation used macOS Intel (x86_64, Intel Core i7-8700B) with a populated Cargo cache and an Ubuntu 22.04.5 LTS x86_64 VM from a fresh clone at `841f5b7e4ecbf8d549566498fc52154b5bd1ca8e` (2 vCPU Intel Xeon Platinum 8457C, 3.9 GiB RAM; rustc/Cargo 1.100.1, Python 3.12.11, Typst/typst-render 0.15.1, tiny-skia 0.12.0, GNU time 1.9). On Linux, both SHA-256 input lists passed, debug and release manifests matched `tools/reference/evidence/manifest.txt` exactly, the 26-line viewport report matched `b-final.txt` byte-for-byte, and replay kept every region bound and ink total while 12 `abs_error` values moved slightly (maximum 13.27%, below the 20% guard). All 28 M0c page windows had `seam_px = 0`, `missing_px = 0` and `extra_px = 0`; the comparison TSV was byte-identical across Linux and macOS. Regional error rates stayed within limits (chapter full pages 16.11–16.74% at 1× down to 4.97–5.16% at 4×; plate page 2.02–0.66%; chord page 8.66–2.39%). Linux M0c warm median/P95 and median peak RSS were: chapter fixed 2.276/2.481 ms, 11.633 MiB; chapter zoom 2.295/7.166 ms, 19.004 MiB; official-chapter fixed 1.429/1.614 ms, 11.809 MiB; official-chapter zoom 1.461/4.907 ms, 18.684 MiB; scroll fixed 1.802/1.975 ms, 6.332 MiB; giant fixed 1.081/1.252 ms, 4.562 MiB; CLI 49.384 ms / 3.875 MiB for `chord.typ` and 101.106 ms / 8.227 MiB for chapter page 4. A separate clean source tree omitted tools and official imagery. It produced the same preview and fourth chapter page at 1.25 and 2 px/pt. A missing marker, page 2 of the one-page lesson and a 319999 pixel limit all failed without output. Inspect GitHub CI for each exact revision. The macOS and Windows jobs exercise Rust tests. Linux runs the workspace checks and the independent reference job on relevant changes. Peak measurements and visual review are local only. No ARM64, Windows or other performance comparison, real device interaction, untrusted input isolation or power-loss testing has been completed.
