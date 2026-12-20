# Circle and Chord / 圆与弦

[Source](../crates/cli/src/demo.rs) · [Font and license](fonts/README.md) · [Rendered example](circle-and-chord.png)

This original exercise uses a 3–4–5 right triangle. On the 960 × 540 pt page the radius is 160 pt, the perpendicular is 96 pt, and the chord is 256 pt. The shaded segment combines a clipped raster strip and diagonal vector strokes. The radical and bar are paths, and the superscript is an explicit character.

To compare a new render from the project root, use a new path under the ignored build directory.

```sh
cargo run --release --locked -- demo target/compare.png
```

Check all three title glyphs, the horizontal bar, the endpoints of the chord, and the cap at both ends. Diagnose differences before changing the reference. The checked-in PNG is a preview, not a platform-independent byte-level golden.
