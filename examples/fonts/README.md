# InkFacet Sample

A small static subset for the built-in illustration, derived from [Noto Serif CJK SC Regular 2.003](https://github.com/notofonts/noto-cjk/blob/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Serif/OTF/SimplifiedChinese/NotoSerifCJKsc-Regular.otf). The subset was renamed and stripped of layout features. It covers only the demo repertoire.

Original font copyright © 2017–2024 Adobe (http://www.adobe.com/). The original and modified font are distributed under the [SIL Open Font License 1.1](OFL.txt). Keep the copyright notice and OFL with redistributed font files.

## Rebuild

Run from the repository root with curl and [uv](https://docs.astral.sh/uv/). This optional maintenance step replaces the tracked subset. Normal builds use the checked-in font.

```sh
mkdir -p target
curl -fL https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Serif/OTF/SimplifiedChinese/NotoSerifCJKsc-Regular.otf -o target/source.otf
uv run --no-project --with fonttools==4.61.1 python scripts/subset-font.py target/source.otf
python3 scripts/check-project.py
```

The [script](../../scripts/subset-font.py) verifies the source SHA-256 before reading the font. Compare the changed character set, font metadata and rendered plate before approving any new input or digest.
