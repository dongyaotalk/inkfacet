# 章节 HTML 输入提案夹具（尚未支持）

本目录是 [决策 0022](../../../docs/decisions/0022-chapter-input.md) 的提案夹具，不是已经开放的输入格式。当前 `inkfacet edition` 仍只接受显式 ID 的 Markdown；用旧 CLI 把这里的 `chapter.html`、`chapter.json` 或 `multiline.txt` 作为输入执行 `edition … --book-dir NEWDIR`，退出码为 3，且不会创建 `NEWDIR`。在 T33–T40 实现并更新公开说明前，根目录 README 和 CLI `--help` 不会宣称支持新格式。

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

## 基线证据与离线对照

当前基线（`origin/main` 提交 `bb307967c1163da08b427f14d348017f3bc637ec`，固定工具链 `rustc/cargo 1.100.1`）：

```sh
cargo run --locked --quiet -- edition examples/edition/chapter-html/chapter.html --book-dir target/chapter-html/out-html
cargo run --locked --quiet -- edition examples/edition/chapter-html/chapter.json --book-dir target/chapter-html/out-json
```

两者都以退出码 3 失败且不创建目标目录，错误均为 ``document content must start with a `## Title {#id}` section``（`chapter.html` 的字节范围为 `0..46`，`chapter.json` 为 `0..5650`）。`multiline.txt` 同样退出 3（`0..177`）。这是旧 CLI 的现状记录，不会被测试固定为永久负例。

离线 DOMParser 最小对照（Chromium 161.0.8219.4、WebKit 27.2）证明 `<h4 class="figure tc"/>` 在 HTML5 中不会自闭合：其后的 `<img>` 成为空 `h4` 的子节点，`div.children` 只有 `H4,H4`；写成显式 `<h4 …></h4>` 时 `div.children` 为 `H4,H4,IMG`。因此输入规则按标记边界把空 `h4` 占位结束在自身，后续图片仍归图组所有，不能直接套用浏览器 DOM。

负例所需的缺失资源（删去 `tables/b2.jpg`）和损坏资源（截断 PNG）只在 [脚本测试](../../../scripts/tests/test_chapter_fixture.py) 的临时目录里构造，不提交。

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
python3 scripts/check-project.py
```

测试使用 Python 标准库，覆盖字体 `cmap`、三载体解码一致、严格/兼容换行、正文外裸换行拒绝、省略/只允许空值规则、前导零键、重复句与中英文标点、PNG/JPEG 结构与像素判序、缺失续片与损坏资源临时目录，以及 `check-project.py` 中的摘要。