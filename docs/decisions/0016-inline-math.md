# 0016 · 受限行内数学与完整桥课公式文法

**Status** · Accepted for M1

## Problem and constraints

受限中文内容模型最初只允许段落与注释包含文本和节引用（`Inline::Text` 与 `Inline::Reference`）；独立的块公式无法保留原文的阅读顺序，例如“把弦长记成 $L$，把弓高记成 $h$。”以及注释里的 `$x_i$`、`$r-h$` 会被拆成多个块，段落与注释的显式 ID、换行和脚注位置都会随之改变。仓库中的原创《从一段旧拱桥量出半径》（`examples/chapter/chapter.typ`）有六个小节、24 段正文、18 处行内数学和五处独立公式；只支持块公式或最初的标量文法既无法保留它的阅读流，也无法生成其中完整的受控函数应用、连续等式、带上下限求和和点名序列。

T22 以这份原创课文作为真实验收材料，要求：

- 把原文的论述、测量数字、六个小节、18 处行内数学和五处独立公式完整迁移到可再分发的受限 Markdown 源，不修改原始 `chapter.typ`、`plate.typ`、字体或参考图。
- 只为样本实际需要的有界结构扩展类型化数学文法，拒绝未知、错误参数、未绑定索引或混合关系，不把任意函数、LaTeX、Typst 标记或作者原始公式直接拼入目标输出。
- 用同一份 AST 生成原生 Typst 数学和可访问的结构化 MathML，并保留段落、注释与块公式的显式 ID、逻辑文本书签和 Web 100%/150% 字号不变性。
- 在单栏和双栏纸面、1.25×/2× 绘制倍率下逐页核对数学字体、中文字体覆盖、分页、基线与列间溢出，并记录原始五页参考和新夹具的实际分页。

## Alternatives and evidence

- **只支持块公式或把段落拆块**：块级 `$$ ... $$` 已有独立显式 ID 与可访问替代文本，但把 `$L$`、`$h$` 拆成块会打断句子、改变段落 ID 和翻页，也无法自然放入注释脚注。因此保留块公式路径，行内数学归入 `Inline::Math`。
- **把行内公式保存为纯文本或直接输出原文**：直接拼接作者输入会让 `$`、`#`、`<`、引号等进入目标数学语法或 HTML，无法保证转义边界；纯文本则丢失数学排版、MathML 结构和可访问名称。解析阶段统一生成 owned `FormulaExpr` AST，两个导出器只遍历该 AST，与 [0013](0013-m1-editions.md) 的块公式边界一致。
- **给每个行内变量分配全局 ID**：这会把 `L`、`h`、`x_i` 等局部符号塞进全局 `ContentId` 空间，迫使作者为每个符号命名，也会改变原有段落/注释 ID 的结构。采用段内 `Inline::Math` 与逻辑文本范围，段落与注释仍只有一个显式 ID；书签仍可在该节点内定位。
- **仅靠规范化源码或仅靠朗读文本作为可访问名称**：只用源码会让复杂式对屏幕阅读器不友好；全部朗读又会把简单 `x_i` 变得冗长。实现区分两类：简单叶/脚本使用规范化受限表达式，复杂式使用 AST 派生的中文读法。
- **把任意函数、任意求和或任意关系转发为目标语法**：原课文的公式只需要少量明确结构。新增显式的 `apply(y, x)`、`sum(i, 1, n, body)`、`points(O, M, B)` 与同类关系链，保留白名单解析、参数检查和预算；未知函数、混合关系、错误参数个数、非法或未绑定索引统一拒绝。隐式乘法按规范改写为显式 `*`，原始作者源码不进入目标数学标记。
- **双栏中缩小或栅格化长公式**：把整条长等式缩小会改变正文与公式的相对字号，栅格化则失去原生 Typst 数学与 MathML 结构。双栏中在关系链的同类关系处换行，并对按无依赖字形宽度估算超过 12 em 预算的顶层关系在关系符后换行；单栏保持单行。实际分页由 Typst 自然决定，不为了页数删改内容。

## Decision and consequences

### 行内数学、定界与可访问名称

[`lib.rs`](../../crates/content/src/lib.rs) 公开 `Inline::Math { source, alt, expr, span }`：

- `source` 是去掉首尾空白后的受限表达式源码，长度按字节计入既有 16 KiB 上限；
- `expr` 是解析得到的 owned `FormulaExpr`，与块公式共用 [`formula.rs`](../../crates/content/src/formula.rs) 的文法和预算；
- `span` 是原始 Markdown 中从开 `$` 到闭 `$` 的精确 UTF-8 字节区间；
- `alt` 是解析器由 AST 生成的可访问名称；公开构造文档的调用方也可显式提供非空替代文本，由导出前校验检查。

段落与注释中的行内数学使用未转义的单美元 `$...$`。规则按源码顺序执行：

1. **引用优先。** `[label](#section-id)` 先于 `$` 识别，因此标签内的 `$`（例如 `[价格 $5$](#sec)`）只是引用标签文本，不触发行内数学；链接目标和原有正文继续按既有规则校验。
2. **转义美元。** 反斜杠紧跟 `$`（`\$`）表示字面 `$`，不开始数学。解码后的 `Text` 保存单个 `$`，其 `span` 仍覆盖原始源码中的 `\$`（因此切片可能比解码文本多一个反斜杠字节）。公式内部不使用 `\$` 转义；受限表达式只接受 ASCII 文法和白名单符号。
3. **单美元定界。** 未转义的单个 `$` 与后续未转义 `$` 之间的内容裁剪首尾空白后交给受限公式解析器；`$L$`、`$ x_i $` 都合法，后者 `source = "x_i"`。同一段落可有任意多个行内数学，每个表达式独立受同一组公式预算限制。
4. **双美元只作块。** 行首的 `$$ ... $$` 是既有的独立块公式。在段落或注释里遇到 `$$` 返回 `Syntax`，包括 `$$x$$` 和单独的 `$$`，不会把 `$` 当作空公式或静默降级为文本。
5. **非法与未闭合。** 空公式 `$ $`、语法错误和闭合 `$` 后紧跟 ASCII 数字的非金额表达式（如 `$x$2`）返回 `InvalidFormula`；单个非金额 `$` 找不到闭合返回 `Syntax`，提示缺少闭合 `$`。
6. **普通金额保留为文本。** 若开 `$` 后是 ASCII 数字，随后只含数字、`,`、`.`，且后面不是字母数字、`_` 或 `\`，同行可选空白后也不是公式运算符，则视为金额形态。没有闭合 `$`、内部不是合法受限表达式，或闭合 `$` 后紧跟数字时，若金额形态成立就保留为普通 `Text` 而不报错。例如 `$5 与 $10 元`、`$1,000.50 元` 都保留原文；`$5$` 视为数字公式，`$5 + $` 返回 `InvalidFormula`。这一规则让中文金额文本无需额外转义就能继续使用。

`accessible_name()` 在 [`formula.rs`](../../crates/content/src/formula.rs) 中按 AST 生成：

- **简单行内式**（数字、标识符，或基与上下标都为数字/标识符且至少有一个槽的脚本）使用规范化受限表达式；上下标顺序规范化为先 `_` 后 `^`，例如 `x_i`、`x_i^2`。
- **复杂式**使用明确的中文读法：一元 `正/负`，二元 `加/减/乘/除以/等于/小于/大于/小于等于/大于等于`，根号 `根号下 …`，分式 `分数，分子为 …，分母为 …`，函数 `… 作用于 …`，上下标读作 `… 下标 …` 或 `… 的 … 次方`，关系链逐个读作 `等于/小于/…`，求和读作 `从 … 等于 … 到 … 对 … 求和`，点名序列读作 `点 O、点 M、点 B`。例如 `r-h` 的名称是 `r 减 h`，`0 < e < h` 是 `0 小于 e 小于 h`。

### T22 扩展的受限数学文法

在 0013 的数字、ASCII 标识符、一元/二元标量运算、单个模板函数、根式、分式和上下标之外，[`formula.rs`](../../crates/content/src/formula.rs) 只新增以下受控结构：

| 结构 | 受限写法 | 语义与校验 | Typst | MathML |
| --- | --- | --- | --- | --- |
| 同类关系链 `RelationChain` | `a = b = c`、`0 < e < h`、`a <= b <= c` | 至少两个关系；所有关系必须是同一个关系符；混合关系（如 `0 < e = h`）拒绝。长度为 1 的关系仍为普通 `Binary`。 | 单栏 `a = b = c`；双栏块公式在关系符处用 `&` 对齐并换行 | 按顺序输出项与关系 `<mo>` |
| 显式函数应用 `Apply` | `apply(y, x)`、`apply(r, h + e)` | 函数名必须是一个 ASCII 字母；只接受一个参数表达式。 | `y(x)` | `<mrow><mi>y</mi><mo>(</mo>…<mo>)</mo></mrow>` |
| 有界求和 `Sum` | `sum(i, 1, n, body)` | 索引必须是一个 ASCII 字母，必须出现在体中，且不得出现在上下界；上下界和体都是受限表达式。 | `sum_(i=1)^n body`，必要时给复合体加括号 | `<munderover><mo>∑</mo><mrow><mi>i</mi><mo>=</mo>…</mrow>…</munderover>` 后接体 |
| 点名序列 `Points` | `points(O, M, B)` | 2 至 16 个单字母大写 ASCII 点名；空序列、单点、小写或多字母拒绝。 | `O M B` | `<mrow><mi>O</mi><mi>M</mi><mi>B</mi></mrow>` |

乘法必须在源中显式写作 `*`（例如原 Typst 的 `2h`、`8h`、`L^2 e` 迁移为 `2 * h`、`8 * h`、`L^2 * e`）；除法继续渲染为结构分式。`apply`、`sum`、`points` 只接受上述参数形式，未知函数名、错误参数个数、空表达式、尾随符号、重复脚本和未闭合调用统一返回 `InvalidFormula`。解析器和公开 AST 校验都检查这些条件；公开构造的树还必须在 `Document::validate` 与两个导出器前重新经过节点数（1,024）、高度（32）、源字节数（16 KiB）和 `MAX_POINT_LABELS`（16）检查。

### 两版输出、双栏换行与逻辑定位

[`typst_emit.rs`](../../crates/content/src/typst_emit.rs) 对行内数学输出无内部空格的 `$math$`，避免 Typst 将 `$ x $` 解释为块级公式；块公式继续使用 `$ ... $` 的块级空格。所有公式都只由 AST 递归构造，作者原始 `source` 不会进入 Typst 数学标记。单栏块公式保持单行排版（关系链不强制换行）；双栏块公式在关系链的每个关系处换行并用 `&` 对齐，且对估算宽度超过 `TWO_COLUMN_WIDTH_BUDGET_EM = 12.0` em 的顶层关系在关系符后换行。该估算由 `formula_width_em` 按 AST 递归计算，不引入字体依赖；12 em 预算为 12 pt 正文下约 13.9 em 的双栏栏宽保留字形边距与运算符间距。此规则只处理顶层关系和关系链，不会把单个超宽项进一步拆开。

[`html_emit.rs`](../../crates/content/src/html_emit.rs) 输出 `<math display="inline" aria-label="安全转义后的可访问名称">` 或块级 `<math display="block">`，MathML 完全由 AST 递归生成（`mrow`、`mi`、`mn`、`mo`、`msub`、`msup`、`msubsup`、`mfrac`、`msqrt`、`munderover` 等），不输出原始 `$...$`、`apply(...)`、`sum(...)`、`points(...)`、`frac(...)` 或 `<code>`。`aria-label` 按 HTML 属性规则转义 `& < > " '`；块公式下方保留可见 `.formula-alt`，行内公式 CSS 使用 `Theme::formula_family`、`font-size: 1em` 与正文颜色。

[`locator.rs`](../../crates/content/src/locator.rs) 的 `inline_text` 按顺序把 `Inline::Text::text`、`Inline::Reference::label` 与 `Inline::Math::alt` 拼接为该节点的逻辑文本。因此“把弦长记成 $L$，把弓高记成 $h$。”的投影是 `把弦长记成 L，把弓高记成 h。`，`points(O, M, B)` 投影为 `点 O、点 M、点 B`，重复的 `$h$` 保留两次 `h`。书签仍只保存节点显式 ID、节点内 UTF-8 字节范围和有限上下文；`Bookmark::from_document` / `resolve` 在单栏、双栏、Web 100%/150% 字号及开头插入新段后都按同一逻辑文本解析。行内数学没有独立全局 ID，删除整个段落时仍沿用既有的上下文消歧或 `Ambiguous` 规则。

### 完整桥课夹具与其分页

[`examples/edition/bridge.md`](../../examples/edition/bridge.md) 是仓库原创《从一段旧拱桥量出半径》的可再分发受限源版本，采用与仓库其余原创材料相同的 MIT OR Apache-2.0 许可；它不修改原始 [`examples/chapter/chapter.typ`](../../examples/chapter/chapter.typ)、`plate.typ`、字体或参考图。原文六个小节、24 段正文、18 处行内数学和五处独立公式的论述、测量数字与自然段顺序保持不变，新增显式稳定 ID 共 35 个（6 个小节、24 个段落、5 个公式；所有 ID 全篇唯一）。迁移规则为：原 `$O M B$` 改写为 `$points(O, M, B)$`；原 `y(x)`、`r(h+e)` 改写为 `apply(y, x)`、`apply(r, h + e)`；原 `sum_(i=1)^n` 改写为 `sum(i, 1, n, ...)`；隐式乘法补上 `*`；原块公式末尾句点作为公式外标点省略，不进入受限表达式。五处公式 ID 为 `eq-pythagoras`、`eq-radius-forms`、`eq-height`、`eq-error` 和 `eq-rmse`；所有公式都有非空中文替代说明，简单行内符号使用规范化名称（如 `r-h` → `r 减 h`），点名和关系链使用可读中文说明（如 `点 O、点 M、点 B`、`0 小于 e 小于 h`）。

原始 `chapter.typ` 保持五页，其 SHA-256 为 `d816ea75c2679d8fead35c250ee0709d482fab03cf806bcb8c04fc038cbd76b5`，已与 `plate.typ`、`InkFacetChapter.otf`、`OFL.txt` 等一起登记在 [`scripts/check-project.py`](../../scripts/check-project.py)。新夹具 `bridge.md` 的 SHA-256 为 `304ee1150fc5a6af69de61f9b940c96bf39a1657195f1e0e51594d8b49091309`，同样登记在夹具清单中。实际分页由 Typst 自然产生，没有为了凑页删改内容：

| 版本 | 物理页数 | 分页概况 |
| --- | --- | --- |
| 原始 `examples/chapter/chapter.typ` | 5 | 原始五页参考，未修改 |
| `bridge.md` 单栏纸面 | 5 | 第 1 页到 `p-triangle`；第 2 页从 `eq-pythagoras` 到 `eq-height`；第 3 页从 `p-heights` 到 `p-range`；第 4 页从 `sec-readings` 到 `p-next-day`；第 5 页为 `p-limit`、`p-record`、`p-exercise`（仅正文字体） |
| `bridge.md` 双栏纸面 | 4 | 第 1 页到 `eq-pythagoras`；第 2 页从 `p-simplify` 到 `p-left`；第 3 页从 `sec-short` 到 `p-rmse`；第 4 页从 `eq-rmse` 到 `p-exercise` |

两版纸面都能完整绘制六个小节和 35 个内容锚点。正文、标题和替代说明使用 `InkFacetChapter-Regular`，数学使用 `NewCMMath-Regular`；`bridge.md` 中全部非 ASCII 字符都在给定字体的 cmap 覆盖范围内，导入时没有缺字。单栏第 5 页只有正文，不泄漏数学字体；其余页面同时使用两种字体。1.25× 输出为 525 × 744，2× 输出为 840 × 1190；逐页检查页面安全框、双栏 204–216 pt 列间空隙、数学基线、上下标偏移、五处公式的墨迹和关键分页锚点。Web 输出在 100% 与 150% 字号下保持 35 个内容 ID 加 6 个自动标题 ID（共 41 个 `id`）、18 个行内 `<math display="inline">`、5 个块级 `<math display="block">` 与 5 个 `.formula-alt`，并且没有 `<img>`、`<svg>`、data URI 或原始受限函数名泄漏。

### 校验、测试与预算

解析器在生成 `Inline::Math` 前调用 `parse_formula`，因此行内数学与块公式共享同一套 ASCII 文法、节点数、高度和源长度限制；超限或语法错误统一返回 `InvalidFormula`，不会截断或部分接受。公开构造的 `Document` 仍可绕过解析器，`Document::validate` 与两个导出器在输出前重新检查每个 `Inline::Math` 和 `Formula`：`alt.trim()` 为空返回 `MissingFormulaAlt`，`source.trim()` 为空、`source.len() > MAX_FORMULA_BYTES` 或 `expr.validate()` 失败返回 `InvalidFormula`；行内数学计为非空块内容。所有公开 AST 测试与 T17 块公式校验共用 `reject_both` 路径，确认打印/HTML 两个导出器返回相同的 `EditionError::InvalidDocument`。

当前测试结果：

- [`crates/content/tests/parse.rs`](../../crates/content/tests/parse.rs)（21 个用例通过）覆盖 T21 的行内定界、转义、金额、注释、重复表达式和预算边界，以及 T22 的关系链、`apply`、`sum`、`points`、错误参数、未知函数、混合关系、非法/未绑定索引、重复脚本和 `MAX_POINT_LABELS`/节点/深度预算负例。
- [`crates/content/tests/editions.rs`](../../crates/content/tests/editions.rs)（25 个用例通过）覆盖两版输出、HTML 结构与属性转义、100%/150% Web 字号、T21 行内专项，以及 T22 的 `extended_math_structures_emit_native_typst_and_accessible_mathml` 和公开 AST 非法树拒绝。
- [`crates/content/tests/bridge.rs`](../../crates/content/tests/bridge.rs)（7 个用例通过）读取真实 `bridge.md`，核对六节、24 段、18 处行内与 5 处块公式、唯一 ID、精确源区间、AST 结构和数值语义（`L = 96`、`h = 16` 得 `r = 80`；`x = 30` 时 `y ≈ 10.162 cm`；误差与均方根式），并验证原始参考五页、单双栏全页渲染与字体、1.25×/2× 页面和公式墨迹、Web 100%/150% 稳定 ID 与插段后的书签。
- `python3 scripts/check-project.py` 校验本地链接、夹具摘要和双语 README 的 `sh` 命令块一致性；`bash scripts/check.sh` 运行完整离线检查。

已知边界：本期文法仍限于白名单 ASCII 表达式，不支持任意函数名、混合关系、隐式乘法、多字母函数名或索引、超过 16 个点的点名序列，也不接受任意 LaTeX/Typst 数学源码。两栏换行只对顶层关系链和超过 12 em 估算预算的顶层关系生效；如果用户自定义主题或单个非关系项本身就比栏宽更宽，导出器不会递归拆开该项。解析器为行内数学自动生成 `alt`，没有作者内联覆盖语法；需要自定义时只能通过公开构造 `Inline::Math` 提供非空 `alt`。浏览器本机 MathML 字体和排版由浏览器决定，因此 HTML 保留相同的结构化 MathML 与 `aria-label`，不承诺逐像素一致。行内数学不产生独立全局 ID 或逐字边界框；定位仍到段落/注释 ID 加逻辑文本范围，没有实现行内公式的任意模板、主题继承、公式编号引用或交互式公式编辑。