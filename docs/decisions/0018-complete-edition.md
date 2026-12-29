# 0018 · 单次编译的整篇导出

**Status** · Accepted

## Problem and constraints

在 [#91](https://github.com/dongyaotalk/inkfacet/issues/91) 的基线 `6249a05` 上，`inkfacet edition` 每次只导出一个选定物理页。导出双栏四页的[桥课](../../examples/edition/bridge.md)需要重复运行四次编译并手工命名，单栏五页亦然，容易漏页、错序或忘记同步 HTML；每页都会重新解析、编译整篇文档。

新增的整篇模式必须保留现有单页命令的选项、产物路径和退出码；同一份源文档只编译一次；按 `Document::pages()` 的 1 起始物理页顺序逐页导入、绘制、流式编码并释放，不能把所有场景、光栅或 PNG 字节留在内存中。页数、页内资源、目标像素、渲染工作缓冲和输出累计字节分别计量，并在写入前拒绝超限、已有目标、冲突参数和危险路径。清理与完成标记只能覆盖本次运行拥有的文件，不能宣称多文件发布的崩溃原子性。

## Alternatives and evidence

- **重复调用单页命令并手工整理。** 基线在 `examples/edition/bridge.md` 上以 `--columns 1 --scale 1.25` 探测 `--page 99` 报 `physical page 99 outside 1..=5`，双栏 `--columns 2 --scale 2` 报 `outside 1..=4`，说明只导出一页且页数须另行探测。要得到整篇仍需五或四次独立编译、自行命名并逐页核对尺寸；中途失败会留下任意子集，没有完成标记，也不能在一次编译中保证页面与 HTML 来自同一文档实例。
- **一次编译后在内存中保留全部页面。** 每页目标光栅在 1.25× 为 525 × 744 × 4 = 1,562,400 字节，在 2× 为 840 × 1190 × 4 = 3,998,400 字节；桥课五页单栏或四页双栏仅目标光栅就需 7,812,000 或 15,993,600 字节，再叠加每页场景、PNG 编码缓冲和已完成页面的 PNG 字节，峰值随页数线性增长，容易被误算进 `--max-work-bytes` 的适用范围。故拒绝先收集后写出的方案。
- **选定方案：编译一次，顺序流式导出。** 读取、资产生成、HTML 生成与 Typst 编译只执行一次；随后按物理页顺序逐页调用导入、`PreparedPage`/渲染、流式 PNG 编码、非覆盖硬链接发布，然后释放该页场景与光栅再处理下一页。`manifest.tsv` 预留空间先于任何写入计入预算，并在所有页面后最后发布。

在 macOS 15.8.5 x86_64（8 GB Intel Mac）、Rust/Cargo 1.100.1、Typst 0.15.1 上，用 `--locked --release` 构建的 CLI 对同一桥课实测（`/usr/bin/time -l`，临时新目录，2026-12-27）：

| 同一桥课输入 | 单页命令（`--page 1`） | `--book-dir` 整篇模式 |
| --- | --- | --- |
| 单栏，`--scale 1.25` | 525 × 744 像素的 1 张 PNG，HTML 15,727 字节；0.14 s；峰值 RSS 17,334,272 字节（16.5 MiB） | 5 页 525 × 744，PNG 共 458,786 字节，`manifest.tsv` 289 字节，HTML 15,727 字节，合计 474,802 字节；0.32 s；峰值 RSS 18,300,928 字节（17.5 MiB） |
| 双栏，`--scale 2` | 840 × 1190 像素的 1 张 PNG，HTML 15,727 字节；0.14 s；峰值 RSS 19,759,104 字节（18.8 MiB） | 4 页 840 × 1190，PNG 共 881,327 字节，`manifest.tsv` 247 字节，HTML 15,727 字节，合计 897,301 字节；0.41 s；峰值 RSS 20,963,328 字节（20.0 MiB） |

预算与内存的范围区分如下：

- 每页目标光栅为 1,562,400 或 3,998,400 字节，实际尺寸逐页写入清单；`--max-pixels` 与单个表面 64 MiB 上限保持不变，渲染工作缓冲（目标、瓦片/遮罩与 PNG 编码工作集）仍由 `--max-work-bytes`（默认 128 MiB）检查。
- 每页导入的字体和图像副本由 `--max-resource-bytes`（默认 128 MiB）及 `ImportLimits` 单独计量；示例字体 `InkFacetChapter.otf` 为 150,828 字节，按页检查而不跨页累计场景。
- 累计输出字节仅包含最终写入新目录的 `index.html`、全部页面 PNG 与 `manifest.tsv`，由 `--max-output-bytes`（默认 268,435,456 字节）约束，使用受检加法；清单预留按最宽字段计算，在创建目录前与 HTML 一并核对。
- 峰值 RSS 是进程级观测，包含 Typst 已编译文档、分配器保留区、字体副本和运行时开销，不等于受管缓冲区总和。整篇模式相对单页命令的峰值只多 966,656 字节（1.25×，5 页）和 1,204,224 字节（2×，4 页），不随页数乘倍增长；这与逐页释放一致，但未做堆剖析，也没有覆盖强制终止或掉电注入。

集成测试在[book.rs](../../crates/cli/tests/book.rs) 中对桥课单栏与双栏实际编译取得页数，逐个解码所有页面 PNG，验证宽高、非空白、物理顺序、首中末页互异，以及与带相同选项的单页命令逐像素一致、`index.html` 与单页 HTML 逐字节一致；同时覆盖 1.25× 与 2× 的公式、中文、脚注、单页源、非法参数、已有目标（目录、文件、软链接）、页数超限、累计字节超限（包括中途流式写入失败）、后页导入失败和无效清单。另在[output.rs](../../crates/cli/src/output.rs) 与 [book.rs](../../crates/cli/src/book.rs) 的单元测试中验证流式预算、非覆盖发布、替换保护、清单往返和清理所有权。

## Decision and consequences

- **命令与参数。** 增加 `inkfacet edition INPUT.md --book-dir NEWDIR [OPTIONS]`。`--book-dir` 不能与 `--html`、`--png` 或显式 `--page` 同用，`--max-pages` 与 `--max-output-bytes` 只能与 `--book-dir` 同用；保留 `--columns`、`--web-scale`、`--body-font`、`--font-dir`、`--scale` 和全部共享预算。`--max-pages N` 默认 256，范围 1 到 9999；`--max-output-bytes N` 默认 268,435,456 字节（256 MiB）。`NEWDIR` 必须是不存在的新目录，拒绝空值、尾部路径分隔符、`..`、已存在的目录、文件和软链接；不自动创建父目录。退出码保持 2（参数冲突或无效）、3（输入、内容、资产、编译、页数限制或导入失败）、4（渲染或输出字节预算失败）、5（输出或文件系统失败，含目标已存在）。
- **单次编译与逐页流水线。** [args.rs](../../crates/cli/src/args.rs) 把单页与整篇共享的选项归入 `EditionSettings`；[edition.rs](../../crates/cli/src/edition.rs) 的 `prepare` 完成源读取、解析、PNG 资产收集、HTML 生成与临时 Typst 工程的一次编译，返回 HTML 与可查询 `Document::pages()` 的文档。[book.rs](../../crates/cli/src/book.rs) 的 `run` 先核验目标目录、编译、页数与预算，再以排他 `create_dir` 创建目录，发布与单页模式相同的 `index.html`，然后对 1 到页数循环：`Document::import`（沿用 `ImportLimits`）、`draw_scene`（沿用 `Request` 与 `Limits`）、`output::publish_png` 流式编码与发布，随后丢弃该页场景和光栅。循环外只保留编译文档、累计字节和页记录，不保留历史光栅或 PNG 字节。
- **文件命名与清单。** 页面使用固定四位名称 `page-0001.png` 至 `page-9999.png`，保证按文件名排序即物理页顺序，因此最大页数为 9999。`manifest.tsv` 是 UTF-8、LF、制表符分隔的版本 1 清单：`format_version`（值为 1）、`page_count`、`index_file`（`index.html`）、`index_bytes`、列头 `page`、`file`、`width_px`、`height_px`、`scale`、`bytes`，以及每页一行，数值来自实际发布的光栅尺寸、倍率和写入字节。发布前先在内存中渲染并自解析核对清单的列数、页序、固定文件名、正尺寸、有限正倍率、字节数和累计值；清单预留覆盖最大宽度字段，实际清单超出预留或总字节超出上限都会失败。
- **发布、完成标记与清理。** 每个文件先写入同目录带独占临时名的新文件，写入时通过有界 writer 按累计预算检查，完成后 `sync_all`、核对长度并读取 PNG 头确认尺寸，再用不覆盖目标的硬链接发布；临时文件清理由身份核对保护。`manifest.tsv` 最后发布，是整篇完成的唯一标记：缺少合法清单的目录视为未完成，程序不会接管、续写或删除它；请人工检查后移走或删除，再向新目录重跑。普通失败只撤销本次运行拥有的文件：[output.rs](../../crates/cli/src/output.rs) 的 `Published::remove_owned` 仅在路径仍是该次发布打开的文件句柄时删除，遇到被替换的文件、外部文件或其他条目会保留并在错误中报告；目录仅在非递归删除成功时移除，否则列出剩余条目。强制退出、掉电、并发替换或目录持久化不在保证范围内，多文件发布不是崩溃原子提交；本模式仍要求支持硬链接的文件系统，沿用 [0015](0015-edition-delivery.md) 的并发与崩溃限制。
- **文档与验证。** 双语 README、`--help`、[样例说明](../../examples/edition/README.md)、架构与路线文档同步说明默认值、字节单位、退出码、清单格式、完成标记与恢复流程；[scripts/check.sh](../../scripts/check.sh) 增加弦课小样例的整篇导出与已有目录负例。若将来需要保留未完成目录并自动恢复，或需要在单次目录切换中原子发布整组文件，应另行设计带提交记录和恢复校验的协议，而不是弱化现有清单与所有权规则。
## T40 addendum · chapter HTML and JSON through edition modes

T40 extends the same complete-edition contract to the restricted chapter profile without changing Markdown defaults, the version-1 manifest or publication order. `inkfacet edition INPUT --input-format markdown|chapter-html|chapter-json` selects `markdown` when the flag is absent, preserves explicit `--input-format markdown` byte-for-byte, and rejects mixed `--allow-content-newlines` (chapter-json only) or `--assets-dir` (chapter modes only) combinations with exit 2. Chapter modes require paired `--font-dir DIR --body-font FAMILY`, resolve images from `--assets-dir DIR` or the input parent, and never guess the input format or switch carriers after a parse error.

[`edition.rs`](../../crates/cli/src/edition.rs) prepares every output from one chapter parse (`load_chapter_file`), one checked `AssetLoader` snapshot map and one print compilation through the new `compile_chapter_print_from_snapshots` in [`project.rs`](../../crates/edition-input/src/project.rs), which consumes the validated snapshots without reopening source images and charges remaining input/resource budgets for fonts and staging. The same snapshots feed `emit_chapter_html` (offline data URLs), `emit_chapter_epub` (typed PNG/JPEG `EpubResource`s sorted by path) and the print Typst project. Single-page mode keeps `--html`/`--png`/optional `--epub`; book mode keeps `--book-dir NEWDIR`, optional `publication.epub`, fixed-width pages and the final `manifest.tsv` completion marker. Missing later assets, page limits, input/font/compile/import failures exit 3; render or cumulative output budgets exit 4; protected destinations and filesystem failures exit 5. Rollback removes only outputs still matching this run's handles and preserves foreign files and directories. Errors never echo full documents.

Unit and integration evidence: an internal event counter test drives `prepare` through parsed chapter single-page arguments and asserts one parse, one snapshot loader, one HTML emission, one print compilation and one EPUB emission; [`crates/cli/tests/chapter.rs`](../../crates/cli/tests/chapter.rs) covers three-carrier HTML/PNG/EPUB byte parity, strict vs compatibility JSON newline warnings, single-page/book alignment at one/two columns and 1.25×/2×, legacy Markdown equivalence, missing later assets, page/input/resource/output/pixel limits, protected targets, rollback ownership and final manifest ordering. [`scripts/check.sh`](../../scripts/check.sh) adds the chapter smoke workflow, and [`examples/edition/chapter-html/README.md`](../../examples/edition/chapter-html/README.md) records reproducible single-page/book and exit-code commands. No dependency, lockfile or manifest-version change is added. External EPUBCheck and reading-system validation remain T43 and are not claimed here.
