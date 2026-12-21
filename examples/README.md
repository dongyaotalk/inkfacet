# Circle and Chord / 圆与弦

[Source](../crates/cli/src/demo.rs) · [Font and license](fonts/README.md) · [Rendered example](circle-and-chord.png)

This original exercise uses a 3–4–5 right triangle. On the 960 × 540 pt page the radius is 160 pt, the perpendicular is 96 pt, and the chord is 256 pt. The shaded segment combines a clipped raster strip and diagonal vector strokes. The radical and bar are paths, and the superscript is an explicit character.

To compare a new render from the project root, use a new path under the ignored build directory.

```sh
cargo run --release --locked -- demo target/compare.png
```

Check all three title glyphs, the horizontal bar, the endpoints of the chord, and the cap at both ends. Diagnose differences before changing the reference. The checked-in PNG is a preview, not a platform-independent byte-level golden.

## Typst edition · 排版样例

[The 400 × 200 pt source](chord.typ) is the project's original [A1 fixture](../tools/reference/fixtures/chord.typ) copied into a standalone local project. The [transparent marker](mark.png) is the same original 12 × 12 diamond used by the reference world. The [test](../crates/import-typst/tests/import.rs) reconstructs its premultiplied pixels from the Manhattan distance to (5,5). These files can be redistributed under the project license. The fonts have [separate notices](../THIRD_PARTY.md).

The importer processes three groups, 17 text runs (44 glyphs), six shapes, one image and 24 tags. At 1, 2 and 4 pixels per point, compare the title, body, labels, formula, circle, chord, leader and marker with the independent official images. The chord and leader windows matched locally. Small text uses outline antialiasing, while enlarged marker edges use nearest-neighbor sampling and differ from the official resampler. Retain these differences when comparing versions.
