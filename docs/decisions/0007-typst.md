# 0007 · Compile trusted local projects with Typst

**Status** · Accepted for C1 and C2

## Problem and constraints

A fixed reference page cannot exercise a reader's own project, physical selection or input diagnostics. The integration target is an independent scene after compilation, with no intermediate PDF. The official rasterizer stays in the isolated reference experiment.

## Alternatives and evidence

A retained upstream page supports preview but ties every redraw to compiler data. A subprocess export loses object identity. Use the libraries pinned in [Cargo.lock](../../Cargo.lock) to compile the full document. [Tests](../../crates/import-typst/tests/compile.rs) select by one-based physical position even when two pages share a logical number. Automatic backgrounds resolve to white for raster output. Explicit transparency survives. Bleed is excluded.

## Decision and consequences

The entry file's directory is the project root. Typst paths starting with a slash resolve inside it. Relative includes can navigate within it. Reject package requests, escapes and symlinks resolving outside it. Read regular files on demand and reuse bytes by virtual ID. The default input ceiling is 64 MiB across files and additional fonts. Embedded assets, parser memory and decoded data are outside this ceiling. Projects must be trusted and stable during compilation. There is no sandbox or execution timeout.

Use a fixed date (2026-12-20), no system font discovery and the three [reviewed fonts](../../THIRD_PARTY.md). An explicit directory adds up to 256 faces first, sorted by path, non-recursively. Unknown family warnings are fatal. Other diagnostics retain available file positions, hints and warnings. Recheck warning wording when upgrading.

Typst and typst-layout 0.15.1 bring in ttf-parser 0.25.1 through library and shaping dependencies. [RUSTSEC-2026-0192](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) records its unmaintained status. This revises the [earlier boundary](0001-scene.md) for trusted compilation only. The CPU crate continues to use skrifa. Check with `cargo tree --locked -i ttf-parser` and `cargo tree --locked -p inkfacet-render-cpu`. No advisory suppression is configured. Revisit before accepting untrusted documents or changing Typst releases. The scene and CPU crates can be built independently if the adapter must be withdrawn.

## Temporary source pin

The registry release of citationberg 0.7.0 requires quick-xml 0.38, flagged by [RUSTSEC-2026-0194](https://rustsec.org/advisories/RUSTSEC-2026-0194.html) and [RUSTSEC-2026-0195](https://rustsec.org/advisories/RUSTSEC-2026-0195.html). Pin the [upstream dependency-only fix](https://github.com/typst/citationberg/commit/06a591e2f237d25e1dfdedac3f3d1494c496c52d) for the root workspace. It selects quick-xml 0.41.0 on the affected path. Only this upstream repository is added to the Git source allowlist. Remove the patch and allowlist entry together once a compatible registry release carries the fix. The historical reference experiment has a separate lockfile and remains limited to its closed, embedded fixtures.

## Full-page conversion (C2)

[Document::import](../../crates/import-typst/src/import.rs) returns an owned scene and source item counts. Groups apply the local transform and then the parent offset. The pen advances in both axes and projects upward offsets onto a downward page axis. Font identity includes bytes and face index. Equal encoded PNG data share one premultiplied buffer. The original document and all upstream handles in the builder can be dropped.

The default import limits are 100,000 frame items (including links and tags), 500,000 glyphs, 1,000,000 source path segments, 128 MiB of copied font and RGBA data, 32 group levels and eight masks. Import checks precede copying. Typst has already compiled and decoded resources by this point. These limits do not cap that work, command storage, cloned fill/stroke paths, or raster allocations.

Supported objects include solid process colors, filled and stroked shapes, affine groups, clips, static outlines and ordinary PNG images. The original PNG sampling policy is superseded by [D2](0010-sampling.md). Animation, ICC-tagged images, SVG, PDF, other raster formats, spot colors, gradients, tilings, dashes, stroked text, variable and color fonts are rejected. Zero-width strokes have no ink. Links and tags have no raster content. Upstream compilation can also reject an input before conversion.
