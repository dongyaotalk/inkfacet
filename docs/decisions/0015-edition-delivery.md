# 0015 · 离线插图与双文件发布

**Status** · Accepted

## Problem and constraints

在 [#68](https://github.com/dongyaotalk/inkfacet/issues/68) 的基线 `6e6146c` 上，`edition` 会把源目录中的 `images/mark.png` 复制到临时 Typst 工程，HTML 却仍按自身位置解析这个相对路径。把输出放到另一个目录就会失图。纸面只选一页，HTML 包含全文，因此只检查纸面可见的图片也不够。

另一个故障发生在发布 PNG 失败时。旧逻辑直接删除 HTML 路径。若其他进程已经替换了该文件，回滚会删掉别人的内容。两个目标可以分属不同目录，现有契约要求保护已有文件和源文件，保留独立的 HTML 与 PNG 路径。

## Alternatives and evidence

在仓库根目录分别用基线和候选版本执行以下命令。每次使用新的临时目录。环境为 macOS 15.8.5 x86_64、Rust 和 Cargo 1.100.1、Typst 0.15.1，图片来自[原有样例](../../examples/README.md)。

```sh
t=$(mktemp -d)
mkdir -p "$t/input/images" "$t/out"
cp examples/mark.png "$t/input/images/mark.png"
printf '## 第一节 弦长 {#intro}\n\n![弦长与半径]%s {#marker}\n\n$$ a / {b + c} $$ {#ratio alt="半径"}\n' '(images/mark.png)' > "$t/input/book.md"
for scale in 1.25 2; do
  cargo run --locked --quiet --release -p inkfacet-cli -- edition "$t/input/book.md" \
    --html "$t/out/book-$scale.html" --png "$t/out/book-$scale.png" --scale "$scale" \
    --font-dir examples/chapter --body-font 'InkFacet Chapter'
done
mv "$t/input" "$t/moved"
wc -c "$t"/out/*.html
shasum -a 256 "$t"/out/*.png
```

| 同一输入 | 基线 | 候选 |
| --- | --- | --- |
| 两个倍率各自的 HTML | 1,868 字节，输出目录缺图 | 2,055 字节，单独移动后仍能解码出原图 |
| 1.25× 纸面 | 525 × 744 px | `cmp` 逐字节相同，SHA-256 前 12 位 `cf038127dd5a` |
| 2× 纸面 | 840 × 1190 px | `cmp` 逐字节相同，SHA-256 前 12 位 `d341c4f63b8b` |

用 Python `html.parser.HTMLParser` 提取唯一的 `img`，用 `base64.b64decode(validate=True)` 解码，结果与原文件的 133 字节完全一致，`alt` 为“弦长与半径”。[CLI 测试](../../crates/cli/tests/edition.rs)还逐像素比较了 12 × 12 图像。目检两种倍率下的橙色标记、图注和分式，版面保持一致。

保留相对引用适合自行管理资源的库调用方。另发图片目录能让重复引用共用一份数据，但要求用户一起移动目录，也增加了路径冲突和清理范围。CLI 选择嵌入原图，单个 HTML 即可携带全部插图。代价是重复图片会增大文件，原图元数据也会随之交付。

对同一个确定性故障，先链接 HTML，再替换该路径并让第二次链接报错。基线删除了替换文件，候选保留替换内容并报告路径。只比较文件名、大小或字节无法识别由其他进程新建的同内容文件。整目录切换要求改变两个独立目标的调用方式。这里保留顺序硬链接，使用打开的原文件句柄核对身份。

## Decision and consequences

- [CLI](../../crates/cli/src/edition.rs) 在源目录内逐级排除软链接，限制为常规文件，检查规范化路径。每次最多读预检长度加一个探测字节，长度变化就报错。源文档、按相对路径去重的 PNG 与附加字体共用 `--max-input-bytes`，默认 64 MiB。临时工程复用同一批已读字节，按检查过的加法给编译器计入暂存内容和剩余预算。
- 每张图都要有 PNG 扩展名和签名。使用 `png 0.18.1` 检查头部、校验和、扫描行和文件结束，拒绝动画块、ICC 配置、截断及尾随字节。按不同路径累计宽 × 高 × 4 字节，在解码行之前对照 `--max-resource-bytes`，默认 128 MiB。纸面导入仍单独按同一上限检查该页字体和图像。原有像素、表面与工作缓冲区限制保持有效。这些预算各有范围，进程总内存还包括解析器、编译器、编码副本和分配器等开销。
- CLI 用 `base64 0.22.1` 编码。每次引用先按带填充的编码长度扣减预算，完整输出再按实际 UTF-8 字节检查，含前缀、标记和转义结果，上限 128 MiB。[内容库](../../crates/content/src/html_emit.rs)保留 `emit_html`，新增 `emit_html_with_pngs`。资源映射由调用方验证图片后构建，库只检查编码外形并固定 `data:image/png;base64,` 前缀，缺图即报错。作者不能传入 URL 或 Data URL。字体不随 HTML 嵌入。
- [输出层](../../crates/cli/src/output.rs)在各目标目录用 `create_new` 保留临时文件，写完并 `sync_all` 两者，再依次用 `hard_link` 发布 HTML 和 PNG。普通写入失败时不会开始链接。第二次链接失败时，用 `same-file 1.0.6` 比较 HTML 与原临时文件的打开句柄，拒绝跟随软链接。身份不明时保留路径，报告原错误、回滚错误和路径。临时文件清理也核验身份并报告异常。
- 其他进程可能看见中间状态。身份检查和删除之间仍可发生替换，文件标识还依赖底层文件系统。请使用可信、稳定的输入和输出目录。同长度改写、恶意并发替换、强制退出和掉电都超出保证范围。文件同步不保证目录持久化。两个路径没有共同提交点，可能残留单个输出、临时文件或构建目录。未做断电或崩溃注入。

运行 `cargo test --locked -p inkfacet-content` 和 `cargo test --locked -p inkfacet-cli` 复核[边界](../../crates/content/tests/editions.rs)、搬移、损坏图片、目标抢占、替换、写入和回滚失败。需要相对链接的调用方可继续使用原库入口并自行交付图片。若重复图片频繁触及上限，再评估显式资源包。若需要崩溃后整组恢复，应另行设计有共同提交点和恢复协议的交付格式。
