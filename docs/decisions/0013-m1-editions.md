# 0013 · M1 双版式生成与跨版式定位

**Status** · Accepted for M1

## Problem and constraints

M1 要求同一份受限中文内容同时生成纸面 Typst 与语义 HTML 两种版式，并在单双栏切换、Web 字号放大到 150% 以及开头插入新段后，仍能准确找回原文中重复出现的句子。内容模型来自 [T7 的显式 ID 解析器](../../crates/content/tests/parse.rs)：每个节、段落、注释、插图与公式都有全局唯一的 `ContentId` 和精确字节 `SourceSpan`，引用只能指向这些稳定 ID。

如果书签保存绝对页码、百分比或版面坐标，任何分栏或字号变化都会使它失效。如果重复句定位只返回首个同文节点，定位结果会静默指向错误对象。导出器还必须把作者输入与目标语法隔离：标题、正文、链接标签、图片替代文本和公式回退文本不能注入 HTML 属性、标签或 Typst 标记。纸面版仅有内容锚点仍不足以驱动阅读器定位：分页后同一锚点可能落在不同物理页或页内位置，调用方还需要一种不泄露 Typst 内部类型的方式取得真实物理页码与页内坐标。

## Alternatives and evidence

- **模板引擎或外部渲染器**：为当前受限内容模型引入模板语言、构建脚本或 Typst HTML 导出，会增加依赖和两条输出路径的语义漂移面。当前两种输出都由同一 Rust 文档直接生成，Typst 源只调用标准元素函数，HTML 使用语义标签。代价是样式能力暂时由 `Theme` 与 `LayoutProfile` 的显式字段限制；当需要更复杂的版式规则或主题继承时再评估模板抽象。
- **绝对位置书签**：页码和百分比在单双栏、字号与段落插入后均会变化。采用内容级 `LayoutMap`、节点内 UTF-8 字节范围与前后最多 24 字的局部上下文；[`editions.rs`](../../crates/content/tests/editions.rs) 中对第二处重复句 `p-close` 建书签后，分别在单栏 Typst、双栏 Typst、150% Web HTML 以及开头插入 `p-inserted` 后的输出中解析，结果都保持 `p-close`，不是第一处 `p-open`。
- **首个匹配或静默回退**：同文节点删除后若上下文不能区分，静默选择首个匹配会把书签带到错误位置。实现先查显式 ID 和源节点内范围，再以局部上下文评分比较全部候选；唯一最高分才返回，同分时返回 `LocateError::Ambiguous { candidates }`。测试覆盖上下文中唯一匹配可恢复 `cand-match`，以及两个无差别同文候选返回 `Ambiguous` 且候选为 `dup-a`、`dup-b`。
- **直接拼接目标标记**：作者输入中的 `<script>`、引号、反斜杠、`#set`、`$` 等会改变输出含义。测试样本同时放入这些字符后，HTML 输出不包含未转义的 `<script>` 或越界 `</main>`，Typst 输出把全部作者文本保留在字符串字面量内且仍能离线编译。
- **布尔校验后输出原文**：旧实现只判断受限公式是否合法，再把源表达式作为纯文本字符串/代码块输出，既没有数学排版语义，也把“是否重建过语法树”留给脆弱的字符串检查。改为在 [`formula.rs`](../../crates/content/src/formula.rs) 解析出 owned `FormulaExpr`，Typst 与 HTML 两个导出器都只遍历 AST：前者生成原生 `$ ... $` 数学，后者生成 `<math>` MathML。这样原始源文本永远不进入目标数学标记，未知函数、错误参数个数和超深嵌套在解析阶段统一返回 `ErrorKind::InvalidFormula`。
- **用逻辑页码或固定偏移推测位置**：Typst 的 `page` 计数器可由 `counter(page).update(1)` 重置（前置页或分卷场景），逻辑页码既不等于物理页序号，也不会在插入正文后保持稳定；按锚点顺序估算则无法反映单双栏和分页重排。改为在 `inkfacet-import-typst::Document` 通过 `PagedDocument::introspector()` 查询每个标签的 `PagedPosition`，只暴露 1-based 物理页码与左上原点 pt 坐标组成的纯数据 `LabelPosition`；`inkfacet-content::LayoutMap` 再用同样纯数据的 `PageLocation` 按锚点名附加到节点。
- **在 `content` 中保存 Typst `Location` 或直接依赖 Typst**：这会把上游枚举、句柄和版本细节扩散到定位层，并给 `crates/content` 增加运行时依赖。保持 `import-typst` 独占 Typst 类型，`content` 只接收 `(label, PageLocation)` 纯数据，既能离线测试也能保持 `crates/content/Cargo.toml` 零生产外部依赖。

## Decision and consequences

`Theme` 集中保存正文字体、标题字体、公式字体、三档字号与四色，`scaled(factor)` 只按正比例缩放字号，默认 12 / 20 / 10 pt 放大 1.5 倍后为 18 / 30 / 15 pt。`LayoutProfile` 区分纸面 `Print`（默认 420 × 595 pt、36 pt 页边距、1 或 2 栏）与 `Web`（视口宽度）；`emit_typst` 只接受纸面配置，`emit_html` 只接受 Web 配置，非法栏数、零视口、非正字号、空字体族和非有限缩放因子均返回 `EditionError`。

[`typst_emit.rs`](../../crates/content/src/typst_emit.rs) 输出 `#set page`、`#set text`、`#show math.equation: set text(font: ...)`、`#heading`、`#block`、`#footnote`、`#figure` 与 `#link`，注释使用 `#footnote`，插图带替代文本和说明。公式块只由 `FormulaExpr` AST 递归构造优先级安全的原生 Typst 数学表达式并输出为块级 `$ ... $`，下方继续用转义后的 `formula.alt` 提供可读说明，`formula.source` 从不直接拼入数学标记。所有作者字符串经 Typst 字符串转义后再传入内容函数。[`html_emit.rs`](../../crates/content/src/html_emit.rs) 输出完整 `lang="zh-CN"` 文档、稳定 `id`/`data-content-id` 锚点，注释使用 `<details>`，图片保留 `alt`；公式输出带转义 `aria-label` 和可见 `.formula-alt` 回退的 `<math display="block">`，由 AST 递归生成 `<mrow>`、`<mi>`、`<mn>`、`<mo>`、`<msup>`、`<msub>`、`<msubsup>`、`<mfrac>` 与 `<msqrt>`，不再输出 `<code class="formula-source">`；样式表以 `.formula math` 绑定 `Theme` 的公式字体。HTML 文本和属性转义 `& < > " '`，样式表中的主题字体字符串另做 CSS 字符串转义。

`Formula` 保留 `source` 与 `alt` 并新增 `expr: FormulaExpr`（[`formula.rs`](../../crates/content/src/formula.rs)）。AST 覆盖数字、ASCII 标识符、一元 `+/-`、二元 `+ - * /`、至多一个关系 `= < > <= >=`、附着于同一基数的上下标（`x_i^2` 与 `x^2_i` 规范化为同一个 `Script { base, sub, sup }`，重复同侧下标/上标被拒绝）、`(...)`/`{...}` 分组、单参数 `sqrt(expr)`、双参数 `frac(num, den)`，以及白名单单参数函数 `sin`、`cos`、`tan`、`log`、`ln`、`exp`、`abs`。未知函数、参数个数不匹配、空表达式、尾随符号和超限输入均返回 `InvalidFormula`。实现不增加运行时依赖，并保留 `#![forbid(unsafe_code)]`。

### 公式的可见分组与预算

在 `2b788f2` 上，`a / {b + c}` 的 MathML 用 `mrow` 包住加法，却只显示斜线和相邻的字母、运算符。读者可能把它读成 `a / b + c`。两版现在都按 AST 的左右操作数、优先级和结合性决定括号。显式圆括号始终可见。花括号只负责组织语法树，连续花括号不会增加可见括号。

| 输入 | 纸面 Typst | MathML 可见结构 |
| --- | --- | --- |
| `a / {b + c}` | `frac(a, b + c)` | `mfrac` 的第二个子元素包含整个和 |
| `a / {b / c}` | `frac(a, frac(b, c))` | 分母内再排一个分式 |
| `a - {b - c}` | `a - (b - c)` | 右侧同优先级的减法带圆括号 |
| `{a + b} * c` | `(a + b) * c` | 乘法左侧的和带圆括号 |
| `-{a + b}` | `-(a + b)` | 负号作用于括号内的和 |
| `{a + b}^2` | `(a + b)^2` | `msup` 的底数包含两个可见的 `mo` 括号 |

根号、上下标槽和分式已限定内容范围。Typst 会消耗脚本操作数外层的一对圆括号，所以 `x^{(a+b)}` 导出为 `x^((a + b))`，实际显示一对。多字符标识符按数学字符串输出，防止 Typst 将名称解析为内置符号或未定义变量。旧测试中斜线配合不可见分组的输出预期已替换为结构化分式，保留原始输入和显式圆括号。

单公式的三项上限均含边界值。

| 项目 | 计算方式 | 接受与拒绝 |
| --- | --- | --- |
| `MAX_FORMULA_BYTES` | 去掉首尾空白后的 ASCII 表达式，包含内部空白，不含 `$$`、ID 或替代文本 | 16,384 字节通过，16,385 字节拒绝 |
| `MAX_FORMULA_NODES` | 每个 AST 节点计一次，含分组，合并的上下标共用一个脚本节点 | 512 个叶子、511 个分式和一个负号通过，再加一个负号拒绝 |
| `MAX_FORMULA_DEPTH` | 叶子高 0，父节点高为最高子树加一 | 32 层分组或 32 次左结合加法通过，33 次拒绝 |

解析器在递归下降前检查嵌套，在创建节点前核对总数与实际高度。这样，循环构造的左结合链也会及时停止。公开构造的文档可绕过解析器，两个导出器因此先检查全篇 ID、引用目标和必需文本，并用显式栈借用遍历公式。数字只允许整数或小数点两侧都有数字的十进制数，标识符须以 ASCII 字母开头且只含 ASCII 字母与数字。脚本至少有一个上下标。除原文长度外，数字和标识符的合计字节数也受 16 KiB 限制。导出以 `expr` 为准，校验失败返回 `EditionError::InvalidDocument`。此校验不负责调用方在导出前自行构造、复制或释放任意深度的树。

HTML 的 `section` 保留作者 ID，`aria-labelledby` 对应的 `h2` 使用 `_if_heading_` 加节 ID。前导下划线不属于作者 ID 的首字符集合。`intro` 与 `intro-title` 可同时作为节 ID，链接和书签仍使用原 ID。重复 ID、指向内容块或缺失节的引用在两版均被拒绝。

`grouped_print_objects_and_ink_at_two_scales` 独立编译表中六式及 `sqrt({a + b}^2)`，核对数学字体、字形基线和横线数量，并在 1.25× 与 2× 检查各公式行的墨迹。首式分母的三个字形共用一条低于分子的基线，嵌套分式有三条基线和两条横线，平方项的指数高于带括号的底数。HTML 测试检查 MathML 结构、标题 ID 唯一性及链接目标。浏览器实际排版取决于浏览器和本机字体。

### 版面与定位验证

版面验证不只检查生成的文本。[`editions.rs`](../../crates/content/tests/editions.rs) 在临时目录中写入 Typst 源和项目夹具图片，使用 `inkfacet-import-typst` 对单栏与双栏输出做离线编译、第 1 页导入、CPU 准备和实际绘制，要求没有警告且页面出现非白像素；同时断言 `LayoutMap` 中两种版的节点 ID、类型、源区间与纯文本一致。公式专项验证使用含幂、根式、分数与函数关系的打印文档编译零警告，检查生成的 Typst 为原生数学而非 `#text("...")`（如 `x^2_i` 规范化为 `$ x_i^2 $`），并在导入的 `PageScene` 中按 OpenType `name` 表确认 `NewCMMath-Regular`（`New Computer Modern Math`）字体被实际用于非空字形，场景含分数横线/根号线等规则形状，CPU 渲染在公式字形行带内出现非白像素。

纸面定位验证分两层。`crates/import-typst/tests/import.rs` 构造三页文档，在第 2、3 页前执行 `counter(page).update(1)` 重置逻辑计数器（`doc.page(2/3).number == 1`），断言 `Document::label_positions()` 按文档顺序返回 `first`、`middle`、`last`，物理页为 1/2/3，坐标精确为 `(30, 12)`、`(44, 70)`、`(90, 20)`，`label_position` 对未知标签返回 `None`。`crates/content/tests/editions.rs` 构造跨页中文样本，把第二处同文句 `p-close` 的书签与 `Document::label_positions()` 绑定：单栏为 2 页、`p-close` 落在第 2 页 `(36, 430.212)`；双栏仍为 2 页但落入第 2 页右栏 `(216.96, 36)`；开头插入 24 段后变为 3 页并移至第 3 页 `(36, 409.464)`。三种版式下 `bookmark.resolve(&layout)` 都返回 `p-close` 且 `Located.page_location` 与 `label_position` 一致；以该坐标为中心的 120 × 44 pt `inkfacet_scene::Region` 经 `Document::import(page, ..)` 与 CPU 渲染后，视口内（包括锚点右侧文本区）存在非白文字墨迹。另有测试确认按上下文消歧到新节点 `cand-match` 时 `resolve` 会携带新节点的 `page_location`，HTML 版及未附加位置的打印版节点均为 `None`。验证命令：`cargo test --locked -p inkfacet-content`（18 个 `editions` 用例与 16 个 `parse` 用例通过）、`cargo test --locked -p inkfacet-import-typst --test import`（9 个用例通过）、`bash scripts/check.sh` 通过。

已知边界：`LayoutMap` 默认仍只记录内容元素与版式锚点，不自行触发 Typst 编译；纸面物理位置需要调用方编译对应 `Document` 后，用 `LayoutMap::with_page_locations` 或 `attach_page_locations` 按锚点附加 `PageLocation`。附加的坐标是 Typst 标签元素的页内左上原点 `(x_pt, y_pt)`，用于把阅读器视口定位到元素附近，并非逐字字形包围盒；Web 版没有固定页面，`page_location` 保持 `None`，滚动或高亮仍由渲染层处理。`label_positions` 报告文档中的全部标签位置，但生成器的显式 `ContentId` 全局唯一，因此每个锚点至多对应一个节点；外部 Typst 若重复声明同名标签，`label_position` 只返回枚举到的首个位置。`Bookmark::from_document` 在同一节点内保存给定引文的首个出现位置，节点内多处同文自身不能仅靠局部范围区分。删除原节点后依赖局部上下文，若上下文也改变或多处同文完全等价，必须由调用方处理 `Ambiguous`，不能降级为跳转首项。公式语法刻意限于上述白名单，不接受任意 LaTeX/Typst 数学源码、变量长度函数名或隐式乘法；HTML MathML 的浏览器字体外观可能不同，因此 `.formula-alt` 始终可见。样式目前是两种目标各自的固定结构，尚未支持自定义模板；当版式规则超出 `Theme` 字段时再决定是否引入模板层。
