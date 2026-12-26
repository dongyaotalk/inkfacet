# 0016 · 段落与注释中的受限行内数学

**Status** · Accepted for M1

## Problem and constraints

受限中文内容模型此前只允许段落与注释包含文本和节引用（`Inline::Text` 与 `Inline::Reference`）。独立的块公式无法保留原文的阅读顺序：例如“把弦长记成 $L$，把弓高记成 $h$。”以及注释里的 `$x_i$`、`$r-h$` 会被拆成多个块，段落与注释的显式 ID、换行和脚注位置都会随之改变。作为来源材料，仓库中的原创《从一段旧拱桥量出半径》在 `examples/chapter/chapter.typ` 里含 18 处行内数学（变量、减法、上下标、链式关系等）；本期只解决受限 Markdown 的显式行内数学，不修改该 Typst 样例，也不扩大公式文法去支持其中的求和与链式关系。

行内数学还必须同时满足三个约束：

- 每个数学对象应是 owned、有界的 `FormulaExpr`，带有原始表达式、准确 UTF-8 `SourceSpan` 和可访问替代说明；不能把作者源码直接拼进 Typst 数学或 HTML/MathML 标记。
- 只给段落或注释原有的显式 `ContentId`，不能为每个变量强迫生成新的全局 ID；同一段落内的数学对象用逻辑文本范围定位。
- 段落和注释的逻辑文本必须有一致投影规则，使引用、重复公式和周围中文在纸面与 Web 版式中保持相同的书签偏移。既有不含公式的正文、链接标签和转义规则不能被破坏。

## Alternatives and evidence

- **只支持块公式或把段落拆块**：块级 `$$ ... $$` 已有独立显式 ID 与可访问替代文本，但把 `$L$`、`$h$` 拆成块会打断句子、改变段落 ID 和翻页，也无法自然放入注释脚注。因此保留块公式路径，另增 `Inline::Math`。
- **把行内公式保存为纯文本或直接输出原文**：直接拼接作者输入会让 `$`、`#`、`<`、引号等进入目标数学语法或 HTML，无法保证转义边界；纯文本则丢失数学排版、MathML 结构和可访问名称。解析阶段统一生成 `FormulaExpr` AST，两个导出器只遍历该 AST，与 [0013](0013-m1-editions.md) 的块公式边界一致。
- **给每个行内变量分配全局 ID**：这会把 `L`、`h`、`x_i` 等局部符号塞进全局 `ContentId` 空间，迫使作者为每个符号命名，也会改变原有段落/注释 ID 的结构。采用段内 `Inline::Math` 与逻辑文本范围，段落与注释仍只有一个显式 ID；书签仍可在该节点内定位。
- **仅靠规范化源码或仅靠朗读文本作为可访问名称**：只用源码会让复杂式（如 `sqrt(r^2 - d^2)`）对屏幕阅读器不友好；全部朗读又会把简单 `x_i` 变得冗长。实现区分两类：简单叶/脚本使用规范化受限表达式，复杂式使用 AST 派生的中文读法。两种名称都进入 HTML 的 `aria-label` 与定位器的逻辑文本。

## Decision and consequences

[`lib.rs`](../../crates/content/src/lib.rs) 新增公开变体 `Inline::Math { source, alt, expr, span }`：

- `source` 是去掉首尾空白后的受限表达式源码，长度按字节计入既有 16 KiB 上限；
- `expr` 是解析得到的 owned `FormulaExpr`，与块公式共用 [`formula.rs`](../../crates/content/src/formula.rs) 的文法和预算；
- `span` 是原始 Markdown 中从开 `$` 到闭 `$` 的精确 UTF-8 字节区间；
- `alt` 是解析器由 AST 生成的可访问名称；公开构造文档的调用方也可显式提供非空替代文本，由导出前校验检查。

### 定界、转义与普通金额

段落与注释中的行内数学使用未转义的单美元 `$...$`。规则按源码顺序执行：

1. **引用优先。** `[label](#section-id)` 先于 `$` 识别，因此标签内的 `$`（例如 `[价格 $5$](#sec)`）只是引用标签文本，不触发行内数学；链接目标和原有正文继续按既有规则校验。
2. **转义美元。** 反斜杠紧跟 `$`（`\$`）表示字面 `$`，不开始数学。解码后的 `Text` 保存单个 `$`，其 `span` 仍覆盖原始源码中的 `\$`（因此切片可能比解码文本多一个反斜杠字节）。公式内部不使用 `\$` 转义；受限表达式只接受 ASCII 文法和白名单符号。
3. **单美元定界。** 未转义的单个 `$` 与后续未转义 `$` 之间的内容裁剪首尾空白后交给受限公式解析器；`$L$`、`$ x_i $` 都合法，后者 `source = "x_i"`。同一段落可有任意多个行内数学，每个表达式独立受同一组公式预算限制。
4. **双美元只作块。** 行首的 `$$ ... $$` 是既有的独立块公式。在段落或注释里遇到 `$$` 返回 `Syntax`，包括 `$$x$$` 和单独的 `$$`，不会把 `$` 当作空公式或静默降级为文本。
5. **非法与未闭合。** 空公式 `$ $`、语法错误（如 `$x_i_j$`、`$a +$`、`$5 + $`）和闭合 `$` 后紧跟 ASCII 数字的非金额表达式（如 `$x$2`）返回 `InvalidFormula`，错误跨度指向整个 `$...$` 或对应片段。单个非金额 `$` 找不到闭合（如 `$x`、`$ `）返回 `Syntax`，提示缺少闭合 `$`。
6. **普通金额保留为文本。** 若开 `$` 后是 ASCII 数字，随后只含数字、`,`、`.`，且后面不是字母数字、`_` 或 `\`，同行可选空白后也不是公式运算符（`+ - * / = < > ^ _ ( {`），则视为金额形态。没有闭合 `$`、内部不是合法受限表达式，或闭合 `$` 后紧跟数字时，若金额形态成立就保留为普通 `Text` 而不报错。例如 `$5 与 $10 元`、`$1,000.50 元` 都保留原文；`$5$` 有合法闭合且后面不是数字，因此解析为数字公式 `5`；`$5 + $` 在金额后出现 `+`，不按金额处理而返回 `InvalidFormula`。这一规则让中文金额文本无需额外转义就能继续使用。

### AST、可访问名称与两版输出

`FormulaExpr` 的语法、可见分组、节点数（1,024）、高度（32）和 16 KiB 源长度上限完全复用 [0013 的公式实现](0013-m1-editions.md)。`accessible_name()` 在 `formula.rs` 中按 AST 生成：

- **简单行内式**（数字、标识符，或基与上下标都为数字/标识符且至少有一个槽的脚本）使用规范化受限表达式；上下标顺序规范化为先 `_` 后 `^`，例如 `x_i`、`x_i^2`。
- **复杂式**使用明确的中文读法：一元 `正/负`，二元 `加/减/乘/除以/等于/小于/大于/小于等于/大于等于`，根号 `根号下 …`，分式 `分数，分子为 …，分母为 …`，函数 `… 作用于 …`，上下标读作 `… 下标 …` 或 `… 的 … 次方`。需要时沿用与可见括号一致的优先级括号。例如 `r-h` 的名称是 `r 减 h`，`a < b` 是 `a 小于 b`，`sqrt(r^2 - d^2)` 是 `根号下 r 的 2 次方 减 d 的 2 次方`。

[`typst_emit.rs`](../../crates/content/src/typst_emit.rs) 对行内数学输出无内部空格的 `$math$`，避免 Typst 将 `$ x $` 解释为块级公式；块公式继续使用 `$ ... $` 的块级空格。行内数学与正文共享当前行基线和字号，可出现在脚注内容中。作者原始 `source` 不会进入 Typst 数学标记。

[`html_emit.rs`](../../crates/content/src/html_emit.rs) 输出 `<math display="inline" aria-label="安全转义后的可访问名称">`，MathML 完全由 AST 递归生成（`mrow`、`mi`、`mn`、`mo`、`msub`、`msup`、`msubsup`、`mfrac`、`msqrt` 等），不输出原始 `$...$` 或 `<code>`。CSS 新增 `math[display="inline"]`，使用 `Theme::formula_family`、`font-size: 1em` 和正文颜色；`aria-label` 按 HTML 属性规则转义 `& < > " '`。块公式仍是 `display="block"` 加可见 `.formula-alt`。

### 逻辑文本与内容定位

[`locator.rs`](../../crates/content/src/locator.rs) 的 `inline_text` 按顺序把 `Inline::Text::text`、`Inline::Reference::label` 与 `Inline::Math::alt` 拼接为该节点的逻辑文本。因此“把弦长记成 $L$，把弓高记成 $h$。”的投影是 `把弦长记成 L，把弓高记成 h。`，段内引用投影为标签，重复的 `$h$` 保留两次 `h`。书签仍只保存节点显式 ID、节点内 UTF-8 字节范围和有限上下文；`Bookmark::from_document` / `resolve` 在单栏、双栏、Web 100%/150% 字号及开头插入新段后都按同一逻辑文本解析。行内数学没有独立全局 ID，删除整个段落时仍沿用既有的上下文消歧或 `Ambiguous` 规则。

### 校验与预算

解析器在生成 `Inline::Math` 前调用 `parse_formula`，因此行内数学与块公式共享同一套 ASCII 文法、节点数、高度和源长度限制；超限或语法错误统一返回 `InvalidFormula`，不会截断或部分接受。公开构造的 `Document` 仍可绕过解析器，`Document::validate` 与两个导出器在输出前重新检查每个 `Inline::Math`：`alt.trim()` 为空返回 `MissingFormulaAlt`，`source.trim()` 为空、`source.len() > MAX_FORMULA_BYTES` 或 `expr.validate()` 失败返回 `InvalidFormula`；行内数学计为非空块内容。所有公开 AST 测试与 T17 块公式校验共用 `reject_both` 路径，确认打印/HTML 两个导出器返回相同的 `EditionError::InvalidDocument`。

### 验证与已知边界

[`crates/content/tests/parse.rs`](../../crates/content/tests/parse.rs) 覆盖相邻中文、引用、注释、转义美元、金额文本、前后空白、重复表达式、`$5$`、空公式、未闭合、行内 `$$`、闭合后紧跟数字以及字节/深度/节点预算边界（19 个解析用例通过）。

[`crates/content/tests/editions.rs`](../../crates/content/tests/editions.rs) 覆盖两版输出、HTML 结构与属性转义、100%/150% Web 字号，以及 T21 新增的行内专项（共 24 个用例通过）：

- `inline_math_emits_native_typst_inline_math_and_accessible_inline_mathml`：检查 Typst 的 `$L$`、`$h$`、`$x_i$`、`$r - h$`、`$x_i^2$`、`$sqrt(r^2 - d^2)$` 与脚注，HTML 的 `display="inline"`、转义 `aria-label`、MathML 子树，并断言原始公式字符串不泄漏、节点逻辑文本两版一致。
- `inline_math_compiles_offline_in_one_and_two_columns_and_draws_at_two_scales`：在单栏和双栏打印文档中离线编译、导入并绘制，核对 `NewCMMath-Regular` 字形与正文字形在基线上对齐、上下标离开主基线、正文存在换行/分页，以及 1.25× 的 525 × 744 和 2× 的 840 × 1190 输出尺寸和墨迹。
- `web_inline_math_scales_to_150_percent_without_changing_ids_or_accessible_names`：在 100% 到 150% 下核对字体从 12/20/10 pt 变为 18/30/15 pt，行内 MathML 数量、`aria-label` 与 `LayoutMap` 节点不变。
- `inline_math_logical_text_preserves_bookmarks_across_editions_scales_and_insertion`：核对跨数学的中文引文、重复 `h`、跨公式与引用的范围、单双栏、100%/150% Web 字号以及开头插入新段落后的书签恢复。
- `public_inline_math_cannot_bypass_validation_and_alt_is_escaped`：核对空 `alt`、空 `source`、超长 `source`、非法数字、超节点和超深度树均被两版拒绝，恶意 `alt` 被 HTML 属性转义。

[`crates/cli/tests/edition.rs`](../../crates/cli/tests/edition.rs) 新增 `exports_inline_math_in_both_editions_at_print_and_web_scales`（13 个 CLI 用例通过）：从同一受限源导出单栏 2×（840 × 1190）与双栏 1.25×（525 × 744）纸面 PNG，检查 150% HTML 的 12 处 `math display="inline"`、块公式、可访问名称、内嵌 PNG 可离线解码，以及未闭合、`$x$2` 和超长表达式返回退出码 3 且不留下输出。

已知边界：本期文法仍限于 0013 的白名单表达式，不支持求和、链式关系（如 `0 < e < h`）、隐式乘法或多字母乘积，也不接受任意 LaTeX/Typst 数学源码；这些留给 T22。解析器为行内数学自动生成 `alt`，没有作者内联覆盖语法；需要自定义时只能通过公开构造 `Inline::Math` 提供非空 `alt`。浏览器本机 MathML 字体和排版由浏览器决定，因此 HTML 保留相同的结构化 MathML 与 `aria-label`，不承诺逐像素一致。行内数学不产生独立全局 ID 或逐字边界框；定位仍到段落/注释 ID 加逻辑文本范围。没有实现行内公式的任意模板、主题继承、公式编号引用或交互式公式编辑。
