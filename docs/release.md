# Release checklist

This is a manual review procedure. A merge, CI success or an agent handoff does not authorize publication.

- [ ] Confirm the [issue-first workflow](../WORKFLOW.md) and required checks for each included change.
- [ ] Verify the milestone gates in the [roadmap](roadmap.md) against a fresh clone. Record the exact revision and toolchain.
- [ ] Run `bash scripts/check.sh` and inspect the required `pr-contract`, `Linux checks`, `Tests on windows-latest`, `Licenses, sources and advisories` and `Fixed Typst fixtures` checks for that revision; dispatch `reference.yml` manually when it is not triggered. Require successful remote macOS compatibility on the exact candidate commit before release. If there is no matching successful run, manually dispatch `macos-compat.yml` on the candidate branch, for example `gh workflow run macos-compat.yml --ref main` for a candidate on main. Verify its `headSha` equals the candidate SHA and its conclusion is `success`; if the branch moved, do not use the mismatched run. Record the run URL. A local test or a green nightly for another SHA does not qualify. Re-run the README commands. Verify the CLI and help output match both READMEs.
- [ ] Inspect unexpected changes to pixels, supported features and failure behavior. Record architecture, operating system, peak memory methodology and unresolved issues.
- [ ] Confirm ownership, package and repository names, version, changelog, artifact contents, fixture licenses, font notices and dependency license texts. Review the entire tracked tree for credentials and private material.
- [ ] Verify the private security contact and the permissions of any delivery job. Keep signing material outside the repository.
- [ ] Obtain explicit release approval before creating a tag, release, public binary or registry upload. This workspace has `publish = false` and no release job.
- [ ] If distribution is approved, publish only reviewed artifacts with SHA-256 checksums and notices. Download and exercise them independently. For a regression, document affected versions and issue a corrective release without rewriting published history.

## v0.1.0 source-only Developer Preview (2026-12-28)

Version `0.1.0` is the first source-only Developer Preview. Cargo package version `0.1.0` pairs with annotated Git tag `v0.1.0` and the release title `InkFacet v0.1.0 · 2026-12-28`. Stable releases and tags follow SemVer: during 0.x, incompatible changes use minor versions and compatible fixes use patch releases without promising complete API stability before 1.0. Future development snapshots, if separately authorized, use a valid SemVer prerelease such as `0.2.0-dev.YYYYMMDD.N`, where `YYYYMMDD` is the Asia/Shanghai snapshot date and `N` is a positive serial starting at 1 per base version and day without leading zeros; snapshot tags may use `v0.2.0-dev.YYYYMMDD.N` only under separate authorization. Published versions are never overwritten or reused, and ordinary commits remain identified by Git SHA without automatic version or date-tag changes.

This release publishes only the complete tracked-source archive `inkfacet-0.1.0-20261228-src.tar.gz` and its `SHA256SUMS.txt` checksum file through the `v0.1.0` GitHub Release. No binaries, installers, containers, crates.io packages or signing material are distributed, and workspace `publish = false` remains unchanged. Build from source with the pinned Rust `1.100.1` toolchain and a native linker; the optional viewer desktop feature also needs a graphical session with OpenGL support. The release keeps the documented capability and trust boundaries: trusted local Typst projects, restricted explicit-ID Chinese Markdown dual print/Web editions, MathML, paged PNG export, bounded search/selection and the optional viewer; general PDF/EPUB/LaTeX input, GPU rendering, arbitrary Markdown GUI, production untrusted-document isolation and physical mobile-device verification are out of scope.

The 2026-12-25 rehearsal, 2026-12-26 developer-candidate rehearsal and 2026-12-28 R01 acceptance records below remain historical evidence at version `0.1.0-dev` and are not rewritten as v0.1.0 results.

### Versioned candidate validation (local)

The versioned candidate was checked on the same Intel x86_64 macOS 15.8.5 host with Rust/Cargo 1.100.1, `CARGO_BUILD_JOBS=1`, Playwright 1.66.1 and cargo-deny 0.22.2. `cargo metadata --locked --no-deps` reported the five workspace crates and the optional `inkfacet-viewer` at `0.1.0`, while `inkfacet-reference` remained `0.1.0`. The three lockfiles changed only the local `inkfacet-*` package versions from `0.1.0-dev` to `0.1.0`; third-party versions, Git source revisions, licenses, features and every `publish = false` setting were unchanged.

- `CARGO_BUILD_JOBS=1 cargo test --workspace --locked` passed 198 tests, 0 failed, in 187.50 s wall time after a 2m12s test-profile rebuild.
- `CARGO_BUILD_JOBS=1 bash scripts/check.sh` passed (including 11 script tests, 198 Rust tests, 672 local documentation links, 12 fixture digests, README command parity, release CLI smoke checks and the bounded book output sample).
- `CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR="$PWD/target/reference" cargo test --locked --manifest-path tools/reference/Cargo.toml` passed 8/8 tests in 20.70 s wall time.
- Root and independent viewer `cargo-deny` checks passed (`advisories ok, bans ok, licenses ok, sources ok`). The root workspace tree contained no `typst-render` dependency.
- In an isolated viewer shell, `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, default tests (17/17), all-features tests (33/33), the headless probe (10 delivered viewport frames, 0 cancellations, peak retained 1,364,224 B) and the release desktop build all passed.
- Release CLI `--version` printed `inkfacet 0.1.0`; `--help` matched the retained R01 help text byte-for-byte. `demo` produced 960 × 540, `render examples/chord.typ` 800 × 400, its 4× page 1 1600 × 800, and chapter page 4 833 × 1089. The two-column `chord-note.md` sample produced 4,708-byte HTML and an 840 × 1190 PNG. The two-column Bridge output was byte-identical to the R01 fixed outputs (15,937-byte HTML SHA-256 `37cda6c3311cfa4ca4a992421eca4c883a057c7dd6eceae7e3575b0883d35b1d`; PNG SHA-256 `c88f2dcd2cadcd742b21b46d5064280ee73ab5f85903a0786573312af557317d`).
- Complete Bridge exports preserved the expected physical page counts: two columns wrote 4 pages at 840 × 1190 (897,511 B total, 247 B `manifest.tsv`), while one column at `--scale 1.25` wrote 5 pages at 525 × 744 (475,012 B total, 289 B `manifest.tsv`). Every page PNG and `index.html` matched the corresponding fresh single-page output byte-for-byte; the manifest was published last with `format_version 1` and matching page counts. Existing-file, existing-directory and budget/page-limit negative cases returned exits 3/4/5 without creating or replacing outputs.
- `target/mobile-venv/bin/python scripts/check-mobile.py` passed 72/72 cells and 1912/1912 assertions across real Chromium `161.0.8219.4` (36/36, 32.8 s) and WebKit `27.2` (36/36, 58.5 s), including the T25 book-directory HTML equivalence regression. Physical iOS Safari and Android Chrome devices remain **not verified**.

The exact tagged commit's remote Linux, Windows, dependency, viewer, reference and macOS compatibility runs and the published source archive's SHA-256 verification are recorded in GitHub Actions and the `v0.1.0` GitHub Release.

## v0.1 candidate clean-tree rehearsal

On 2026-12-25, the five-crate baseline at revision `d0acdbe2ba88c86cb0e19cae21b3a1e541462a0c` was exercised from a fresh `git archive` export on macOS 15.8.5 (build 24H350), `Darwin 24.6.0 x86_64`, Intel Core i7-8700B at 3.20 GHz. Toolchain: `rustc 1.100.1 (20ddd0171 2026-11-25)` and `cargo 1.100.1 (3acc79c0c 2026-11-05)` (Homebrew builds, host `x86_64-apple-darwin`, LLVM 23.1.8), matching the `rust-toolchain.toml` channel; `rustup` is not installed on this host. Python 3.14.7 and actionlint 1.7.12 were used. This was a local rehearsal only: no Git tag, GitHub Release or registry upload was created.

The production-only export was the complete tracked tree with `tools/` removed (116 files from 165 tracked files), no `.git` directory and no untracked files. The temporary directory was removed afterwards. All Cargo commands below ran with `CARGO_NET_OFFLINE=true` against the already populated local Cargo cache, including the pinned `citationberg` Git checkout.

Verified items:

- `cargo test --workspace --locked` compiled and passed directly in the `tools/`-free export, with no crate exclusions: all five workspace crates compiled and 25 test/doc-test suites passed, 88 passed, 0 failed, 0 ignored (compilation 5m 17s). Crate totals were `inkfacet-scene` 2, `inkfacet-render-cpu` 38, `inkfacet-import-typst` 20, `inkfacet-cli` 10 and `inkfacet-content` 18 (11 parser tests and 7 edition/locator tests). The `whole_chord_page_outlives_the_compiler` test used its embedded table of the 44 positioned glyphs and all owned assertions, skipping only the external `tools/reference/evidence` comparison because `tools/reference` was absent; the full checkout still enforces that comparison.
- `cargo build --workspace --release --locked` passed in the production-only export (release build finished in 11m 09s).
- README commands ran in the production-only export: `--version` printed `inkfacet 0.1.0-dev`; `--help` matched the documented options; `render examples/chord.typ chord.png` produced 800 × 400; `render examples/chord.typ chord-4x.png --page 1 --scale 4` produced 1600 × 800; `render examples/chapter/chapter.typ target/lesson.png --font-dir examples/chapter --page 4` produced 833 × 1089; and `demo circle.png` produced 960 × 540.
- Negative CLI cases all failed without creating their new output file: page 2 of the one-page lesson exited 3 with `physical page 2 outside 1..=1`; `--max-pixels 319999` exited 4 with `target needs 320000 pixels, limit is 319999`; `--max-work-bytes 1000000` exited 4 with `PNG encoding needs 1296896 bytes, limit is 1000000`. Rendering onto a pre-existing sentinel file exited 5 with `output existing.png already exists` and left its SHA-256 unchanged.
- `actionlint .github/workflows/*.yml` passed on the export.
- Workspace metadata lists the five members `crates/scene`, `crates/render-cpu`, `crates/cli`, `crates/import-typst` and `crates/content`; `cargo metadata --no-deps` reports five packages, all with no publish targets. Version remains `0.1.0-dev`, license `MIT OR Apache-2.0`, repository `https://github.com/dongyaotalk/inkfacet` and workspace `publish = false`, inherited by every crate. `Cargo.toml` still patches `citationberg` to the `typst/citationberg` commit `06a591e2f237d25e1dfdedac3f3d1494c496c52d` until upstream includes typst/citationberg#44; `Cargo.lock` records the same Git source and `deny.toml` allows only that Git URL.
- The six documentation files updated by `sync-five-crate-docs` add only public prose, relative links and commands; they introduce no credentials, private paths or generated artifacts.

Locally skipped or blocked checks, and remaining risks:

- `cargo deny check` was not run locally because `cargo-deny` is not installed; the repository `Dependencies` workflow enforces `deny.toml` in CI.
- The offline build used a warm Cargo cache. A cold clone still requires network access to crates.io and the `citationberg` Git revision; removal of the patch should re-verify the lockfile and build.
- No distribution binaries, SHA-256 artifact checks, signing material, installed-artifact exercises or notice bundle were produced. `THIRD_PARTY.md` notes that a distributing binary requires collecting complete copyright and license texts from the exact linked crates in addition to font notices; that collection remains outstanding before any release.
- Only local macOS x86_64 was exercised in this rehearsal. Windows, macOS arm64, cold-cache builds, untrusted-input isolation, forced-termination recovery and power-loss behaviour remain unverified here; the earlier Linux x86_64 evidence in this file covers a different host and revision.

## v0.1 developer candidate clean-tree rehearsal (2026-12-26)

On 2026-12-26, the five-crate candidate at code revision `6eaafb44999fa526e64c0202058b237dac1be308` (after T16–T19 and CI migration #73) was exercised in a full Git checkout and independently in a production-only `git archive` export. The accompanying PR changes only six Markdown files (`CHANGELOG.md`, `README.md`, `README.zh-CN.md`, `docs/architecture.md`, `docs/roadmap.md` and `docs/release.md`); it changes no code, tests, manifests, lockfile, workflows, fixtures or CLI behavior. This is a local rehearsal and documentation alignment record, not release approval: no Git tag, GitHub Release, binary artifact, registry upload or signing material was created, and version `0.1.0-dev` and workspace `publish = false` remain unchanged.

Host: macOS 15.8.5 (build 24H350), Darwin 24.6.0 `x86_64`, Intel Core i7-8700B at 3.20 GHz. Toolchain: `rustc 1.100.1 (20ddd0171 2026-11-25)` and `cargo 1.100.1 (3acc79c0c 2026-11-05)` (Homebrew, host `x86_64-apple-darwin`, LLVM 23.1.8), matching `rust-toolchain.toml`; `rustup` is not installed. Python 3.14.7 and actionlint 1.7.12 were used; `cargo-deny` is not installed on this host.

### Git checkout evidence (local)

- `cargo test --workspace --locked`: 27 test/doc-test suites (23 test binaries and 4 doc-test suites), 134 passed, 0 failed, 0 ignored, 0 filtered out (62 s warm build/run). Crate totals: `inkfacet-scene` 2 (unit 2); `inkfacet-render-cpu` 47 (unit 3, geometry 6, long_page 3, prepared 5, raster 6, sampling 5, seams 4, session 7, text 7, viewport 1); `inkfacet-import-typst` 21 (unit 1, chapter 4, compile 5, import 9, sampling 2); `inkfacet-content` 35 (unit 0, editions 19, parse 16); `inkfacet-cli` 29 (unit 9, demo 2, edition 12, render 6). The four doc-test suites contain 0 tests. Platform-conditional cases: 3 `#[cfg(unix)]` tests ran on this macOS host (`crates/cli/tests/edition.rs`, the unit test in `crates/cli/src/output.rs` and `crates/import-typst/tests/compile.rs`); Windows omits those 3 cases, and this tree has no `#[cfg(windows)]` cases.
- `bash scripts/check.sh`: passed (exit 0, 64 s), including 11 Python script tests, `cargo fmt --check`, workspace clippy with `-D warnings`, workspace tests, release build, CLI smoke checks, and `Checked 448 local links, 11 fixture digests and README command parity.` The `scripts/check-project.py` step requires `git ls-files`, so it ran in the Git checkout, not inside the archive.
- `cargo metadata --locked --no-deps`: five workspace members (`crates/scene`, `crates/render-cpu`, `crates/cli`, `crates/import-typst`, `crates/content`), all version `0.1.0-dev`, license `MIT OR Apache-2.0`, repository `https://github.com/dongyaotalk/inkfacet`, and `publish = []` inherited from workspace `publish = false`. `Cargo.toml` continues to patch `citationberg` to `typst/citationberg` revision `06a591e2f237d25e1dfdedac3f3d1494c496c52d`; `deny.toml` allows only that Git source.
- `cargo tree --locked -p inkfacet-cli` and the workspace normal dependency graph contain no `typst-render` or reference experiment tool. `inkfacet-content` has no production dependencies; `inkfacet-render-cpu` depends on `tiny-skia` and `skrifa` plus workspace `inkfacet-scene`; the CLI adds `base64 0.22.1`, `png 0.18`, `same-file 1.0.6`, `skrifa`, `tiny-skia` and workspace crates. `tools/reference` keeps its own lockfile and remains outside the production dependency graph.
- `actionlint 1.7.12 .github/workflows/*.yml` passed in the Git checkout and in the production archive.
- `cargo deny check` was not run locally because `cargo-deny` is not installed; the `Dependencies` workflow enforces `deny.toml` in CI. Local macOS x86_64 checks are not a substitute for other platforms or performance measurements.
- Isolated reference experiment in the Git checkout: `CARGO_TARGET_DIR=$PWD/target/reference cargo test --locked --manifest-path tools/reference/Cargo.toml` passed, 8 passed, 0 failed, 0 ignored.

### Production-only archive evidence (local)

A fresh temporary tree was created from `git archive HEAD` with `tools/` excluded, then extracted outside the repository. It contained 127 files from 176 tracked files, with no `.git`, `tools/`, `private/`, `target/` or untracked files. All Cargo commands used a fresh `CARGO_TARGET_DIR` outside the archive and `CARGO_NET_OFFLINE=true` against the populated local Cargo cache, including the cached `citationberg` Git revision.

- `CARGO_NET_OFFLINE=true cargo test --workspace --locked`: 27 suites, 134 passed, 0 failed, 0 ignored (16m47s including clean-target compilation). The embedded-table test `whole_chord_page_outlives_the_compiler` ran its owned assertions and skipped only its external `tools/reference/evidence` comparison because `tools/` is absent; the full Git checkout enforces that comparison.
- `CARGO_NET_OFFLINE=true cargo build --workspace --release --locked`: passed (16m50s).
- `actionlint` passed, and the 11 fixture SHA-256 digests recorded in `scripts/check-project.py` matched their archive files. The complete `scripts/check.sh` was not run in the archive because `scripts/check-project.py` depends on Git metadata.
- `--version` printed `inkfacet 0.1.0-dev`; `--help` matched the documented render/edition/demo options.
- Positive CLI samples: `demo` → 960 × 540; `render examples/chord.typ` → 800 × 400; `render examples/chord.typ --page 1 --scale 4` → 1600 × 800; `render examples/chapter/chapter.typ --font-dir examples/chapter --page 4` → 833 × 1089; `edition examples/edition/chord-note.md --html ... --png ... --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"` → 4418-byte HTML and 840 × 1190 PNG; adding `--scale 1.25` → 525 × 744 PNG; `--columns 1 --scale 2` → 840 × 1190 PNG with a different pixel hash and ink bounding box, confirming column layout changes.
- At 2× and 1.25×, the two-column edition PNG had non-white ink in the expected text and figure bounds (2×: 106,225 non-white pixels, bbox (72, 67)-(766, 1122), SHA-256 `66b090bd0419…`; 1.25×: 48,798 non-white pixels, bbox (45, 42)-(479, 702), SHA-256 `34d926df5606…`); both layouts were visually reviewed with the same two-column arrangement.
- The HTML sample was 4,418 UTF-8 bytes with `<details id="note-measure">`, section links, listed IDs including `p-open` and `p-close`, two occurrences of “先求半弦长，再求弦长”, `<math display="block" aria-label="用 r 的平方减去 d 的平方，开平方后加倍，就得到弦长 L。">`, and `<msqrt>`. Its single `<img>` used `data:image/png;base64,` and decoded byte-for-byte to `examples/edition/mark.png` (133 bytes, SHA-256 `1822157fa630…`, alt “弦中点 M 的标记”). A copy of the HTML moved alone to another directory produced the same result, confirming offline image delivery; fonts remain separate and browser MathML typography depends on the local font stack.
- Negative CLI cases (all left no new output, sentinel hashes unchanged): pre-existing PNG and pre-existing HTML each exited 5 with `output ... already exists` and no companion file; `render examples/chord.typ --page 2` and two-column `edition --page 2` exited 3 with `physical page 2 outside 1..=1`; `--max-pixels 319999` exited 4 with `target needs 320000 pixels, limit is 319999`; `--max-work-bytes 1000000` exited 4 with `PNG encoding needs 1296896 bytes, limit is 1000000`; a copied lesson with `mark.png` missing exited 3 with `figure image "mark.png": No such file or directory`; a paragraph lacking an explicit ID and an invalid restricted formula (`a @ b`) each exited 3 and created neither HTML nor PNG. The one-column edition has at least two pages, so page 2 is valid there; the out-of-range edition check used `--columns 2`.
- The temporary archive root was removed after these checks; no generated artifact entered the repository.

### Remote evidence and CPU measurement provenance

- The exact tested code revision `6eaafb44999fa526e64c0202058b237dac1be308` has successful remote runs: CI run [51948494629](https://github.com/dongyaotalk/inkfacet/actions/runs/51948494629) (`Linux checks`, `Tests on windows-latest`), Dependencies run [51948494639](https://github.com/dongyaotalk/inkfacet/actions/runs/51948494639) (`Licenses, sources and advisories`), manually dispatched macOS compatibility run [51948535331](https://github.com/dongyaotalk/inkfacet/actions/runs/51948535331) (`Tests on macos-latest`), and manually dispatched reference run [51948540177](https://github.com/dongyaotalk/inkfacet/actions/runs/51948540177) (`Fixed Typst fixtures`). These are remote CI results for that code revision; the later documentation-only PR is checked separately and is not a code change.
- CPU timings cited elsewhere are historical, not remeasured here: M0c timings in decision 0011 were recorded at code baseline `d363527` on local macOS x86_64, the glyph-cache comparison in decision 0012 is its follow-up, and the Linux x86_64 reproduction in `tools/reference/README.md` used revision `841f5b7e4ecbf8d549566498fc52154b5bd1ca8e`. This 2026-12-26 rehearsal records functional, build and CLI evidence only; it makes no new performance or cold-cache claim.

### Remaining publication gates

- No distribution binaries, SHA-256 artifact checks, signing material, installed-artifact exercises or complete notice bundle were produced. `THIRD_PARTY.md` requires collecting complete copyright and license notices from the exact linked crate set, the bundled font notices and upstream `typst-assets` notices before distributing any binary; that remains outstanding.
- Local software license verification is limited to repository declarations, fixture provenance and the `Dependencies` CI policy (`deny.toml`: yanked crates denied; allowed licenses plus documented exceptions; wildcard versions and unknown registries/Git sources denied). `cargo-deny` was not installed locally. Confirm signing keys, private security contact, delivery-job permissions and the exact packaged notices before release.
- The archive used a warm Cargo download cache. A cold clone or cold CI runner still needs network access to crates.io and the pinned `citationberg` Git revision; removing the patch requires a fresh lockfile/build review.
- Platform gaps: this rehearsal ran locally only on macOS x86_64. Remote evidence covers Linux checks, Windows tests, macOS compatibility and fixed fixtures at the tested code revision; macOS arm64, other architectures, cross-platform performance and cold-cache builds remain unverified. Rerun the full release checklist and obtain a fresh successful macOS compatibility run for the exact final commit before any release decision if the commit changes code.
- Failure behavior gaps: untrusted input isolation, execution timeout, total process memory guarantees, forced-termination recovery and power-loss behavior remain out of scope. `edition` links two independent paths sequentially and can leave a partial output or temporary file on forced exit, concurrent replacement or cleanup failure; stdout/stderr report affected paths. No crash-injection or power-loss test was run.

## v0.1 release-candidate validation after the dual-edition showcase (2026-12-28)

On 2026-12-28, task `v01-release-candidate-validation` (Issue [#97](https://github.com/dongyaotalk/inkfacet/issues/97)) validated the frozen candidate `a7e67217233e232946eb5525e55d1308164404f0` (C), the merge of PR #96 after GUI-03 (#90), T25 (#92) and T26 (#94). This task changed no code, tests, manifests, lockfile, workflows, fixtures, licenses or version numbers; its only tracked change is this documentation section. This section is release-candidate acceptance evidence, not release approval: no Git tag, GitHub Release, public binary, registry upload or signing material was created, and version `0.1.0-dev` and workspace `publish = false` remain unchanged. The candidate includes the text geometry/selection/copy work, complete-edition `--book-dir` export, semantic HTML browser validation and optional desktop Bridge edition showcase.

Host: macOS 15.8.5 (build 24H350), `Darwin 24.6.0 x86_64`, Intel Core i7-8700B at 3.20 GHz, 8 GB memory. Toolchain: `rustc 1.100.1 (20ddd0171 2026-11-25)` and `cargo 1.100.1 (3acc79c0c 2026-11-05)` (Homebrew, host `x86_64-apple-darwin`, LLVM 23.1.8), matching `rust-toolchain.toml`; `rustup` is not installed. Python 3.14.7, actionlint 1.7.12, Playwright 1.66.1 (isolated `target/mobile-venv`), and `cargo-deny 0.22.2` (pinned local binary) were used. `Cargo.lock` SHA-256 `b7cd95f02b76a7c1d0b438c2f12b79efb3e39d730892652b25fbf06ea96b1c5b`, `examples/viewer/Cargo.lock` `748f40c2357a6b51643b18c4dea9db102d726265ee74dfa26bb9e4a8e2f14131`, and `tools/reference/Cargo.lock` `ae048ac1b7d7cb77be73025c0d45f8385715a5f8898baf482b8eacb1fd5902b9`. The worktree was clean; `docs/v01-release-candidate-validation` was created from `origin/main` at C without force-reset. All large builds, viewer checks and browser runs used `CARGO_BUILD_JOBS=1` and ran sequentially. Elapsed times are wall-clock seconds from `/usr/bin/time -l`, and maximum RSS values are that command's `maximum resident set size` bytes on this host, including cargo-driven children; they are not a cross-run performance benchmark.

### Complete Git checkout evidence (local, Intel macOS x86_64)

- `CARGO_BUILD_JOBS=1 cargo test --workspace --locked`: exit 0, 80.29 s, maximum RSS 70,316,032 B; 31 test/doc-test suites (27 test binaries plus 4 doc-test targets) reported 198 passed, 0 failed, 0 ignored, 0 filtered out. Per-crate totals: `inkfacet-scene` 2, `inkfacet-render-cpu` 47, `inkfacet-import-typst` 41, `inkfacet-content` 64 and `inkfacet-cli` 44.
- `CARGO_BUILD_JOBS=1 bash scripts/check.sh`: exit 0, 113.94 s, maximum RSS 70,266,880 B. It passed 11 Python script tests, `cargo fmt --all -- --check`, workspace clippy with `-D warnings`, workspace tests, release build, README CLI smoke checks, and reported `Checked 598 local links, 12 fixture digests and README command parity.` The `scripts/check-project.py` step uses `git ls-files`; it therefore ran in this Git checkout, not in the archive below.
- `CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR="$PWD/target/reference" cargo test --locked --manifest-path tools/reference/Cargo.toml`: exit 0, 8 passed, 0 failed, 0 ignored (test binary 0.41 s; 3.17 s wall including warm compilation), maximum RSS 65,609,728 B.
- `cargo metadata --locked --no-deps`: five workspace packages (`inkfacet-scene`, `inkfacet-render-cpu`, `inkfacet-import-typst`, `inkfacet-content`, `inkfacet-cli`), all version `0.1.0-dev`, license `MIT OR Apache-2.0`, repository `https://github.com/dongyaotalk/inkfacet`, `publish = []` inherited from workspace `publish = false`.
- `cargo tree --workspace --locked`: 759 output lines; counts for `typst-render`, `reference`, `eframe`, `egui`, `winit`, `clipboard`, `arboard`, `gl`, `librsvg` and `skia` were all zero. The CLI adds only `base64 0.22.1`, `png 0.18.1`, `same-file 1.0.6`, `skrifa 0.50.0`, `tiny-skia 0.12.0` and internal crates; `tools/reference` keeps its own lockfile and is outside the production graph. All three lockfiles have one Git source: `citationberg` at `https://github.com/typst/citationberg` revision `06a591e2f237d25e1dfdedac3f3d1494c496c52d`; no dependency was upgraded.
- Local dependency audit with pinned `cargo-deny 0.22.2`: root `cargo deny --manifest-path Cargo.toml --locked --all-features check` exited 0 with `advisories ok, bans ok, licenses ok, sources ok` (duplicate-version diagnostics are warnings); viewer `cargo deny --manifest-path examples/viewer/Cargo.toml --locked --all-features --config examples/viewer/deny.toml check` also exited 0 with all four checks ok. The viewer policy mirrors root policy with exactly `libloading@0.8.9` ISC and `clipboard-win@5.5.1` / `error-code@3.4.1` BSL-1.0; `cargo metadata` reports 292 resolved packages for the root all-features graph and 492 for the viewer all-features graph, all with declared licenses and only the pinned `citationberg` Git source.

### Optional desktop viewer evidence (local, Intel macOS x86_64)

Commands used `CARGO_BUILD_JOBS=1`, `CARGO_TARGET_DIR="$PWD/target/viewer"` and `V=examples/viewer/Cargo.toml`:

- `cargo fmt --manifest-path "$V" --all -- --check`: passed.
- `cargo clippy --manifest-path "$V" --locked --all-targets --all-features -- -D warnings`: passed, 10.14 s wall, maximum RSS 183,230,464 B.
- `cargo test --manifest-path "$V" --locked`: passed, 17 passed, 0 failed, 0 ignored (test binary 6.95 s; 25.94 s wall, maximum RSS 860,471,296 B).
- `cargo test --manifest-path "$V" --locked --all-features`: passed, 33 passed, 0 failed, 0 ignored (test binary 8.67 s; 29.98 s wall, maximum RSS 1,213,009,920 B).
- `cargo run --manifest-path "$V" --locked -- --headless`: exit 0, 16.68 s wall, maximum RSS 26,976,256 B; first frame 742.640482 ms, ten delivered frames (five pages at 1.25 and 2 px/pt), final `Stats { peak_pending: 1, peak_active: 1, peak_ready: 1, replacements: 0, cancellations: 0, discarded: 0, delivered: 10, peak_output: 1048576, peak_retained: 1364224 }`.
- `cargo build --release --manifest-path "$V" --locked --features desktop`: passed, 3.22 s wall with warm cache (cargo 1.91 s), maximum RSS 99,786,752 B; `target/viewer/release/inkfacet-viewer` is 55,086,704 B, SHA-256 `616e220bf5c4e71d29a25c849b864cc36f92291584bad8bf31aec1bd57c7e95a`.

Real macOS desktop run: a temporary local `.app` bundle (ignored under `target/`) wrapped the built Release binary; the native window opened through the local desktop operator and was exercised in two sessions. Observed behavior: original Typst chapter opened at 1/5, 125%, with Chinese text and formulas readable on pages 1, 2 and 3; Bridge editions parsed once (`parse 1, 6 sections / 35 IDs / 18 inline / 5 display, labels 35, print compiles 1, layout generation 1`), showed one column at 1/5 with Web 100%, projected the quote `p-triangle` `"把半径记成 r"` range `[126..143]` to page 1 with two fragments and real overlay geometry `(192.0, 494.2)`, and Re-locate verified the bookmark without increasing compile count. Switching to Print 2 columns changed to 1/4 with `print compiles 2, layout generation 2` and re-projected the same quote to `(241.0, 416.4)` with two fragments; switching Web 150% and Web 200% reported `Web 150% (15937 bytes); print layout and page unchanged` and `Web 200% (15937 bytes); print layout and page unchanged`, with the page count, compile/layout counters and quote coordinates unchanged. Find for `圆心` reported `0 / 7 hits on 5 scanned pages | partial mapping`, drew all hit highlights, and Next hit moved to `1 / 7`; Text selection by clicking a glyph showed `Selection ready` with a blue selection and enabled Copy. Returning to the Typst chapter, navigating to 3/5 and reopening Bridge kept `parse 1` while print layout recomputed (`print compiles 4, layout generation 4`); switching to 2 columns advanced to `print compiles 5, layout generation 5`, and a subsequent Web 150% switch kept both counters at 5. Export to the isolated path `target/r01-evidence/gui-bridge-web150.html` reported `Exported 15937 bytes (Web 150%)`, `export: 15937 B, Web 150% (rev 1.1)`; the file is 15,937 B with SHA-256 `37cda6c3311cfa4ca4a992421eca4c883a057c7dd6eceae7e3575b0883d35b1d`. Exporting again to the same path failed with `Export failed: export path already exists or is a symlink` and left the file size and SHA-256 unchanged. Closing the window released the page handle and joined the worker (`Close: 5 uploads, page handle released, worker joined: Stats { peak_pending: 1, peak_active: 1, peak_ready: 1, replacements: 0, cancellations: 0, discarded: 0, discarded_text: 0, delivered: 8, peak_output: 6820800, peak_retained: 2085504 }`), and no InkFacet viewer process remained.

Real-window limitations and isolation distinction: Copy path, Open browser and selection Copy were not clicked in the real window, and Box selection and Diagnostics were not manually exercised; Copy path/Open browser/clipboard handoff and export identity/refusal behavior are covered by the 33 all-features tests using isolated backends, without reading or writing the system clipboard or opening the user's browser. Rapid 200%→125% zoom was attempted twice; the final view was correct and no error appeared, but the second-session log recorded `cancellations: 0, discarded: 0`, so a live cancellation counter increase was not observed on this run; cancellation and stale-reply behavior remain covered by automated viewer/worker tests. The native window was observed only on local Intel macOS; Linux desktop build/headless CI does not open a native window, and no ARM64 native-window or display-latency measurement was made.

### Real-browser and complete-edition evidence (local)

`CARGO_BUILD_JOBS=1 target/mobile-venv/bin/python scripts/check-mobile.py` ran with Playwright 1.66.1 and real Chromium `161.0.8219.4` (51.2 s) and WebKit `27.2` (117.7 s), sequentially. Result: `RESULT: PASS`, 72/72 cells and 1912/1912 assertions: base 48/48 (2 engines × 2 inputs `chord-note`/`bridge` × 4 CSS widths 320/375/390/430 × 3 Web scales 100/150/200%), desktop 12/12 (1280×900), no-font fallback 8/8, long-formula controls 4/4. Verified document-width containment (no whole-document horizontal overflow), local formula scrolling, actual glyph and fallback evidence, complete author IDs (35 IDs for bridge; 6 sections; 18 inline and 5 display MathML with 5 visible fallbacks), Chinese text, embedded PNG offline rendering, keyboard Tab/Enter order, repeated-sentence DOM ranges and UTF-8-to-UTF-16 logical offsets. Its T25 regression confirmed `bridge@150% index.html 15937B sha256=37cda6c3311c equals single-page HTML=True; pages=4`. Physical iOS Safari and Android Chrome devices are **not verified**: Playwright WebKit is a desktop engine simulation, not a real iPhone test.

A task-local Playwright check additionally opened the actual GUI-exported HTML, the byte-identical CLI HTML and both complete-edition `index.html` files directly from offline `file://` URLs in both Chromium and WebKit: 8 engine×artifact cells and 160 assertions passed. Each retained 35 author IDs, 6 sections, 18 inline and 5 display formulas, 5 fallbacks, body/heading colours `#172d38`/`#9b432d`, expected 16/26.67 px (100%) or 24/40 px (150%) type, 320/390/720 px reflow with no document overflow, local formula scrolling, and zero non-`file://` requests or page errors.

Real complete-edition outputs were regenerated in the checkout and compared with the single-page CLI path. Single-column `bridge.md` produced 5 pages at 525×744 (`--scale 1.25`), total 475,012 B with 15,937 B `index.html` and 289 B `manifest.tsv` (SHA-256 `3c8bab37dcf85130dac6c58ca46ded433e61557f1a1b5a97816b18eb7ee7827a`); two-column produced 4 pages at 840×1190, total 897,511 B with 15,937 B `index.html` and 247 B `manifest.tsv` (SHA-256 `3b64ca5795a3e3de1068ccb57f7a30cef65122503df384425f0a263c5bd447bf`). `format_version 1`, page count, ordered file names, dimensions, scale, declared byte counts and PNG IHDR/bytes matched for every row. Every page PNG and single-page HTML was byte-identical to the corresponding fresh `--page N` single-page output (byte equality implies pixel equality). The GUI-exported Web 150% HTML was also byte-identical (`cmp`) to CLI output with the same parameters, and its CLI PNG was 840×1190 with 128,921 non-white pixels and SHA-256 `c88f2dcd2cadcd742b21b46d5064280ee73ab5f85903a0786573312af557317d`. These are local validation artifacts only and were not uploaded.

### Independent production-only archive evidence (local)

A fresh archive was exported from frozen SHA `a7e67217233e232946eb5525e55d1308164404f0` with `git archive` excluding `tools/`, then extracted into an exclusive new directory outside the checkout. Archive file count: 153 files (202 tracked files minus 49 under `tools/`), with no `.git`, `tools/`, `private/`, `target/`, credentials or untracked files; the tar stream SHA-256 was `d820a0fc72d80de70acad43397f55c818d75a82ab87a13a2a4476e7f98e50715`. It retained licenses and all public fixtures. All Cargo commands used `CARGO_NET_OFFLINE=true`, `CARGO_BUILD_JOBS=1`, and a fresh independent `CARGO_TARGET_DIR` outside both the archive and original checkout, against the populated local download cache (including cached pinned `citationberg`). This proves independent compilation from the extracted source, not a clean cold-cache network build; full `check.sh` git-metadata checks were run only in the Git checkout.

- `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1 cargo test --workspace --locked`: exit 0, 2522.50 s wall (1792.71 s user, 294.44 s system), maximum RSS 1,017,737,216 B; 31 test/doc-test suites reported 198 passed, 0 failed, 0 ignored, 0 filtered out. This is an independent debug build in the fresh archive target, not copied from the checkout target.
- `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1 cargo build --workspace --release --locked`: exit 0 when resumed in the same independent target after an environment host pause interrupted the first invocation at 256 crates; the completing invocation took 640.21 s wall (cargo reported 10m38s) and maximum RSS 1,289,162,752 B, producing `target/r01-archive-target/release/inkfacet` (46,464,696 B, SHA-256 `3c5fe8711c1b5bb4138a741c86eb5614b4dcc9d5c30769765e999063b6826ad6`). The build never used the checkout's compiled binaries.
- In the archive, `actionlint .github/workflows/*.yml` passed, all 12 fixture SHA-256 digests matched, and `cargo metadata --locked --no-deps` reported the same five `0.1.0-dev` packages with no publish targets. The root workspace built without `tools/reference` and without the optional Viewer; `examples/viewer` remains in the source tree as a separate workspace with its own lockfile, desktop feature and Linux/desktop environment, and was validated in the checkout section above rather than being deleted to claim core lightness. The archive intentionally omits `tools/`, so Markdown links into `tools/` remain broken there (33 links in 13 Markdown files) and `scripts/check-project.py`'s `git ls-files` link check is not applicable; the complete Git checkout passed that check.

Positive CLI checks against the archive-produced Release binary (`--version` printed `inkfacet 0.1.0-dev`; help matched the checkout exactly, including render/edition/book-dir options and exit codes):

- `demo`: 960×540 PNG, 518,400 non-white pixels, 39,839 B.
- `render examples/chord.typ`: 800×400 PNG, 15,344 non-white pixels, bounding box [44, 38, 757, 332], 23,542 B.
- `render examples/chord.typ --page 1 --scale 4`: 1600×800 PNG, 52,579 non-white pixels, bounding box [89, 76, 1514, 664], 53,723 B.
- `render examples/chapter/chapter.typ --font-dir examples/chapter --page 4`: 833×1089 PNG, 112,629 non-white pixels, bounding box [64, 68, 768, 1053], 193,937 B, confirming Chinese text and formula output.
- `edition examples/edition/chord-note.md --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"`: 4,708 B HTML and 840×1190 PNG. HTML contains `id="note-measure"` `<details>`, section links, both repeated sentences (`p-open`, `p-close`), `data:image/png;base64` matching `examples/edition/mark.png` byte-for-byte, Chinese text, `<math display="block">`/`<msqrt>` and the accessible label; PNG has 107,110 non-white pixels, bounding box [72, 67, 765, 1121], 159,419 B.
- `edition examples/edition/bridge.md --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"`: 15,937 B HTML and 840×1190 PNG; HTML has 35 unique author IDs, 6 sections, 18 inline and 5 display MathML formulas, 5 `formula-alt` fallbacks. PNG has 128,921 non-white pixels, bounding box [72, 67, 762, 1118] and size 225,943 B. The archive-produced `chord-note.html` and `book-chord/index.html` were also opened from offline `file://` in both Chromium and WebKit (4 cells, 44 assertions): 17 unique IDs, 2 sections, 1 display formula with 1 fallback, a decoded 12×12 embedded marker image, closed `<details>`, 320/720 containment and zero external requests.
- `edition ... --book-dir` regenerated three manifests: bridge two-column 4 pages at 840×1190, bridge one-column at `--scale 1.25` 5 pages at 525×744, and `chord-note.md` two-column at `--web-scale 1.5 --scale 1.25` 1 page at 525×744. Manifest checks verified `format_version 1`, page count, `index_file`, `index_bytes`, header, ordered fixed-width names, dimensions, scale, per-page byte counts, exact directory listing and total bytes; the archive `index.html` and every page PNG were byte-identical to matching single-page CLI outputs. Totals were 897,511 B for the two-column bridge book (index 15,937 B, manifest 247 B), 475,012 B for the one-column bridge book (index 15,937 B, manifest 289 B) and 92,828 B for the chord-note book (index 4,708 B, manifest 145 B).

Negative CLI checks (all left no new output and preserved any pre-existing file, directory or symlink and sentinel SHA-256): nonexistent page 2 on the one-page chord: exit 3 (`physical page 2 outside 1..=1`); chapter page 99: exit 3 (`physical page 99 outside 1..=5`); `--max-pixels 319999`: exit 4 (`target needs 320000 pixels, limit is 319999`); `--max-work-bytes 1000000`: exit 4 (`PNG encoding needs 1296896 bytes, limit is 1000000`); `--max-input-bytes 100`: exit 3 (`input needs 1163 bytes, 100 remaining`); `--max-pages 4` on five-page single-column Bridge: exit 3 (`document has 5 pages, --max-pages limit is 4`); `--max-output-bytes 1000`: exit 4 (`index.html needs 15937 bytes and manifest reserves 290 bytes`) and no book directory remained; existing output file, `.png` directory, render symlink, book `--book-dir` directory and book symlink: each exit 5 with no replacement and all sentinel bytes/symlink targets preserved; edition with one existing HTML or PNG target: exit 5 with the other target not created; copied chord-note source without `mark.png`: exit 3 (`figure image "mark.png": No such file or directory (os error 2)`); source missing an explicit section ID: exit 3 (`missing explicit ID for section`); invalid restricted formula `a @ b`: exit 3 (`invalid restricted formula`), with no output files.

All positive checks exited 0, all 20 archive validation groups passed, and the archive-produced CLI reported `inkfacet 0.1.0-dev` throughout. The complete checkout, not the tools-free archive, is the source of the 598-link and git-metadata checks; no archive test was counted as a substitute for those checks.

### Security, licensing and distribution boundary

The entire tracked tree at C (202 files) was scanned as data for private keys, GitHub/AWS/Slack/OpenAI-style tokens, credential assignments, emails and private user paths; zero hits were found. Public fixtures and provenance remain explicit: `examples/chord.typ` and `examples/mark.png` are original project work; `examples/chapter/chapter.typ` and `plate.typ` are original; both fonts are renamed subsets of Noto Serif CJK SC Regular 2.003, © 2017–2024 Adobe, under SIL OFL 1.1 with identical `OFL.txt` copies (SHA-256 `6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2`); `examples/edition/mark.png` copies the project marker; `bridge.md` and `chord-note.md` are original restricted sources; their 12 fixture digests matched in both checkout and archive. `LICENSE-MIT` (`b0637ca0…`) and `LICENSE-APACHE` (`cfc7749b…`) cover original work. Ignored and untracked local files outside Git were excluded from the archive.

`SECURITY.md` directs reports to GitHub private vulnerability reporting, states that fixes target current `main`, that there are no supported releases yet, and warns that the compiler adapter is for trusted stable local inputs/fonts with no sandbox, execution timeout or total-memory guarantee. It contains no personal contact address or secret. The dual-language READMEs, changelog, package names, repository URL, version `0.1.0-dev` and `publish = false` are aligned with this candidate; the viewer README repeats the fixed-fixture/optional-example boundary.

CI dependency policy and local `cargo-deny` both pass for the exact locks, but a passing license identifier check is not a binary notice bundle. The source tree, standalone CLI binary and optional desktop viewer binary have separate obligations: before any binary distribution, collect complete copyright and license texts from the exact linked crate closure (including Unicode-3.0, LLVM exception, 0BSD, ISC and BSL-1.0 terms), the font OFL notices, and the upstream `typst-assets` NOTICE (including its bundled fonts); keep signing material outside the repository. No SHA-256 artifact checksum manifest, signing, notarization, installer or installed-artifact exercise exists yet, and crate-level notices are not packaged.

### Remote evidence at candidate C

All runs below matched `headSha = a7e67217233e232946eb5525e55d1308164404f0` and concluded `success`:

- CI ([run 52134717516](https://github.com/dongyaotalk/inkfacet/actions/runs/52134717516)): `Linux checks` and `Tests on windows-latest`.
- Dependencies ([run 52134717434](https://github.com/dongyaotalk/inkfacet/actions/runs/52134717434)): `Licenses, sources and advisories`.
- Viewer example ([run 52134717460](https://github.com/dongyaotalk/inkfacet/actions/runs/52134717460)): `Desktop build and headless viewer on Linux` and `Viewer dependency policy`.
- Reference experiments ([run 52134805666](https://github.com/dongyaotalk/inkfacet/actions/runs/52134805666), manual dispatch): `Fixed Typst fixtures`.
- macOS compatibility ([run 52137626787](https://github.com/dongyaotalk/inkfacet/actions/runs/52137626787), manual dispatch after confirming `main` was still C): `Tests on macos-latest` on aarch64 (`1.100.1-aarch64-apple-darwin`) reported 31 test/doc-test suites, 198 passed, 0 failed, 0 ignored.
- Merged PR #96 head `9c1d890cac326254bbabe77b44b8f4067bab6876` also had successful `pr-contract`, `Linux checks`, `Tests on windows-latest`, `Licenses, sources and advisories`, `Desktop build and headless viewer on Linux` and `Viewer dependency policy` checks before merge; the task branch itself changed only this file after C.

### Acceptance status and decision

- **Source candidate acceptance: GO.** At C, all core/workspace, reference, optional Viewer and real-browser checks pass; the tools-free offline production archive independently compiles, passes tests/build and CLI positive/negative checks; tracked-tree security/license review found no blocker; Linux, Windows and exact-candidate macOS aarch64 remote runs are green. No code fix is requested by this validation.
- **Complete source distribution: GO for the full tracked source tree, subject to formal release authorization.** The full tree retains `tools/`, fixture provenance, MIT/Apache-2.0 licenses and font OFL notices; any published archive still needs a declared artifact name, SHA-256 checksums and release notes. The `tools/`-free production archive above is a verification artifact, not a ready-by-itself full documentation/source package without resolving its 33 links into `tools/`. Version remains `0.1.0-dev`; no tag or release was created.
- **Public binary distribution: NO-GO.** Before shipping CLI or viewer binaries, complete copyright/license notice bundles, signing/notarization, checksums, per-platform install and artifact exercises, cold-cache builds, ARM64/Windows/macOS performance and native-window coverage remain outstanding.
- **Formal release authorization: HOLD / not granted.** This task does not authorize creating a tag, GitHub Release, public binary, registry upload, changing `publish = false` or changing the version; that decision requires separate maintainer authorization after reviewing this record. T27 and any formal release preparation were not started.

Known capability and risk boundaries: PDF/EPUB/general LaTeX/arbitrary Markdown GUI and GPU drawing are not supported; the desktop Bridge showcase only embeds the fixed image-free bridge fixture, while arbitrary restricted Markdown uses the CLI; Typst import supports only trusted stable local trees and rejects gradients, dashed strokes, variable/color/SVG/bitmap fonts, SVG and embedded PDF, with `ttf-parser` a parser risk; no untrusted-input isolation, execution timeout or total-memory guarantee exists. CLI outputs use hard-link publication and can leave partial output or temporary files on forced termination, power loss or concurrent changes, and `--book-dir` is explicitly not crash-atomic. Physical iOS/Android devices, ARM64 performance measurements, native ARM64 desktop window interaction, Windows/macOS ARM64 desktop windows, cold-cache network builds, crash injection and power-loss behavior remain unverified.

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

## T43 chapter edition validation (local, 2026-12-30)

T43 adds only validation tooling, tests and documentation inside the declared write paths; it changes no production crate, Cargo manifest, lockfile, workflow, version, tag, release, protection rule or fixture. Host: macOS 15.8.5 (24H350) x86_64, Intel Core i7-8700B, 8 GiB RAM; fixed toolchain `1.100.1-x86_64-apple-darwin` (`rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)`); release CLI SHA-256 `9de72f9038db7f7e6cf08a29d0db987df878a25bbd98edbd4630c78089908769`; release desktop viewer 55,809,304 bytes, SHA-256 `bdfd8a6ce79ec1d60b74a5882bcbb58815f523b17318550a06d55f75bc84e5ef`. Full evidence, environment, inputs and reproducible negative controls are in [chapter validation](chapter-validation.md); the rerun of the old mobile baseline is in [mobile validation](mobile-validation.md).

- `CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p inkfacet-cli`: exit 0.
- `python3 -m unittest discover -s scripts/tests -p test_chapter_delivery.py`: 20 tests passed in 0.089 s.
- `python3 scripts/check-chapter.py --deterministic --cli "$CLI"`: PASS (source hashes, three carriers, print layouts, repeated assets, exact/over budgets, missing `tables/b2.jpg` control, long chapter, protected targets).
- `target/mobile-venv/bin/python scripts/check-chapter.py --cli "$CLI"`: exit 0; Chromium 161.0.8219.4 and WebKit 27.2 24/24 cells with 444 assertions; EPUBCheck v5.4.0 7/7 packages with 0 fatals/errors/warnings; viewer measurements and SIGTERM cancellation passed; no traceback.
- `target/mobile-venv/bin/python scripts/check-mobile.py --cli "$CLI"`: exit 0; 72/72 cells, 1912/1912 assertions; T25 book-dir regression PASS.
- `bash scripts/check.sh`: exit 0; 51 Python tests, workspace Rust tests, formatting, warning-denied Clippy, release build, CLI samples, deterministic chapter checks, 954 local links, 20 fixture digests and README command parity.
- `CARGO_TARGET_DIR="$PWD/target/reference" cargo test --locked --manifest-path tools/reference/Cargo.toml`: 10 passed, 0 failed.
- Viewer commands in the independent `target/viewer` directory: `cargo fmt --all -- --check` exit 0; warning-denied `cargo clippy --locked --all-targets --all-features` exit 0; `cargo build --locked --features desktop` exit 0; `cargo test --locked --all-features` 47 passed; `cargo test --locked` 17 passed; `cargo run --locked -- --headless` exit 0 with 10 delivered frames; release desktop build exit 0.
- Viewer dependency policy: the workflow's exact three-exception mirror check against `deny.toml` exited 0. `cargo-deny` is not installed on this host, so the local `cargo-deny` run is skipped and left to the `Viewer dependency policy` CI job; no workflow changed, so no `actionlint` rerun was required.
- Real reading system: Thorium Reader 3.5.1 on macOS imported the generated chapter EPUB, jumped from its nested TOC to `content.xhtml#s3038`, and displayed table 2's caption plus both continuation images in order. This is one desktop reader on macOS; physical mobile devices, other readers, Windows/Linux native viewer UI and assistive technology remain unverified. No release approval is implied by this local validation.

## T44 documentation rehearsal (local, 2026-12-30)

T44 is a documentation and capture-only task on code baseline
`9388619929ca13bbf90157dcef7aa5998aac76f3`: it changes both READMEs, the
changelog, roadmap, architecture, showcase and validation notes, four example
READMEs, two `docs/images` captures and `scripts/check-project.py`. It changes
no production crate, Cargo manifest, lockfile, CLI flag, workflow, protection
rule, fixture, version, tag, archive or release. The version/release update is
deferred to T45; `--version` therefore still prints `inkfacet 0.1.0` on current
main as well as the v0.1.0 archive, and this section does not authorize a new
release. The v0.1.0 date (2026-12-28), tag, download instructions and historical
measurements remain in their original sections above.

### Repeatable pre-release documentation rehearsal

Use this sequence before any future release to prove that the landing pages are
executable from an empty directory and do not conflate unreleased main with a
published archive:

1. From an empty temporary directory, clone the authorized candidate commit (or
   unpack the candidate source archive); record `git rev-parse HEAD`, confirm the
   worktree is clean, and check `cargo run --locked -- --version` together with
   the `--help` option list. Do not use the numeric version alone to identify
   main because T44 intentionally leaves it at `0.1.0`.
2. From the checkout root with no pre-existing `target/`, execute every `sh`
   block in both READMEs with `bash -euo pipefail` into new output names. Expect
   `inspect` to create nothing; HTML, strict JSON, book/EPUB, Typst, Markdown,
   headless viewer, deterministic chapter check and `scripts/check.sh` blocks to
   exit 0; HTML and PNG outputs of the HTML and strict-JSON carriers to compare
   byte-identical; and the book's `index.html` to match the single-page HTML.
3. Confirm `python3 scripts/check-project.py` passes on the final tracked tree
   (local links, registered fixture and capture digests, README command parity),
   `git diff --check` is clean, and `--help` still has no option missing from the
   README table. Re-check the public fixture's title and first image, table 2
   caption plus continuation, illegal-input failures and missing continuation
   image as recorded in [chapter validation](chapter-validation.md).
4. Inspect the two capture images against their recorded hashes and provenance in
   [showcase](showcase.md); ensure no private document, screenshot, personal path
   or generated mock-up was added. Compare the changelog Unreleased section and
   both READMEs against the actual `--help`; verify v0.1.0's date, tag and old
   measurements were not rewritten. Publication remains a separate authorized
   decision (and version updates belong to T45).

### T44 observed results

- Fresh empty-directory rehearsal: a copy of the staged working tree without
  `target/` was placed at `target/t44-work/fresh/inkfacet`; all ten README `sh`
  blocks were run from its root with Bash `-euo pipefail`. Blocks 1–4 (inspect,
  HTML, strict JSON, book/EPUB), 5 (`--help`, `--version`, check-project,
  `git diff --check`, `scripts/check.sh`), 6 (deterministic chapter check), 7–8
  (Typst render and Markdown edition) and 9 (headless viewer), plus 10
  (workspace tests and `scripts/check.sh`), exited 0. The fresh
  copy's `check.sh` passed 51 Python tests and the deterministic chapter checks.
  Outputs from the fresh copy: `target/chapter-html.html` and
  `target/chapter-json.html` both 9853 bytes SHA-256
  `ebbd03c64cbf6cb55de9557a56cac74cb0eb3de4e4b24b105cb5832e035d5510`,
  both PNGs 177723 bytes SHA-256
  `2ee756fa8eb92052255b95216a67616c39588d3cce9082cff52adf3cccf3124b`,
  `target/chapter-book/` 3 pages with `publication.epub` 13790 bytes
  (independent `check-epub.py` PASS), `target/chord.png` 23542 bytes,
  `target/lesson.png` 193937 bytes and `target/chord-note.png` 159419 bytes
  SHA-256 `66b090bd0419ce8ca0d3faa7f6b12f91f5c29ffbbecec3e03cba7a31cc1e78a3`.
  The help output contains 26 long options, all present in the README option
  table. This copy was taken before the final documentation edits; the final
  tracked tree below was checked separately.
- Public captures (details, commands, crops, geometry and hashes in
  [showcase](showcase.md)): `docs/images/inkfacet-chapter-print.png` (742 × 800,
  42548 bytes, SHA-256
  `a76abf6715891e047570b16621991fa5e533f4fab26e7974445b0f668f5400f8`)
  compares native crops of real 1.25× and 2× two-column page 2 with the caption,
  first part and continuation; `docs/images/inkfacet-chapter-web.png` (780 × 1688,
  186657 bytes, SHA-256
  `926cf15e0c0f00c47078edf187c41b263b6ad4fbcf6e9322e7aec5e0e9ec4915`)
  is a real Chromium 161.0.8219.4 viewport capture at 390 × 844 CSS px, DPR 2,
  150% Web type from offline `file://`. Neither is a mock-up, native book spread
  or physical-device capture; both are derived only from the public
  `examples/edition/chapter-html` fixture.
- Capture/negative checks (full record in [chapter validation](chapter-validation.md)):
  the HTML title is `1 量一块圆石板上的弦`, first `figcaption`/`alt` is
  `表 1 测点与弦线` with `tables/a.png`, and page-1 2× output contains the
  green/blue table marker pixels; table 2 shows its caption once before
  `b1.jpg` and continuation `b2.jpg`; injected `<script>` exits 3, conflicting
  `--allow-content-newlines` with chapter HTML exits 2, raw-newline JSON without
  the flag exits 3, and a controlled root missing `tables/b2.jpg` exits 3 with
  `missing: group="024" part=2 path="tables/b2.jpg"` and no outputs.
- Final tracked-tree checks on this branch: `python3 scripts/check-project.py`
  reports 968 local links, 22 fixture digests and README command parity (the
  two new captures are registered); `cargo run --locked -- --help` and
  `cargo run --locked -- --version` exit 0; `git diff --check` is clean. The
  final local runs: `bash scripts/check.sh` exit 0 (51 Python tests; deterministic
  chapter check PASS; 968 local links and 22 fixture digests);
  `CARGO_TARGET_DIR="$PWD/target/reference" cargo test --locked --manifest-path
  tools/reference/Cargo.toml` 10 passed; independent viewer `cargo fmt --check`,
  warning-denied clippy, desktop build and tests passed 47 all-feature tests and
  17 default tests, and `--headless` delivered 10 frames (5 pages at 1.25 and 2
  px/pt). Full results and reuse notes are also recorded in
  [chapter validation](chapter-validation.md). Reused evidence: because no
  production or viewer code changed from T43, the independent viewer fmt,
  warning-denied clippy, desktop build, all-feature/default tests, headless
  run, EPUBCheck and real-reading-system smoke results remain the T43 evidence
  recorded above; T44 performed no new desktop GUI interaction and adds no
  claim about it. `cargo-deny` is still absent locally, so the dependency-policy
  check is left to CI; no workflow changed, so actionlint is not applicable.

## T45 v0.2.0 source-only release-candidate rehearsal (unreleased, 2026-12-30)

*Historical record at T45, before T47 publication; current v0.2.0 results are recorded below.*

T45 prepares the source-only v0.2.0 release candidate on baseline
`f0b28573d4367b880c10b679a29ad9f3c359b855` without publishing it. All changes
stay inside the 15 paths declared by issue #143. The workspace crates and
optional `inkfacet-viewer` are versioned `0.2.0`; independent
`inkfacet-reference` keeps its tool version `0.1.0`. Only local package version
references changed in the three lockfiles — no third-party version, feature,
Git revision, toolchain, `publish = false` setting, historical tag or v0.1.0
date/measurement was rewritten. No production crate, CLI flag, workflow,
protection rule or fixture changed. The candidate adds no `v0.2.0` tag, source
archive, binary, registry package, release or prefilled date/SHA/URL/checksum.
The v0.1.0 sections above remain the evidence for the last published version.

### Candidate scope and boundary

- Both READMEs now distinguish the published v0.1.0 Developer Preview
  (2026-12-28) from this unreleased v0.2.0 source candidate, preserve the old
  archive entry, and cover the four required `sh` groups: `inspect` on all
  three carriers; one command producing HTML, PNG and EPUB; `--page 2` single
  page selection; and the optional desktop viewer opening a local chapter.
- `CHANGELOG.md` aggregates the shipped changes since v0.1.0, including the
  chapter edition, EPUB, static JPEG, bounded dashes and analytic gradients,
  Base64 handling and the reader features tested above. `SECURITY.md`,
  `THIRD_PARTY.md`, `docs/architecture.md`, `docs/roadmap.md`,
  `examples/viewer/README.md` and the standalone bilingual
  [v0.2.0 release notes](release-notes-0.2.0.md) state the same candidate
  boundary. T46 remains the separate freeze/release task.

### Local validation (working tree candidate, Intel macOS x86_64)

Host: macOS 15.8.5 (24H350) x86_64, Intel Core i7-8700B, 8 GiB RAM. An
independent shell placed the rustup proxy ahead of Homebrew Rust:
`rustup show active-toolchain` = `1.100.1-x86_64-apple-darwin (overridden by
repo rust-toolchain.toml)`, `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo
1.100.1 (3acc79c0c 2026-11-05)`.

- `cargo metadata --format-version 1 --no-deps --locked` passed for the root,
  `examples/viewer/Cargo.toml` and `tools/reference/Cargo.toml`: workspace
  crates `0.2.0`, `inkfacet-viewer` `0.2.0`, `inkfacet-reference` `0.1.0`, all
  `publish = []`. `cargo tree --locked -p inkfacet-cli -e normal` completed.
- `cargo run --locked --release -p inkfacet-cli -- --version` printed
  `inkfacet 0.2.0`.
- `python3 scripts/check-project.py` passed with 1007 local links, 24 fixture
  digests and README command parity. `git diff --check` was clean.
- `bash scripts/check.sh` exited 0: 51 Python tests, 342 Rust tests reported
  across workspace test binaries, deterministic chapter check `PASS` with
  `failures: []`, 1007 local links, 24 fixture digests and README parity.
- `CARGO_TARGET_DIR="$PWD/target/reference" cargo test --locked
  --manifest-path tools/reference/Cargo.toml`: 10 passed, 0 failed.
- Independent viewer shell (`CARGO_TARGET_DIR="$PWD/target/viewer"`):
  `cargo fmt --all -- --check` exit 0; warning-denied `cargo clippy --locked
  --all-targets --all-features` exit 0; `cargo build --locked --features
  desktop` exit 0; `cargo test --locked --all-features` 47 passed; `cargo test
  --locked` 17 passed; `cargo run --locked -- --headless` delivered 10 frames
  and exited 0; the desktop-feature headless local chapter command from the
  README exited 0.
- Viewer dependency policy: `examples/viewer/deny.toml` differs from root
  `deny.toml` only by the three documented exceptions (`libloading@0.8.9` ISC,
  `clipboard-win@5.5.1` BSL-1.0, `error-code@3.4.1` BSL-1.0). `cargo-deny` is
  not installed on this host, so the local `cargo-deny` run is skipped and left
  to the `Viewer dependency policy` and `Licenses, sources and advisories` CI
  jobs. No workflow changed, so `actionlint` is not applicable. Desktop window
  interaction was not re-exercised; headless commands above are the local
  viewer evidence, while CI covers Linux desktop build and Windows tests.
- README public commands in a clean copy: see the candidate PR verification
  record. Because an unpacked source archive has no `.git`, the
  repository-only `git diff --check` line is checked on the checkout and noted
  as not applicable in the archive; all other commands, including `--help`,
  `--version`, `check-project.py`, `check.sh` and the deterministic chapter
  check, are rerun from the unpacked archive.

### Handoff, authorization and rollback

The exact candidate commit SHA and post-merge `main` SHA are recorded in the
combined task handoff and PR evidence for this change; this committed text does
not invent them or claim publication. After merge, the clean-source and
`git archive` rehearsals are bound to that real `main` commit, and the separate
T46 freeze decides whether any release artifact is produced. Publication still
requires explicit maintainer approval after the checklist at the top of this
file; this task creates no tag, archive, draft, upload or registry change. If a
published candidate later needs correction, document the affected version and
issue a corrective patch or minor release without rewriting tags or published
history.

## v0.2.0 published source-only Developer Preview (2026-12-30)

**Publication:** [InkFacet v0.2.0 · 2026-12-30](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0), public, non-prerelease, latest at publication. GitHub recorded `2026-12-30T05:32:31Z` (13:32:31 Beijing time, UTC+8). Only the reviewed tracked-source archive and its checksum companion were distributed; no binary, installer, registry package or container. Both the prior v0.1.0 tag/archive and the new v0.2.0 tag/archive remain immutable.

| Identity | Verified value |
| --- | --- |
| Original T46 candidate C | `0a730b1b2d0b8d5927e1ca9b36badb37e4755998` |
| T46.1 PR [#146](https://github.com/dongyaotalk/inkfacet/pull/146) head H | `8d72107d5437c7a18a3609de19f4edb5ae228f07` |
| Frozen and tagged source commit C′ | [`8d6bf588200ef9e0a7e1d51ae4e7b48f532cc2b5`](https://github.com/dongyaotalk/inkfacet/commit/8d6bf588200ef9e0a7e1d51ae4e7b48f532cc2b5) |
| Annotated tag object (peeled to C′) | `2372e3a21542ca14dc3ee7cb5fac496b6bd5cbfd` |
| [Source archive](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/inkfacet-0.2.0-20261230-src.tar.gz) | `inkfacet-0.2.0-20261230-src.tar.gz` · 6,632,652 B |
| Archive SHA-256 | `cf40681e39c89aa9487e51f7486cc2b78bb4bffe3fad56bd77be4284e35f0018` |
| [SHA256SUMS.txt](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/SHA256SUMS.txt) | 101 B · SHA-256 `b53c65794877c13f8e8f59675646ad71a12ec3a691d8859c89da54c2c65831ac` |

T46.1 changed exactly one non-code README version statement in the old T46
candidate; the PR head and merged C′ share the same Git tree
`a1c9c073f4157ad3178f2438d5889dcd5accb663`. Old full-tree and tools-free
production-only offline workspace tests/builds (dependencies prefetched before
offline build) were retained as equivalent evidence, not newly repeated cold
builds. Local T46.1 candidate checks on Intel macOS 15.8.5 x86_64 with pinned Rust/Cargo
1.100.1 passed 342 Rust tests, 51 Python tests, root and Viewer dependency-policy
checks and deterministic delivery checks. The final freeze separately checked
the revised tree and independently replayed the public fixture using the
verified equivalent CLI. Historical T43/T44 and original T46 records retain
their own platform and method, including 24 chapter browser cells/444 assertions,
72 mobile browser cells/1,912 assertions, seven EPUBCheck 5.4.0 packages,
native macOS Viewer evidence and one Thorium Reader 3.5.1 smoke test. They
are not additional new executions on C′.

### Exact tagged-commit remote checks

The PR head passed the applicable protected checks, including PR Contract.
The final main C′ had five successful workflows, seven actual successful
jobs, with no skipped job counted as a pass:

| Workflow | Job results | Exact C′ run |
| --- | --- | --- |
| CI | Linux checks; Tests on windows-latest | [52684180987](https://github.com/dongyaotalk/inkfacet/actions/runs/52684180987) |
| Dependencies | Licenses, sources and advisories | [52684181037](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181037) |
| Viewer example | Viewer dependency policy; Desktop build and headless viewer on Linux | [52684181051](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181051) |
| Reference experiments (manual) | Fixed Typst fixtures | [52684288850](https://github.com/dongyaotalk/inkfacet/actions/runs/52684288850) |
| macOS compatibility (manual) | Tests on macos-latest | [52684294909](https://github.com/dongyaotalk/inkfacet/actions/runs/52684294909) |

PR [#146](https://github.com/dongyaotalk/inkfacet/pull/146) merged on
2026-12-30, closing [#145](https://github.com/dongyaotalk/inkfacet/issues/145).
The manual reference and macOS runs are on C′, not the PR head. The exact PR
head had four workflows and six passing jobs (PR Contract, CI, Dependencies
and Viewer); reference/macOS were not triggered there.

### T47 actual publication and independent download

The local archive was produced with `git archive --format=tar
--prefix=inkfacet-0.2.0/ C′` and `gzip -n`. T47 renamed only the file to
the actual Beijing publication date and regenerated its filename-relative
checksum, then created the annotated tag and a draft, verified its assets
and published. Anonymous independent downloads matched both approved local
assets and the server-reported SHA-256 digests, and
`shasum -a 256 -c SHA256SUMS.txt` passed. The archive has one safe root
`inkfacet-0.2.0/`, 308 unique members (264 regular files, 44 directories),
no links/special entries, no `private/`, `target/` or `.git/`, and matches
the tagged Git objects. It includes all three locks, public examples, both
licenses, font notices, independent reference tool and optional viewer.

From the anonymously downloaded and extracted archive, T47 replayed
`--version` (printed `inkfacet 0.2.0`), `--help`, strict HTML, strict JSON,
and Content-only multiline-compatible JSON using the byte-equivalent
verified T46 CLI (SHA-256
`60e6cc1a5c16f92cf4b126e89aa42f2af04e5dd1900f9b8afa93a1a976c106fb`).
Inspect reported 7 sections, 39 nodes, 4 unique images, 220 unique
characters with 0 missing glyphs, and the compatibility warning count of
22. Each carrier emitted the same verified public-fixture bytes:

| Output | Size (B) | SHA-256 |
| --- | ---: | --- |
| HTML | 9853 | `ebbd03c64cbf6cb55de9557a56cac74cb0eb3de4e4b24b105cb5832e035d5510` |
| PNG | 177723 | `2ee756fa8eb92052255b95216a67616c39588d3cce9082cff52adf3cccf3124b` |
| EPUB | 13789 | `21b840df666ebce90a43598a0180ab4a8c9e09b60f32cdff0ec24c0a8ba6a538` |

The independent EPUB structure check passed, and exits 2/3/4/5
(argument conflict, strict JSON/missing continuation, output budget,
protected destination) produced no new partial outputs or overwritten
sentinels. This was fresh replay, not a new cold build. Physical mobile
devices, actual pinch gestures, readers other than the recorded Thorium
smoke and native Windows/Linux viewer interaction remain unverified.

### T48 post-publication documentation and identity

The immutable source archive retains pre-publication candidate text because
C′ was frozen before release. T48 records the actual title, date, tag, assets,
checksums and download instructions on live main in a separate
[claimed documentation task #147](https://github.com/dongyaotalk/inkfacet/issues/147).
Its PR head and eventual squash-main commit are distinct from the tagged
C′; the native linked PR records their exact SHAs and checks. No self-referential
commit ID, future pass or publication claim is entered in advance. T48
does not retag, repack, modify released assets, change production code or
authorize another release.

On T48 the two public assets were downloaded again into a fresh directory,
verified against the server and original checksums, and all 308 archive
members matched the frozen file manifest. The corrected English and Chinese
README shell blocks match. Sixteen example/help commands replayed on the
newly extracted public inputs using the already verified T46 CLI and Viewer
builds: all three chapter carriers, normal and selected-page delivery,
complete book (3 pages), Typst and Markdown samples, independent EPUB checks
and both legacy and local-edition headless Viewer modes. The root CLI
`--version` is supported; the Viewer package version is recorded in its own
manifest and lockfile rather than a Viewer `--version` flag. These replays did
not rebuild the released archive or claim another cold build. Git-only
checks belong to the T48 checkout, and the PR records its own actual results. If an engineering regression is found, document
the affected version and use a separately authorized new corrective release,
not a rewrite of the published history.

GitHub release language navigation was corrected to use version-specific
anchors without altering title, tag, assets or timestamps:
[v0.2.0 English](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0#user-content-inkfacet-v020-english),
[v0.2.0 简体中文](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0#user-content-inkfacet-v020-zh-cn),
[v0.1.0 English](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.1.0#user-content-inkfacet-v010-english)
and [v0.1.0 简体中文](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.1.0#user-content-inkfacet-v010-zh-cn).
The releases list truncates long bodies; the old release uses its full-page
links so the Chinese heading remains reachable.
