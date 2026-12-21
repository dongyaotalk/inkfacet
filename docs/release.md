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

Local validation used macOS Intel with a populated Cargo cache. A separate clean source tree omitted tools and official imagery. It produced the same preview and fourth chapter page at 1.25 and 2 px/pt. A missing marker, page 2 of the one-page lesson and a 319999 pixel limit all failed without output. Inspect GitHub CI for each exact revision. The macOS and Windows jobs exercise Rust tests. Linux runs the workspace checks and the independent reference job on relevant changes. Peak measurements and visual review are local only. No ARM or Windows performance comparison, real device interaction, untrusted input isolation or power-loss testing has been completed.
