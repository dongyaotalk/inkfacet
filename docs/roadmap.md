# Roadmap and acceptance

**Current status** · Development snapshot. [Phase B](decisions/0005-phase-b.md) covers the hand-built M0a scene. [A1](../tools/reference/README.md) compiles a fixed real page in an isolated workspace. [Phase A findings](decisions/0002-phase-a.md) cover a real text column and bounded viewports. [B0](decisions/0003-grid.md) verifies exact same-page reassembly on the fixtures. [C1](decisions/0007-typst.md) compiles trusted local projects and selects physical pages. [C2](../crates/import-typst/tests/import.rs) imports and independently redraws all visible objects in the sample. [C3](decisions/0008-phase-c.md) exports a physical page through the CLI. [D1](decisions/0009-chapter.md) checks natural pagination, seams, bounded views and four independent fault cases. [PNG sampling](decisions/0010-sampling.md) covers enlargement, reduction and fractional placement. [M0c findings](decisions/0011-m0c.md) cover the measured subset. [Glyph cache findings](decisions/0012-glyph-cache.md) measure bounded repeated-glyph reuse. A [Linux x86_64 reproduction](../tools/reference/README.md#cross-platform-reproduction) at `841f5b7e` matches the manifest, selected faces, glyph IDs and baselines, keeps all 28 page seams at zero, and records regional error, timings and peak RSS on a non-Apple host. The [changelog](../CHANGELOG.md) and bilingual READMEs now describe current crate capabilities, CLI flags, budgets and known limits, and the early planning documents carry archival notes pointing here and to the [release checklist](release.md). The next review concerns candidate packaging and broader workloads.

| Stage | Work | Evidence to close |
| --- | --- | --- |
| M0a · hand-built cases verified | Draw validated scenes at multiple scales | [Repeated draws and formulas](../crates/render-cpu/tests/text.rs), [transformed clips](../crates/render-cpu/tests/geometry.rs), [resource and allocation limits](../crates/render-cpu/tests/prepared.rs) and [fractional reassembly](../crates/render-cpu/tests/seams.rs) |
| A1 · reference captured | Compile a small original Chinese Typst page using pinned static fonts, fixed date and no system font discovery | Reproducible tool versions, font manifest, warnings, page size, object counts and official references at 1, 2 and 4 px/pt |
| A2 · [column replayed](../tools/reference/README.md#a2--owned-text-column) | Extract Chinese, Latin, radical and superscript outlines from that page | Drop compiler and document objects, replay using owned resources, compare IDs, baselines and ink regions |
| A3 · measured | Compare retained upstream page, a cropped upstream view and an owned scene | Equal regions, import cost, peak memory and timings for repeated zooms. Record which approach meets actual requirements |
| M0b · [CLI integrated](../crates/cli/tests/render.rs) | Expose the one-page Typst adapter through the CLI | A fresh clone renders the example through InkFacet with no intermediate PDF, system fonts or hidden reference fallback |
| M0c · [measured](decisions/0011-m0c.md) | Validate fidelity and resource use | [Four injected faults](../crates/import-typst/tests/chapter.rs), [28 reassembly checks](../tools/reference/evidence/m0c-compare.tsv), [heap and RSS](../tools/reference/evidence/m0c-summary.tsv), [cross-platform reproduction](../tools/reference/README.md#cross-platform-reproduction) and [test coverage](release.md) |
| M0d · [bounded glyph cache](decisions/0012-glyph-cache.md) | Cache upright glyph coverage masks without changing seams, accuracy gates or budgets | [Glyph fill profile](../tools/reference/README.md#glyph-fill-profile), [text fallback/compositing tests](../crates/render-cpu/tests/text.rs), [nested-clip seam test](../crates/render-cpu/tests/seams.rs) and updated [M0c measurements](decisions/0012-glyph-cache.md) |
| v0.1 candidate | Reproduce the full path | Document clean builds, supported features, licenses, limitations and actual CLI output. Keep the [changelog](../CHANGELOG.md), bilingual READMEs and [release checklist](release.md) current |
| M1 | One source, two editions | A Chinese chapter can change print template and Web font size while preserving references and locating repeated sentences |

PDF and LaTeX input, EPUB, other raster backends and reader integration are separate investigations. They are not prerequisites for the first candidate.

[B1](decisions/0004-prepared.md) adds immutable CPU snapshots, validation, active surface limits and opt-in reuse within one view.

[B2](../crates/render-cpu/tests/geometry.rs) covers transformed clips, curves, fill rules, solid stroke styles and transparent image composition.

## Initial contributions

- Measure edge differences after moving objects relative to the fixed grid.
- Measure the bounded glyph cache on additional fonts, scripts and pages larger than the cache budget.
- Reproduce the independent [Typst reference](../tools/reference/README.md) on ARM64, Windows and other architectures; the [Linux x86_64 run](../tools/reference/README.md#cross-platform-reproduction) is recorded.

中文提要：已完成第一阶段 A1～A3 的技术验证。文字与公式片段可独立重绘，大页可以只申请视口和遮罩。第二阶段已验证同页拼接、手写场景、资源预算与视口复用。长页首帧、远跳和连续缩放已用合成页面验证，第三阶段已贯通可信本地 Typst 编译、选页、整页独立重绘和命令行 PNG 导出。M0c 已核对实排课文、分块接缝、局部预算和四项故障检测，并记录与官方绘制的速度和内存差距。随后实现了有界字形覆盖率掩码缓存，整页与四块视口拼接保持零差异，并复核了保真度、速度和内存峰值。另已在 Ubuntu 22.04.5 LTS x86_64（Intel Xeon Platinum 8457C 云主机，rustc/Cargo 1.100.1）上完成交叉复现：清单与字体、字形 ID、基线及对象计数完全一致，28 组整页拼接差异均为 0，M0c 对比表与 macOS 逐字节一致；课文第 4 页整页暖帧中位数 2.276 ms、P95 2.481 ms、峰值 RSS 11.633 MiB，局部窗口误差仍在上限内。候选版文档已同步：CHANGELOG 覆盖四个 crate 的能力、CLI 预算参数与已知限制，中英文 README 的选项说明与 `--help` 一致，早期开发方案和 M0 验收草案已标注为历史基线并指向当前路线与发布检查清单。
