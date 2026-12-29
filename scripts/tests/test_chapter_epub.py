#!/usr/bin/env python3
"""Tests for the independent EPUB checker, including chapter navigation."""

from __future__ import annotations

import importlib.util
import subprocess
import sys
import tempfile
import unittest
import warnings
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("check_epub", ROOT / "scripts" / "check-epub.py")
assert SPEC is not None and SPEC.loader is not None
check_epub = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(check_epub)

PNG_BYTES = (
    b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01"
    b"\x08\x06\x00\x00\x00\x1f\x15\xc4\x89\x00\x00\x00\rIDATx\x9cc\xf8\xcf"
    b"\xc0\xf0\x1f\x00\x05\x00\x01\xff\x89\x99=\x1d\x00\x00\x00\x00IEND\xaeB`\x82"
)
JPEG_BYTES = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00\xff\xd9"

CONTAINER_XML = """<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"""

PACKAGE_OPF = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="pub-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="pub-id">urn:inkfacet:test:chapter</dc:identifier>
    <dc:title>Chapter Test</dc:title>
    <dc:language>zh-CN</dc:language>
    <meta property="dcterms:modified">2026-12-29T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="content" href="content.xhtml" media-type="application/xhtml+xml"/>
    <item id="img-1" href="images/tables/a.png" media-type="image/png"/>
    <item id="img-2" href="images/tables/b.jpg" media-type="image/jpeg"/>
  </manifest>
  <spine>
    <itemref idref="content"/>
  </spine>
</package>
"""

NAV_XHTML = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="zh-CN" lang="zh-CN">
  <head>
    <meta charset="utf-8"/>
    <title>Chapter Test</title>
  </head>
  <body>
    <nav epub:type="toc" id="toc">
      <h1>目录</h1>
      <ol>
        <li><a href="content.xhtml#s-root">根 &amp; 标题</a>
          <ol>
            <li><a href="content.xhtml#s-child">子 节</a>
              <ol>
                <li><a href="content.xhtml#s-grand">孙节</a></li>
              </ol>
            </li>
          </ol>
        </li>
      </ol>
    </nav>
  </body>
</html>
"""

CONTENT_XHTML = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="zh-CN" lang="zh-CN">
  <head>
    <meta charset="utf-8"/>
    <title>Chapter Test</title>
  </head>
  <body>
    <main>
      <section id="s-root" data-content-id="s-root" aria-labelledby="_if_chapter_heading_s-root">
        <h1 id="_if_chapter_heading_s-root">根 &amp; 标题</h1>
        <p id="p-one" data-content-id="p-one">正文 <a href="#s-child">子节</a></p>
        <figure id="t-multi" data-content-id="t-multi" data-source-kind="table" data-part-count="2">
          <figcaption>表 2 复核</figcaption>
          <img src="images/tables/a.png" alt="表 2 复核 第 1 片" data-source-path="tables/a.png"/>
          <img src="images/tables/b.jpg" alt="表 2 复核 第 2 片" data-source-path="tables/b.jpg"/>
        </figure>
        <section id="s-child" data-content-id="s-child" aria-labelledby="_if_chapter_heading_s-child">
          <h2 id="_if_chapter_heading_s-child">子 节</h2>
          <p id="p-two" data-content-id="p-two">子节正文</p>
          <figure id="t-single" data-content-id="t-single" data-source-kind="table" data-part-count="1">
            <figcaption>表 3 记录</figcaption>
            <img src="images/tables/a.png" alt="表 3 记录" data-source-path="tables/a.png"/>
          </figure>
          <section id="s-grand" data-content-id="s-grand" aria-labelledby="_if_chapter_heading_s-grand">
            <h3 id="_if_chapter_heading_s-grand">孙节</h3>
          </section>
        </section>
      </section>
    </main>
  </body>
</html>
"""

LEGACY_PACKAGE_OPF = PACKAGE_OPF.replace(
    '    <item id="img-2" href="images/tables/b.jpg" media-type="image/jpeg"/>\n', ""
)
LEGACY_NAV_XHTML = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="zh-CN" lang="zh-CN">
  <head><meta charset="utf-8"/><title>Chapter Test</title></head>
  <body><nav epub:type="toc" id="toc"><h1>目录</h1><ol>
    <li><a href="content.xhtml#legacy-one">Legacy One</a></li>
  </ol></nav></body>
</html>
"""
LEGACY_CONTENT_XHTML = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="zh-CN" lang="zh-CN">
  <head><meta charset="utf-8"/><title>Chapter Test</title></head>
  <body><main>
    <section id="legacy-one" data-content-id="legacy-one" aria-labelledby="_if_heading_legacy-one">
      <h2 id="_if_heading_legacy-one">Legacy One</h2>
      <p id="p-legacy" data-content-id="p-legacy">Text</p>
      <figure id="fig-legacy" data-content-id="fig-legacy">
        <img src="images/tables/a.png" alt="Legacy alt"/>
        <figcaption>Legacy alt</figcaption>
      </figure>
    </section>
  </main></body>
</html>
"""


def make_entries(
    *,
    package: str = PACKAGE_OPF,
    nav: str = NAV_XHTML,
    content: str = CONTENT_XHTML,
    extra_entries: list[tuple[str, bytes]] | None = None,
    duplicate_paths: bool = False,
) -> list[tuple[str, bytes]]:
    entries = [
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", CONTAINER_XML.encode()),
        ("EPUB/package.opf", package.encode()),
        ("EPUB/nav.xhtml", nav.encode()),
        ("EPUB/content.xhtml", content.encode()),
        ("EPUB/images/tables/a.png", PNG_BYTES),
        ("EPUB/images/tables/b.jpg", JPEG_BYTES),
    ]
    if extra_entries:
        entries.extend(extra_entries)
    if duplicate_paths:
        entries.append(("EPUB/images/tables/a.png", PNG_BYTES))
    return entries


class ChapterEpubCheckerTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)

    def tearDown(self) -> None:
        self.temp.cleanup()

    def write_zip(self, name: str, entries: list[tuple[str, bytes]]) -> Path:
        path = self.root / name
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as archive:
                for entry_name, payload in entries:
                    info = zipfile.ZipInfo(entry_name, date_time=(1980, 1, 1, 0, 0, 0))
                    info.compress_type = zipfile.ZIP_STORED
                    info.create_system = 0
                    info.flag_bits = 0
                    archive.writestr(info, payload)
        return path

    def assert_rejected(
        self,
        name: str,
        entries: list[tuple[str, bytes]] | None = None,
        *,
        raw_path: Path | None = None,
    ) -> str:
        if entries is not None:
            path = self.write_zip(name, entries)
        else:
            assert raw_path is not None
            path = raw_path
        with self.assertRaises(ValueError) as raised:
            check_epub.validate_package(path)
        return str(raised.exception)

    def test_valid_chapter_package_passes(self) -> None:
        path = self.write_zip("valid.epub", make_entries())
        report = check_epub.validate_package(path)
        self.assertEqual(report["sections"], 3)
        self.assertEqual(report["images"], 2)
        self.assertEqual(report["table_groups"], 2)
        self.assertEqual(report["table_parts"], 3)

    def test_legacy_flat_package_still_passes(self) -> None:
        entries = make_entries(
            package=LEGACY_PACKAGE_OPF,
            nav=LEGACY_NAV_XHTML,
            content=LEGACY_CONTENT_XHTML,
        )
        entries = [(name, payload) for name, payload in entries
                   if name != "EPUB/images/tables/b.jpg"]
        report = check_epub.validate_package(self.write_zip("legacy.epub", entries))
        self.assertEqual(report["sections"], 1)
        self.assertEqual(report["images"], 1)
        self.assertEqual(report["table_groups"], 0)

    def test_rejects_wrong_navigation_depth_order_and_structure(self) -> None:
        flat_nav = NAV_XHTML.replace(
            """        <li><a href="content.xhtml#s-root">根 &amp; 标题</a>
          <ol>
            <li><a href="content.xhtml#s-child">子 节</a>
              <ol>
                <li><a href="content.xhtml#s-grand">孙节</a></li>
              </ol>
            </li>
          </ol>
        </li>""",
            """        <li><a href="content.xhtml#s-root">根 &amp; 标题</a></li>
        <li><a href="content.xhtml#s-child">子 节</a></li>
        <li><a href="content.xhtml#s-grand">孙节</a></li>""",
        )
        self.assertIn("depth", self.assert_rejected(
            "flat-nav.epub", make_entries(nav=flat_nav)
        ))
        # Swap the two nested links and labels to create an order mismatch.
        swapped_nav = NAV_XHTML.replace(
            """            <li><a href="content.xhtml#s-child">子 节</a>
              <ol>
                <li><a href="content.xhtml#s-grand">孙节</a></li>
              </ol>
            </li>""",
            """            <li><a href="content.xhtml#s-grand">孙节</a>
              <ol>
                <li><a href="content.xhtml#s-child">子 节</a></li>
              </ol>
            </li>""",
        )
        self.assertIn("order", self.assert_rejected(
            "order-nav.epub", make_entries(nav=swapped_nav)
        ))
        duplicate_toc = NAV_XHTML.replace(
            "</nav>",
            """</nav><nav epub:type="toc" id="toc-2"><ol><li><a href="content.xhtml#s-root">根 &amp; 标题</a></li></ol></nav>""",
        )
        self.assertIn("multiple toc", self.assert_rejected(
            "two-toc.epub", make_entries(nav=duplicate_toc)
        ))
        empty_label = NAV_XHTML.replace(">孙节</a>", "></a>")
        self.assertIn("label", self.assert_rejected(
            "empty-label.epub", make_entries(nav=empty_label)
        ))
        wrong_label = NAV_XHTML.replace(">孙节</a>", ">其他</a>")
        self.assertIn("label", self.assert_rejected(
            "wrong-label.epub", make_entries(nav=wrong_label)
        ))

    def test_rejects_duplicate_or_missing_ids_and_fragments(self) -> None:
        duplicate_id = CONTENT_XHTML.replace(
            '<p id="p-two" data-content-id="p-two">子节正文</p>',
            '<p id="p-one" data-content-id="p-one">子节正文</p>',
        )
        self.assertIn("duplicate", self.assert_rejected(
            "duplicate-id.epub", make_entries(content=duplicate_id)
        ))
        missing_fragment = NAV_XHTML.replace("#s-grand", "#s-missing")
        self.assertIn("missing", self.assert_rejected(
            "missing-fragment.epub", make_entries(nav=missing_fragment)
        ))
        broken_link = CONTENT_XHTML.replace('href="#s-child"', 'href="#missing"')
        self.assertIn("missing", self.assert_rejected(
            "broken-link.epub", make_entries(content=broken_link)
        ))
        broken_aria = CONTENT_XHTML.replace(
            'aria-labelledby="_if_chapter_heading_s-child"',
            'aria-labelledby="_if_chapter_heading_missing"',
        )
        self.assertIn("aria-labelledby", self.assert_rejected(
            "broken-aria.epub", make_entries(content=broken_aria)
        ))

    def test_rejects_spine_manifest_closure_and_duplicate_resources(self) -> None:
        two_itemrefs = PACKAGE_OPF.replace(
            '<itemref idref="content"/>',
            '<itemref idref="content"/><itemref idref="nav"/>',
        )
        self.assertIn("spine", self.assert_rejected(
            "two-spine.epub", make_entries(package=two_itemrefs)
        ))
        missing_manifest = PACKAGE_OPF.replace(
            '    <item id="img-2" href="images/tables/b.jpg" media-type="image/jpeg"/>\n', ""
        )
        self.assertIn("unreferenced", self.assert_rejected(
            "missing-manifest.epub", make_entries(package=missing_manifest)
        ))
        extra_manifest = PACKAGE_OPF.replace(
            "</manifest>",
            '    <item id="img-3" href="images/tables/c.png" media-type="image/png"/>\n  </manifest>',
        )
        self.assertIn("manifest resource missing",
                      self.assert_rejected("extra-manifest.epub",
                                           make_entries(package=extra_manifest)))
        duplicate_manifest = PACKAGE_OPF.replace(
            "</manifest>",
            '    <item id="img-3" href="images/tables/a.png" media-type="image/png"/>\n  </manifest>',
        )
        self.assertIn("duplicate manifest resource",
                      self.assert_rejected("duplicate-manifest.epub",
                                           make_entries(package=duplicate_manifest)))
        extra_archive = make_entries(
            extra_entries=[("EPUB/images/tables/unused.png", PNG_BYTES)]
        )
        self.assertIn("unreferenced", self.assert_rejected(
            "extra-archive.epub", extra_archive
        ))
        duplicate_archive = make_entries(duplicate_paths=True)
        self.assertIn("duplicate archive paths", self.assert_rejected(
            "duplicate-archive.epub", duplicate_archive
        ))

    def test_rejects_mime_and_crc_errors(self) -> None:
        wrong_png_type = PACKAGE_OPF.replace(
            'href="images/tables/a.png" media-type="image/png"',
            'href="images/tables/a.png" media-type="image/jpeg"',
        )
        self.assertIn("JPEG media mismatch",
                      self.assert_rejected("png-as-jpeg.epub",
                                           make_entries(package=wrong_png_type)))
        wrong_jpeg_type = PACKAGE_OPF.replace(
            'href="images/tables/b.jpg" media-type="image/jpeg"',
            'href="images/tables/b.jpg" media-type="image/png"',
        )
        self.assertIn("PNG media mismatch",
                      self.assert_rejected("jpeg-as-png.epub",
                                           make_entries(package=wrong_jpeg_type)))
        raw_path = self.write_zip("bad-crc.epub", make_entries())
        raw = bytearray(raw_path.read_bytes())
        marker = b"<dc:title>Chapter Test</dc:title>"
        offset = raw.find(marker)
        self.assertGreaterEqual(offset, 0)
        raw[offset + 10] ^= 0x01
        raw_path.write_bytes(bytes(raw))
        self.assertIn("CRC", self.assert_rejected("bad-crc.epub", raw_path=raw_path))

    def test_rejects_missing_duplicate_or_misordered_table_parts(self) -> None:
        missing_part = CONTENT_XHTML.replace(
            '          <img src="images/tables/b.jpg" alt="表 2 复核 第 2 片" data-source-path="tables/b.jpg"/>\n',
            "",
        )
        # Keep the manifest/archive closure valid so the table-specific
        # part-count check is exercised independently.
        missing_part_package = PACKAGE_OPF.replace(
            '    <item id="img-2" href="images/tables/b.jpg" media-type="image/jpeg"/>\n', ""
        )
        missing_part_entries = [
            (name, payload)
            for name, payload in make_entries(
                package=missing_part_package, content=missing_part
            )
            if name != "EPUB/images/tables/b.jpg"
        ]
        self.assertIn("missing or has extra parts", self.assert_rejected(
            "missing-part.epub", missing_part_entries
        ))
        missing_all_parts = CONTENT_XHTML.replace(
            '            <img src="images/tables/a.png" alt="表 3 记录" data-source-path="tables/a.png"/>\n',
            "",
        )
        self.assertIn("no image parts", self.assert_rejected(
            "missing-all-parts.epub", make_entries(content=missing_all_parts)
        ))
        swapped_parts = CONTENT_XHTML.replace(
            """          <img src="images/tables/a.png" alt="表 2 复核 第 1 片" data-source-path="tables/a.png"/>
          <img src="images/tables/b.jpg" alt="表 2 复核 第 2 片" data-source-path="tables/b.jpg"/>""",
            """          <img src="images/tables/b.jpg" alt="表 2 复核 第 2 片" data-source-path="tables/b.jpg"/>
          <img src="images/tables/a.png" alt="表 2 复核 第 1 片" data-source-path="tables/a.png"/>""",
        )
        self.assertIn("wrong alt text or order", self.assert_rejected(
            "swapped-parts.epub", make_entries(content=swapped_parts)
        ))
        duplicate_caption = CONTENT_XHTML.replace(
            "          <figcaption>表 2 复核</figcaption>",
            "          <figcaption>表 2 复核</figcaption>\n          <figcaption>表 2 复核</figcaption>",
        )
        self.assertIn("exactly one figcaption", self.assert_rejected(
            "duplicate-caption.epub", make_entries(content=duplicate_caption)
        ))
        data_uri = CONTENT_XHTML.replace(
            'src="images/tables/a.png"',
            'src="data:image/png;base64,AAAA"',
        )
        self.assertIn("unsafe image source", self.assert_rejected(
            "data-uri.epub", make_entries(content=data_uri)
        ))

    def test_mathml_property_matches_content_and_cli_reports_status(self) -> None:
        no_math_with_property = PACKAGE_OPF.replace(
            '<item id="content" href="content.xhtml" media-type="application/xhtml+xml"/>',
            '<item id="content" href="content.xhtml" media-type="application/xhtml+xml" properties="mathml"/>',
        )
        self.assertIn("without MathML", self.assert_rejected(
            "extra-mathml-property.epub",
            make_entries(package=no_math_with_property),
        ))
        math_content = CONTENT_XHTML.replace(
            "正文 <a href=\"#s-child\">子节</a>",
            '正文 <math xmlns="http://www.w3.org/1998/Math/MathML" display="inline" aria-label="x"><mi>x</mi></math>',
        )
        missing_math_property = self.assert_rejected(
            "missing-mathml-property.epub",
            make_entries(content=math_content),
        )
        self.assertIn("missing properties=mathml", missing_math_property)
        math_package = PACKAGE_OPF.replace(
            '<item id="content" href="content.xhtml" media-type="application/xhtml+xml"/>',
            '<item id="content" href="content.xhtml" media-type="application/xhtml+xml" properties="mathml"/>',
        )
        valid_math = self.write_zip(
            "math.epub", make_entries(package=math_package, content=math_content)
        )
        report = check_epub.validate_package(valid_math)
        self.assertEqual(report["math_inline"], 1)

        valid_path = self.write_zip("cli-valid.epub", make_entries())
        script = ROOT / "scripts" / "check-epub.py"
        ok = subprocess.run(
            [sys.executable, str(script), str(valid_path)],
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(ok.returncode, 0, ok.stderr)
        self.assertTrue(ok.stdout.startswith("PASS "), ok.stdout)
        help_result = subprocess.run(
            [sys.executable, str(script), "--help"],
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(help_result.returncode, 0)
        bad_path = self.write_zip(
            "cli-bad.epub", make_entries(nav=NAV_XHTML.replace("#s-grand", "#missing"))
        )
        bad = subprocess.run(
            [sys.executable, str(script), str(bad_path)],
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(bad.returncode, 1)
        self.assertIn("FAIL ", bad.stderr)


if __name__ == "__main__":
    unittest.main()