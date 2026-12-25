# 0013 · M1 双版式生成与跨版式定位

**Status** · Accepted for M1

## Problem and constraints

M1 要求同一份受限中文内容同时生成纸面 Typst 与语义 HTML 两种版式，并在单双栏切换、Web 字号放大到 150% 以及开头插入新段后，仍能准确找回原文中重复出现的句子。内容模型来自 [T7 的显式 ID 解析器](../../crates/content/tests/parse.rs)：每个节、段落、注释、插图与公式都有全局唯一的 `ContentId` 和精确字节 `SourceSpan`，引用只能指向这些稳定 ID。

如果书签保存绝对页码、百分比或版面坐标，任何分栏或字号变化都会使它失效。如果重复句定位只返回首个同文节点，定位结果会静默指向错误对象。导出器还必须把作者输入与目标语法隔离：标题、正文、链接标签、图片替代文本和公式回退文本不能注入 HTML 属性、标签或 Typst 标记。

## Alternatives and evidence

- **模板引擎或外部渲染器**：为当前受限内容模型引入模板语言、构建脚本或 Typst HTML 导出，会增加依赖和两条输出路径的语义漂移面。当前两种输出都由同一 Rust 文档直接生成，Typst 源只调用标准元素函数，HTML 使用语义标签。代价是样式能力暂时由 `Theme` 与 `LayoutProfile` 的显式字段限制；当需要更复杂的版式规则或主题继承时再评估模板抽象。
- **绝对位置书签**：页码和百分比在单双栏、字号与段落插入后均会变化。采用内容级 `LayoutMap`、节点内 UTF-8 字节范围与前后最多 24 字的局部上下文；[`editions.rs`](../../crates/content/tests/editions.rs) 中对第二处重复句 `p-close` 建书签后，分别在单栏 Typst、双栏 Typst、150% Web HTML 以及开头插入 `p-inserted` 后的输出中解析，结果都保持 `p-close`，不是第一处 `p-open`。
- **首个匹配或静默回退**：同文节点删除后若上下文不能区分，静默选择首个匹配会把书签带到错误位置。实现先查显式 ID 和源节点内范围，再以局部上下文评分比较全部候选；唯一最高分才返回，同分时返回 `LocateError::Ambiguous { candidates }`。测试覆盖上下文中唯一匹配可恢复 `cand-match`，以及两个无差别同文候选返回 `Ambiguous` 且候选为 `dup-a`、`dup-b`。
- **直接拼接目标标记**：作者输入中的 `<script>`、引号、反斜杠、`#set`、`$` 等会改变输出含义。测试样本同时放入这些字符后，HTML 输出不包含未转义的 `<script>` 或越界 `</main>`，Typst 输出把全部作者文本保留在字符串字面量内且仍能离线编译。

## Decision and consequences

`Theme` 集中保存正文字体、标题字体、公式字体、三档字号与四色，`scaled(factor)` 只按正比例缩放字号，默认 12 / 20 / 10 pt 放大 1.5 倍后为 18 / 30 / 15 pt。`LayoutProfile` 区分纸面 `Print`（默认 420 × 595 pt、36 pt 页边距、1 或 2 栏）与 `Web`（视口宽度）；`emit_typst` 只接受纸面配置，`emit_html` 只接受 Web 配置，非法栏数、零视口、非正字号、空字体族和非有限缩放因子均返回 `EditionError`。

[`typst_emit.rs`](../../crates/content/src/typst_emit.rs) 输出 `#set page`、`#set text`、`#heading`、`#block`、`#footnote`、`#figure` 与 `#link`，注释使用 `#footnote`，插图带替代文本和说明，公式同时输出受限源文本与可读回退。所有作者字符串经 Typst 字符串转义后再传入内容函数。[`html_emit.rs`](../../crates/content/src/html_emit.rs) 输出完整 `lang="zh-CN"` 文档、稳定 `id`/`data-content-id` 锚点，注释使用 `<details>`，图片保留 `alt`，公式保留源文本与可读说明；HTML 文本和属性转义 `& < > " '`，样式表中的主题字体字符串另做 CSS 字符串转义。

版面验证不只检查生成的文本。[`editions.rs`](../../crates/content/tests/editions.rs) 在临时目录中写入 Typst 源和项目夹具图片，使用 `inkfacet-import-typst` 对单栏与双栏输出做离线编译、第 1 页导入、CPU 准备和实际绘制，要求没有警告且页面出现非白像素；同时断言 `LayoutMap` 中两种版的节点 ID、类型、源区间与纯文本一致。验证命令：`cargo test -p inkfacet-content --locked`（7 个 `editions` 用例与 11 个 `parse` 用例通过）、`cargo clippy --workspace --all-targets --locked -- -D warnings` 与 `bash scripts/check.sh` 均通过。

已知边界：`LayoutMap` 记录的是内容元素及其版式锚点，不保存 Typst 内部页面矩形或 Web 渲染后的像素坐标；书签恢复以元素和元素内文本范围为目标，真实滚动或高亮仍需由后续渲染层将锚点映射到视口。`Bookmark::from_document` 在同一节点内保存给定引文的首个出现位置，节点内多处同文自身不能仅靠局部范围区分。删除原节点后依赖局部上下文，若上下文也改变或多处同文完全等价，必须由调用方处理 `Ambiguous`，不能降级为跳转首项。样式目前是两种目标各自的固定结构，尚未支持自定义模板；当版式规则超出 `Theme` 字段时再决定是否引入模板层。