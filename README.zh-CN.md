# InkFacet · 墨棱

**同一份内容，多种版式。**
用 Rust 编写的开源文档渲染引擎。

[English](README.md) · [架构](docs/architecture.md) · [章节验收](docs/chapter-validation.md) · [桌面阅读器](examples/viewer/README.md) · [示例图来源](docs/showcase.md) · [路线图](docs/roadmap.md) · [发布检查清单](docs/release.md) · [参与开发](CONTRIBUTING.md)

[![CI](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml)
[![Dependencies](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml)

> **最新发布：[v0.2.0 Developer Preview](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0)（北京时间 2026-12-30）。** 13:32:31（UTC+8）正式发布，仅提供源码。包含章节 HTML/JSON 输入、`inspect`、纸面/Web/EPUB 交付、JPEG、有界虚线与解析式渐变、Viewer 本地版式与阅读位置。不提供预编译应用、安装器、二进制、软件仓库包或容器。

## 下载并构建 v0.2.0

- [源码归档 — inkfacet-0.2.0-20261230-src.tar.gz](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/inkfacet-0.2.0-20261230-src.tar.gz)（6,632,652 字节）
- [SHA256SUMS.txt](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/SHA256SUMS.txt)
- 标签对应源码提交：[`8d6bf588200ef9e0a7e1d51ae4e7b48f532cc2b5`](https://github.com/dongyaotalk/inkfacet/commit/8d6bf588200ef9e0a7e1d51ae4e7b48f532cc2b5)
- 归档 SHA-256：`cf40681e39c89aa9487e51f7486cc2b78bb4bffe3fad56bd77be4284e35f0018`
- 精确标签提交 CI（5 个工作流、7 个作业均通过）：[Linux/Windows CI](https://github.com/dongyaotalk/inkfacet/actions/runs/52684180987) · [依赖检查](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181037) · [Viewer](https://github.com/dongyaotalk/inkfacet/actions/runs/52684181051) · [固定 Typst 夹具](https://github.com/dongyaotalk/inkfacet/actions/runs/52684288850) · [macOS](https://github.com/dongyaotalk/inkfacet/actions/runs/52684294909)

将两份文件下载到新目录，先校验再解压，然后进入归档唯一顶层目录；Linux 如无 `shasum`，可改用 `sha256sum -c SHA256SUMS.txt`。

```sh
shasum -a 256 -c SHA256SUMS.txt
tar -xzf inkfacet-0.2.0-20261230-src.tar.gz
cd inkfacet-0.2.0
cargo run --locked -- --version
```

预期输出 `inkfacet 0.2.0`。从源码构建需要固定 Rust/Cargo 1.100.1 和原生链接器；首次 Cargo 调用会获取尚未缓存的依赖并编译，样例字体已随仓库提供，CLI 不需要窗口工具包。归档保持不可变，内含冻结时的**发布前**文档，其中某些说明仍标记为「未发布候选」。当前网页文档是发布后更新的记录，标签和归档字节未改。详见[发布说明](docs/release-notes-0.2.0.md)与[经核验的发布记录](docs/release.md#v020-published-source-only-developer-preview-2026-12-30)。若想检出精确 Git 标签，可执行 `git clone --branch v0.2.0 https://github.com/dongyaotalk/inkfacet.git`；当前 `main` 之后可能包含新的工作。

以下章节及构建示例从解压或克隆后的源码根目录运行。依赖 Git 元数据的检查（`check-project.py`、`git diff --check` 和 `check.sh`）应在 Git 检出而非解包归档中运行。CLI 拒绝覆盖已有文件或目录，重复运行请换新输出路径。

## 从一章开始

v0.2.0 的最短路径，是把一份可信章节从显式 HTML 片段或 JSON 封套变成三种交付物：只读结构检查、语义化离线 HTML 与纸面 PNG，以及可选的 EPUB 3.3 包。[examples/edition/chapter-html](examples/edition/chapter-html/README.md) 中的公开七节夹具是 MIT OR Apache-2.0 下的原创项目内容，含 39 个语义锚点、三组带题表图和四个图像分片，并提供三个等价载体。

![两张由公开 chapter.json 夹具通过真实 InkFacet CLI 双栏渲染的纸面图，分别使用 1.25 倍与 2 倍倍率。每个裁剪都显示同一页第 2 页的题名「表 2 上下片的复核图」、橙角红条的第一片、紫角青绿带的续片，以及其后的说明段。](docs/images/inkfacet-chapter-print.png)

两幅画面分别裁自两次独立的真实 CLI 输出，输入都是 `chapter.json`，参数都含 `--columns 2`：左图是 `--scale 1.25`（页面 525 × 744 像素），右图是 `--scale 2`（页面 840 × 1190 像素）。裁剪显示第 2 页右栏的表 2 题名、第一片 `b1.jpg`（橙角红条）、续片 `b2.jpg`（紫角青绿带，不重复题名）及其后的说明段。它比较的是两份独立输出，不是原生书籍跨页。命令、裁剪偏移和摘要记录在 [docs/showcase.md](docs/showcase.md)。

![真实 Chromium 在 390 × 844 CSS 像素视口、150% 网页字号下的窄屏截图：离线章节 HTML 在窄屏重排，显示第 3.3 节标题、两个折行段落、题名「表 2 上下片的复核图」、橙角红条第一片、紫角青绿带续片和后续段落。](docs/images/inkfacet-chapter-web.png)

同一公开夹具在真实 Chromium `161.0.8219.4`、`390 × 844` CSS 像素视口、设备倍率 2、`150%` 网页字号（正文 `24 px`）下的实际画面。页面宽度保持 `390` CSS 像素，文字在题名和两张有序图片旁自然重排。这是浏览器视口模拟，不是实体手机。来源和实测几何见 [docs/showcase.md](docs/showcase.md)，完整浏览器、纸面、预算与阅读系统矩阵见 [docs/chapter-validation.md](docs/chapter-validation.md)。

**换了版式，也能找回原来的阅读位置。** 在 Mac 原生阅读器里，先打开单栏的 JSON 章节（5 页），保存「先记下读数，再复核一次。」中的「记」。退出后用同一章节的 HTML 重新打开，切成双栏（3 页），点击 **Load location**，高亮回到同一个字，而不只是跳回第 1 页。下面是v0.2.0 发布前实测的两个独立窗口状态，不是 v0.1.0 发行包截图。

| 保存 · JSON · 单栏 | 重启后恢复 · HTML · 双栏 |
| --- | --- |
| ![原生阅读器单栏章节，已保存正文中高亮的「记」，节点 p303236，UTF-8 字节范围 3 到 6。](docs/images/inkfacet-chapter-viewer-single.png) | ![重启后的原生阅读器在另一版式左栏高亮同一「记」字，并报告已恢复同一节点和字节范围。](docs/images/inkfacet-chapter-viewer-restored.png) |

[查看两张原尺寸截图与复现步骤](docs/showcase.md#native-chapter-viewer-t441)。

### 1. 只读检查三种章节载体（不写文件）

```sh
cargo run --locked -- inspect examples/edition/chapter-html/chapter.html --input-format chapter-html --font-dir examples/chapter --body-font "InkFacet Chapter"
cargo run --locked -- inspect examples/edition/chapter-html/chapter.json --input-format chapter-json --font-dir examples/chapter --body-font "InkFacet Chapter"
cargo run --locked -- inspect examples/edition/chapter-html/multiline.txt --input-format chapter-json --allow-content-newlines --font-dir examples/chapter --body-font "InkFacet Chapter"
```

这三条命令分别检查 HTML 片段、严格 JSON 封套和仅在 Content 内允许换行的 multiline JSON 载体。它们都会打印 `structure: ok`、`levels: 3`、`sections: 7`、`nodes: 39`、`paragraphs: 29`、`groups: 3`、`references: 4`、`unique_resources: 4`、七项目录，以及内置静态字体 `InkFacet Chapter` 的 `unique_chars=220 missing_chars=0`；multiline 载体还会在 stdout 检查报告中显示 `newline-warning: count=22 first=bytes 177..178`。`inspect` 不创建输出文件、不访问网络、不打印完整章节正文。`--structure-only` 不打开图片或字体，并报告 `assets=unchecked`、`fonts=unchecked`；缺失或无效资源会按组键、分片序号和相对路径列出。

### 2. 一次导出 HTML、纸面 PNG 与 EPUB

```sh
cargo run --locked -- edition examples/edition/chapter-html/chapter.json --input-format chapter-json --html target/chapter-edition.html --png target/chapter-edition.png --epub target/chapter-edition.epub --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN --epub-modified 2026-01-01T00:00:00Z --columns 2 --scale 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py target/chapter-edition.epub
```

一次解析产生单页全部三种输出：自包含的离线 HTML、一张纸面 PNG 和确定性的 EPUB 3.3 包。HTML 将每个表图分片以 data URL 内嵌，单独移动 HTML 仍可离线看到表图；字体不内嵌，缺少内置字体时浏览器排版取决于设备字体栈。默认 `--scale 2` 的 PNG 为 840 × 1190 像素，`--scale 1.25` 为 525 × 744 像素。`scripts/check-epub.py` 独立检查 ZIP、XML、导航和表图分片闭合。严格 HTML（`chapter.html` 配 `--input-format chapter-html`）与兼容的 multiline JSON（`multiline.txt` 配 `--input-format chapter-json --allow-content-newlines`）承载同一份内容；相同元数据和选项下输出具有确定性。

### 3. 选择单个物理页输出

```sh
cargo run --locked -- edition examples/edition/chapter-html/chapter.json --input-format chapter-json --html target/chapter-page2.html --png target/chapter-page2.png --page 2 --columns 2 --scale 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

`--page 2` 为纸面 PNG 选择从 1 开始的第二个物理页；HTML 仍是完整语义版式。在双栏夹具中，第 2 页包含表 2 的题名、第一片和续片。省略 `--page` 时选择第 1 页。`--page` 不能与 `--book-dir` 同用，整篇模式始终按顺序导出所有页。

### 4. 在可选阅读器中打开本地章节

```sh
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml --features desktop -- --headless examples/edition/chapter-html/chapter.json --input-format chapter-json --font-dir examples/chapter --body-font "InkFacet Chapter"
```

`desktop` 特性把同一套共享章节准备逻辑链接到阅读器的 Local 路径；`--headless` 在不打开窗口的情况下验证本地章节入口。去掉 `--headless` 并在支持 OpenGL 的图形会话中运行同一命令，可使用 Local 标签页的目录跳转、纸面栏数、网页字号、显式导出和保存/加载位置控件。headless 仍检查文档字形覆盖；真实原生窗口交互是独立的环境专项检查。

v0.2.0 之后的开发主线中，原生 Viewer 以真实纸面为中心提供响应式工作台：48 点顶栏、可折叠的 240 点目录/搜索/书签导航、独立的 280 点纸面/Web/界面文字/诊断检查器、显式 Open 与仅 HTML 的 Export 面板，以及小窗口可返回的独立面板视图。界面保留 eframe 基础字体，并通过官方系统字体回退显示动态内容，不再把文档示例子集注册为 UI 字体。未解析的界面字符单独提示；可在系统安装有授权的字体后重开。显式指定的正文字体、导出和已发布的 v0.2.0 归档不变。

### 5. 导出整篇书籍目录与 EPUB

```sh
cargo run --locked -- edition examples/edition/chapter-html/chapter.json --input-format chapter-json --book-dir target/chapter-book --epub publication.epub --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN --epub-modified 2026-01-01T00:00:00Z --columns 2 --scale 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py target/chapter-book/publication.epub
```

`target/chapter-book/` 中会写入 `index.html`、按物理页顺序的 `page-0001.png` 至 `page-0003.png`、`publication.epub`，以及最后发布的 `manifest.tsv` 完成标记。改用 `--columns 1 --scale 1.25` 会写出五页 525 × 744 页面。`--book-dir` 必须是新目录，不能与 `--html`、`--png` 或 `--page` 同用；`--max-pages` 默认 256（允许 1 到 9999），`--max-output-bytes` 默认 268435456 字节。EPUBCheck v5.4.0 与 Thorium Reader 3.5.1 的真实冒烟结果单独记录在[章节验收报告](docs/chapter-validation.md)。

### 章节输入规则：字体、资源与 `data-src`

- **载体必须显式。** 章节模式必须提供 `--input-format chapter-html|chapter-json`，不会从后缀猜测，也不会在解析失败后自动换通道。省略 `--input-format` 或写 `--input-format markdown` 时保持 Markdown 默认。`--allow-content-newlines` 只允许与 `chapter-json` 搭配，冲突参数退出 2。
- **只用静态字体。** 章节模式要求成对的 `--font-dir DIR --body-font FAMILY`，只扫描该显式目录中的静态 OTF/TTF/TTC/OTC 字体；系统字体发现和网络包下载均被禁用。覆盖预检只检查 `cmap` 成员关系，不代表塑形或排版；内置 `InkFacet Chapter` 是有限子集，超出覆盖范围的文字请提供自己的静态字体。
- **受控图片根。** 相对图片路径默认从输入文件父目录解析，也可用 `--assets-dir DIR` 指定受控根。夹具把每个表图分片写成 `data-image="true"` 包装内的一张图片，图片带 `data-src="tables/a.png"`（`data-src` 非空时 `src=""` 可行；两者冲突或同时为空则失败）。路径必须是安全的相对写法：绝对路径、URL、反斜杠、空段/点段/百分号段、符号链接、非常规文件、大小写冲突和保留名 `edition.typ` 都会被拒绝。静态 PNG 与 8 位基线/渐进 JPEG 会验证到最后一个块或扫描；动画、内嵌 ICC、媒体类型不匹配、截断或尾部多余数据均失败。每个被引用资源都会在编译或发布前检查，即使它不在所选纸面页上；缺失任何后续分片会以退出码 3 失败且不留下新输出。
- **JSON 换行。** 严格 `chapter-json` 拒绝 `Data.Data.Content` 内的裸换行。`--allow-content-newlines` 只在该 JSON 字符串值内接受裸 LF 或 CRLF，统一规范化为 LF，在 `inspect` stdout 中报告数量和首个区间、在 `edition` stderr 中发出警告，不改变输出字节。仓库中的 `multiline.txt` 就是该兼容变体；`--allow-content-newlines` 不能用于 `chapter-html`。

章节命令共享一次解析、同一组已校验资源快照和一次纸面编译。退出码：`2` 为无效或冲突参数，`3` 为输入、内容、资源、字体、编译、页数或导入失败，`4` 为绘制或输出字节预算失败，`5` 为受保护目标或文件系统发布失败。三个载体、错误示例和来源见[章节夹具说明](examples/edition/chapter-html/README.md)。

## 命令行选项与退出码

以 `cargo run --locked -- --help` 为准。v0.2.0 选项如下：

| 分组 | 选项 | 含义与默认值 |
| --- | --- | --- |
| 命令 | `render INPUT.typ OUTPUT.png`、`edition INPUT …`、`inspect INPUT …`、`demo OUTPUT.png`、`--help`、`--version` | 渲染一张 Typst 物理页、导出版式、只读检查章节、绘制内置演示，或打印帮助/版本。 |
| 共享 | `--page N`、`--scale N`、`--font-dir DIR` | 物理页从 1 开始（默认 1；与 `--book-dir` 同用会被拒绝）；每点像素数（`render`/`edition` 默认 2，`demo` 默认 1）；从一个目录添加静态字体。 |
| 共享预算 | `--max-input-bytes N`、`--max-resource-bytes N`、`--max-pixels N`、`--max-work-bytes N` | 默认分别为 67108864 字节（源、本地文件与字体）、134217728 字节（复制字体与解码图像）、16777216 像素/页（每表面另有 64 MiB 上限）、134217728 字节（活动表面或目标加 PNG 缓冲）。 |
| 版式输入 | `--input-format FORMAT`、`--allow-content-newlines`、`--assets-dir DIR` | `markdown`（默认）、`chapter-html` 或 `chapter-json`；仅 JSON Content 内允许裸 LF/CRLF（只能配 chapter-json）；章节图片受控根（默认输入父目录）。 |
| 版式输出 | `--html OUTPUT.html`、`--png OUTPUT.png`、`--columns 1\|2`、`--web-scale N`、`--body-font FAMILY` | 单页必填 HTML 与纸面 PNG；纸面栏数（默认 1）；网页字号倍率（默认 1）；覆盖正文和标题字体族。章节模式必须配合 `--font-dir` 使用 `--body-font`。 |
| EPUB | `--epub OUTPUT.epub`、`--epub-id ID`、`--epub-language LANG`、`--epub-modified UTC`、`--epub-title TITLE` | 可选确定性 EPUB 3.3 输出。使用 `--epub` 时必须提供标识符、BCP 47 语言和 UTC `YYYY-MM-DDThh:mm:ssZ` 时间；标题默认取首个经校验的节标题。 |
| 整篇 | `--book-dir NEWDIR`、`--epub publication.epub`、`--max-pages N`、`--max-output-bytes N` | 新目录写入 `index.html`、有序 `page-NNNN.png`、可选 `publication.epub` 和最后的 `manifest.tsv`。页数范围 1–9999（默认 256）；累计输出默认 268435456 字节。 |
| 检查 | `--input-format chapter-html\|chapter-json`、`--allow-content-newlines`、`--assets-dir DIR`、`--structure-only`、`--font-dir DIR`、`--body-font FAMILY` | 只读结构、资源和字体预检；不写文件、不联网、不输出完整正文。`--structure-only` 跳过图片和字体；字体参数必须成对。 |
| 退出码 | `0`、`2`、`3`、`4`、`5` | 成功；无效或冲突参数；输入/内容/资源/编译/页数/导入失败；绘制或输出字节预算失败；输出或文件系统失败。 |

支持的章节与 Markdown 内容是刻意受限的：章节 HTML 使用并列的 `section` 结构（`h1`–`h3`）、带键段落、由题名 `h4`、一个空占位 `h4` 和有序 `data-image="true"` 包装组成的图组；未知可见元素、活动标记、脚本、样式、事件属性、外部链接和不安全资源路径都会被拒绝。确切配置与预算见[决策 0022](docs/decisions/0022-chapter-input.md)、[决策 0024](docs/decisions/0024-chapter-assets.md) 和[决策 0025](docs/decisions/0025-chapter-print.md)。Typst 导入只覆盖受信静态本地项目的文档化子集；PDF、EPUB、LaTeX 和任意 HTML/Markdown 输入、通用浏览器排版引擎、GPU 绘制与不可信文档隔离不在范围内。

## 验证 Git 检出

```sh
cargo run --locked -- --help
cargo run --locked -- --version
python3 scripts/check-project.py
git diff --check
bash scripts/check.sh
```

`--version` 在已发布的 v0.2.0 归档和本版本工作区上打印 `inkfacet 0.2.0`，在已发布的 v0.1.0 归档上打印 `inkfacet 0.1.0`；请结合 `--help` 与 Git 提交区分二者；版本号本身不能区分发布后的文档提交。`check.sh` 在依赖可用后运行确定性离线检查（包括章节夹具、已记录的文本/纸面版式以及移动端/EPUB 脚本测试）。浏览器与阅读系统检查是可选的独立步骤：

```sh
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p inkfacet-cli
CLI="$PWD/target/release/inkfacet"
python3 scripts/check-chapter.py --deterministic --cli "$CLI"
```

完整运行 `scripts/check-chapter.py` 需要 `target/mobile-venv` 中的 Playwright 及 Chromium/WebKit 浏览器，并按需安装 EPUBCheck（`INKFACET_EPUBCHECK` 或文档中的本地路径）；缺少可选运行时会以退出 2 报告缺口。旧移动端基线是同一可选 Playwright 环境下的 `scripts/check-mobile.py`。环境准备、结果与实体设备未验边界见[移动端验证](docs/mobile-validation.md)和[章节验收](docs/chapter-validation.md)。

## 其他可用入口

### Typst 页面与手写演示

```sh
cargo run --locked -- render examples/chord.typ target/chord.png
cargo run --locked -- render examples/chapter/chapter.typ target/lesson.png --font-dir examples/chapter --page 4
```

InkFacet 编译受信本地 Typst 项目，导入一个物理页并在 CPU 上直接绘制，不生成中间 PDF。默认 `--scale 2` 把 400 × 200 pt 的弦课页面画成 800 × 400；五页中文课文第 4 页在 2 倍下为 833 × 1089。`cargo run --locked -- demo target/demo.png` 绘制原创手写弦课场景。输出要求新路径并需要支持硬链接的文件系统。支持静态轮廓、原生数学、实心路径、有界虚线/点线、解析式线性/径向形状填充、变换、裁剪、透明 PNG 和无 ICC 的静态 8 位 JPEG；禁用系统字体和远程包。见 [Typst 支持与退出码](docs/decisions/0008-phase-c.md)、[虚线描边](docs/decisions/0020-dashed-strokes.md)和[形状渐变](docs/decisions/0021-shape-gradients.md)。

### 受限中文 Markdown 版式

```sh
cargo run --locked -- edition examples/edition/chord-note.md --html target/chord-note.html --png target/chord-note.png --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

Markdown 仍是默认版式输入。相同的 `edition` 选项、`--book-dir`、`--epub` 与预算适用于显式 ID 的受限 Markdown；不接受 PDF/EPUB/LaTeX 输入。两节弦课与六节桥课保留公开夹具和原始五页 Typst 参考，见 [examples/edition/README.md](examples/edition/README.md)、[examples/edition/bridge.md](examples/edition/bridge.md)和[公式与行内数学规则](docs/decisions/0016-inline-math.md)。长独立公式只在自身 `.formula` 容器内横向滚动，注释、节引用和公式图可用键盘到达；Chromium/WebKit 的 72 格实测基线见[移动端验证](docs/mobile-validation.md)：

![三张真实 Chromium 390 × 844 CSS 像素视口截图，显示离线 bridge.md HTML 在 100% 与 150% 网页字号下的中文正文与 MathML，以及 150% 下长公式只在自身容器横向滚动、页面宽度仍为 390 CSS 像素。](docs/images/inkfacet-mobile-web.png)

### 可选桌面阅读器

```sh
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml -- --headless
```

独立的[阅读器示例](examples/viewer/README.md)有自己的锁文件。上面的命令运行默认无窗口演示（五页课文的十次有界视口请求）。加 `--features desktop` 构建需要带 OpenGL 支持的图形会话，启用原生翻页、平移/缩放、字面查找、经核验的文本簇选择与显式复制、固定的无图片 **Bridge editions** 展示，以及可选 **Local** 标签页——在相同共享准备库下打开受信章节 HTML/JSON 与受限 Markdown（需配对静态字体）。Bridge 与 Local 都可通过显式操作保存/加载一份有界本地 JSON 段落位置；不提供 OCR、图表单元格推断、外部阅读器同步或自动文件操作。下面的发布配置桌面截图来自已发布阅读器的记录工作流，来源见 [docs/showcase.md](docs/showcase.md)：

![InkFacet 桌面阅读器在 125% 缩放下显示五页中文桥课第 1 页，Find 框输入「半径」，状态为 0 / 13 次命中、扫描 5 页、部分映射，页面上有真实字形高亮。](docs/images/inkfacet-playground.png)

固定的 **Bridge editions** 视图可切换单/双栏纸面（五页/四页），在新版式上严格恢复引文书签，并缓存 100%/150%/200% 离线 Web HTML：

![并排比较两张独立 InkFacet Viewer 状态截图：公开桥课在 Bridge editions 中单栏纸面为 5 页、双栏为 4 页，引文「把半径记成 r」在两处版式的不同页面位置高亮，而引文范围保持 [126..143]。](docs/images/inkfacet-editions.png)

不发布预编译 `.app`、安装器或二进制。原生 Windows/Linux 阅读器界面、实体移动设备、真实双指缩放，以及除已记录的 macOS Thorium 冒烟之外的阅读系统均未验证。

## 已发布 v0.1.0 与 v0.2.0

| 方面 | 已发布 v0.1.0 源码归档（2026-12-28） | 已发布 v0.2.0 源码归档（2026-12-30） |
| --- | --- | --- |
| Typst 渲染与演示 | `render`、`demo`、PNG 页面、实心路径、原生数学、PNG 图片 | 增加静态 JPEG 输入、有界虚线/点线描边与解析式形状渐变 |
| 受限 Markdown 版式 | `edition` 输出 HTML、单张纸面 PNG、`--book-dir` 与预算 | 增加可选 `--epub` 与 `publication.epub`；旧 Markdown 输出保持逐字节一致 |
| 章节 HTML/JSON | 不存在；没有 `inspect`、`--input-format`、章节模型或章节发射器 | 提供 `inspect`、三载体章节解析、章节 HTML、纸面排版、EPUB 导航、单页与整篇交付 |
| 桌面阅读器 | Typst 课文/弦课预览、固定 Bridge 展示、搜索与选择 | 增加显式 Local 章节 HTML/JSON 与 Markdown 版式、缓存网页字号、显式导出和保存/加载位置 |
| 验证报告 | 移动端 Chromium/WebKit 72 格基线及更早发布证据 | 增加章节 24 格矩阵、EPUBCheck 5.4.0、阅读器 headless RSS/取消测量及 macOS Thorium 3.5.1 冒烟 |
| 版本与产物 | [v0.1.0 发布页](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.1.0)上的源码归档 `inkfacet-0.1.0-20261228-src.tar.gz` 与 `SHA256SUMS.txt` | [v0.2.0 发布页](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0)上的源码归档 [inkfacet-0.2.0-20261230-src.tar.gz](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/inkfacet-0.2.0-20261230-src.tar.gz) 与 [SHA256SUMS.txt](https://github.com/dongyaotalk/inkfacet/releases/download/v0.2.0/SHA256SUMS.txt)；无二进制、安装器或软件仓库包 |

两个版本均为仅源码 Developer Preview。[v0.1.0 归档及校验文件](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.1.0)解压后唯一顶层目录为 `inkfacet-0.1.0/`。不要从这份历史归档推断其支持章节、`inspect`、EPUB、JPEG、虚线/渐变或 Local 阅读器；这些能力已包含在 v0.2.0 中。精确标签提交、验收与归档不可变规则见[发布记录](docs/release.md#v020-published-source-only-developer-preview-2026-12-30)。

## 限制、字体、隐私与发布边界

- **只处理受信本地输入。** Typst 编译与阅读器不是沙箱，也没有执行超时；不要打开不可信文档。章节输入是受限且经校验的配置，不是通用 HTML 解析器；不支持的标记、未知属性、外部 URL 和不安全路径均以类型化错误失败。安全问题请按 [SECURITY.md](SECURITY.md) 私下报告，不要带私人材料公开发 Issue。
- **字体。** 只使用显式提供的静态字体；系统字体发现、字体下载、可变字体、彩色字体、SVG/位图字体和任意字体回退均被拒绝或不支持。内置样例字体是 Noto Serif CJK SC Regular 2.003 的改名子集，遵循 SIL OFL 1.1，见 [THIRD_PARTY.md](THIRD_PARTY.md)、[examples/chapter/OFL.txt](examples/chapter/OFL.txt) 和 [examples/fonts/OFL.txt](examples/fonts/OFL.txt)。HTML 不内嵌字体而回退到浏览器本地字体栈，纸面使用显式字体目录；`cmap` 覆盖只是成员检查，不保证塑形或排版结果。
- **资源与输出。** 图片只接受静态 PNG 或 8 位基线/渐进 JPEG；动画、ICC、SVG 和内嵌 PDF 不支持。HTML 以 data URL 内嵌原始图片字节（包括图片中可能已有的元数据），因此导出的 HTML 应按源文档同样保管。EPUB 与 HTML 会包含原始图片、注释和正文；输出只写入新路径，强制终止或文件系统失败时可能留下部分文件（多文件发布不宣称崩溃原子性）。只有 `manifest.tsv` 是整篇完成标记，缺少它的目录属于未完成输出。
- **浏览器、阅读器与阅读系统边界。** Chromium 与 WebKit 结果来自模拟视口的真实桌面引擎，不是实体 iPhone/Android 测试。桌面阅读器需要带 OpenGL 的图形会话，原生 Windows/Linux 阅读器界面未验证。唯一真实阅读系统冒烟使用 macOS Thorium Reader 3.5.1，只验证一次目录跳转与表图续片；其他阅读器、辅助技术和移动阅读应用未验证。不宣称跨平台性能保证。
- **隐私。** 构建、渲染、检查和测试不上传内容；浏览器验证只从 `127.0.0.1` 提供单个本地 HTML 文件并中止非精确请求。Inspect 只打印结构和有界诊断，不输出完整章节正文，错误消息不回显整篇文档。阅读器位置文件只在显式 Save 时以独占新建写入，并提示摘录和上下文可能含敏感文字。本仓库的示例图和夹具均为原创公开项目材料，不包含私人文档、文件名、路径、截图或对话。
- **发布边界。** v0.2.0 是仅源码 Developer Preview；测试和文档不授权未来发布二进制、标签、Release、软件仓库包或修改保护规则。人工发布门槛与历史证据见[发布检查清单](docs/release.md)。

## 架构与 API 入口

[架构文档](docs/architecture.md)说明页面/场景边界、Typst 导入、CPU 渲染与版式流水线。工作区按职责拆成几个小 crate：

- [scene](crates/scene/src/lib.rs) 拥有几何、绘制顺序、类型化资源槽、目标检查和错误；不含后端、UI 或文档编译器类型。
- [render-cpu](crates/render-cpu/src/lib.rs) 拥有准备后的页面、路径转换、裁剪、静态轮廓、图像采样、光栅像素、PNG 字节、协作式取消与代次守卫阅读会话。
- [import-typst](crates/import-typst/src/lib.rs) 拥有受信本地项目策略、Typst 编译、物理页选择、场景转换、可选页面文本索引与查询。
- [content](crates/content/src/lib.rs) 拥有受限显式 ID 中文 Markdown 与独立的经校验 `ChapterDocument`、公式 AST、纸面 Typst、语义 HTML、章节 HTML/EPUB 发射器、`LayoutMap` 和 `Bookmark` 定位器；不做光栅化、HTML 解析或 EPUB 读取。
- [edition-input](crates/edition-input/src/lib.rs) 是工作区库，负责有界章节 JSON 封套/HTML 输入解码、受限章节 HTML 读取器、受控根静态 PNG/JPEG 快照与预算、显式静态字体 `cmap` 预检和分阶段章节纸面编译；`inspect` 只读使用它，`edition` 用它完成章节交付。
- [cli](crates/cli/src/main.rs) 拥有命令选择、参数、退出码、内置演示、版式资源、只读 `inspect`、可选 EPUB 交付、整篇书籍发布和流式 PNG 输出。

| 目标 | 从这里开始 |
| --- | --- |
| 运行 CLI | `cargo run --locked -- --help`、`--version` 或 `demo target/demo.png`；选项以 `--help` 为准。 |
| 检查或导出章节 | 使用上面的 `inspect` 与 `edition --input-format chapter-html\|chapter-json` 命令；配置见[决策 0022](docs/decisions/0022-chapter-input.md)，夹具说明见 [chapter-html/README.md](examples/edition/chapter-html/README.md)。 |
| 从 Rust 绘制 Typst 页面 | 构造 [PageScene](crates/scene/src/lib.rs)，用 [render](crates/render-cpu/src/lib.rs) 指定倍率和可选区域，或用 [import-typst](crates/import-typst/src/lib.rs) 编译导入。 |
| 平移、缩放与取消 | 通过 [prepare](crates/render-cpu/src/prepare.rs) 准备一次快照；用 [CancelToken 与 Session](crates/render-cpu/src/session.rs) 在分块边界取消并拒绝过期代次。 |
| 读取页面文字 | `Document::page_size_pt`、`Document::page_text` 与[文本查询](crates/import-typst/src/text_query.rs) 提供自有字形簇、搜索和选择四边形；限制见[页面文本决策](docs/decisions/0017-page-text-index.md)。 |
| 保存并恢复位置 | 使用 `LayoutMap::logical_text`、`Bookmark::from_layout_range` 及严格资源/修订解析；行内数学按整体原子名称处理。阅读器的显式保存/加载位置沿用同一经核验投影规则。 |
| 发射纸面、Web 与 EPUB | 使用 `inkfacet-content`：受限 Markdown 的 `emit_typst`/`emit_html`/`emit_epub`，或章节的 `emit_chapter_html`、`emit_chapter_typst` 和 `emit_chapter_epub`；见[章节 Web 测试](crates/content/tests/chapter_web.rs)、[章节纸面决策](docs/decisions/0025-chapter-print.md)与 [EPUB 决策 0019](docs/decisions/0019-epub3-edition.md)。 |
| 运行浏览器或章节验收 | [check-mobile.py](scripts/check-mobile.py) 与 [check-chapter.py](scripts/check-chapter.py) 不进入生产 Cargo 依赖；报告见[移动端验证](docs/mobile-validation.md)和[章节验收](docs/chapter-validation.md)。 |
| 打开可选阅读器 | [examples/viewer/README.md](examples/viewer/README.md) 说明原生与 `--headless` 路径、固定 Bridge 展示、Local 标签页、内存上限以及导出/位置边界。 |

## 性能与验证

这里只引用记录了基线、平台和方法的测量。CPU 暖帧数字测量的是指定机器上重复绘制，不是应用启动时间，也不能证明 InkFacet 普遍比 Typst 快。

[长页测量](docs/decisions/0006-long-page.md)比较 512 行页面的首帧、远距跳转与连续缩放。[真实页面检查](docs/decisions/0011-m0c.md)覆盖五页中文、数学、图片和内存峰值；28 组页面/倍率组合全部精确重组。加入[有界字形缓存](docs/decisions/0012-glyph-cache.md)后，第 4 页 2 倍重复 CPU 绘制中位数为 2.33 ms，同机保留 Typst 页面为 1.48 ms；冷绘制、CLI 耗时和峰值内存取舍保留在两份报告中。

[章节验收](docs/chapter-validation.md)记录 v0.2.0 发布前验收证据：Chromium/WebKit 24 格（444 项断言）、四种纸面栏数/倍率组合、重复资源与 25 节长章节、刚好/超过输入/页数/输出预算、缺续片失败、七个包的 EPUBCheck v5.4.0 结果、阅读器 headless 首帧/暖帧/跳转/缩放耗时、峰值 RSS、受管缓冲与 SIGTERM 取消，以及独立的 macOS Thorium Reader 3.5.1 冒烟。[移动端验证](docs/mobile-validation.md)记录 72 格 Chromium/WebKit 基线（1912 项断言）；[示例图来源](docs/showcase.md)记录每张 README 示例图的制作过程；[发布检查清单](docs/release.md)把 v0.1.0 历史演练与当前验证记录分开保留。

## 路线、贡献、许可与安全

里程碑与工程方向见[路线图](docs/roadmap.md)，候选和发布证据见[发布检查清单](docs/release.md)，另见[v0.2.0 发布说明](docs/release-notes-0.2.0.md)。版本 `0.2.0` 是最新已发布的仅源码 Developer Preview；`main` 后续提交由各自 Git SHA 标识，不是该归档。

### 版本政策

- 稳定版本与标签遵循 SemVer：Cargo 版本 `0.1.0` 对应 Git 标签 `v0.1.0`，`0.2.0` 对应 `v0.2.0`。0.x 期间，不兼容变更使用次版本号，兼容修复使用补丁版本；不承诺 1.0 前完整 API 稳定性。
- 开发快照使用合法 SemVer 预发布版本，例如 `0.2.0-dev.YYYYMMDD.N`，其中 `YYYYMMDD` 是 Asia/Shanghai 构建或快照日期，`N` 是该基础版本和日期从 1 开始的正整数序列号，不带前导零。若另行授权，快照标签可使用 `v0.2.0-dev.YYYYMMDD.N`。已发布版本绝不覆盖或复用；普通提交仍由 Git SHA 标识，不自动改版本或创建日期标签。
- 发布标题使用正式 SemVer 与实际北京时间日期，例如 `InkFacet v0.2.0 · 2026-12-30`。两个已发布版本都是用固定 Rust 工具链与原生链接器从源码构建的仅源码 Developer Preview，不是 API 稳定性承诺。后续发布仍需另行授权。

### 参与开发与可选的 AI 工具

**构建、渲染和测试不需要模型账号。** 若使用编码助手，请在对应客户端配置模型和凭据；仓库提供共享说明和可选的 DeepSeek 启动器。

| 编码工具或模型 | 项目入口 |
| --- | --- |
| OpenAI Codex | [AGENTS.md](AGENTS.md) |
| Claude Code · Claude | [CLAUDE.md](CLAUDE.md) |
| Gemini CLI · Gemini | [GEMINI.md](GEMINI.md) |
| GitHub Copilot · Cursor | [Copilot](.github/copilot-instructions.md) · [Cursor](.cursor/rules/inkfacet.mdc) |
| 通过 Claude Code 使用 DeepSeek | [会话启动器与离线检查](DEEPSEEK.md) |
| 其他客户端或本地模型 | 在会话中提供[同样的说明](AGENTS.md)。 |

Rust 变更按[四项验收准则](WORKFLOW.md#rust-变更验收)审查数据流向、类型边界、能力契约、资源生命周期与故障恢复。

不要把密钥或私人文档放入提示。先阅读[数据边界与任务示例](docs/ai-workflow.md)。从[已认领 Issue](WORKFLOW.md)开始，然后提交一个关联 PR。提交前用 Bash 和 Python 3.10+ 运行检查。

```sh
cargo test --workspace --locked
bash scripts/check.sh
```

### 许可与安全

原创工作按 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可。样例字体使用 SIL OFL 1.1。见[第三方声明](THIRD_PARTY.md)、[安全报告](SECURITY.md)和[发布检查清单](docs/release.md)。