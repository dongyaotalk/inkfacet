# 0007 · Compile trusted local projects with Typst

**Status** · Accepted for C1

## Problem and constraints

A fixed reference page cannot exercise a reader's own project, physical selection or input diagnostics. The integration target is an independent scene after compilation, with no intermediate PDF. The official rasterizer stays in the isolated reference experiment.

## Alternatives and evidence

A retained upstream page supports preview but ties every redraw to compiler data. A subprocess export loses object identity. Use the libraries pinned in [Cargo.lock](../../Cargo.lock) to compile the full document. [Tests](../../crates/import-typst/tests/compile.rs) select by one-based physical position even when two pages share a logical number. Automatic backgrounds resolve to white for raster output. Explicit transparency survives. Bleed is excluded.

## Decision and consequences

The entry file's directory is the project root. Typst paths starting with a slash resolve inside it. Relative includes can navigate within it. Reject package requests, escapes and symlinks resolving outside it. Read regular files on demand and reuse bytes by virtual ID. The default input ceiling is 64 MiB across files and additional fonts. Embedded assets, parser memory and decoded data are outside this ceiling. Projects must be trusted and stable during compilation. There is no sandbox or execution timeout.

Use a fixed date (2026-12-20), no system font discovery and the three [reviewed fonts](../../THIRD_PARTY.md). An explicit directory adds up to 256 faces first, sorted by path, non-recursively. Unknown family warnings are fatal. Other diagnostics retain available file positions, hints and warnings. Recheck warning wording when upgrading.

Typst and typst-layout 0.15.1 bring in ttf-parser 0.25.1 through library and shaping dependencies. [RUSTSEC-2026-0192](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) records its unmaintained status. This revises the [earlier boundary](0001-scene.md) for trusted compilation only. The CPU crate continues to use skrifa. Check with `cargo tree --locked -i ttf-parser` and `cargo tree --locked -p inkfacet-render-cpu`. No advisory suppression is configured. Revisit before accepting untrusted documents or changing Typst releases. The scene and CPU crates can be built independently if the adapter must be withdrawn.
