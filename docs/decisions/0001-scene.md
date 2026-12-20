# 0001 · Keep the page independent of the rasterizer

**Status** · Accepted for the prototype

A reader may zoom the same page several times. The scene owns its font and image bytes and contains ordered, positioned drawing operations. A rendering request supplies a scale, optional region and pixel budget. The CPU implementation uses tiny-skia and ttf-parser. The scene crate depends on neither.

Retaining an original Typst page could be cheaper for a single-format product. The prototype lets us test the alternative without committing to a public format. Revisit the decision after [A1–A3](../roadmap.md), measuring conversion time, retained bytes, accuracy, and actual caller requirements. No performance advantage is assumed.
