# 从一段旧拱桥量出半径

原创六节几何课文，讲述如何从弦长与弓高推得半径、复核测点和估计误差。场景与读数均为教学设计。正文按段落自然排版，未循环填充或手工分页。正文和[独立检测页](plate.typ)可按仓库的 MIT 或 Apache-2.0 许可使用。请从仓库根目录运行，输出文件须为新文件。

```sh
cargo run --locked -- render examples/chapter/chapter.typ target/lesson.png --font-dir examples/chapter --page 4
cargo test --locked --workspace --test chapter
```

The six-section [original chapter](chapter.typ) and diagnostic plate are authored for this project. The fonts directory must be supplied explicitly. InkFacet Chapter is a renamed static subset of Noto Serif CJK SC Regular 2.003, copyright © 2017–2024 Adobe. Both original and subset are covered by the included [SIL OFL 1.1](OFL.txt). It covers the chapter repertoire and printable ASCII. The equations use the bundled [New Computer Modern Math](../../THIRD_PARTY.md).

For maintenance, download the verified original as target/source.otf following the [font instructions](../fonts/README.md), install fonttools 4.61.1 in an isolated Python environment and run `python3 scripts/subset-font.py target/source.otf --chapter`. This replaces only the chapter subset. Review the new coverage, font names, page counts and pixels before updating [fixture checksums](../../scripts/check-project.py). Normal tests use the committed font offline.
