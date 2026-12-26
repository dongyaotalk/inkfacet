# 圆形木板上的弦

半径 5 厘米的木板上，一条弦离圆心 3 厘米。这条弦有多长？[两节短课](chord-note.md)先画出弦的中点，再用勾股定理求得半弦长 4 厘米、弦长 8 厘米。

## 从仓库根目录运行

```sh
cargo run --locked -- edition examples/edition/chord-note.md --html target/chord-note.html --png target/chord-note.png --columns 2 --web-scale 1.5 --font-dir examples/chapter --body-font "InkFacet Chapter"
```

首次构建需要下载依赖。两个输出路径都必须是新路径。再次导出时请换用两个文件名。

- 打开 `target/chord-note.html`，第一节可展开测量注释，点击“第二节”可跳到带中文说明的 MathML 根式。网页字号放大到 150%。单独移动 HTML 后仍能看到橙色标记，字体由浏览器所在设备提供。
- 打开 `target/chord-note.png`，左栏是作图步骤，右栏是计算和复核，测量提示在页底。默认 2× 输出 840 × 1190 像素，追加 `--scale 1.25` 得到 525 × 744 像素。
- 在 HTML 中查找“先求半弦长，再求弦长”。两处文字相同，段落 ID 分别为 `p-open` 和 `p-close`，可用来区分两处位置。

## 来源与许可

讲义为 InkFacet 原创。[中点标记](mark.png)是项目[原图](../mark.png)的逐字节副本，图中是 12 × 12 像素的透明背景菱形。[像素测试](../../crates/import-typst/tests/import.rs)按到点 (5, 5) 的曼哈顿距离重建标记。讲义和标记均可按 [MIT](../../LICENSE-MIT) OR [Apache-2.0](../../LICENSE-APACHE) 许可使用。两份文件的 SHA-256 记录在[夹具清单](../../scripts/check-project.py)中。

纸面正文复用 [InkFacet Chapter](../chapter/README.md)，它是 Noto Serif CJK SC Regular 2.003 的改名子集，遵循 [SIL OFL 1.1](../chapter/OFL.txt)。新增文字可能超出子集覆盖范围。公式使用内置的 New Computer Modern Math，许可见[第三方材料](../../THIRD_PARTY.md)。
