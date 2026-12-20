# Roadmap and acceptance

**Current status** · Development snapshot. The hand-built scene demonstrates a portion of M0. No real Typst page has passed import, and the comparison experiments are still open.

| Stage | Work | Evidence to close |
| --- | --- | --- |
| M0a · prototype | Finish hand-built scene coverage | Capture repeated renders and fractional-scale edge cases, transformed clips, resource failures and explicit allocation limits |
| A1 · next experiment | Compile a small original Chinese Typst page using pinned static fonts, fixed date and no system font discovery | Reproducible tool versions, font manifest, warnings, page size, object counts and official references at 1, 2 and 4 px/pt |
| A2 | Extract Chinese, Latin, radical and superscript outlines from that page | Drop compiler and document objects, replay using owned resources, compare IDs, baselines and ink regions |
| A3 | Compare retained upstream page, a cropped upstream view and an owned scene | Equal regions, import cost, peak memory and timings for repeated zooms. Record which approach meets actual requirements |
| M0b | Implement the real one-page Typst adapter if the experiments justify it | A fresh clone renders the example through InkFacet with no intermediate PDF, system fonts or hidden reference fallback |
| M0c | Validate fidelity and resource use | Tests catch a deleted glyph, broken line, shifted object and missing clip. Record seam differences, limits and untested platforms |
| v0.1 candidate | Reproduce the full path | Document clean builds, supported features, licenses, limitations and actual CLI output. Follow the [release checklist](release.md) |
| M1 | One source, two editions | A Chinese chapter can change print template and Web font size while preserving references and locating repeated sentences |

PDF and LaTeX input, EPUB, other raster backends and reader integration are separate investigations. They are not prerequisites for the first candidate.

## Initial contributions

- Add an independent test for the alignment of a clipped image across two nonzero viewports.
- Verify explicit errors for unsupported glyph outlines and deeply nested clips.
- Propose a separately built Typst reference tool with a public, reproducible fixture manifest. Keep it outside production dependencies.

中文提要：当前是手写场景原型。下一步用固定字体编译真实 Typst 页面，依次验证字形提取、独立重绘和局部画布。通过对照后再决定是否扩大导入器范围。
