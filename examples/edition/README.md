# InkFacet 版式示例

本目录包含当前主分支的受限 Markdown 版式示例。首次使用建议先看双语首页的[章节工作流](../../README.md#start-with-a-chapter)，或直接阅读[章节 HTML/JSON 夹具说明](chapter-html/README.md)：那里有 `inspect`、章节 HTML、严格 JSON、整篇书籍与 EPUB 的最短命令。v0.1.0 源码归档早于章节输入、`inspect`、EPUB 和下列部分选项；这些功能已包含在[发布的 v0.2.0 源码版](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0)；请用该版本源码或当前主分支构建运行。下面的 Markdown 命令、`--book-dir`、可选 `--epub` 预算和失败边界在 v0.2.0 源码版中均可用，旧 Markdown 输出与 v0.1.0 保持逐字节一致。

## 圆形木板上的弦

半径 5 厘米的木板上，一条弦离圆心 3 厘米。这条弦有多长？[两节短课](chord-note.md)先画出弦的中点，再用勾股定理求得半弦长 4 厘米、弦长 8 厘米。同一目录还提供完整的[《从一段旧拱桥量出半径》受限源](bridge.md)，见下文。

### 从仓库根目录运行

```sh
cargo run --locked -- edition examples/edition/chord-note.md --html target/chord-note.html --png target/chord-note.png --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

首次构建需要下载依赖。两个输出路径都必须是新路径。再次导出时请换用两个文件名。

- 打开 `target/chord-note.html`，第一节可展开测量注释，点击“第二节”可跳到带中文说明的 MathML 根式。网页字号放大到 150%。单独移动 HTML 后仍能看到橙色标记，字体由浏览器所在设备提供。
- 打开 `target/chord-note.png`，左栏是作图步骤，右栏是计算和复核，测量提示在页底。默认 2× 输出 840 × 1190 像素，追加 `--scale 1.25` 得到 525 × 744 像素。
- 在 HTML 中查找“先求半弦长，再求弦长”。两处文字相同，段落 ID 分别为 `p-open` 和 `p-close`，可用来区分两处位置。

## 从一段旧拱桥量出半径

[`bridge.md`](bridge.md) 把仓库原创的[五页 Typst 桥课](../chapter/chapter.typ)完整迁移为受限中文源：六个小节、24 段正文、18 处行内数学和五处独立公式，共 35 个唯一 ID（6 个小节、24 个段落、5 个公式）。行内式保留 `$L$`、`$h$`、`$r-h$`、`$x_i$` 等写法；独立公式覆盖勾股关系、半径连续等式、两个根式相减、弓高误差和带上下限的均方根。源内用 `points(O, M, B)`、`apply(y, x)`、`sum(i, 1, n, ...)` 与显式乘号描述数学结构。原始 `chapter.typ`、`plate.typ`、字体和参考图均未修改，原版参考仍为五页。

从仓库根目录导出双版式（两个输出路径都必须是新路径）：

```sh
cargo run --locked -- edition examples/edition/bridge.md --html target/bridge.html --png target/bridge.png --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

- 单栏纸面实测 5 页，双栏实测 4 页，分页由 Typst 自然产生，没有为凑页删改内容。默认 2× 输出 840 × 1190 像素，追加 `--scale 1.25` 得到 525 × 744 像素。
- 正文、标题与公式替代说明使用 [InkFacet Chapter](../chapter/README.md)，数学使用内置 New Computer Modern Math；夹具全部字符均在给定字体覆盖范围内。
- 网页保留 18 处行内 MathML、5 处块级 MathML 和 5 条可见替代说明；100% 与 150% 字号下 35 个内容 ID 与 6 个自动标题 ID 保持稳定，插入新段后书签仍可恢复。

### 一次导出整篇纸面页

上面的双版式命令只导出一个选定物理页。要一次编译得到整篇页面和 HTML，改用新目录 `--book-dir`：

```sh
cargo run --locked -- edition examples/edition/bridge.md --book-dir target/bridge-book --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

- 新目录 `target/bridge-book/` 中写入 `index.html`、按物理页顺序的 `page-0001.png` 至 `page-0004.png`，以及最后发布的 `manifest.tsv`；清单是整篇完成的标记，记录格式版本 1、页数、`index.html` 字节数，以及每页的文件名、实际宽高、倍率和字节数。
- 双栏 2× 实测 4 页，每页 840 × 1190 像素；改用 `--columns 1 --scale 1.25` 得到 5 页，每页 525 × 744 像素。页面与相同选项的单页命令逐像素一致。
- 目标目录必须尚不存在，重复写入会以退出码 5 失败且目录不变。`--max-pages` 默认 256（允许 1 到 9999），`--max-output-bytes` 默认 268435456 字节（256 MiB）。失败时只撤销本次运行拥有的文件，保留并报告目录中的外部文件。强制退出可能留下缺少清单的未完成目录，请检查后自行移走或删除，再向新目录重跑；多文件发布不保证崩溃原子性。详见[整篇导出设计](../../docs/decisions/0018-complete-edition.md)。
- [`chord-note.md`](chord-note.md) 同样支持 `--book-dir`，因为只有一页，目录中生成 `index.html`、`page-0001.png` 与 `manifest.tsv`。

### 可选 EPUB 与三种交付物

在单页命令中追加 `--epub target/chord-note.epub` 以及必填的 `--epub-id`、`--epub-language` 和 UTC `--epub-modified`（`--epub-title` 可选，默认取首个经校验的节标题），即可从同一次解析与同一组已验证图片写出纸面 PNG、语义 HTML 和 EPUB 3.3：

```sh
cargo run --locked -- edition examples/edition/chord-note.md --html target/triple.html --png target/triple.png --epub target/triple.epub --epub-id urn:inkfacet:example:chord-note --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

- 三个目标都必须是互不相同且不同于输入的新路径；EPUB 目标需以 `.epub` 结尾，父目录必须存在。CLI 在编译前校验标识符、语言、UTC 时间与目标；随后先同步三个临时文件，再按 HTML、PNG、EPUB 顺序硬链接。后续链接失败时仅撤销仍匹配原始句柄的先前输出，被替换或清理失败的文件会保留并在错误中报告；不保证多文件崩溃原子性。
- 同一输入在启用或不启用 `--epub` 时，HTML 与 PNG 均逐字节一致，1.25× 与 2× 纸面输出也保持一致。未指定 `--epub` 时旧命令、退出码与输出不变；单独给出 EPUB 元数据会被拒绝。
- 在 `--book-dir` 模式中，`--epub` 只接受单一相对文件名 `publication.epub`；目录按 `index.html`、页面 PNG、`publication.epub`、`manifest.tsv` 顺序发布。清单在 `index_bytes` 后增加 `epub_file	publication.epub` 与 `epub_bytes	<实际字节数>` 两行，EPUB 大小计入 `--max-output-bytes` 和清单预留，只有 EPUB 写入核实后才发布最终清单：

```sh
cargo run --locked -- edition examples/edition/bridge.md --book-dir target/bridge-book-epub --epub publication.epub --epub-id urn:inkfacet:example:bridge --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z --columns 2 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

`python3 scripts/check-epub.py target/triple.epub` 可用 Python 标准库独立检查 ZIP 结构、XML、OPF、导航、资源闭包与 MathML，`scripts/check.sh` 已对一源三出样例运行同一校验；外部 EPUBCheck 仅作为可选验证，不是默认离线检查的前提。详细边界见[决策 0019](../../docs/decisions/0019-epub3-edition.md)。

## 移动端浏览器验证

两个样例的 HTML 都可在窄屏和大字号下阅读：长独立公式在自身的 `figure.formula` 内横向滚动，不会把整页撑宽；公式图和节引用链接带有显式 `tabindex="0"`，在 WebKit/Safari 默认设置下也能用 Tab 到达并用 Enter 打开注释或跳转。HTML 不嵌入字体，正文回退到设备上的中文衬线字体，数学使用浏览器可用的 MathML 字体，因此在没有 `InkFacet Chapter` 的设备上仍会实际渲染，但字形细节会随字体环境变化。

浏览器检查使用仓库外的独立 Playwright 环境和隔离临时目录，不加入 Cargo 生产依赖，也不上传讲义。完成环境准备后，从仓库根目录运行 `target/mobile-venv/bin/python scripts/check-mobile.py`（`--help` 可查看选项）；它会用真实 CLI 生成两份样例的三档字号，在 Chromium 与 WebKit 中顺序检查 320、375、390、430 CSS 像素宽度，并附桌面、无字体和长公式对照，同时回归 T25 的 `--book-dir` 输出。环境、完整命令、72 格结果、缺字排查和未验证的实机项见[移动端浏览器验证](../../docs/mobile-validation.md)。

## 章节 HTML/JSON 夹具（当前主分支支持）

[`chapter-html/`](chapter-html/README.md) 提供决策 [0022](../../docs/decisions/0022-chapter-input.md) 的原创公开夹具：同一篇七节、二十九段、三题四片表图的短章分别写成 HTML 片段、严格 JSON 封套和只在 Content 字符串内混入物理换行的 `.txt`，以及独立的 `expected.json` 和四张原创表图。当前主分支的 `inkfacet inspect --input-format chapter-html|chapter-json` 与 `inkfacet edition --input-format chapter-html|chapter-json` 已支持这三种载体导出语义 HTML、纸面 PNG、整篇书籍与 EPUB；命令和退出码见[夹具说明](chapter-html/README.md)，跨端证据见[章节验收报告](../../docs/chapter-validation.md)。历史 T32 的“旧 CLI 退出 3”基线保留在夹具说明末尾，仅代表当时状态，不再是当前行为。夹具用 `python3 -m unittest discover -s scripts/tests -p test_chapter_fixture.py` 和 `python3 scripts/check-project.py` 核验；来源、许可、尺寸、字体与摘要见[夹具说明](chapter-html/README.md)。

## 从网页到阅读器的边界

- 纸面图来自真实 CLI 输出，不是 PDF 或整页截图替代排版；Web/EPUB 由同一 `ChapterDocument` 和已验证图片快照生成。
- 示例字体 `InkFacet Chapter` 是 Noto Serif CJK SC Regular 2.003 的有限子集；新文字可能需要自有静态字体。HTML 不内嵌字体，纸面与章节预检只使用显式 `--font-dir`。
- 不提交私人文档、文件名、路径或截图；本目录的夹具、表图和[示例图说明](../../docs/showcase.md)全部来自公开原创素材。不发布二进制、标签或新版本；`docs/release.md` 记录人工发布检查清单。

## 可选阅读器入口

当前主分支的[可选桌面阅读器](../viewer/README.md)在同一可执行文件中提供固定 Bridge editions、Local 章节 HTML/JSON 与受限 Markdown 版式、缓存 Web 字号和显式保存/加载位置；无窗口环境可用 `--headless`。阅读器仍只处理受信本地输入，不提供通用 Markdown 编辑器或不可信文档服务。

## 来源与许可

两篇讲义均为 InkFacet 原创，均可按 [MIT](../../LICENSE-MIT) OR [Apache-2.0](../../LICENSE-APACHE) 许可使用。弦课的[中点标记](mark.png)是项目[原图](../mark.png)的逐字节副本，图中是 12 × 12 像素的透明背景菱形；[像素测试](../../crates/import-typst/tests/import.rs)按到点 (5, 5) 的曼哈顿距离重建标记。弦课的 `chord-note.md`、`mark.png` 以及桥课的 `bridge.md`（SHA-256 `304ee1150fc5a6af69de61f9b940c96bf39a1657195f1e0e51594d8b49091309`）和原始 `chapter.typ`（`d816ea75c2679d8fead35c250ee0709d482fab03cf806bcb8c04fc038cbd76b5`）的 SHA-256 均记录在[夹具清单](../../scripts/check-project.py)中。桥课论述、测量数字与公式含义来自原始 `chapter.typ`；迁移时只把 Typst 数学改写为受限文法（点名序列、显式 `apply`/`sum`、显式乘号，并省去块公式末尾句点），不改写原文事实与自然段顺序。

纸面正文复用 [InkFacet Chapter](../chapter/README.md)，它是 Noto Serif CJK SC Regular 2.003 的改名子集，遵循 [SIL OFL 1.1](../chapter/OFL.txt)。新增文字可能超出子集覆盖范围。公式使用内置的 New Computer Modern Math，许可见[第三方材料](../../THIRD_PARTY.md)。
