# InkFacet · 墨棱

**同一份内容，不止一种版式。**
一个用 Rust 编写的独立开源文档渲染引擎。

[English](README.md) · [架构](docs/architecture.md) · [桌面阅读示例](examples/viewer/README.md) · [展示与来源](docs/showcase.md) · [开发路线](docs/roadmap.md) · [发布检查清单](docs/release.md) · [贡献指南](CONTRIBUTING.md)

[![CI](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml)
[![Dependencies](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml)

> **开发者预览：** 墨棱 `0.1.0` 是首个仅提供源代码的开发者预览。Rust 接口、命令行和输出仍处于实验阶段，API 尚不稳定，以下限制仍然适用。本版本不发布预编译二进制或软件包仓库发行物。

## 真实桌面阅读器

![墨棱桌面阅读器显示五页中文桥课的第 1 页、125% 倍率，Find 输入框填写“半径”，状态栏显示 5 个已扫描页面共 13 处命中、0 / 13、部分映射，页面上显示真实字形高亮。](docs/images/inkfacet-playground.png)

这是[独立桌面阅读示例](examples/viewer/README.md)的 Release 配置构建所显示的真实窗口，不是界面示意图。它正在显示内置原创中文桥课的第 `1 / 5` 页，倍率 `125%`；`Find` 输入了 `半径`，状态栏真实显示 `0 / 13 hits on 5 scanned pages | partial mapping`，页面上对应字形簇以高亮显示。完整窗口、翻页与倍率控件、查找控件以及诊断入口均保留在画面中，未触发任何 Copy 操作。采集条件、哈希与处理方式见 [docs/showcase.md](docs/showcase.md)。

## 墨棱是什么

**墨棱把 Typst 文档的一页画成 PNG，也能为阅读器单独绘制屏幕上可见的部分。** 命令行适合导出插图、页面预览，或从同一份受限 Markdown 同时导出一份语义 HTML 与一张纸面 PNG。Rust 库可以保留排版结果，平移或放大时只重绘需要的区域。

当前实现是一个实验性的文档渲染引擎，而不只是 Typst 转 PNG 的工具：

- **独立 CPU 渲染内核。** 校验场景，按顺序裁剪绘制项，在 CPU 上栅格化静态轮廓、实色路径、有界虚线/点线描边、解析线性/径向形状填充和图片，并支持预准备快照、有界区域重绘、有界字形覆盖率缓存、带代次守卫的阅读会话以及分块边界上的协作式取消。
- **在明确子集内忠实重绘 Typst 页面。** 可信本地 Typst 工程被编译并导入为真实定位文字、原生公式、实色路径、有界虚线/点线描边、解析线性/径向形状填充、变换、裁剪、透明 PNG 和无 ICC 静态 JPEG，然后直接渲染成 PNG，不需要中间 PDF。
- **从一份受限中文源生成三种交付格式。** `inkfacet edition` 默认把一份带显式 ID 的 Markdown，或在显式指定 `--input-format chapter-html|chapter-json` 时把一份已验证的章节 HTML/JSON 解析为共享内容树，并导出纸面 Typst 版（PNG）、可离线阅读的语义 HTML 版（包含 MathML 或内嵌章节插图）以及可选的、复用同一组已校验资源的确定性可重排 EPUB 3.3 包。切换栏数或 Web 字号不会加载另一份源文档。
- **带明确预算的整篇发布。** 单次编译的 `--book-dir` 导出在页数和累计字节限制内写入 HTML 索引、固定宽度页面 PNG、可选的 `publication.epub` 与最后发布的完成清单；输入、资源、像素和工作缓冲区预算在工作扩张前检查。
- **阅读文字交互。** 物理页暴露经过验证的字形簇，支持字面量查找、有界命中跳转、点选与矩形选区、几何诊断，以及内容级书签；书签在纸面版式与 Web 字号变化后仍能恢复，而不会无声跳到相似句子。桌面示例还能把已验证的段落选区显式保存为有界本地阅读位置，并在列切换或重启后经唯一严格解析恢复，歧义、缺证或资源不符时不跳转。

### 把 Typst 页面直接画成 PNG

下面是墨棱从[《圆与弦》源码](examples/chord.typ)直接生成的图片。Typst 负责文字排版和公式布局，墨棱在 CPU 上绘制字形、线条和图片。放大根号时，公式与右侧图形的相对位置保持不变，整个过程无需中间 PDF。

![圆与弦。左侧是中文讲解和弦长公式，右侧用圆、半径和弦说明几何关系。](examples/chord.png)

## 同一份内容，多种版式

一份带显式 ID 的文档只解析一次，纸面版与 Web 版来自同一棵内容树：切换纸面栏数改变的是版式而不是源文件，调整 Web 字号放大的仍是同一份语义文档。

![并排对比墨棱阅读器 Bridge editions 的两个独立窗口状态：单栏纸面版为 5 页、双栏纸面版为 4 页；引文“把半径记成 r”在两种布局中的真实页面位置不同，但引文范围始终保持 [126..143]。](docs/images/inkfacet-editions.png)

桌面示例中的 **Bridge editions** 视图用内置无图[桥课](examples/edition/bridge.md)演示这一点。经验证的纸面版包含六节、35 个作者 ID、18 处行内公式和五处独立公式。`Print: 1 column` 编译为 5 个物理页，`Print: 2 columns` 编译为 4 个物理页。当前引文保持相同文本与范围 `把半径记成 r`（`[126..143]`，节点 `p-triangle`），在新布局上严格恢复，投影后的页面几何从 `(192.0, 494.2)` 移动到 `(241.0, 416.4)`，两种布局下均为两个片段。这张图对照的是两个独立窗口状态，不是原生双预览窗口。

![三个真实 Chromium 390 × 844 CSS 像素视口截图：来自 bridge.md 的离线 HTML 在 100% 与 150% Web 字号下显示中文正文与可读 MathML；右侧为同一 150% 页面中长公式仅在自身容器内横向滚动、整页宽度仍为 390 CSS 像素。](docs/images/inkfacet-mobile-web.png)

便携 Web 版也来自同一份源文档。`Web 100%`、`Web 150%` 与 `Web 200%` 在三份预计算的离线 HTML 版式间切换，不重新编译纸面版式，也不改变源内容。上方真实浏览器截图使用 Chromium `161.0.8219.4` 与 `390 × 844` CSS 像素视口：100% 和 150% Web 字号都展示语义页面与可读 MathML；右栏显示同一条 150% 页面中长公式只在自身 347 像素容器内滚动（内容宽 367 像素），整页仍保持 390 CSS 像素宽。这是浏览器视口模拟，不是移动真机测试；详见[移动端浏览器验证](docs/mobile-validation.md)与[展示图来源](docs/showcase.md)。

## 快速上手

安装 [Rust](https://rustup.rs/) 和系统链接器。[工具链](rust-toolchain.toml)版本已固定，首次构建会下载并编译 Typst 等依赖，示例字体已备好。命令行不依赖窗口工具库。可选桌面阅读器需从源码构建，并要求支持 OpenGL 的图形会话；本仓库不提供也不暗示已有 `.app` 或 DMG。

如需从 v0.1.0 源码发行包构建，请从 [GitHub Release](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.1.0) 下载 `inkfacet-0.1.0-20261228-src.tar.gz` 与 `SHA256SUMS.txt`，用 `sha256sum -c SHA256SUMS.txt`（macOS 可使用 `shasum -a 256 -c SHA256SUMS.txt`）校验归档，解压唯一的 `inkfacet-0.1.0/` 根目录，并在该目录运行下列命令。本版本是仅提供源代码的开发者预览，不发布预编译应用、安装包或软件包仓库发行物。

### 用命令行构建并渲染

```sh
git clone https://github.com/dongyaotalk/inkfacet.git
cd inkfacet
cargo run --locked -- render examples/chord.typ chord.png
cargo run --locked -- render examples/chord.typ chord-4x.png --page 1 --scale 4
```

打开当前目录的两张图片。原页为 400 × 200 pt，默认每点 2 像素，得到上图的 800 × 400 像素。第二条绘制命令输出 1600 × 800 像素。请使用支持硬链接的输出目录，重复运行时换一个文件名，程序会保护已有文件。

#### 换成自己的文档

将 `examples/chord.typ` 换成可信本地工程的入口文件，入口所在目录就是项目根目录。程序编译完整文档，导出指定的一个物理页，不含出血。

| 参数 | 用法和默认值 |
| --- | --- |
| `--page`、`--scale` | 物理页从 1 开始，与印刷页码无关。倍率可用小数，`render` 与 `edition` 默认 2，`demo` 默认 1。 |
| `--font-dir` | 从指定目录加载静态字体。内置中文字体只覆盖示例所需的少量字符，绘制自己的中文文档通常需要提供字体，并在源码中指定字体家族。 |
| `--max-input-bytes`、`--max-resource-bytes` | 工程文件和外加字体默认共 64 MiB（67108864 字节），导入时复制的字体与图片默认共 128 MiB（134217728 字节），参数单位均为字节。 |
| `--max-pixels`、`--max-work-bytes` | 默认 16777216 像素和 128 MiB（134217728 字节）工作缓冲，单个绘制缓冲上限为 64 MiB。编译、解码等内存另计。 |

支持静态轮廓文字、原生公式、实色路径、有界虚线/点线描边、解析线性/径向形状填充、变换、裁剪、透明 PNG 和无 ICC 静态 JPEG。沿坐标轴缩放时，放大采用双线性插值，缩小按面积平均。在 Typst 中可用 `scaling: "pixelated"` 保留像素边缘。当前不搜索系统字体，不下载外部包。不受支持的渐变类型/混色空间、不受支持的虚线模式、彩色或可变字体、SVG 和嵌入 PDF 等会报错。详见[支持范围和错误码](docs/decisions/0008-phase-c.md)。 当前主线支持形状虚线的奇偶间隔、有符号相位、圆形/方形零长点段和端帽/连接样式（见[决策 0020](docs/decisions/0020-dashed-strokes.md)）；无效或过度复杂的几何会在分配目标画布前报错。本项是 v0.1.0 发布后的新增能力。 当前主线另支持相对自身或父容器的连续形状填充，包括线性及已验证的径向几何、sRGB 和有界 Oklab 转换及透明色标；在视口内解析取样，不生成容器纹理。Typst 的锥形、sharp/不连续、已解析专色、文字/描边/背景渐变，以及偏心非零焦半径的径向渐变仍会报错，详见[决策 0021](docs/decisions/0021-shape-gradients.md)。

[五页中文章节](examples/chapter/README.md)展示分式、根式和求和。用 `cargo run --locked -- render examples/chapter/chapter.typ target/lesson.png --font-dir examples/chapter --page 4` 导出第四页。

### 同源导出双版式

`inkfacet edition` 默认从一份带显式 ID 的受限中文 Markdown 生成可重排的语义 HTML 和指定物理页的 PNG，也接受显式 `--input-format chapter-html|chapter-json` 的已验证章节 HTML/JSON。两种输入都可复用同一次解析与同一组已校验图片追加确定性的 EPUB 3.3 包。`--columns 1|2` 选择纸面栏数，`--web-scale` 缩放 Web 字号，`--body-font` 配合 `--font-dir` 指定两版正文字族。页码、倍率、像素和工作缓冲区选项与 `render` 一致。`--input-format markdown` 可显式选择默认输入；章节模式要求成对 `--font-dir DIR --body-font FAMILY`，支持用 `--assets-dir DIR` 指定受控图片根目录（默认输入文件父目录），且 `--allow-content-newlines` 仅适用于 `chapter-json`。章节导出使用一次解析、一组已校验资源快照和一次纸面编译，再交付内嵌图片的独立 HTML、纸面 PNG 与可选章节 EPUB。输入格式从不猜测，解析失败也不会自动换通道；退出码 2 为参数无效或冲突，3 为输入、资源、字体、编译、页数上限或导入失败，4 为渲染或输出预算失败，5 为受保护目标或文件系统失败。

`--html OUTPUT.html` 与 `--png OUTPUT.png` 必填，且必须互不相同、分别以 `.html` 和 `.png` 结尾的新文件；`--columns` 只接受 `1` 或 `2`，所有数值选项必须为正数。`--web-scale` 缩放 Web 字号；当 `--font-dir` 提供对应字体时，`--body-font` 同时覆盖纸面与 Web 的正文字族。追加 `--epub OUTPUT.epub`，并配合 `--epub-id ID`、`--epub-language LANG` 与 `--epub-modified YYYY-MM-DDThh:mm:ssZ` 可请求第三种输出；`--epub-title TITLE` 可选，缺省时使用首个经校验的节标题。EPUB 目标必须是不同于输入与其他输出的新 `.epub` 文件，元数据在编译前校验。未指定 `--epub` 时，命令、退出码与输出保持兼容；没有 `--epub` 却单独给出 EPUB 元数据会被拒绝。

请把 `images/mark.png` 这样的插图放在源文件目录内。CLI 会检查全文引用的每张静态 PNG 或 JPEG，包括所选纸面页以外的插图。软链接、网址、动画和嵌入 ICC 配置的图片会被拒绝。单独移走 HTML 也能离线查看插图。原始图片的元数据会随图片一起嵌入，字体仍需另行提供。JPEG 支持 8 位基线与渐进式，限灰度或三分量 RGB/YCbCr（.jpg/.jpeg）。拒绝 CMYK/YCCK、ICC、多图像与未支持的帧。CLI 按去重路径先核验尺寸与预算再解码；资源预算不等于 Typst 内部或解码器总内存上限。

- Markdown、按路径去重的图片和附加字体共用 `--max-input-bytes`。每个不同图片路径按宽 × 高 × 4 字节累计，总量受 `--max-resource-bytes` 限制。导入所选纸面页时仍按该上限独立检查。
- 完整 HTML 上限为 128 MiB。每次引用同一张图片都要再计入一份完整的 Base64 数据。
- 请在支持硬链接的文件系统上选用两个或三个新路径。CLI 同步每个请求的临时文件，再依次链接 HTML、PNG 与可选 EPUB。若后续链接失败，程序仅在核对输出仍匹配原始打开句柄后删除先前输出，若已被替换或清理失败则保留并报告。并发改写、强制退出或掉电可能留下部分输出；多文件发布不保证崩溃原子性。详见[双文件交付设计](docs/decisions/0015-edition-delivery.md)与 [EPUB 版式设计](docs/decisions/0019-epub3-edition.md)。

#### 一次导出整篇纸面版

给 `edition` 加上 `--book-dir NEWDIR`，可只编译一次就导出整篇物理纸面页与可离线阅读的 HTML。它不能与 `--html`、`--png` 或显式 `--page` 同用；`--columns`、`--web-scale`、`--body-font`、`--font-dir`、`--scale` 与共享预算参数保持原义。`NEWDIR` 必须是不存在的新目录，不能包含 `..` 或以路径分隔符结尾。CLI 只解析并编译源文档一次，随后按物理页顺序导入、绘制并流式编码第 1、2……页，每页处理完即释放。目录中写入 `index.html`（与单页模式生成的 HTML 相同）、固定宽度的 `page-0001.png` 等页面文件，在指定 `--epub publication.epub` 及同一组元数据选项时写入可选的 `publication.epub`，最后发布 `manifest.tsv`。

- `--max-pages N` 限制物理页数，默认 256，允许 1 到 9999；固定四位文件名保证按文件名排序即页序。超出上限会在创建 `NEWDIR` 前以退出码 3 失败。
- `--max-output-bytes N` 限制 `index.html`、全部页面 PNG、可选的 `publication.epub` 与 `manifest.tsv` 的累计字节数，单位为字节，默认 268435456（256 MiB）。写入前先计入清单预留；某页在流式写入中超出上限即停止，并以退出码 4 失败。
- `manifest.tsv` 是 UTF-8、制表符分隔的版本 1 清单，依次包含 `format_version`、`page_count`、`index_file`、`index_bytes`，存在 EPUB 输出时的可选 `epub_file publication.epub` 与 `epub_bytes` 两行，列头 `page`、`file`、`width_px`、`height_px`、`scale`、`bytes`，以及每个物理页一行，记录实际尺寸、倍率与写入字节数。EPUB 在最终清单前写入并核实；清单以不覆盖已有文件的方式最后发布，是整篇完成的标记：缺少合法清单的目录视为未完成。
- 退出码 2 表示参数无效或冲突，3 表示输入、内容、资产、编译、页数限制或导入失败，4 表示渲染或输出字节预算失败，5 表示输出或文件系统失败（包括目标目录、文件或软链接已存在）。失败时只撤销仍匹配本次运行句柄的文件，遇到外部文件会保留并报告，目录仅在为空时删除。强制退出可能留下缺少 `manifest.tsv` 的目录，请视为未完成，检查后自行移走或删除，再向新目录重跑。多文件发布不保证崩溃原子性。详见[整篇导出设计](docs/decisions/0018-complete-edition.md)。

#### 只读检查章节 HTML 或 JSON

`inkfacet inspect INPUT --input-format chapter-html|chapter-json` 是受限章节格式的只读预检。它先输出大纲与结构计数，再检查输入父目录（或 `--assets-dir DIR`）下的全部静态 PNG/JPEG 引用：每个唯一相对路径只读取一次并共享快照，每次 HTML 引用仍分别计入 128 MiB 载荷上限。不安全路径、软链接、大小写冲突、动画、ICC 配置、媒体类型不符与超预算文件都在渲染或发布前被拒绝。缺失或无效资源按组键、片序号与相对路径逐条列出，并附 `diagnostics: total=... missing=... shown=... omitted=...`（最多显示 64 行，总数始终保留），随后以退出码 3 结束且不创建任何输出。`--structure-only` 不打开图片或字体，报告 `assets=unchecked` 与 `fonts=unchecked`。成对提供 `--font-dir DIR --body-font FAMILY` 时，对受控静态字体执行显式 `cmap` 覆盖预检，不启用系统字体回退；这不是排版或塑形证明，缺字会连同所属节点元数据列出，覆盖不足时退出 3。`--allow-content-newlines` 仅适用于 `chapter-json`，参数冲突退出 2。inspect 不联网、不创建文件、不输出章节全文；`--max-input-bytes` 与 `--max-resource-bytes` 沿用 edition 预算。`inkfacet edition` 通过 `--input-format markdown|chapter-html|chapter-json`（默认 `markdown`）使用相同的格式值和已校验快照交付三种载体；见下一节。

```sh
cargo run --locked -- inspect examples/edition/chapter-html/chapter.html --input-format chapter-html --font-dir examples/chapter --body-font "InkFacet Chapter"
```

#### 通过 edition 交付章节 HTML 或 JSON

`inkfacet edition INPUT --input-format chapter-html|chapter-json` 复用共享章节读取器、受控资源快照与字体预检，再以单页模式（`--html OUTPUT.html`、`--png OUTPUT.png` 与可选 `--epub OUTPUT.epub`）或整篇模式（`--book-dir NEWDIR`、可选 `--epub publication.epub` 与最后发布的 `manifest.tsv`）交付同样的三种载体。一次解析、一组已校验资源快照和一次纸面编译服务全部输出；后续缺片会在编译或发布前被拒绝。HTML 内嵌全部插图，单独移走文件仍可阅读。严格 JSON、仅限 Content 的裸换行兼容（`--allow-content-newlines`，仅 chapter-json）与原始 HTML 都是显式载体，从不猜测。章节模式必须成对提供 `--font-dir`/`--body-font`；`--assets-dir DIR` 可替换默认输入父目录图片根；参数或输出路径冲突退出 2，源、资源、字体、编译、页数或导入错误退出 3，绘制或输出预算退出 4，受保护目标或文件系统发布错误退出 5。完整重现命令与错误示例见[章节夹具说明](examples/edition/chapter-html/README.md)。

```sh
cargo run --locked -- edition examples/edition/chapter-html/chapter.json --input-format chapter-json --book-dir target/chapter-book --epub publication.epub --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN --epub-modified 2026-01-01T00:00:00Z --columns 2 --scale 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py target/chapter-book/publication.epub
```

#### 生成可重排的 EPUB 3.3 版式

内容 crate 通过 `emit_epub` 生成确定性的可重排 EPUB 3.3 包，`inkfacet edition --epub OUTPUT.epub` 可直接从 CLI 交付同一个包。它复用同一棵带显式 ID 的文档树、调用方提供的 `EpubMetadata`（标识符、标题、BCP 47 语言和 UTC `dcterms:modified`，不读取系统时钟），以及与另外两种输出共享的、经过校验的静态 PNG/JPEG `EpubResource`。包内第一条记录是内容精确且按 Stored 保存的 `mimetype`，ZIP 时间戳与元数据固定；`package.opf`、`nav.xhtml` 与 `content.xhtml` 使用 XHTML5 和 MathML（行内公式同样声明），保留作者 ID、内部链接、注释与插图替代文本，并通过 `EditionKind::Epub3` 的版式锚点参与书签恢复。内容 crate 还导出面向已验证 `ChapterDocument` 的 `emit_chapter_epub`：它保留单个 spine `content.xhtml`，把父子章节镜像为嵌套的 `nav.xhtml` 目录列表与 `h1`–`h3` 标题，并为每个图片表组输出一个带唯一题名的 figure，其有序分片使用相对 `images/<path>` 链接、按类型声明的 PNG/JPEG 媒体、题名或 `第 N 片` 替代名，重复路径只保留一个归档条目。独立检查器校验嵌套导航深度/顺序/标签、标题级别、唯一 ID/片段、清单闭包、MIME/CRC 与表组分片数量和顺序，同时继续接受旧扁平包。章节 CLI 已通过上文的 `inkfacet edition --input-format chapter-html|chapter-json` 交付；T43 章节验收报告记录了新的外部 EPUBCheck v5.4.0 结果与真实 Thorium 阅读系统冒烟，其他阅读器与设备仍未验证。SVG、远程图片、APNG 和 ICC 配置会被拒绝。不包含 EPUB 阅读器或导入器。详见[决策 0019](docs/decisions/0019-epub3-edition.md)与独立的 [check-epub.py](scripts/check-epub.py) 校验脚本。

```sh
cargo run --locked -p inkfacet-content --example epub -- \
  examples/edition/chord-note.md target/chord-note.epub \
  --identifier urn:inkfacet:example:chord-note \
  --title "弦课：弦的中点与弦长" \
  --language zh-CN \
  --modified 2026-12-28T00:00:00Z
```

CLI 可以从同一次解析同时写出纸面 PNG、Web HTML 与 EPUB；每次运行请换用新的输出文件名：

```sh
cargo run --locked -- edition examples/edition/chord-note.md --html target/triple.html --png target/triple.png --epub target/triple.epub --epub-id urn:inkfacet:example:chord-note --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

在 `--book-dir` 模式中，追加 `--epub publication.epub` 与同一组元数据参数即可在新目录内加入 EPUB；它会在清单发布前校验并记入 `manifest.tsv`。示例与库写入器仍可直接从 Rust 调用，`python3 scripts/check-epub.py target/triple.epub` 可用标准库独立检查该包，且不增加 Cargo 依赖。

#### 公式、行内数学与 ID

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

新目录内包含 `index.html`、`page-0001.png` 至 `page-0004.png` 和最后发布的 `manifest.tsv`；改用 `--columns 1 --scale 1.25` 会写出五页 525 × 744 像素的页面。追加 `--epub publication.epub --epub-id urn:inkfacet:example:bridge --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z` 可在同一目录放入确定性 EPUB 并在清单中记录大小，或者每次运行换用新目录：

```sh
cargo run --locked -- edition examples/edition/bridge.md --book-dir target/bridge-book-epub --epub publication.epub --epub-id urn:inkfacet:example:bridge --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z --columns 2 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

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

#### 跨版式与阅读系统验证章节交付

可选的 [check-chapter.py](scripts/check-chapter.py) 接受 `--cli PATH`，不进入生产依赖。确定性模式检查公开章节夹具的三载体、39 个锚点、目录、正文、表题/分片顺序、内嵌图片、独立 EPUB 结构、单双栏 × 1.25×/2× 四种纸面、重复资源、生成的长章节、刚好/超过输入、页数和输出预算、缺失续片失败及受保护目标；`scripts/check.sh` 会在无网络、无浏览器与无 Java 环境下运行这一模式。完整模式另行增加真实 Chromium/WebKit 24 格（320/375/390/430 CSS 像素 × 100%/150%/200% 网页字号）、断网资源加载、重排、图片像素、键盘与 DOM Range、可用时的外部 EPUBCheck、viewer headless 测量/RSS/取消，以及单独记录的真实 Thorium 阅读系统冒烟；缺少运行时会按缺口退出 2，而不是记为通过。

```sh
CLI="$PWD/target/release/inkfacet"
python3 scripts/check-chapter.py --deterministic --cli "$CLI"
target/mobile-venv/bin/python scripts/check-chapter.py --cli "$CLI"
```

[章节跨端验收报告](docs/chapter-validation.md)将结构、浏览器模拟、桌面 viewer、外部校验器和真实阅读系统证据分层记录，并给出可重演的缺图/超限失败与明确的未验证边界。

### 启动可选的桌面阅读器

[独立 Rust 示例](examples/viewer/README.md)用同一套 CPU 渲染器提供两种模式。第一条命令无需窗口，逐页输出五页课文的十次视口统计。第二条命令在原生 egui 窗口打开课文。翻到第 4 页，试试 125% 和 200%，拖动后在指针处缩放，再切换到“圆与弦”查看图示。Glow 负责呈现像素，CLI 不依赖窗口库。使用 Find 查找文字，按 Back hit / Next hit 跳转；切换 Text 或 Box 可选取已验证字形簇，按 Copy 显式复制。Geometry 仅显示诊断叠层，不提供 OCR。桌面窗口还提供固定的 **Bridge editions** 演示，只读取编译时嵌入的无图桥课：在单栏/双栏两种纸面版式（五页/四页）间切换，用严格范围书签恢复同一引文并查看投影后的真实页面几何，选择 100%/150%/200% 离线 Web 字号，并在明确操作后把预算受控的新 HTML 文件导出、复制本地路径或交给默认浏览器（均不经过 shell）。固定桥课入口仍只接受内置无图夹具；可信本地章节 HTML/JSON 与受限 Markdown（例如带图片和显式静态字体的 `chapter.json`、`chord-note.md`）则通过可选 `desktop` 构建的同一入口及与 CLI 共享的准备库打开。其 **Local** 页签提供真实目录树跳转、复用已检查图片快照的单双栏切换及失败时保留旧布局、不重编纸面的 Web 100/150/200%、带文件身份校验的显式离线 HTML 导出与复制路径/浏览器交接、旧帧/文字索引/选区失效、四类内存上界以及显式中文 UI 字体诊断。**Bridge** 与 **Local** 页签还提供显式的 **Location path**、**Save location** 与 **Load location** 控件，用于保存一个经过核验的单页段落选区；记录为带版本、上限 64 KiB、不保存页面几何的本地 JSON 文件，列切换或重启恢复时必须通过唯一严格解析与精确投影，陈旧、缺失、歧义、资源不符或不支持的选区均报告原因且不跳转。位置文件只留在本地、仅在明确操作时读写，并提示摘录和上下文可能含敏感文字。旧 `.typ` 路径保持不变。

```sh
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml -- --headless
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --release --locked --manifest-path examples/viewer/Cargo.toml --features desktop
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml --features desktop -- --headless examples/edition/chapter-html/chapter.json --input-format chapter-json --font-dir examples/chapter --body-font "InkFacet Chapter"
CARGO_TARGET_DIR="$PWD/target/viewer" cargo run --locked --manifest-path examples/viewer/Cargo.toml --features desktop -- examples/edition/chord-note.md --input-format markdown --font-dir examples/chapter --body-font "InkFacet Chapter"
```

桌面命令需要支持 OpenGL 的图形会话；可选 `desktop` 特性启用 eframe、egui 和 Glow，并启用平台剪贴板功能。[阅读示例说明](examples/viewer/README.md)记录了完整控件、查找与选区限制、有界取消及几何诊断。

## 架构与模块入口

[架构文档](docs/architecture.md)说明页面/场景边界、Typst 导入、CPU 渲染和双版式管线。工作区把职责分散在几个小 crate 中：

- [scene](crates/scene/src/lib.rs) 负责几何、绘制顺序、类型化资源槽、目标检查和错误；不包含后端、界面或文档编译器类型。
- [render-cpu](crates/render-cpu/src/lib.rs) 负责预准备页面、路径转换、裁剪、静态轮廓、图片采样、栅格像素、PNG 字节、协作式取消和带代次守卫的阅读会话；排版与字形塑形留在外部。
- [import-typst](crates/import-typst/src/lib.rs) 负责可信本地工程策略、Typst 编译、物理页选择、场景转换，以及可选的页面文字索引与查询。
- [content](crates/content/src/lib.rs) 负责受限显式 ID 中文内容模型、独立的已验证分级 [ChapterDocument](crates/content/src/chapter.rs) 视图、有界公式 AST、旧 Markdown 纸面 Typst、章节纸面 Typst（`emit_chapter_typst`）、语义 HTML、章节 HTML 与 EPUB 3.3 导出器、`LayoutMap` 数据和 `Bookmark` 定位器；浏览器排版、HTML 解析与 EPUB 阅读不在其中。
- [edition-input](crates/edition-input/src/lib.rs) 是尚未发布的库，用于有界读取章节输入与宿主资源：严格 JSON 信封、仅限 `Data.Data.Content` 内原始 LF/CRLF 的可选兼容模式（规范为 LF，并报告次数与首处区间告警）、显式原始 UTF-8 HTML 片段、通过单次实体解码生成共享 `ChapterDocument` 的受限章节 HTML 词法/语法读取器、共享的 `load_chapter_file`/`AssetLoader` 宿主辅助（受控根下的静态 PNG/JPEG 快照与预算，复用已锁定的 `png 0.18.1`、`skrifa 0.50.0`、`zune-core 0.5.5` 与 `zune-jpeg 0.5.17`）、不启用系统回退的显式静态字体 `cmap` 覆盖预检（`check_font_coverage`），以及分阶段章节纸面编译（`compile_chapter_print`）：校验几何、通过固定版本的 `inkfacet-import-typst` 路径与显式字体目录编译、清理临时工程并附加物理 `PageLocation`。紧凑 `SourceMap` 将解码后的 HTML 字节映射回源字节，类型化错误报告解码 HTML 与原始输入的字节位置而不回显正文。`inkfacet inspect` 只读使用这些辅助；内容 crate 的章节 HTML 发射器通过 `emit_chapter_html` 使用共享模型与已校验快照，章节纸面通过 `emit_chapter_typst` 与共享快照的 `compile_chapter_print_from_snapshots` 使用它们。`inkfacet edition` 提供显式 `--input-format markdown|chapter-html|chapter-json`（默认 `markdown`），并以同一章节管线交付单页与整篇。
- [cli](crates/cli/src/main.rs) 负责命令选择、参数与退出状态、内置演示场景、版式资产、只读章节 `inspect` 预检、可选 EPUB 交付、整篇纸面版管线、流式 PNG 输出和文件发布。

[阅读示例](examples/viewer/README.md)是建立在这些公共 crate 之上的独立可选 Rust 示例，拥有自己的锁文件和 `desktop` 特性，不是渲染器或 CLI 的核心依赖。启用 `desktop` 后还使用共享的 `inkfacet-edition-input` 准备库打开可信本地章节 HTML/JSON 与受限 Markdown，包括已检查图片、字体、纸面布局和缓存的离线 Web 版本。根工作区检查不运行该示例；其 Linux 工作流会构建桌面特性，在不打开原生窗口的情况下检查两种模式，运行本地 chapter-json、chapter-html 与 Markdown 无窗口入口，并监听共享 edition-input 与公开版式夹具路径。

### 按用途选择入口

| 想做什么 | 从这里开始 |
| --- | --- |
| 查看命令说明或手写示例 | 用 `cargo run --locked -- --help` 查看选项，`cargo run --locked -- --version` 查看版本，`cargo run --locked -- demo circle.png` 可绘制[手工定位的样例](examples/README.md)。 |
| 只读检查章节 HTML 或 JSON | 运行 `cargo run --locked -- inspect INPUT --input-format FORMAT`（`chapter-html` 或 `chapter-json`）；它输出结构，在受控根下检查静态 PNG/JPEG 资源，并可成对预检静态字体 `cmap` 覆盖，不创建输出也不联网。 |
| 在 Rust 程序里画一页 | 用 [PageScene](crates/scene/src/lib.rs) 组合已定位的静态字形、路径、裁剪和预乘图片，调用 [render](crates/render-cpu/src/lib.rs)，指定倍率和可选的局部区域。 |
| 平移与缩放 | 先建立[快照](crates/render-cpu/src/prepare.rs)，释放输入，再按需绘制。[视口缓存](crates/render-cpu/tests/prepared.rs)可在同一倍率下复用仍可见的分块。 |
| 取消过时绘制 | 用 [CancelToken 与 Session](crates/render-cpu/src/session.rs) 在分块边界取消，并拒绝旧代次的渲染或提交。预取消请求不发出任何绘制面事件且不改动视口，已完成的同倍率分块在 `Limits` 内保持一致。 |
| 在 Rust 里导入 Typst 整页 | [编译](crates/import-typst/src/lib.rs)可信工程，按从 1 开始的物理页序号调用 [Document::import](crates/import-typst/src/import.rs)。[完整样例](examples/chord.typ)包含原生公式、矢量路径和透明 PNG。`Document::label_positions()` 以纯数据提供 1 起始物理页码和页内左上坐标，供内容锚点附加位置。 |
| 查看物理页文字 | `Document::page_size_pt(n)` 只读页尺寸。`Document::page_text(n)` 返回[独立持有的文字与字形簇](docs/decisions/0017-page-text-index.md)，包含选择带四角、可选墨迹界和标签证据。使用前检查 `coverage()` 和各段连接类型。页内字节范围只适用于该次排版。 |
| 逐字定位与复制 | [页面查询](crates/import-typst/src/text_query.rs)按完整字形簇返回选区和四角。调用 `PageText::search`、`hit_test`、`select_rect` 和 `select_between`。全文查询 `Document::search` 逐页匹配字面量，需检查续查游标和覆盖缺口。单次命中限同一物理页。 |
| 保存范围书签 | 用 `Bookmark::from_range` 和 `resolve_strict` 按稳定 ID、资源和修订恢复书签。标记段落使用 `emit_typst_indexed`，先[核对整段文字](crates/content/tests/text_locations.rs)再绘制高亮。`LayoutMap::logical_text` 与 `Bookmark::from_layout_range` 暴露经验证的布局范围，可选阅读器通过显式本地 **Save location**/**Load location** 控件保存一个已核验段落选区为有界本地 JSON 记录，恢复时要求唯一严格解析与精确投影，不提供 OCR 或外部阅读器同步。行内数学的可访问名称只能整体定位。 |
| 用 `inkfacet-content` 生成纸面、Web 与 EPUB 版式 | 解析带显式 ID 的[受限中文文档](crates/content/src/lib.rs)，块公式与[行内公式](docs/decisions/0016-inline-math.md)都解析为有界 AST 并保留优先级所需的可见括号。以目标专用转义导出纸面 Typst、语义 HTML 或确定性的 [EPUB 3.3 包](docs/decisions/0019-epub3-edition.md)，可通过 `LayoutMap` 附加来自 Typst 导入层的纯数据 `PageLocation` 锚点，再在单双栏、字号、版式和段落插入变化后恢复[书签](crates/content/src/locator.rs)。定位停留在内容层，浏览器排版与 EPUB 阅读仍不属于该 crate。 |
| 验证移动端版式 | 在可选 Playwright 环境中运行 [check-mobile.py](scripts/check-mobile.py)，用 Chromium 和 WebKit 测量 320～430 CSS 像素、100%/150%/200% 网页字号下的版式；见[移动端浏览器验证](docs/mobile-validation.md)。 |
| 在 Rust 中读取章节输入 | 尚未发布的 [inkfacet-edition-input](crates/edition-input/src/lib.rs) 提供 `decode`/`decode_with_limits`、`parse_chapter`/`parse_chapter_with_limits`（支持 `InputFormat::JsonStrict`、`InputFormat::JsonContentNewlines` 和 `InputFormat::HtmlFragment`），以及用于受控根静态 PNG/JPEG 快照、预算和显式静态字体 `cmap` 预检的 `load_chapter_file`、`AssetLoader` 与 `check_font_coverage`。默认限制包括源 64 MiB、解码正文 16 MiB、跨度映射 32 MiB、JSON 深度 32 以及 HTML 深度 16、词法与文本预算；重复键、未知可见元素、不安全标记、有歧义的图像源、软链接、媒体类型不符与超预算资源会被拒绝，类型化错误只报告原因和跨度而不回显输入。`inkfacet inspect` 暴露只读检查；`inkfacet-content` 的 `emit_chapter_html`、`emit_chapter_typst` 与 `emit_chapter_epub` 使用 `ChapterDocument` 与调用方校验的值；`inkfacet edition --input-format chapter-html|chapter-json` 复用这些宿主辅助与一组已校验资源快照交付 HTML、PNG 与 EPUB。 |
| 在 Rust 中建立章节结构模型 | 已验证的 [ChapterDocument](crates/content/src/chapter.rs) 表示 1～3 级章节、父指针、有序段落，以及每组仅一个题注且图像有序的图像表。原始键可逆映射为 `s`/`p`/`t` 十六进制内容 ID；同一 `walk()` 遍历驱动夹具中的 39 个节点（7 节、29 段、3 张图表），`image_references()` 列出表格图像；[章节模型测试](crates/content/tests/chapter_model.rs)覆盖层级、重复键与来源范围校验、续片稳定、布局映射和书签恢复。[章节 HTML 读取测试](crates/edition-input/tests/chapter_html.rs)将三种夹具载体解析到此模型，`inkfacet inspect` 只读报告其结构与受控资源，[章节 Web 测试](crates/content/tests/chapter_web.rs)与[章节交付测试](crates/edition-input/tests/chapter_delivery.rs)覆盖章节 HTML 发射器；`inkfacet edition` 通过章节模式消费此模型；详见[决策 0023](docs/decisions/0023-chapter-model.md)。 |
| 在 Rust 中发射离线章节 HTML | `inkfacet-content` 提供 `emit_chapter_html`，为已验证的 `ChapterDocument` 生成按层级开关的 `section` 地标与嵌套可导航 `nav` 目录，输出 `h1`–`h3`，每组图像表一个 `figure`、位于图片之前的唯一 `figcaption` 及有序 `img`，对文本、属性与路径分别转义；单片替代名为题名，多片追加 ` 第 N 片`，以 `data-source-kind="table"` 与 `aria-description` 保留表格图像来源并声明栅格图不能传达图内单元格（不虚构 ARIA 数据表），使用 `Theme` 驱动样式并约束响应式图片宽度。复用 `HtmlBuffer`、`EmbeddedImage` 与 `LayoutMap::from_chapter`，重复图片每次按完整 Base64 计入 HTML 字节上限，缺图或媒体类型不符时失败，DOM 锚点一一对应，移走文件后仍可离线显示全部图片。见[章节 Web 测试](crates/content/tests/chapter_web.rs)与[章节交付测试](crates/edition-input/tests/chapter_delivery.rs)。 |
| 在 Rust 中排版中文纸面章节 | `inkfacet-content::emit_chapter_typst` 在既有 `420 × 595 pt` 单双栏纸面版上生成两字首行缩进的中文段落、保留原始编号的 `h1`–`h3` 标题、与不可拆首片绑定上置题注且带表格唯一 `ContentId` 标签的 `figure`，以及按顺序流动、无重复题注或标签的不可拆续片块；图片按调用方提供的真实像素几何与 `fit: "contain"` 缩放，缺失/无效几何或缩放后低于 `48 pt × 32 pt` 可读下限时报出表格、片号与路径的类型化错误。`inkfacet-edition-input::compile_chapter_print` 校验快照、预检显式静态字体 `cmap` 覆盖、通过固定版本 Typst 导入器在成功失败均清理的临时工程中编译、拒绝告警，并返回带物理 `PageLocation` 且保留章节锚点的 `CompiledChapterPrint::located_layout()`。见[决策 0025](docs/decisions/0025-chapter-print.md)、[章节纸面测试](crates/content/tests/chapter_print.rs)与[章节纸面交付测试](crates/edition-input/tests/chapter_print.rs)；CLI 章节模式通过共享快照的 `compile_chapter_print_from_snapshots` 路径编译。 |

**只画局部能省多少内存？** 一张 16,384 × 16,384 的 RGBA8 整页需要 1 GiB，而 [512 × 512 的视口](crates/render-cpu/tests/raster.rs)只需 1 MiB 输出缓冲。临时分块、遮罩、源数据与编码另计，详见[实测与限制](docs/decisions/0005-phase-b.md)。

## 性能与验证

这里只引用具有基线、平台和测量方法的既有证据。下方 CPU 暖帧数字测量的是指定机器上的重复绘制耗时，不是应用整体启动时间，也不代表墨棱普遍快于 Typst。

[长页实测](docs/decisions/0006-long-page.md)记录了 512 行页面的首次绘制、远距离跳转和连续缩放。

[实排验证报告](docs/decisions/0011-m0c.md)记录了五页中文课文、公式、图片和内存峰值。28 组页面与倍率组合的分块拼接均与整页一致。加入[有界字形缓存](docs/decisions/0012-glyph-cache.md)后，课文第四页 2 倍重复绘制中位数为 2.33 毫秒，保留 Typst 页面后用官方绘制器重绘为 1.48 毫秒；首次绘制、命令行耗时和内存峰值取舍见两份报告。

[发布检查清单](docs/release.md)记录了 v0.1 开发者候选版干净树演练、R01 验收证据、Linux/macOS/Reference 结果及 v0.1.0 源码发行记录。[移动端浏览器验证](docs/mobile-validation.md)记录了真实 Chromium 与 WebKit 的测量和模拟边界；[展示图来源](docs/showcase.md)记录了 README 展示图的制作过程。

## 当前能力与限制

- 可信 Typst 工程支持静态轮廓文字、原生公式、实色路径、有界虚线/点线描边、解析线性/径向形状填充、变换、裁剪、透明 PNG 和无 ICC 静态 JPEG；受限中文源支持带显式 ID 的节、段落、注释、受控相对 PNG/JPEG 插图、行内/独立公式 AST 及文内节引用。系统字体与远程包已禁用。不受支持的渐变类型/混色空间、不受支持的虚线模式、彩色或可变字体、SVG 和嵌入 PDF 会报错，详见[支持范围和错误码](docs/decisions/0008-phase-c.md)。
- 桌面阅读器是诊断式阅读示例和可选集成，不是通用编辑器或 WebView。固定 **Bridge editions** 演示只接受内置无图桥课夹具；可信本地章节 HTML/JSON 与受限 Markdown（如 `chord-note.md`）通过共享准备库显式打开，要求成对静态字体和已检查资源。阅读器自身不解析 HTML，也不应打开不受信任的文件。
- 当前不支持 PDF 或 EPUB 导入、通用 LaTeX 导入、GPU 绘制、库内通用浏览器排版引擎、可变字体和彩色字形。EPUB 输出仅接受受控静态 PNG 或受支持的 JPEG 资源；CLI 多文件发布不保证崩溃原子性，Rust 接口仍处于实验阶段。
- 当前主线包含尚未发布的 `inkfacet-edition-input` 库，用于有界读取章节 JSON 信封与原始 HTML 片段输入及其受限章节 HTML 读取器、受控根资源与字体宿主辅助，`inkfacet-content` 中的共享 `ChapterDocument` 模型、其离线章节 HTML 发射器（`emit_chapter_html`，支持嵌套目录、单题注分片图像表、内嵌已校验图片与 `LayoutMap` 锚点）、章节纸面排版路径（`emit_chapter_typst` 与共享快照的 `compile_chapter_print_from_snapshots`，保留原始编号标题、绑定表题、安全续片分页、显式几何错误与已附加位置的 `LayoutMap` 锚点）以及章节 EPUB 发射器（`emit_chapter_epub`）；`inkfacet inspect` 与 `inkfacet edition --input-format chapter-html|chapter-json` 使用这些章节辅助交付单页与整篇。
- 编译和阅读器都面向可信本地输入：Typst 编译没有沙箱或硬内存上限，阅读器不应打开不受信任的文件。墨棱不是未受信文档服务。
- 浏览器验证运行的是真实 Chromium 和 WebKit 引擎，在窄屏与多个 Web 字号下进行视口模拟，不代表已在真实 iPhone 或 Android 设备上验证；见[移动端浏览器验证](docs/mobile-validation.md)。

## 路线、贡献、许可与安全

里程碑与工程方向见[开发路线](docs/roadmap.md)，候选版证据与发行记录见[发布检查清单](docs/release.md)。版本 `0.1.0` 是首个仅提供源代码的开发者预览；不发布二进制或软件包仓库发行物。

### 版本政策

- 稳定发行版本与标签遵守 SemVer：Cargo 版本 `0.1.0` 对应 Git 标签 `v0.1.0`。在 0.x 阶段，不兼容变更通过次版本表达，兼容缺陷修复通过补丁版本表达；不承诺 1.0 前完整 API 稳定。
- 开发快照使用合法 SemVer prerelease，例如 `0.2.0-dev.YYYYMMDD.N`，其中 `YYYYMMDD` 为北京时间（Asia/Shanghai）构建或快照日期，`N` 为同一基础版本、同一天内从 1 起递增的正整数，数值标识符不得添加前导零。快照标签若今后获得独立授权，可为 `v0.2.0-dev.YYYYMMDD.N`。已发行版本不得覆盖或重复使用；普通提交继续以 Git SHA 定位，不自动修改版本，也不自动创建日期标签。
- Release 标题使用正式 SemVer 与实际北京时间发行日期，例如 `InkFacet v0.1.0 · 2026-12-28`。v0.1.0 是仅提供源代码的开发者预览，需使用固定 Rust 工具链和系统链接器从源码构建；它不构成 API 稳定承诺。

### 参与开发与可选的 AI 工具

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

### 许可与安全

原创代码和文档可选用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)。[示例字体](examples/fonts/README.md)遵循 SIL OFL 1.1。另见[第三方材料](THIRD_PARTY.md)、[安全报告](SECURITY.md)与[发布检查清单](docs/release.md)。