#!/usr/bin/env bash
# Run from any directory. The smoke test always uses a fresh output path.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -m unittest discover -s scripts/tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cli=(cargo run --quiet --locked --release -p inkfacet-cli --)
"${cli[@]}" --help
"${cli[@]}" --version
"${cli[@]}" demo "$scratch/page.png"
test -s "$scratch/page.png"
if "${cli[@]}" demo "$scratch/over.png" --scale 100 2>"$scratch/error"; then
  echo 'Expected the pixel budget to reject this request' >&2
  exit 1
fi
grep -q 'pixels, limit' "$scratch/error"
test ! -e "$scratch/over.png"
"${cli[@]}" render examples/chord.typ "$scratch/chord.png"
test -s "$scratch/chord.png"
if "${cli[@]}" render examples/chord.typ "$scratch/missing.png" --page 2 2>"$scratch/error"; then
  echo 'Expected an out-of-range physical page to fail' >&2
  exit 1
fi
grep -q 'physical page 2 outside 1..=1' "$scratch/error"
test ! -e "$scratch/missing.png"

edition=(edition examples/edition/chord-note.md --columns 2 --web-scale 1.5
         --font-dir examples/chapter --body-font "InkFacet Chapter")
"${cli[@]}" "${edition[@]}" --html "$scratch/chord-note.html" --png "$scratch/chord-note.png"
python3 - "$scratch/chord-note.html" <<'PY'
from base64 import b64encode
from html.parser import HTMLParser
from pathlib import Path
import sys

tags = []


class Edition(HTMLParser):
    def handle_starttag(self, tag, attrs):
        tags.append((tag, dict(attrs)))


html = Path(sys.argv[1]).read_text(encoding="utf8")
parser = Edition()
parser.feed(html)
parser.close()
marker = b64encode(Path("examples/edition/mark.png").read_bytes()).decode("ascii")
for tag, attrs in [
    ("section", {"id": "sec-chord"}),
    ("section", {"id": "sec-formula"}),
    ("p", {"id": "p-open"}),
    ("p", {"id": "p-close"}),
    ("a", {"href": "#sec-formula"}),
    ("a", {"href": "#sec-chord"}),
    ("details", {"id": "note-measure"}),
    ("figure", {"id": "fig-mark"}),
    ("figure", {"id": "eq-chord"}),
    ("math", {"display": "block", "aria-label": "用 r 的平方减去 d 的平方，开平方后加倍，就得到弦长 L。"}),
    ("msqrt", {}),
    ("img", {"src": "data:image/png;base64," + marker, "alt": "弦中点 M 的标记"}),
]:
    if not any(name == tag and attrs.items() <= actual.items() for name, actual in tags):
        raise SystemExit(f"Missing edition element: {tag} {attrs}")
PY

# One source, three outputs: print PNG, Web HTML and an independently checked EPUB.
"${cli[@]}" "${edition[@]}" --html "$scratch/triple.html" --png "$scratch/triple.png" \
  --epub "$scratch/triple.epub" --epub-id urn:inkfacet:example:chord-note \
  --epub-language zh-CN --epub-modified 2026-12-28T00:00:00Z
cmp "$scratch/chord-note.html" "$scratch/triple.html"
cmp "$scratch/chord-note.png" "$scratch/triple.png"
python3 scripts/check-epub.py --help >/dev/null
python3 scripts/check-epub.py "$scratch/triple.epub"

# Exercise the existing PNG decoder by placing the exported page in a new project.
test -s "$scratch/chord-note.png"
printf '%s\n' '#set page(width: 84pt, height: 120pt, margin: 0pt)' \
  '#image("chord-note.png", width: 84pt)' > "$scratch/decode.typ"
"${cli[@]}" render "$scratch/decode.typ" "$scratch/decoded.png"
test -s "$scratch/decoded.png"

edition_sentinel_digest() {
  python3 -c 'import hashlib, sys; print(hashlib.sha256(sys.stdin.buffer.read()).hexdigest())' < "$scratch/kept.png"
}
printf '%s\n' 'keep this file' > "$scratch/kept.png"
before=$(edition_sentinel_digest)
if "${cli[@]}" "${edition[@]}" --html "$scratch/unpublished.html" --png "$scratch/kept.png" 2>"$scratch/error"; then
  echo 'Expected edition to reject an existing PNG' >&2
  exit 1
else
  test "$?" -eq 5
fi
grep -Fq 'kept.png already exists' "$scratch/error"
test "$(edition_sentinel_digest)" = "$before"
test ! -e "$scratch/unpublished.html"

book=(edition examples/edition/chord-note.md --columns 2 --web-scale 1.5 --scale 1.25
      --font-dir examples/chapter --body-font "InkFacet Chapter" --book-dir "$scratch/book")
"${cli[@]}" "${book[@]}"
python3 - "$scratch/book" <<'PY'
from pathlib import Path
import struct
import sys

root = Path(sys.argv[1])
index = (root / "index.html").read_bytes()
assert b'id="note-measure"' in index and b"<details" in index
raw = (root / "manifest.tsv").read_text("utf8")
assert raw.endswith("\n")
lines = raw.split("\n")
assert len(lines) == 7, lines
assert lines[0] == "format_version\t1"
assert lines[1] == "page_count\t1"
assert lines[2] == "index_file\tindex.html"
assert lines[3] == f"index_bytes\t{len(index)}"
assert lines[4] == "page\tfile\twidth_px\theight_px\tscale\tbytes"
page, name, width, height, scale, size = lines[5].split("\t")
assert (page, name, width, height, scale) == ("1", "page-0001.png", "525", "744", "1.25")
data = (root / name).read_bytes()
assert len(data) == int(size)
assert data[:8] == b"\x89PNG\r\n\x1a\n"
assert struct.unpack(">II", data[16:24]) == (525, 744)
assert sorted(path.name for path in root.iterdir()) == ["index.html", "manifest.tsv", name]
PY

book_snapshot() {
  python3 - "$1" <<'PY'
from hashlib import sha256
from pathlib import Path
import sys

root = Path(sys.argv[1])
for path in sorted(root.iterdir()):
    print(path.name, sha256(path.read_bytes()).hexdigest())
PY
}
before=$(book_snapshot "$scratch/book")
if "${cli[@]}" "${book[@]}" 2>"$scratch/error"; then
  echo 'Expected edition book mode to reject an existing directory' >&2
  exit 1
else
  status=$?
fi
test "$status" -eq 5
grep -Fq 'book directory' "$scratch/error"
grep -Fq 'already exists' "$scratch/error"
test "$(book_snapshot "$scratch/book")" = "$before"

# Chapter input modes: strict HTML/JSON and Content-newline compatibility carry
# one source into offline HTML, print PNG and independently checked EPUB.
"${cli[@]}" --help | grep -Fq -- '--input-format FORMAT'
chapter_root="$scratch/chapter"
mkdir -p "$chapter_root"
chapter_fonts=(--font-dir examples/chapter --body-font "InkFacet Chapter")
chapter_meta=(--epub-id urn:inkfacet:chapter-demo --epub-language zh-CN
              --epub-modified 2026-01-01T00:00:00Z)
chapter_single() {
  local format=$1 input=$2 prefix=$3
  shift 3
  "${cli[@]}" edition "$input" --input-format "$format" \
    --html "$chapter_root/$prefix.html" --png "$chapter_root/$prefix.png" \
    --epub "$chapter_root/$prefix.epub" "${chapter_meta[@]}" \
    --columns 1 --scale 1.25 --web-scale 1.5 "${chapter_fonts[@]}" "$@"
}
chapter_single chapter-html examples/edition/chapter-html/chapter.html strict-html
chapter_single chapter-json examples/edition/chapter-html/chapter.json strict-json
chapter_single chapter-json examples/edition/chapter-html/multiline.txt compat-json \
  --allow-content-newlines 2>"$scratch/chapter-warning"
grep -q 'warning:.*newline' "$scratch/chapter-warning"
for suffix in html png epub; do
  cmp "$chapter_root/strict-html.$suffix" "$chapter_root/strict-json.$suffix"
  cmp "$chapter_root/strict-json.$suffix" "$chapter_root/compat-json.$suffix"
done
python3 scripts/check-epub.py "$chapter_root/strict-json.epub"
python3 - "$chapter_root/strict-json.html" "$chapter_root/strict-json.png" <<'PY'
from base64 import b64decode
from pathlib import Path
import struct
import sys

html = Path(sys.argv[1]).read_text("utf8")
assert html.count("<figure ") == 3 and html.count("<figcaption") == 3
assert html.count("<img ") == 4 and "src=\"tables/" not in html
assert "表 2 上下片的复核图 第 1 片" in html and "表 2 上下片的复核图 第 2 片" in html
expected = [Path("examples/edition/chapter-html") / name for name in (
    "tables/a.png", "tables/b1.jpg", "tables/b2.jpg", "tables/c.png")]
for tag, path in zip(html.split("<img ")[1:], expected):
    rest = tag.split('src="data:', 1)[1].split('"', 1)[0]
    mime, payload = rest.split(";base64,", 1)
    assert mime == ("image/jpeg" if path.suffix == ".jpg" else "image/png")
    assert b64decode(payload) == path.read_bytes()
png = Path(sys.argv[2]).read_bytes()
assert png[:8] == b"\x89PNG\r\n\x1a\n"
assert struct.unpack(">II", png[16:24]) == (525, 744)
PY

chapter_book=(edition examples/edition/chapter-html/chapter.json --input-format chapter-json
              --book-dir "$scratch/chapter-book" --columns 2 --scale 2 --web-scale 1.5
              --epub publication.epub "${chapter_meta[@]}" "${chapter_fonts[@]}")
"${cli[@]}" "${chapter_book[@]}"
python3 scripts/check-epub.py "$scratch/chapter-book/publication.epub"
python3 - "$scratch/chapter-book" "$chapter_root/strict-json.html" "$chapter_root/strict-json.epub" <<'PY'
from pathlib import Path
import struct
import sys

root = Path(sys.argv[1])
index = (root / "index.html").read_bytes()
assert index == Path(sys.argv[2]).read_bytes()
assert (root / "publication.epub").read_bytes() == Path(sys.argv[3]).read_bytes()
raw = (root / "manifest.tsv").read_text("utf8")
assert raw.endswith("\n")
lines = raw.split("\n")[:-1]
assert lines[0] == "format_version\t1"
pages = int(lines[1].split("\t")[1])
assert pages >= 2
assert lines[2] == "index_file\tindex.html"
assert lines[3] == f"index_bytes\t{len(index)}"
assert lines[4] == "epub_file\tpublication.epub"
assert lines[5] == f"epub_bytes\t{(root / 'publication.epub').stat().st_size}"
assert lines[6] == "page\tfile\twidth_px\theight_px\tscale\tbytes"
assert len(lines) == 7 + pages
expected_names = ["index.html", "manifest.tsv", "publication.epub"]
for number, line in enumerate(lines[7:], 1):
    page, name, width, height, scale, size = line.split("\t")
    assert (page, name, width, height, scale) == (
        str(number), f"page-{number:04}.png", "840", "1190", "2")
    data = (root / name).read_bytes()
    assert len(data) == int(size)
    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    assert struct.unpack(">II", data[16:24]) == (840, 1190)
    expected_names.append(name)
assert sorted(path.name for path in root.iterdir()) == sorted(expected_names)
PY

# Explicit Markdown preserves legacy default behavior and existing EPUB output.
"${cli[@]}" "${edition[@]}" --input-format markdown \
  --html "$scratch/explicit-markdown.html" --png "$scratch/explicit-markdown.png"
cmp "$scratch/chord-note.html" "$scratch/explicit-markdown.html"
cmp "$scratch/chord-note.png" "$scratch/explicit-markdown.png"

# Chapter-specific exit codes: argument conflicts (2), source/input (3),
# output budgets (4), and protected destinations (5) publish nothing partial.
if "${cli[@]}" edition examples/edition/chapter-html/chapter.html \
  --input-format chapter-html --allow-content-newlines \
  --html "$scratch/reject2.html" --png "$scratch/reject2.png" \
  "${chapter_fonts[@]}" 2>"$scratch/error"; then
  echo 'Expected chapter-html newline compatibility flag to fail' >&2
  exit 1
else
  test "$?" -eq 2
fi
grep -Fq 'allow-content-newlines is only valid' "$scratch/error"
test ! -e "$scratch/reject2.html" && test ! -e "$scratch/reject2.png"

if "${cli[@]}" edition examples/edition/chapter-html/multiline.txt \
  --input-format chapter-json --html "$scratch/reject3.html" --png "$scratch/reject3.png" \
  "${chapter_fonts[@]}" 2>"$scratch/error"; then
  echo 'Expected strict chapter-json to reject raw Content newlines' >&2
  exit 1
else
  test "$?" -eq 3
fi
grep -Fq 'raw line break is not accepted' "$scratch/error"
test ! -e "$scratch/reject3.html" && test ! -e "$scratch/reject3.png"

mkdir -p "$scratch/chapter-missing/tables"
cp examples/edition/chapter-html/tables/a.png \
   examples/edition/chapter-html/tables/b1.jpg \
   examples/edition/chapter-html/tables/c.png "$scratch/chapter-missing/tables/"
if "${cli[@]}" edition examples/edition/chapter-html/chapter.json \
  --input-format chapter-json --assets-dir "$scratch/chapter-missing" \
  --book-dir "$scratch/chapter-missing-book" "${chapter_fonts[@]}" 2>"$scratch/error"; then
  echo 'Expected a missing second table part to fail' >&2
  exit 1
else
  test "$?" -eq 3
fi
grep -Fq 'tables/b2.jpg' "$scratch/error"
test ! -e "$scratch/chapter-missing-book"

if "${cli[@]}" edition examples/edition/chapter-html/chapter.json \
  --input-format chapter-json --book-dir "$scratch/chapter-budget-book" \
  --max-output-bytes 1000 "${chapter_fonts[@]}" 2>"$scratch/error"; then
  echo 'Expected chapter book output budget to fail' >&2
  exit 1
else
  test "$?" -eq 4
fi
grep -Fq -- '--max-output-bytes' "$scratch/error"
test ! -e "$scratch/chapter-budget-book"

before=$(book_snapshot "$scratch/chapter-book")
if "${cli[@]}" "${chapter_book[@]}" 2>"$scratch/error"; then
  echo 'Expected chapter book mode to protect its existing directory' >&2
  exit 1
else
  test "$?" -eq 5
fi
grep -Fq 'already exists' "$scratch/error"
test "$(book_snapshot "$scratch/chapter-book")" = "$before"

# Independent offline chapter delivery checks (no network, browser or external
# validator): structure, three carriers, print columns/scales, repeated
# assets, long chapter, near/over budgets and protected destinations.
python3 scripts/check-chapter.py --deterministic --cli "${CARGO_TARGET_DIR:-$PWD/target}/release/inkfacet"

python3 scripts/check-project.py
