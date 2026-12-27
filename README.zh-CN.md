# InkFacet · 墨棱

[English](README.md) · [架构](docs/architecture.md) · [开发路线](docs/roadmap.md) · [贡献指南](CONTRIBUTING.md)

[![CI](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml)
[![Dependencies](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml)

**墨棱把 Typst 文档的一页画成 PNG，也能为阅读器单独绘制屏幕上可见的部分。** 命令行适合导出插图、页面预览，或从同一份受限 Markdown 同时导出一份语义 HTML 与一张纸面 PNG。Rust 库可以保留排版结果，平移或放大时只重绘需要的区域。

下面是墨棱从[《圆与弦》源码](examples/chord.typ)直接生成的图片。Typst 负责文字排版和公式布局，墨棱在 CPU 上绘制字形、线条和图片。放大根号时，公式与右侧图形的相对位置保持不变，整个过程无需中间 PDF。

![圆与弦。左侧是中文讲解和弦长公式，右侧用圆、半径和弦说明几何关系。](examples/chord.png)

## 导出第一张图

安装 [Rust](https://rustup.rs/) 和系统链接器。[工具链](rust-toolchain.toml)版本已固定，首次构建会下载并编译 Typst 等依赖，示例字体已备好。

```sh
git clone https://github.com/dongyaotalk/inkfacet.git
cd inkfacet
cargo run --locked -- render examples/chord.typ chord.png
cargo run --locked -- render examples/chord.typ chord-4x.png --page 1 --scale 4
```

打开当前目录的两张图片。原页为 400 × 200 pt，默认每点 2 像素，得到上图的 800 × 400 像素。第二条绘制命令输出 1600 × 800 像素。请使用支持硬链接的输出目录，重复运行时换一个文件名，程序会保护已有文件。

### 换成自己的文档

将 `examples/chord.typ` 换成可信本地工程的入口文件，入口所在目录就是项目根目录。程序编译完整文档，导出指定的一个物理页，不含出血。

| 参数 | 用法和默认值 |
| --- | --- |
| `--page`、`--scale` | 物理页从 1 开始，与印刷页码无关。倍率可用小数，`render` 与 `edition` 默认 2，`demo` 默认 1。 |
| `--font-dir` | 从指定目录加载静态字体。内置中文字体只覆盖示例所需的少量字符，绘制自己的中文文档通常需要提供字体，并在源码中指定字体家族。 |
| `--max-input-bytes`、`--max-resource-bytes` | 工程文件和外加字体默认共 64 MiB（67108864 字节），导入时复制的字体与图片默认共 128 MiB（134217728 字节），参数单位均为字节。 |
| `--max-pixels`、`--max-work-bytes` | 默认 16777216 像素和 128 MiB（134217728 字节）工作缓冲，单个绘制缓冲上限为 64 MiB。编译、解码等内存另计。 |

支持静态轮廓文字、原生公式、实色路径、变换、裁剪和普通透明 PNG。沿坐标轴缩放时，放大采用双线性插值，缩小按面积平均。在 Typst 中可用 `scaling: "pixelated"` 保留像素边缘。当前不搜索系统字体，不下载外部包。渐变、虚线、彩色或可变字体、SVG 和嵌入 PDF 等会报错。详见[支持范围和错误码](docs/decisions/0008-phase-c.md)。

[五页中文章节](examples/chapter/README.md)展示分式、根式和求和。用 `cargo run --locked -- render examples/chapter/chapter.typ target/lesson.png --font-dir examples/chapter --page 4` 导出第四页。

### 同源导出双版式

`inkfacet edition` 从一份带显式 ID 的受限中文 Markdown 生成可重排的语义 HTML 和指定物理页的 PNG。`--columns 1|2` 选择纸面栏数，`--web-scale` 缩放 Web 字号，`--body-font` 配合 `--font-dir` 指定两版正文字族。页码、倍率、像素和工作缓冲区选项与 `render` 一致。

`--html OUTPUT.html` 与 `--png OUTPUT.png` 必填，且必须互不相同、分别以 `.html` 和 `.png` 结尾的新文件；`--columns` 只接受 `1` 或 `2`，所有数值选项必须为正数。`--web-scale` 缩放 Web 字号；当 `--font-dir` 提供对应字体时，`--body-font` 同时覆盖纸面与 Web 的正文字族。

请把 `images/mark.png` 这样的插图放在源文件目录内。CLI 会检查全文引用的每张静态 PNG，包括所选纸面页以外的插图。软链接、网址、动画和嵌入 ICC 配置的图片会被拒绝。单独移走 HTML 也能离线查看插图。原始 PNG 的元数据会随图片一起嵌入，字体仍需另行提供。

- Markdown、按路径去重的图片和附加字体共用 `--max-input-bytes`。每个不同图片路径按宽 × 高 × 4 字节累计，总量受 `--max-resource-bytes` 限制。导入所选纸面页时仍按该上限独立检查。
- 完整 HTML 上限为 128 MiB。每次引用同一张图片都要再计入一份完整的 Base64 数据。
- 请在支持硬链接的文件系统上选用两个新路径。CLI 同步两个临时文件后先链接 HTML。若 PNG 链接失败，程序会核对 HTML 文件身份后再尝试删除。清理失败时请检查报错中的路径。并发改写、强制退出或掉电都可能留下部分输出或临时文件。详见[双文件交付设计](docs/decisions/0015-edition-delivery.md)。

#### 一次导出整篇纸面版

给 `edition` 加上 `--book-dir NEWDIR`，可只编译一次就导出整篇物理纸面页与可离线阅读的 HTML。它不能与 `--html`、`--png` 或显式 `--page` 同用；`--columns`、`--web-scale`、`--body-font`、`--font-dir`、`--scale` 与共享预算参数保持原义。`NEWDIR` 必须是不存在的新目录，不能包含 `..` 或以路径分隔符结尾。CLI 只解析并编译源文档一次，随后按物理页顺序导入、绘制并流式编码第 1、2……页，每页处理完即释放。目录中写入 `index.html`（与单页模式生成的 HTML 相同）、固定宽度的 `page-0001.png` 等页面文件，最后发布 `manifest.tsv`。

- `--max-pages N` 限制物理页数，默认 256，允许 1 到 9999；固定四位文件名保证按文件名排序即页序。超出上限会在创建 `NEWDIR` 前以退出码 3 失败。
- `--max-output-bytes N` 限制 `index.html`、全部页面 PNG 与 `manifest.tsv` 的累计字节数，单位为字节，默认 268435456（256 MiB）。写入前先计入清单预留；某页在流式写入中超出上限即停止，并以退出码 4 失败。
- `manifest.tsv` 是 UTF-8、制表符分隔的版本 1 清单，依次包含 `format_version`、`page_count`、`index_file`、`index_bytes`、列头 `page`、`file`、`width_px`、`height_px`、`scale`、`bytes`，以及每个物理页一行，记录实际尺寸、倍率与写入字节数。它以不覆盖已有文件的方式最后发布，是整篇完成的标记：缺少合法清单的目录视为未完成。
- 退出码 2 表示参数无效或冲突，3 表示输入、内容、资产、编译、页数限制或导入失败，4 表示渲染或输出字节预算失败，5 表示输出或文件系统失败（包括目标目录、文件或软链接已存在）。失败时只撤销仍匹配本次运行句柄的文件，遇到外部文件会保留并报告，目录仅在为空时删除。强制退出可能留下缺少 `manifest.tsv` 的目录，请视为未完成，检查后自行移走或删除，再向新目录重跑。多文件发布不保证崩溃原子性。详见[整篇导出设计](docs/decisions/0018-complete-edition.md)。

独立公式可写作 `$$ a / {b + c} $$ {#ratio alt="a 除以 b 与 c 的和"}`。两版都把整个和放在分数线下。圆括号保持可见，花括号用于分组，例如 `{a + b}^2` 显示为 `(a + b)²`。单个表达式去掉首尾空白后最多允许 16 KiB ASCII 源码、1,024 个语法树节点，从根到叶最多 32 条边。详见[公式规则与示例](docs/decisions/0013-m1-editions.md)。

段落和注释中可用单美元写行内数学，例如 `把弦长记成 $L$，把弓高记成 $h$。`。Typst 输出原生行内数学，HTML 输出带转义可访问名称的 `<math display="inline">`。引用会优先识别，因此链接标签里的 `$` 仍是标签文本；`\$` 写出字面美元，`$5 与 $10 元` 这样的普通金额保留为文本，双美元仍只用于块公式。简单式子使用规范化名称（如 `x_i`、`x_i^2`），复杂式子使用由 AST 派生的中文读法（如 `r 减 h`）。行内数学不增加全局 ID；书签逻辑文本按顺序包含可访问名称，在单双栏纸面、100%/150% Web 字号和开头插入新段后保持稳定。文法还支持同类关系链（如 `0 < e < h`）、显式函数应用 `apply(y, x)`、带上下限求和 `sum(i, 1, n, ...)` 与点名序列 `points(O, M, B)`；乘法须显式写 `*`，混合关系、任意函数以及 LaTeX/Typst 原文仍会被拒绝。可查看完整的[六节桥课](examples/edition/bridge.md)，它保留了原始的 18 处行内公式和五处独立公式。详见[行内数学规则](docs/decisions/0016-inline-math.md)。

每个节和内容块都需要以 ASCII 字母开头的全篇唯一 ID，链接指向节 ID。HTML 保留作者的 `intro` 和 `intro-title` 等 ID，自动生成的标题 ID 使用专用前缀 `_if_heading_`。

在仓库根目录运行[两节弦长小课](examples/edition/README.md)。仓库已包含源文档、标记图和纸面字体。

```sh
cargo run --locked -- edition examples/edition/chord-note.md --html target/chord-note.html --png target/chord-note.png --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

打开 `target/chord-note.html`，点击“第二节”查看弦长为什么是 8 厘米，再回到第一节展开测量注释。打开 `target/chord-note.png`，同一条注释会出现在双栏页面底部的脚注里。再次运行时请换用两个新文件名。

在仓库根目录把五页桥课按双栏整篇导出到新目录：

```sh
cargo run --locked -- edition examples/edition/bridge.md --book-dir target/bridge-book --columns 2 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

新目录内包含 `index.html`、`page-0001.png` 至 `page-0004.png` 和最后发布的 `manifest.tsv`；改用 `--columns 1 --scale 1.25` 会写出五页 525 × 744 像素的页面。每次运行请换用新目录。

#### 在真实浏览器中验证移动端版式

HTML 版式中的长公式只在自身区域内横向滚动，不会撑宽整页；注释、引用和公式图既可用鼠标操作，也可用键盘访问。可选的 [check-mobile.py](scripts/check-mobile.py) 脚本使用不进入 Cargo 生产依赖的独立 Playwright 环境与本地临时文件（不上传讲义），在 Chromium 与 WebKit 中测量[弦课](examples/edition/README.md)和[桥课](examples/edition/bridge.md)在 320、375、390、430 CSS 像素以及 100%/150%/200% 网页字号下的表现，并附带桌面、无字体与长公式对照；它同时回归 T25 的 `--book-dir` 输出。只有运行这个可选脚本才需要下载浏览器，`scripts/check.sh` 不依赖它。

```sh
python3 -m venv target/mobile-venv
target/mobile-venv/bin/python -m pip install playwright
target/mobile-venv/bin/playwright install chromium
target/mobile-venv/bin/playwright install webkit
CARGO_BUILD_JOBS=1 cargo build --locked -p inkfacet-cli
target/mobile-venv/bin/python scripts/check-mobile.py
```

[移动端浏览器验证报告](docs/mobile-validation.md)记录了环境、完整矩阵、实际字形与字体回退证据、DOM Range 结果，以及“WebKit 模拟不等于真实 iPhone 测试”的边界。`--help` 可查看 `--engine` 与 `--keep-artifacts` 等选项。

### 试用阅读示例

[独立 Rust 示例](examples/viewer/README.md)用同一套 CPU 渲染器提供两种模式。第一条命令无需窗口，逐页输出五页课文的十次视口统计。第二条命令在原生 egui 窗口打开课文。翻到第 4 页，试试 125% 和 200%，拖动后在指针处缩放，再切换到“圆与弦”查看图示。Glow 负责呈现像素，CLI 不依赖窗口库。使用 Find 查找文字，按 Back hit / Next hit 跳转；切换 Text 或 Box 可选取已验证字形簇，按 Copy 显式复制。Geometry 仅显示诊断叠层，不提供 OCR。桌面窗口还提供固定的 **Bridge editions** 演示，只读取编译时嵌入的无图桥课：在单栏/双栏两种纸面版式（五页/四页）间切换，用严格范围书签恢复同一引文并查看投影后的真实页面几何，选择 100%/150%/200% 离线 Web 字号，并在明确操作后把预算受控的新 HTML 文件导出、复制本地路径或交给默认浏览器（均不经过 shell）。该入口不接受任意 Markdown 或图片；`chord-note.md` 等文件请使用 CLI 的 `--book-dir` 模式。

```sh
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml -- --headless
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --release --locked --manifest-path examples/viewer/Cargo.toml --features desktop
```

## 按用途选择入口

| 想做什么 | 从这里开始 |
| --- | --- |
| 查看命令说明或手写示例 | 用 `cargo run --locked -- --help` 查看选项，`cargo run --locked -- --version` 查看版本，`cargo run --locked -- demo circle.png` 可绘制[手工定位的样例](examples/README.md)。 |
| 在 Rust 程序里画一页 | 用 [PageScene](crates/scene/src/lib.rs) 组合已定位的静态字形、路径、裁剪和预乘图片，调用 [render](crates/render-cpu/src/lib.rs)，指定倍率和可选的局部区域。 |
| 平移与缩放 | 先建立[快照](crates/render-cpu/src/prepare.rs)，释放输入，再按需绘制。[视口缓存](crates/render-cpu/tests/prepared.rs)可在同一倍率下复用仍可见的分块。 |
| 取消过时绘制 | 用 [CancelToken 与 Session](crates/render-cpu/src/session.rs) 在分块边界取消，并拒绝旧代次的渲染或提交。预取消请求不发出任何绘制面事件且不改动视口，已完成的同倍率分块在 `Limits` 内保持一致。 |
| 在 Rust 里导入 Typst 整页 | [编译](crates/import-typst/src/lib.rs)可信工程，按从 1 开始的物理页序号调用 [Document::import](crates/import-typst/src/import.rs)。[完整样例](examples/chord.typ)包含原生公式、矢量路径和透明 PNG。`Document::label_positions()` 以纯数据提供 1 起始物理页码和页内左上坐标，供内容锚点附加位置。 |
| 查看物理页文字 | `Document::page_size_pt(n)` 只读页尺寸。`Document::page_text(n)` 返回[独立持有的文字与字形簇](docs/decisions/0017-page-text-index.md)，包含选择带四角、可选墨迹界和标签证据。使用前检查 `coverage()` 和各段连接类型。页内字节范围只适用于该次排版。 |
| 逐字定位与复制 | [页面查询](crates/import-typst/src/text_query.rs)按完整字形簇返回选区和四角。调用 `PageText::search`、`hit_test`、`select_rect` 和 `select_between`。全文查询 `Document::search` 逐页匹配字面量，需检查续查游标和覆盖缺口。单次命中限同一物理页。 |
| 保存范围书签 | 用 `Bookmark::from_range` 和 `resolve_strict` 按稳定 ID、资源和修订恢复书签。标记段落使用 `emit_typst_indexed`，先[核对整段文字](crates/content/tests/text_locations.rs)再绘制高亮。行内数学的可访问名称只能整体定位。 |
| 用 `inkfacet-content` 生成同源双版式 | 解析带显式 ID 的[受限中文文档](crates/content/src/lib.rs)，块公式与[行内公式](docs/decisions/0016-inline-math.md)都解析为有界 AST 并保留优先级所需的可见括号。以目标专用转义导出纸面 Typst 或语义 HTML，可通过 `LayoutMap` 附加来自 Typst 导入层的纯数据 `PageLocation` 锚点，再在单双栏、字号和段落插入变化后恢复[书签](crates/content/src/locator.rs)。定位停留在内容层，浏览器排版仍不属于该 crate。 |
| 验证移动端版式 | 在可选 Playwright 环境中运行 [check-mobile.py](scripts/check-mobile.py)，用 Chromium 和 WebKit 测量 320～430 CSS 像素、100%/150%/200% 网页字号下的版式；见[移动端浏览器验证](docs/mobile-validation.md)。 |

**只画局部能省多少内存？** 一张 16,384 × 16,384 的 RGBA8 整页需要 1 GiB，而 [512 × 512 的视口](crates/render-cpu/tests/raster.rs)只需 1 MiB 输出缓冲。临时分块、遮罩、源数据与编码另计，详见[实测与限制](docs/decisions/0005-phase-b.md)。

Rust 接口仍处于实验阶段，仅用于可信输入。当前不支持 PDF 或 EPUB 导入、网页重排、GPU 绘制、可变字体和彩色字形。

[长页实测](docs/decisions/0006-long-page.md)记录了 512 行页面的首次绘制、远距离跳转和连续缩放。

[实排验证报告](docs/decisions/0011-m0c.md)记录了五页中文课文、公式、图片和内存峰值。28 组页面与倍率组合的分块拼接均与整页一致。加入[有界字形缓存](docs/decisions/0012-glyph-cache.md)后，课文第四页 2 倍重复绘制中位数为 2.33 毫秒，保留 Typst 页面后用官方绘制器重绘为 1.48 毫秒；首次绘制、命令行耗时和内存峰值取舍见两份报告。

## 参与开发与可选的 AI 工具

**构建、绘制和测试都不需要模型账号。** 如需 AI 辅助开发，请在自己的客户端选择模型并配置凭据。仓库提供统一的协作规则，以及可选的 DeepSeek 启动器。

| 开发工具或模型 | 仓库接入方式 |
| --- | --- |
| OpenAI Codex | [AGENTS.md](AGENTS.md) |
| Claude Code · Claude | [CLAUDE.md](CLAUDE.md) |
| Gemini CLI · Gemini | [GEMINI.md](GEMINI.md) |
| GitHub Copilot · Cursor | [Copilot](.github/copilot-instructions.md) · [Cursor](.cursor/rules/inkfacet.mdc) |
| DeepSeek 通过 Claude Code 使用 | [会话启动器与离线自检](DEEPSEEK.md) |
| 其他客户端或本地模型 | 在会话中手动提供[同一份规则](AGENTS.md)。 |

请勿将密钥或私有文档放入提示词。先看[数据边界和任务示例](docs/ai-workflow.md)，按[流程](WORKFLOW.md)先认领 Issue 再提交关联 PR。提交前用 Bash 和 Python 3.10 以上版本执行检查。

```sh
cargo test --workspace --locked
bash scripts/check.sh
```

## 许可与安全

原创代码和文档可选用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)。[示例字体](examples/fonts/README.md)遵循 SIL OFL 1.1。另见[第三方材料](THIRD_PARTY.md)与[安全报告](SECURITY.md)。
