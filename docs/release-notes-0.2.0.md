# InkFacet v0.2.0 · 2026-12-30 (source-only Developer Preview)

> **Published:** [InkFacet v0.2.0 · 2026-12-30](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0) at 13:32:31 Beijing time (UTC+8). The tagged source is `8d6bf588200ef9e0a7e1d51ae4e7b48f532cc2b5`. This page records the actual source-only release; v0.1.0 remains a historical release. Archived pre-release documentation is intentionally unchanged. See the [verified release record](release.md#v020-published-source-only-developer-preview-2026-12-30).

## Highlights since v0.1.0

- **Chapter-first input and delivery.** `inkfacet inspect` performs a read-only structure, asset and static-font preflight over explicit chapter HTML fragments or JSON envelopes. `inkfacet edition --input-format chapter-html|chapter-json` parses one trusted chapter, validates referenced static PNG/JPEG assets inside a controlled directory, preflights an explicit static font and emits a semantic offline HTML edition, print PNGs, an optional deterministic EPUB 3.3 package, one selected physical page or a complete `--book-dir` edition with `index.html`, ordered page PNGs, `publication.epub` and a final `manifest.tsv`. Strict HTML, strict JSON and opt-in Content-only multiline JSON produce the same validated chapter for the public fixture; invalid arguments, source/asset errors, budgets and protected destinations fail with distinct exit codes without publishing partial new targets.
- **EPUB 3.3 output.** Restricted Markdown and validated chapters can emit deterministic, reflowable EPUB 3.3 packages from the same parse as HTML and print PNGs. Chapter packages include nested navigation, section headings, MathML where present, typed PNG/JPEG resources and table parts without duplicating captions. EPUB reading/import is still unsupported.
- **Static JPEG input.** Typst projects and edition assets accept unprofiled 8-bit baseline/progressive grayscale and three-component JPEGs, preserving original JPEG bytes and media types in HTML/EPUB. There is no JPEG encoder, ICC handling, animation support or broader raster/vector expansion.
- **Bounded dashed strokes and analytic gradients.** Typst solid paths gain bounded dashed/dotted patterns with normalized odd/even intervals, phase, caps and joins. Linear and radial scene fills support bounded sRGB stops, local transforms and bounded Oklab conversion; unsupported paints fail explicitly rather than falling back.
- **Optional viewer Local editions and locations.** With the `desktop` feature, the isolated viewer opens trusted local chapter HTML/JSON and restricted Markdown editions, reuses the shared chapter preparation, caches offline Web editions at 100%/150%/200%, switches one/two-column print layouts and explicitly exports self-contained HTML. Bridge and Local tabs can explicitly save and load a bounded local JSON reading location that is restored only through verified layout projection.
- **Verification and documentation.** The public chapter fixture, independent standard-library HTML/EPUB/EPUB-check scripts, deterministic chapter checks, browser/print/viewer checks, EPUBCheck and a macOS Thorium Reader smoke record are documented in [chapter validation](chapter-validation.md) and [showcase provenance](showcase.md). Both READMEs now lead with chapter workflows, document four working command groups (three-carrier inspect, complete three-output delivery, single-page selection and the local viewer), and distinguish the historical v0.1.0 archive from v0.2.0. The changelog also records the Base64 0.23.1 maintenance update and keeps v0.1.0 history unchanged.

## Upgrade and migration notes

- Existing Typst render/demo and restricted Markdown edition commands keep their previous defaults and outputs. `inkfacet edition` defaults to restricted Markdown; chapter input is selected only by an explicit `--input-format chapter-html|chapter-json`. Markdown remains restricted explicit-ID source, not arbitrary Markdown or HTML.
- Chapter modes require a paired `--font-dir DIR --body-font FAMILY` for static-font preflight; no system fonts or fallback are used. `--allow-content-newlines` is valid only with chapter JSON, normalizes raw LF/CRLF inside the Content field and emits a warning. Chapter images are resolved relative to the input or `--assets-dir`, never by network fetch.
- Optional EPUB metadata (`--epub-id`, `--epub-language`, UTC `--epub-modified`, optional `--epub-title`) is required with `--epub`; existing commands without EPUB keep their earlier outputs. In `--book-dir` mode, `manifest.tsv` is still the completion marker and now records `epub_file`/`epub_bytes` when an EPUB is requested.
- `--version` in v0.2.0 prints `inkfacet 0.2.0`. The published v0.1.0 source archive prints `0.1.0`. The independent `inkfacet-reference` tool remains on its own `0.1.0` version; workspace `publish = false` and the pinned Rust `1.100.1` toolchain are unchanged.

## Build and source archive

Download the [complete source archive inkfacet-0.2.0-20261230-src.tar.gz](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/inkfacet-0.2.0-20261230-src.tar.gz) (6,632,652 bytes) and [SHA256SUMS.txt](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/SHA256SUMS.txt). Archive SHA-256: `cf40681e39c89aa9487e51f7486cc2b78bb4bffe3fad56bd77be4284e35f0018`. Verify both and unpack the unique `inkfacet-0.2.0/` root as described in the [README](../README.md#download-v020-and-build). Build with pinned Rust/Cargo `1.100.1` and a native linker; the optional desktop viewer needs an OpenGL graphical session. From a source root, run the first three commands below; the Git-specific `check.sh` additionally requires a Git checkout.

```sh
cargo run --locked -- --version
cargo run --locked -- --help
cargo test --workspace --locked
bash scripts/check.sh
```

The same locked source can be exercised without the separate `tools/reference` workspace; the optional viewer remains an independent workspace with its own lockfile. The published archive contains the complete tracked source tree and all three locks with its companion checksum. Both assets were anonymously downloaded and verified using `shasum -a 256 -c SHA256SUMS.txt`. Do not infer chapter, `inspect`, EPUB, JPEG, dashed/gradient or Local-viewer support from the v0.1.0 archive; none of those features are in that published archive.

## Known limits and security boundary

InkFacet is an experimental Developer Preview built from source, not an API-stability or support guarantee. It handles trusted local Typst projects, restricted explicit-ID Markdown, validated chapter HTML/JSON and explicitly supplied static fonts; it is not a sandbox, has no execution timeout and is not safe for untrusted documents. General PDF/EPUB/LaTeX input, EPUB reading/import, arbitrary HTML/Markdown, a complete Typst paint implementation, GPU rendering, system font discovery, physical-device verification and untrusted-document isolation remain out of scope. The desktop viewer has macOS native interaction evidence; native Windows/Linux viewer UI and readers other than the recorded smoke test remain unverified. Report vulnerabilities through [SECURITY.md](../SECURITY.md), never in a public issue with private material. Third-party licenses and notices are in [THIRD_PARTY.md](../THIRD_PARTY.md); project code is MIT OR Apache-2.0 and bundled sample fonts remain under SIL OFL 1.1.

## Release authorization and rollback

The maintainer authorized the published source-only v0.2.0 release after the final candidate checks and independent archive validation. The five workflows on the exact tagged commit passed: [Linux/Windows CI](https://github.com/dongyaotalk/inkfacet/actions/runs/52684180987) · [Dependencies](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181037) · [Viewer](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181051) · [Fixed Typst fixtures](https://github.com/dongyaotalk/inkfacet/actions/runs/52684288850) · [macOS](https://github.com/dongyaotalk/inkfacet/actions/runs/52684294909). Publication does not authorize another tag, upload, registry publication or protection-rule change. Published tags and archives are never rewritten, deleted or reused; a defect requires a separately authorized corrective version. Post-release documentation changes have their own commits and do not alter the archive or inherit its exact-commit test status.

---

# InkFacet v0.2.0 · 2026-12-30（仅源码 Developer Preview）

> **正式发布：** [InkFacet v0.2.0 · 2026-12-30](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0) 于北京时间 13:32:31（UTC+8）公开，标签对应源码 `8d6bf588200ef9e0a7e1d51ae4e7b48f532cc2b5`。本页记录实际仅源码发布结果，v0.1.0 仍为历史版本。归档中的发布前文档保持不变，证据见[经核验的发布记录](release.md#v020-published-source-only-developer-preview-2026-12-30)。

## 自 v0.1.0 以来的主要变化

- **章节优先的输入与交付。** `inkfacet inspect` 对显式章节 HTML 片段或 JSON 封套执行只读结构、资源与静态字体预检。`inkfacet edition --input-format chapter-html|chapter-json` 从一份受信章节在一次解析中校验受控目录内的静态 PNG/JPEG 资源、预检显式静态字体，并输出语义化离线 HTML、纸面 PNG、可选确定性 EPUB 3.3 包、指定单个物理页，或包含 `index.html`、按序页面 PNG、`publication.epub` 与最终 `manifest.tsv` 的 `--book-dir` 整篇输出。严格 HTML、严格 JSON 与显式启用的仅在 Content 内允许换行的 JSON 对公开夹具生成同一份经校验章节；参数冲突、源/资源错误、预算失败与受保护目标使用不同退出码，且不发布半成品新目标。
- **EPUB 3.3 输出。** 受限 Markdown 与经校验章节可从与 HTML、纸面 PNG 相同的一次解析输出确定性、可重排 EPUB 3.3 包；章节包包含嵌套导航、节标题、存在时的 MathML、按类型记录的 PNG/JPEG 资源，以及不重复题名的表图分片。EPUB 阅读/导入仍不支持。
- **静态 JPEG 输入。** Typst 项目与版式资源接受无 ICC 的 8 位基线/渐进灰度与三通道 JPEG，并在 HTML/EPUB 中保留原始 JPEG 字节与媒体类型；不提供 JPEG 编码器、ICC 处理、动画或更广光栅/矢量能力。
- **有界虚线与解析式渐变。** Typst 实线路径增加有界虚线/点线，支持规范化奇偶间隔、相位、端点与连接样式。线性与径向场景填充支持有界 sRGB 色标、局部变换与有界 Oklab 转换；不支持的绘制以显式错误失败，不静默回退。
- **可选阅读器的本地版式与位置。** 启用 `desktop` 特性后，独立阅读器可打开受信本地章节 HTML/JSON 与受限 Markdown，复用共享章节准备逻辑，缓存 100%/150%/200% 离线网页版式，切换单/双栏纸面并显式导出自包含 HTML。Bridge 与 Local 标签页可显式保存/加载有界本地 JSON 阅读位置，且只在版式投影经核验后恢复。
- **验证与文档。** 公开章节夹具、独立标准库 HTML/EPUB 与 EPUBCheck 脚本、确定性章节检查、浏览器/纸面/阅读器检查、EPUBCheck 与 macOS Thorium Reader 冒烟记录见[章节验收](chapter-validation.md)与[示例图来源](showcase.md)。两份 README 已从章节工作流开始，覆盖四组可用命令（三载体 inspect、完整三输出、单页选择与本地阅读器），并区分历史 v0.1.0 归档与 v0.2.0。更新日志同时记录 Base64 0.23.1 维护更新，并保留 v0.1.0 历史不变。

## 升级与迁移说明

- 既有 Typst 渲染/演示与受限 Markdown 版式命令保持原默认值和输出。`inkfacet edition` 默认仍是受限 Markdown；章节输入必须显式指定 `--input-format chapter-html|chapter-json`。Markdown 仍是受限显式 ID 源，不是任意 Markdown 或 HTML。
- 章节模式必须配对提供 `--font-dir DIR --body-font FAMILY` 以进行静态字体预检；不使用系统字体或回退。`--allow-content-newlines` 只适用于章节 JSON，会把 Content 字段内的原始 LF/CRLF 规范化并输出警告。章节图片相对输入或 `--assets-dir` 解析，不访问网络。
- 可选 EPUB 元数据（`--epub-id`、`--epub-language`、UTC `--epub-modified`、可选 `--epub-title`）在指定 `--epub` 时必填；不带 EPUB 的既有命令保持原输出。`--book-dir` 模式中 `manifest.tsv` 仍是完成标记，并在请求 EPUB 时记录 `epub_file`/`epub_bytes`。
- v0.2.0 的 `--version` 打印 `inkfacet 0.2.0`；已发布 v0.1.0 源码归档打印 `0.1.0`。独立的 `inkfacet-reference` 工具保留自身 `0.1.0` 版本；工作区 `publish = false` 与固定 Rust `1.100.1` 工具链不变。

## 构建与源码归档

下载[完整源码归档 inkfacet-0.2.0-20261230-src.tar.gz](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/inkfacet-0.2.0-20261230-src.tar.gz)（6,632,652 字节）与 [SHA256SUMS.txt](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/SHA256SUMS.txt)。归档 SHA-256：`cf40681e39c89aa9487e51f7486cc2b78bb4bffe3fad56bd77be4284e35f0018`。按照[中文首页](../README.zh-CN.md#下载并构建-v020)先核验，再解压唯一 `inkfacet-0.2.0/` 顶层目录。构建使用固定 Rust/Cargo `1.100.1` 和原生链接器；可选桌面阅读器另需支持 OpenGL 的图形会话。在源码根目录可运行下列前三项命令，依赖 Git 的 `check.sh` 需在 Git 检出中执行。

```sh
cargo run --locked -- --version
cargo run --locked -- --help
cargo test --workspace --locked
bash scripts/check.sh
```

同一份锁定源码可不依赖独立的 `tools/reference` 工作区运行；可选阅读器仍是带独立锁文件的工作区。已发布归档包含完整受版本控制源码树与三份锁文件，并附带校验文件；两件资产均已匿名回下载并用 `shasum -a 256 -c SHA256SUMS.txt` 核验。不要从 v0.1.0 归档推断其支持章节、`inspect`、EPUB、JPEG、虚线/渐变或 Local 阅读器；这些功能都不在该已发布归档中。

## 已知限制与安全边界

InkFacet 是从源码构建的实验性 Developer Preview，不是 API 稳定性或支持承诺。它处理受信本地 Typst 项目、受限显式 ID Markdown、经校验章节 HTML/JSON 与显式提供的静态字体；它不是沙箱，没有执行超时，不适用于不可信文档。通用 PDF/EPUB/LaTeX 输入、EPUB 阅读/导入、任意 HTML/Markdown、完整 Typst 绘制实现、GPU 渲染、系统字体发现、实体设备验证和不可信文档隔离仍不在范围内。桌面阅读器有 macOS 原生交互证据；原生 Windows/Linux 阅读器界面以及已记录冒烟之外的阅读系统仍未验证。安全问题请按 [SECURITY.md](../SECURITY.md) 私下报告，不要带私人材料公开发 Issue。第三方许可证与声明见 [THIRD_PARTY.md](../THIRD_PARTY.md)；项目代码为 MIT OR Apache-2.0，内置样例字体仍遵循 SIL OFL 1.1。

## 发布授权与回滚

维护者在最终候选核验及独立归档验证后授权发布仅源码 v0.2.0，精确标签提交的五个工作流全部成功：[Linux/Windows CI](https://github.com/dongyaotalk/inkfacet/actions/runs/52684180987) · [依赖检查](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181037) · [Viewer](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181051) · [固定 Typst 夹具](https://github.com/dongyaotalk/inkfacet/actions/runs/52684288850) · [macOS](https://github.com/dongyaotalk/inkfacet/actions/runs/52684294909)。本次发布不授权另一次创建标签、上传、软件仓库发行或修改保护规则。已发布标签与归档绝不改写、删除或复用；缺陷应通过另行授权的修正版解决。发布后文档拥有独立提交，不改变归档，也不冒充发布提交的精确 SHA 实测。
