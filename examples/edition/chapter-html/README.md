# 章节 HTML/JSON 输入夹具（当前主分支 CLI 交付）

本目录是 [决策 0022](../../../docs/decisions/0022-chapter-input.md) 的公开原创夹具，[已发布的 v0.2.0 源码版](https://github.com/dongyaotalk/inkfacet/releases/tag/v0.2.0)已通过 `inkfacet inspect` 与 `inkfacet edition` 接入三端交付。已发布的 v0.1.0 源码归档是历史版本，没有这些章节载体、`inspect`、`--input-format` 或 EPUB 能力；v0.2.0 CLI 版本为 `0.2.0`（`--version` 打印 `inkfacet 0.2.0`）；发布归档中的候选状态说明是冻结时的历史记录，当前发布事实见[发布记录](../../../docs/release.md#v020-published-source-only-developer-preview-2026-12-30)；请以本目录命令与 `--help` 为准。`--input-format` 接受 `markdown`（默认）、`chapter-html` 与 `chapter-json`；本目录三个载体分别验证严格 HTML、严格 JSON 与仅在 `Data.Data.Content` 内允许裸 LF/CRLF 的兼容 JSON（必须显式 `--allow-content-newlines`）。章节模式要求成对 `--font-dir examples/chapter --body-font "InkFacet Chapter"`；默认图片根为输入文件父目录，也可用 `--assets-dir DIR` 指定受控目录。默认不猜测输入格式，也不在解析失败后自动换通道；参数冲突退出 2，输入/资源/编译/页数/导入错误退出 3，绘制与输出预算退出 4，目标与文件系统发布错误退出 5。输入缺第二片或任何失败都不会创建成品。

## 来源与许可

短章《量一块圆石板上的弦》的全部标题、正文、表题、数字键、路径、表图与独立真值均于 2026-12-29 为本任务从零创作；没有从私人正文、附件、对话或既有课文中裁剪、替换名词或复制结构。正文与表题共 29 段、7 节、3 个表题，文字、键和图像均可按 [MIT](../../../LICENSE-MIT) OR [Apache-2.0](../../../LICENSE-APACHE) 许可再分发。

正文与表题使用的每个可见字符都在仓库公开字体 [InkFacet Chapter](../../chapter/README.md) 的 `cmap` 覆盖范围内；该字体是 Noto Serif CJK SC Regular 2.003 的改名子集，遵循 [SIL OFL 1.1](../../chapter/OFL.txt)。夹具只做字符覆盖校验，没有嵌入或修改字体。

四张表图是纯几何原创栅格，不含第三方素材：

- 背景均为白色 `[255,255,255]`；左上角是 16 × 16 像素角标方块；底边是通栏色带。
- `a.png`、`c.png` 用 Python 标准库 `zlib`/`struct` 直接写成 8 位 RGB、非隔行、filter 0 的静态 PNG（只含 `IHDR`、`IDAT`、`IEND`，无 ICC、动画或文本块）。
- `b1.jpg`、`b2.jpg` 先按同一几何规则生成 PNG 源，再用 ImageMagick 7.1.2-39 Q16-HDRI 执行 `magick INPUT.png -strip -quality 100 -sampling-factor 4:4:4 JPEG:OUTPUT.jpg` 编码为 8 位基线、4:4:4、无 ICC 的静态 JPEG（`-strip` 去除所有配置与元数据；只有 JFIF APP0）。
- JPEG 的有损 YCbCr 舍入会让个别通道与请求值差 1；`expected.json` 记录的是实际解码真值，测试用独立的标准库基线 DC-only 解码器确认每个 8 × 8 块只有 DC 和 AC 结束码（块内平坦），并断言下列采样像素。

| 文件 | 尺寸 | 格式 | 角标像素 | 色带像素 | 其他采样 |
| --- | --- | --- | --- | --- | --- |
| `tables/a.png` | 96 × 64 | 8 位 RGB PNG | `(8,8)` = `[30,142,62]` 绿 | `(48,60)` = `[26,115,232]` 蓝，自 y=52 起 12 px | `(48,20)` 白；`(48,51)` 白 / `(48,52)` 蓝 |
| `tables/b1.jpg` | 128 × 80 | 基线 4:4:4 JPEG | `(8,8)` = `[242,153,0]` 橙 | `(64,76)` = `[179,38,29]` 深红，自 y=64 起 16 px | `(64,40)` 白；`(64,63)` 白 / `(64,64)` 深红 |
| `tables/b2.jpg` | 128 × 96 | 基线 4:4:4 JPEG | `(8,8)` = `[122,31,162]` 紫 | `(64,92)` = `[0,121,106]` 青绿，自 y=80 起 16 px | `(64,48)` 白；`(64,79)` 白 / `(64,80)` 青绿 |
| `tables/c.png` | 80 × 64 | 8 位 RGB PNG | `(8,8)` = `[197,34,31]` 红 | `(40,60)` = `[249,171,0]` 黄，自 y=52 起 12 px | `(40,24)` 白；`(40,51)` 白 / `(40,52)` 黄 |

第二组两片按源码顺序为 `b1.jpg` 后 `b2.jpg`；两者尺寸、角标色、色带色和采样位置都不同，肉眼和像素断言都能判序。

## 三个载体与真值

- `chapter.html`：可独立校验的 HTML 片段，包含 7 个并列的 `<div class="ChapterWrap Content" data-id="…">`，没有 `html/head/body` 外壳；5,245 字节、66 个换行、250 个双引号，无 CR 与反斜杠。
- `chapter.json`：严格 JSON 封套，单行紧凑加末尾 LF，共 5,651 字节；`Code=200`、`Error=null`、`IsMult=false`、`Data.Data.Content` 是上述片段、`Data.Data.CataParaCount=0`（仅为来源元数据，不代表正文没有段落）。Content 原始值 5,561 字节 = 5,245 + 250 个 `\"` + 66 个 `\n`。
- `multiline.txt`：只在 Content 字符串值内混入物理换行，共 5,629 字节；22 个裸 LF、44 个保留的 `\n` 转义和 250 个 `\"`。仓库 `.gitattributes` 的 `* text=auto eol=lf` 会把提交文件中的裸 CRLF 规范化，因此该载体不提交裸 CRLF；测试在内存中构造含裸 CRLF 的变体验证 CRLF 解码为一个 LF，并把裸 LF 改回 `\n` 转义后与 `chapter.json` 逐字节一致。第一个裸 LF 位于字节 177、字符 159、第 1 行第 160 列；严格 `json.loads` 在字符 159 以 `Invalid control character at` 失败。原文 Content 值 5,539 字节 = 5,245 + 250 + 44。
- `expected.json`：与三个载体独立的真值文件，记录封套语义、计数、有序目录/段落/表组、重复句、实体源文本与解码文本、JSON 偏移和换行真值、图像元数据与采样像素、字体路径，以及 T38–T39 的分页与三端预期（题名与首片同栏、第二片可换页、等比不裁切、HTML/EPUB 三层目录、39 锚点、每组一个题名、每片替代名）。它不是由未来解析器生成的。

固定结构真值：层级 `1/2/2/3/3/3/2`，父索引 `null/0/0/2/2/2/0`，段落分布 `1/4/3/6/6/4/5`（29 段），3 个图组（`06`、`024`、`91`）分片 `1/2/1`（4 张图），3 个非空表题与 3 个空 `<h4 …/>` 占位成对（共 6 个 `h4`），7 个节键加 32 个块键共 39 个逻辑锚点。键保留前导零，`07` 与 `7` 是不同段落；重复句 `先记下读数，再复核一次。` 恰出现两次（段落 `026`、`15`）；实体 `&amp;` 与 `&#x5F26;` 各解码一次；行内英文 `chord`、`span`、`check` 与中文标点 `，。、？` 保留。每张图都满足 `src=""` 且 `data-src` 有效；`display`/`placement` 覆盖同时空、仅 `display` 空、仅 `placement` 空、两者都省略四种写法，`anchor` 始终出现且只允许为空。

## 当前重现命令

以下命令都使用全新的输出目录；`target/t40-*` 是项目忽略的临时输出路径。先创建一个新目录（若已存在请换新路径，CLI 会以退出 5 保护已有目标）：

```sh
mkdir -p target/t40-single
cargo run --locked --quiet -- edition examples/edition/chapter-html/chapter.json \
  --input-format chapter-json --html target/t40-single/chapter.html \
  --png target/t40-single/chapter.png --epub target/t40-single/chapter.epub \
  --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN \
  --epub-modified 2026-01-01T00:00:00Z --columns 1 --scale 1.25 --web-scale 1.5 \
  --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py target/t40-single/chapter.epub
```

严格与兼容三载体分别运行，再逐字节比较 HTML、PNG 与 EPUB：

```sh
mkdir -p target/t40-carriers
for pair in "chapter-html chapter.html html" "chapter-json chapter.json json" \
  "chapter-json multiline.txt compat"; do
  set -- $pair
  extra=()
  if [ "$3" = compat ]; then extra=(--allow-content-newlines); fi
  cargo run --locked --quiet -- edition "examples/edition/chapter-html/$2" \
    --input-format "$1" --html "target/t40-carriers/$3.html" \
    --png "target/t40-carriers/$3.png" --epub "target/t40-carriers/$3.epub" \
    --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN \
    --epub-modified 2026-01-01T00:00:00Z --columns 1 --scale 1.25 --web-scale 1.5 \
    --font-dir examples/chapter --body-font "InkFacet Chapter" "${extra[@]}"
done
cmp target/t40-carriers/html.html target/t40-carriers/json.html
cmp target/t40-carriers/json.html target/t40-carriers/compat.html
cmp target/t40-carriers/json.png target/t40-carriers/compat.png
cmp target/t40-carriers/json.epub target/t40-carriers/compat.epub
python3 scripts/check-epub.py target/t40-carriers/compat.epub
```

整篇模式（单栏 1.25× 与双栏 2× 各用一个新目录；默认最终写入 `manifest.tsv`，并把 `publication.epub` 记录在其中）：

```sh
cargo run --locked --quiet -- edition examples/edition/chapter-html/chapter.json \
  --input-format chapter-json --book-dir target/t40-book-c1-s125 \
  --columns 1 --scale 1.25 --epub publication.epub \
  --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN \
  --epub-modified 2026-01-01T00:00:00Z \
  --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py target/t40-book-c1-s125/publication.epub
cargo run --locked --quiet -- edition examples/edition/chapter-html/chapter.json \
  --input-format chapter-json --book-dir target/t40-book-c2-s2 \
  --columns 2 --scale 2 --epub publication.epub \
  --epub-id urn:inkfacet:chapter-demo --epub-language zh-CN \
  --epub-modified 2026-01-01T00:00:00Z \
  --font-dir examples/chapter --body-font "InkFacet Chapter"
python3 scripts/check-epub.py target/t40-book-c2-s2/publication.epub
```

四种错误码的最小复现（均不得留下新成品）：

```sh
# 2：参数冲突（chapter-html 混用仅限 chapter-json 的兼容标志）
cargo run --locked --quiet -- edition examples/edition/chapter-html/chapter.html \
  --input-format chapter-html --allow-content-newlines \
  --font-dir examples/chapter --body-font "InkFacet Chapter" \
  --html target/reject2.html --png target/reject2.png
# 3：严格 JSON 拒绝 Content 裸换行，或缺失第二片 tables/b2.jpg
cargo run --locked --quiet -- edition examples/edition/chapter-html/multiline.txt \
  --input-format chapter-json \
  --font-dir examples/chapter --body-font "InkFacet Chapter" \
  --html target/reject3.html --png target/reject3.png
# 4：输出预算不足
cargo run --locked --quiet -- edition examples/edition/chapter-html/chapter.json \
  --input-format chapter-json --book-dir target/reject4-book --max-output-bytes 1000 \
  --font-dir examples/chapter --body-font "InkFacet Chapter"
# 5：目标已存在（把上一节 t40-book-c2-s2 换成真实存在的目录路径）
cargo run --locked --quiet -- edition examples/edition/chapter-html/chapter.json \
  --input-format chapter-json --book-dir target/t40-book-c2-s2 \
  --font-dir examples/chapter --body-font "InkFacet Chapter"
```

缺第二片时把 `tables/a.png`、`tables/b1.jpg`、`tables/c.png` 复制到新目录并传入 `--assets-dir DIR`，在退出 3 前不会创建单页或整篇目标。

## 双语首页示例图

双语首页（[English](../../../README.md) / [中文](../../../README.zh-CN.md)）的 `docs/images/inkfacet-chapter-print.png` 与 `docs/images/inkfacet-chapter-web.png` 都只使用本目录的 `chapter.json` 与四张原创表图：前者是 `--columns 2`、1.25× 与 2× 两次真实纸面输出的第 2 页右栏裁剪合成（题名「表 2 上下片的复核图」、第一片 `b1.jpg` 与续片 `b2.jpg`），后者是 `--web-scale 1.5` 离线 HTML 在真实 Chromium 390 × 844 CSS px 视口的截屏。两份图不是原始书籍、原生跨页或实体手机；命令、裁剪、几何与摘要见[示例图来源](../../../docs/showcase.md)。首图、题名、续片、非法输入与缺片核验记录在[章节验收报告](../../../docs/chapter-validation.md)。

## T43 跨端验收脚本

[T43 验收脚本](../../../scripts/check-chapter.py) 以本目录为公开基线，不引入生产依赖：确定性模式只用 Python 标准库和已构建的 release CLI，检查三载体逐字节一致、39 锚点、目录父子、归一化正文、表题/分片顺序、内嵌图片字节、EPUB 独立 zip/XML、单双栏 × 1.25×/2× 纸面、重复资源、长章节（25 节/150 锚点）、刚好/超过输入、页数与输出预算、缺失续片 `tables/b2.jpg` 及受保护目标；完整模式另行运行 Chromium/WebKit 24 格浏览器矩阵、EPUBCheck、viewer headless 测量与取消控制。确定性模式已接入 `scripts/check.sh`，无需网络或浏览器；缺可选运行时按缺口退出 2，失败保留含 `repro.txt` 的临时目录。分层的真实证据与未测范围见 [章节验收报告](../../../docs/chapter-validation.md)。

```sh
CLI="$PWD/target/release/inkfacet"
python3 scripts/check-chapter.py --deterministic --cli "$CLI"
target/mobile-venv/bin/python scripts/check-chapter.py --cli "$CLI"
```

旧移动基线另用 `target/mobile-venv/bin/python scripts/check-mobile.py --cli "$CLI"` 复跑，结果分表记录在 [移动布局验收](../../../docs/mobile-validation.md)。浏览器或 EPUBCheck 缺失时不会把模拟或跳过写成真机通过。

## 历史提案基线

T32 提案时（当时 `origin/main` 提交 `bb307967c1163da08b427f14d348017f3bc637ec`，固定工具链 `rustc/cargo 1.100.1`）旧 `inkfacet edition` 只接受 Markdown，把本目录三个载体作为输入执行 `--book-dir` 都会退出 3 且不创建目标目录，错误为 ``document content must start with a `## Title {#id}` section``。T33–T40 已依次完成受限封套、模型、HTML 读取、受控资源、inspect、三个发射器和本章 CLI 交付；以上旧结果仅作为历史基线保留，不再是当前行为。

离线 DOMParser 最小对照（Chromium 161.0.8219.4、WebKit 27.2）证明 `<h4 class="figure tc"/>` 在 HTML5 中不会自闭合：其后的 `<img>` 成为空 `h4` 的子节点，`div.children` 只有 `H4,H4`；写成显式 `<h4 …></h4>` 时 `div.children` 为 `H4,H4,IMG`。因此输入规则按标记边界把空 `h4` 占位结束在自身，后续图片仍归图组所有，不能直接套用浏览器 DOM。

负例所需的缺失资源（删去 `tables/b2.jpg`）和损坏资源（截断 PNG）只在 [脚本测试](../../../scripts/tests/test_chapter_fixture.py)、[交付测试](../../../scripts/tests/test_chapter_delivery.py)、`scripts/check-chapter.py` 与 `scripts/check.sh` 的临时目录里构造，不提交。

## 文件摘要与检查

八个数据文件的 SHA-256 已登记在 [scripts/check-project.py](../../../scripts/check-project.py)：

| 文件 | SHA-256 |
| --- | --- |
| `chapter.html` | `475770f5ba69aade2f5090cbd66d96ed2a986fac4b4163a210d8575c14105e84` |
| `chapter.json` | `5f4048c26711794e49171cff2657fd3db634885a19d3c4aeade432f1e3b17020` |
| `expected.json` | `ae3acaabc42da620cc5c367b9d220dd0fb923e1f0e680117737d24c2aa11acbc` |
| `multiline.txt` | `6c7fa339be49a1f142abff48810e25b7d8890abc2a8ceb0009b6b06b40bc5e0d` |
| `tables/a.png` | `197b70a24aa3f3784d8e230b61dfa819635444138091dfb59455d6ad619b1b84` |
| `tables/b1.jpg` | `88810067d18ba63e9164eddeb2968d663455fac88854ee46d0457aef29471f2c` |
| `tables/b2.jpg` | `6898b1481c384c10ee6564f8dbb38b1eb4f8f5c739e0175df99f7e69713bcf91` |
| `tables/c.png` | `a309c97d34116dd3be1f98411d17253c9067a02e42816e4f11f57d31e1f70dc7` |

在仓库根目录运行：

```sh
python3 -m unittest discover -s scripts/tests -p test_chapter_fixture.py
cargo test --locked -p inkfacet-cli --test chapter
python3 scripts/check-project.py
```

测试使用 Python 标准库与 CLI 集成测试，覆盖字体 `cmap`、三载体解码一致、严格/兼容换行、正文外裸换行拒绝、省略/只允许空值规则、前导零键、重复句与中英文标点、PNG/JPEG 结构与像素判序、缺失续片与损坏资源临时目录、单页与整篇单双栏/双倍率对齐、四种退出码、受保护目标与回滚，以及 `check-project.py` 中的摘要。