#!/usr/bin/env python3
"""Standard-library tests for the independent chapter delivery checks.

These tests do not run Cargo, the built CLI, a browser, Java or any network
service. They construct small deterministic HTML/EPUB fixtures from the public
chapter expected.json in a temporary directory and exercise the positive and
negative paths of scripts/check-chapter.py.
"""

from __future__ import annotations

import base64
import html
import importlib.util
import json
import sys
import tempfile
import unittest
import warnings
import zipfile
from pathlib import Path
from xml.etree import ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]
CHAPTER_DIR = ROOT / "examples" / "edition" / "chapter-html"
EXPECTED_PATH = CHAPTER_DIR / "expected.json"


def load_script(name: str, filename: str):
    module_name = name
    if module_name in sys.modules:
        return sys.modules[module_name]
    spec = importlib.util.spec_from_file_location(module_name, ROOT / "scripts" / filename)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[module_name] = module
    spec.loader.exec_module(module)
    return module


cc = load_script("check_chapter_under_test", "check-chapter.py")


def fake_png(width: int, height: int) -> bytes:
    return b"\x89PNG\r\n\x1a\n" + b"\x00" * 8 + width.to_bytes(4, "big") + height.to_bytes(4, "big")


def build_generated_html(truth: dict, *, copies: int = 1, repeated: bool = False) -> str:
    expected = cc.expected_semantics(truth, copies=copies, repeated=repeated)
    nodes_by_id: dict[str, dict] = {}
    roots: list[dict] = []
    current: dict | None = None
    for item in expected["items"]:
        if item["kind"] == "section":
            node = {"info": item, "blocks": [], "children": []}
            nodes_by_id[item["id"]] = node
            parent = item["parent"]
            if parent is None:
                roots.append(node)
            else:
                nodes_by_id[parent]["children"].append(node)
            current = node
        else:
            assert current is not None
            current["blocks"].append(item)

    def nav_ol(nodes: list[dict]) -> str:
        parts = ["<ol>"]
        for node in nodes:
            info = node["info"]
            parts.append(f'<li><a href="#{info["id"]}">{html.escape(info["title"])}</a>')
            if node["children"]:
                parts.append(nav_ol(node["children"]))
            parts.append("</li>")
        parts.append("</ol>")
        return "".join(parts)

    def render_section(node: dict) -> str:
        info = node["info"]
        level = info["level"]
        heading_id = f"_if_chapter_heading_{info['id']}"
        parts = [
            f'<section id="{info["id"]}" data-content-id="{info["id"]}" aria-labelledby="{heading_id}">',
            f'<h{level} id="{heading_id}">{html.escape(info["title"])}</h{level}>',
        ]
        for block in node["blocks"]:
            if block["kind"] == "paragraph":
                parts.append(
                    f'<p id="{block["id"]}" data-content-id="{block["id"]}">{html.escape(block["text"])}</p>'
                )
            else:
                parts.append(
                    f'<figure id="{block["id"]}" data-content-id="{block["id"]}" data-source-kind="table">'
                    f'<figcaption>{html.escape(block["caption"])}</figcaption>'
                )
                for part in block["parts"]:
                    source = (CHAPTER_DIR / part["path"]).read_bytes()
                    media = part["image"]["media_type"]
                    encoded = base64.b64encode(source).decode("ascii")
                    parts.append(
                        f'<img src="data:{media};base64,{encoded}" alt="{html.escape(part["alt"])}" '
                        f'data-source-kind="table" data-source-path="{part["path"]}" '
                        'aria-description="表格图像，不能传达图内单元格。">'
                    )
                parts.append("</figure>")
        for child in node["children"]:
            parts.append(render_section(child))
        parts.append("</section>")
        return "".join(parts)

    title = expected["titles"][0]
    body_sections = "".join(render_section(node) for node in roots)
    return (
        "<!DOCTYPE html>"
        '<html lang="zh-CN"><head><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width, initial-scale=1">'
        f"<title>{html.escape(title)}</title>"
        "<style>body { margin: 0; font-family: 'InkFacet Chapter', serif; }</style>"
        f"</head><body><main><nav id=\"_if_chapter_toc\" aria-label=\"目录\">{nav_ol(roots)}</nav>"
        f"{body_sections}</main></body></html>"
    )


def build_epub(truth: dict, path: Path, *, copies: int = 1, repeated: bool = False) -> None:
    expected = cc.expected_semantics(truth, copies=copies, repeated=repeated)
    nodes_by_id: dict[str, dict] = {}
    roots: list[dict] = []
    current: dict | None = None
    for item in expected["items"]:
        if item["kind"] == "section":
            node = {"info": item, "blocks": [], "children": []}
            nodes_by_id[item["id"]] = node
            parent = item["parent"]
            if parent is None:
                roots.append(node)
            else:
                nodes_by_id[parent]["children"].append(node)
            current = node
        else:
            assert current is not None
            current["blocks"].append(item)

    def nav_ol(nodes: list[dict]) -> str:
        parts = ["<ol>"]
        for node in nodes:
            info = node["info"]
            parts.append(f'<li><a href="content.xhtml#{info["id"]}">{html.escape(info["title"])}</a>')
            if node["children"]:
                parts.append(nav_ol(node["children"]))
            parts.append("</li>")
        parts.append("</ol>")
        return "".join(parts)

    def render_section(node: dict) -> str:
        info = node["info"]
        level = info["level"]
        heading_id = f"_if_chapter_heading_{info['id']}"
        parts = [
            f'<section id="{info["id"]}" data-content-id="{info["id"]}" aria-labelledby="{heading_id}">',
            f'<h{level} id="{heading_id}">{html.escape(info["title"])}</h{level}>',
        ]
        for block in node["blocks"]:
            if block["kind"] == "paragraph":
                parts.append(
                    f'<p id="{block["id"]}" data-content-id="{block["id"]}">{html.escape(block["text"])}</p>'
                )
            else:
                parts.append(
                    f'<figure id="{block["id"]}" data-content-id="{block["id"]}" data-source-kind="table">'
                    f'<figcaption>{html.escape(block["caption"])}</figcaption>'
                )
                for part in block["parts"]:
                    parts.append(
                        f'<img src="images/{part["path"]}" alt="{html.escape(part["alt"])}" '
                        f'data-source-path="{part["path"]}"/>'
                    )
                parts.append("</figure>")
        for child in node["children"]:
            parts.append(render_section(child))
        parts.append("</section>")
        return "".join(parts)

    title = expected["titles"][0]
    nav = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="zh-CN" lang="zh-CN">'
        f'<head><title>{html.escape(title)}</title></head><body>'
        f'<nav epub:type="toc">{nav_ol(roots)}</nav></body></html>'
    )
    content = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="zh-CN" lang="zh-CN">'
        f'<head><title>{html.escape(title)}</title></head><body><main>'
        + "".join(render_section(node) for node in roots)
        + "</main></body></html>"
    )
    image_paths = expected["unique_resources"]
    items = [
        '<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>',
        '<item id="content" href="content.xhtml" media-type="application/xhtml+xml"/>',
    ]
    for index, relative in enumerate(image_paths, 1):
        media = cc.image_map(truth)[relative]["media_type"]
        items.append(f'<item id="img-{index}" href="images/{relative}" media-type="{media}"/>')
    package = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="pub-id">'
        '<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">'
        '<dc:identifier id="pub-id">urn:inkfacet:chapter-validation</dc:identifier>'
        f"<dc:title>{html.escape(title)}</dc:title>"
        "<dc:language>zh-CN</dc:language>"
        '<meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>'
        "</metadata>"
        f"<manifest>{''.join(items)}</manifest>"
        '<spine><itemref idref="content"/></spine></package>'
    )
    container = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">'
        '<rootfiles><rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/>'
        "</rootfiles></container>"
    )
    entries: list[tuple[str, bytes]] = [
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.encode("utf-8")),
        ("EPUB/package.opf", package.encode("utf-8")),
        ("EPUB/nav.xhtml", nav.encode("utf-8")),
        ("EPUB/content.xhtml", content.encode("utf-8")),
    ]
    for relative in image_paths:
        entries.append((f"EPUB/images/{relative}", (CHAPTER_DIR / relative).read_bytes()))
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as archive:
            for name, payload in entries:
                info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_STORED
                info.create_system = 0
                info.flag_bits = 0
                archive.writestr(info, payload)


class ChapterDeliveryHtmlTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.truth = json.loads(EXPECTED_PATH.read_text(encoding="utf-8"))

    def test_positive_generated_html(self) -> None:
        html_text = build_generated_html(self.truth)
        report = cc.validate_chapter_html(html_text, self.truth, CHAPTER_DIR, label="positive")
        self.assertEqual(report["anchors"], 39)
        self.assertEqual(report["sections"], 7)
        self.assertEqual(report["paragraphs"], 29)
        self.assertEqual(report["groups"], 3)
        self.assertEqual(report["parts"], 4)
        self.assertEqual(report["outline_parents"], [None, 0, 0, 2, 2, 2, 0])

    def test_positive_repeated_and_long_html(self) -> None:
        repeated = build_generated_html(self.truth, repeated=True)
        report = cc.validate_chapter_html(repeated, self.truth, CHAPTER_DIR, repeated=True, label="repeated")
        self.assertEqual(report["parts"], 4)
        self.assertEqual(report["unique_images"], 2)
        self.assertEqual(repeated.count("<img "), 4)
        long_html = build_generated_html(self.truth, copies=cc.LONG_COPIES)
        long_report = cc.validate_chapter_html(
            long_html, self.truth, CHAPTER_DIR, copies=cc.LONG_COPIES, label="long"
        )
        self.assertEqual(long_report["sections"], 25)
        self.assertEqual(long_report["anchors"], 150)
        self.assertEqual(long_report["paragraphs"], 113)
        self.assertEqual(long_report["groups"], 12)
        self.assertEqual(long_report["parts"], 16)

    def test_negative_anchor_missing(self) -> None:
        html_text = build_generated_html(self.truth)
        sentence = "先记下读数，再复核一次。"
        first = html_text.index(sentence)
        start = html_text.rfind('<p id="p3133"', 0, first)
        end = html_text.index("</p>", first) + 4
        mutated = html_text[:start] + html_text[end:]
        with self.assertRaises(cc.CheckError) as raised:
            cc.validate_chapter_html(mutated, self.truth, CHAPTER_DIR, label="missing-anchor")
        self.assertTrue("anchors" in str(raised.exception) or "item count" in str(raised.exception))

    def test_negative_caption_part_order(self) -> None:
        html_text = build_generated_html(self.truth)
        first_alt = 'alt="表 2 上下片的复核图 第 1 片"'
        second_alt = 'alt="表 2 上下片的复核图 第 2 片"'
        mutated = html_text.replace(first_alt, "__FIRST_ALT__").replace(second_alt, first_alt).replace("__FIRST_ALT__", second_alt)
        with self.assertRaises(cc.CheckError):
            cc.validate_chapter_html(mutated, self.truth, CHAPTER_DIR, label="caption-order")

    def test_negative_duplicate_id(self) -> None:
        html_text = build_generated_html(self.truth).replace('<p id="p3037"', '<span id="p3037"></span><p id="p3037"', 1)
        with self.assertRaises(cc.CheckError) as raised:
            cc.validate_chapter_html(html_text, self.truth, CHAPTER_DIR, label="duplicate-id")
        self.assertIn("duplicate DOM id", str(raised.exception))

    def test_negative_nav_hierarchy(self) -> None:
        html_text = build_generated_html(self.truth)
        old = (
            '<li><a href="#s3137">3.1 读出圆上的弧与弦</a></li>'
            '<li><a href="#s303331">3.2 记下两次读数</a></li>'
        )
        new = (
            '<li><a href="#s303331">3.2 记下两次读数</a><ol>'
            '<li><a href="#s3137">3.1 读出圆上的弧与弦</a></li></ol></li>'
        )
        self.assertIn(old, html_text)
        mutated = html_text.replace(old, new, 1)
        with self.assertRaises(cc.CheckError) as raised:
            cc.validate_chapter_html(mutated, self.truth, CHAPTER_DIR, label="nav-hierarchy")
        self.assertIn("nav", str(raised.exception))

    def test_negative_body_text(self) -> None:
        html_text = build_generated_html(self.truth).replace("先记下读数，再复核一次。", "被改写的正文。", 1)
        with self.assertRaises(cc.CheckError) as raised:
            cc.validate_chapter_html(html_text, self.truth, CHAPTER_DIR, label="body-text")
        self.assertIn("body", str(raised.exception).lower())

    def test_negative_embedded_image_bytes(self) -> None:
        html_text = build_generated_html(self.truth)
        marker = "data:image/png;base64,"
        index = html_text.index(marker) + len(marker)
        replacement = "A" if html_text[index] != "A" else "B"
        mutated = html_text[:index] + replacement + html_text[index + 1 :]
        with self.assertRaises(cc.CheckError) as raised:
            cc.validate_chapter_html(mutated, self.truth, CHAPTER_DIR, label="bad-image")
        self.assertTrue("base64" in str(raised.exception) or "embedded bytes" in str(raised.exception))

    def test_negative_relative_image_source(self) -> None:
        html_text = build_generated_html(self.truth)
        start = html_text.index('src="data:image/png;base64,')
        end = html_text.index('"', start + 5)
        mutated = html_text[:start] + 'src="tables/a.png"' + html_text[end + 1 :]
        with self.assertRaises(cc.CheckError) as raised:
            cc.validate_chapter_html(mutated, self.truth, CHAPTER_DIR, label="relative-src")
        self.assertIn("not embedded", str(raised.exception))

    def test_negative_css_overflow_hidden(self) -> None:
        html_text = build_generated_html(self.truth).replace("</style>", "p { overflow-x: hidden; }</style>")
        with self.assertRaises(cc.CheckError) as raised:
            cc.validate_chapter_html(html_text, self.truth, CHAPTER_DIR, label="css-hidden")
        self.assertIn("CSS violation", str(raised.exception))


class ChapterDeliveryEpubTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.truth = json.loads(EXPECTED_PATH.read_text(encoding="utf-8"))

    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)

    def tearDown(self) -> None:
        self.temp.cleanup()

    def test_positive_epub_normal_repeated_and_long(self) -> None:
        for label, kwargs, expected_counts in [
            ("normal", {}, (4, 3, 4, 7, 39)),
            ("repeated", {"repeated": True}, (2, 3, 4, 7, 39)),
            ("long", {"copies": cc.LONG_COPIES}, (4, 12, 16, 25, 150)),
        ]:
            path = self.root / f"{label}.epub"
            build_epub(self.truth, path, **kwargs)
            report = cc.validate_chapter_epub(path, self.truth, CHAPTER_DIR, label=label, **kwargs)
            self.assertEqual(
                (report["images"], report["table_groups"], report["table_parts"], report["sections"]),
                expected_counts[:4],
            )
            self.assertEqual(report["outline_parents"][0], None)

    def test_negative_epub_nav_depth_or_order(self) -> None:
        path = self.root / "bad-nav.epub"
        build_epub(self.truth, path)
        with zipfile.ZipFile(path) as archive:
            entries = [(name, archive.read(name)) for name in archive.namelist()]
        rebuilt: list[tuple[str, bytes]] = []
        for name, payload in entries:
            if name == "EPUB/nav.xhtml":
                text = payload.decode("utf-8")
                old = '<li><a href="content.xhtml#s3137">3.1 读出圆上的弧与弦</a></li>'
                new = '<li><a href="content.xhtml#s3137">3.1 被改名的旧弧</a></li>'
                self.assertIn(old, text)
                payload = text.replace(old, new, 1).encode("utf-8")
            rebuilt.append((name, payload))
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as archive:
                for name, payload in rebuilt:
                    info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                    info.compress_type = zipfile.ZIP_STORED
                    info.create_system = 0
                    info.flag_bits = 0
                    archive.writestr(info, payload)
        with self.assertRaises((cc.CheckError, ValueError)):
            cc.validate_chapter_epub(path, self.truth, CHAPTER_DIR, label="bad-nav")

    def test_negative_epub_body_text_and_nav_parent(self) -> None:
        for label, old, new, expected in [
            (
                "body-text",
                "先记下读数，再复核一次。",
                "被改写的正文。",
                "body",
            ),
        ]:
            path = self.root / f"{label}.epub"
            build_epub(self.truth, path)
            with zipfile.ZipFile(path) as archive:
                entries = [(name, archive.read(name)) for name in archive.namelist()]
            rebuilt: list[tuple[str, bytes]] = []
            for name, payload in entries:
                if name == "EPUB/content.xhtml":
                    text = payload.decode("utf-8")
                    self.assertIn(old, text)
                    payload = text.replace(old, new, 1).encode("utf-8")
                rebuilt.append((name, payload))
            with warnings.catch_warnings():
                warnings.simplefilter("ignore")
                with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as archive:
                    for name, payload in rebuilt:
                        info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                        info.compress_type = zipfile.ZIP_STORED
                        info.create_system = 0
                        info.flag_bits = 0
                        archive.writestr(info, payload)
            with self.assertRaises(cc.CheckError) as raised:
                cc.validate_chapter_epub(path, self.truth, CHAPTER_DIR, label=label)
            self.assertIn(expected, str(raised.exception).lower())

    def test_negative_epub_caption_part_order(self) -> None:
        path = self.root / "bad-order.epub"
        build_epub(self.truth, path)
        with zipfile.ZipFile(path) as archive:
            entries = [(name, archive.read(name)) for name in archive.namelist()]
        rebuilt: list[tuple[str, bytes]] = []
        for name, payload in entries:
            if name == "EPUB/content.xhtml":
                text = payload.decode("utf-8")
                first = 'alt="表 2 上下片的复核图 第 1 片"'
                second = 'alt="表 2 上下片的复核图 第 2 片"'
                text = text.replace(first, "__A__").replace(second, first).replace("__A__", second)
                payload = text.encode("utf-8")
            rebuilt.append((name, payload))
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as archive:
                for name, payload in rebuilt:
                    info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                    info.compress_type = zipfile.ZIP_STORED
                    info.create_system = 0
                    info.flag_bits = 0
                    archive.writestr(info, payload)
        with self.assertRaises((cc.CheckError, ValueError)):
            cc.validate_chapter_epub(path, self.truth, CHAPTER_DIR, label="bad-order")


class ChapterDeliveryUtilityTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.truth = json.loads(EXPECTED_PATH.read_text(encoding="utf-8"))

    def test_source_variant_helpers(self) -> None:
        source = (CHAPTER_DIR / "chapter.html").read_text(encoding="utf-8")
        repeated = cc.make_repeated_html(source)
        self.assertEqual(repeated.count("tables/b1.jpg"), 2)
        self.assertEqual(repeated.count("tables/a.png"), 2)
        self.assertNotIn("tables/b2.jpg", repeated)
        self.assertNotIn("tables/c.png", repeated)
        repeated_expected = cc.expected_semantics(self.truth, repeated=True)
        figures = [item for item in repeated_expected["items"] if item["kind"] == "figure"]
        self.assertEqual([[part["path"] for part in item["parts"]] for item in figures], [
            ["tables/a.png"],
            ["tables/b1.jpg", "tables/b1.jpg"],
            ["tables/a.png"],
        ])
        self.assertEqual(repeated_expected["unique_resources"], ["tables/a.png", "tables/b1.jpg"])
        long_source = cc.make_long_html(source, cc.LONG_COPIES)
        self.assertEqual(long_source.count('<div class="ChapterWrap Content"'), 1 + 6 * cc.LONG_COPIES)
        ids = cc.re.findall(r'\bdata-id="([^"]+)"', long_source)
        self.assertEqual(len(ids), len(set(ids)))
        long_expected = cc.expected_semantics(self.truth, copies=cc.LONG_COPIES)
        self.assertEqual(len(long_expected["sections"]), 25)
        self.assertEqual(long_expected["anchors"], 150)
        near = cc.make_near_limit_html(source, cc.NEAR_LIMIT_BYTES)
        self.assertEqual(len(near.encode("utf-8")), cc.NEAR_LIMIT_BYTES)
        self.assertTrue(near.startswith(source))
        with self.assertRaises(cc.CheckError):
            cc.make_near_limit_html(source, len(source.encode("utf-8")))

    def test_inspect_parser(self) -> None:
        sample = (
            "structure: ok\ninput_format: chapter-json\nlevels: 3\nsections: 7\n"
            "nodes: 39\nparagraphs: 29\ngroups: 3\nreferences: 4\n"
            "unique_resources: 4\nnewline-warning: none\nassets=unchecked\n"
        )
        parsed = cc.parse_inspect_output(sample)
        self.assertEqual(parsed["nodes"], 39)
        self.assertEqual(parsed["unique_resources"], 4)
        self.assertEqual(parsed["newline_warning"], "none")

    def test_book_manifest_and_print_png_dimensions(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "index.html").write_bytes(b"<html></html>")
            page = fake_png(525, 744)
            (root / "page-0001.png").write_bytes(page)
            (root / "page-0002.png").write_bytes(page)
            manifest = (
                "format_version\t1\n"
                "page_count\t2\n"
                "index_file\tindex.html\n"
                "index_bytes\t13\n"
                "page\tfile\twidth_px\theight_px\tscale\tbytes\n"
                f"1\tpage-0001.png\t525\t744\t1.25\t{len(page)}\n"
                f"2\tpage-0002.png\t525\t744\t1.25\t{len(page)}\n"
            )
            (root / "manifest.tsv").write_text(manifest, encoding="utf-8")
            book = cc.parse_book_manifest(root, "test-book")
            self.assertEqual(book["page_count"], 2)
            self.assertEqual(book["pages"][0]["width"], 525)
            cc.validate_print_pngs(book["pages"], 1.25, "test-book")
            (root / "foreign.txt").write_text("x", encoding="utf-8")
            with self.assertRaises(cc.CheckError):
                cc.parse_book_manifest(root, "test-book")
            (root / "foreign.txt").unlink()
            (root / "page-0001.png").write_bytes(fake_png(840, 1190))
            with self.assertRaises(cc.CheckError):
                cc.validate_print_pngs(
                    [{"name": "page-0001.png", "bytes": len(page), "path": root / "page-0001.png"}],
                    1.25,
                    "test-book",
                )

    def test_viewer_output_parser_and_timing(self) -> None:
        sample = "\n".join(
            [
                "First frame ready in 742.640482ms",
                "Local chapter-json edition: 1 量一块圆石板上的弦 | 5 pages, 1 column, 5651 source bytes, 4 image snapshot(s)",
                "layout anchors: 39",
                "Web 100%: 9853 bytes (print compiles 1)",
                "Web 150%: 9853 bytes (print compiles 1)",
                "memory: project 13176 / 201326592 B; tiles 0 / 2097152 B",
                "page 1/5 at 1.25 px/pt, 512x512, center (1, 2), generation 1, retained 1364224 B",
                "page 1/5 at 2 px/pt, 512x512, center (1, 2), generation 2, retained 1364224 B",
                "page 2/5 at 1.25 px/pt, 512x512, center (1, 2), generation 3, retained 1364224 B",
                "Stats { peak_pending: 1, peak_active: 1, peak_ready: 1, replacements: 0, cancellations: 0, discarded: 0, delivered: 3, peak_output: 1048576, peak_retained: 1364224 }",
            ]
        )
        parsed = cc.parse_viewer_output(sample)
        self.assertEqual(parsed["first_frame_ms"], 742.64)
        self.assertEqual((parsed["pages"], parsed["columns"], parsed["snapshots"]), (5, 1, 4))
        self.assertEqual(parsed["layout_anchors"], 39)
        self.assertEqual(len(parsed["web"]), 2)
        self.assertEqual(parsed["stats"]["delivered"], 3)
        self.assertEqual(parsed["stats"]["cancellations"], 0)
        self.assertEqual(parsed["all_frames_retained_max"], 1364224)
        timed = [
            (0.010, "page 1/5 at 1.25 px/pt, 512x512, retained 1364224 B"),
            (0.030, "page 1/5 at 2 px/pt, 512x512, retained 1364224 B"),
            (0.070, "page 2/5 at 1.25 px/pt, 512x512, retained 1364224 B"),
        ]
        timing = cc.parse_captured_viewer_lines(timed)
        self.assertEqual(timing["warm_frame_median_ms"], 30.0)
        self.assertEqual(timing["page_jump_median_ms"], 40.0)
        missing = cc.parse_viewer_output("Local chapter-json edition: broken")
        self.assertNotIn("stats", missing)

    def test_system_parsers_and_summary_status(self) -> None:
        self.assertEqual(cc.parse_peak_rss("   123 maximum resident set size\n", "darwin"), 123)
        self.assertEqual(cc.parse_peak_rss("Maximum resident set size (kbytes): 123\n", "gnu"), 123 * 1024)
        self.assertIsNone(cc.parse_peak_rss("", "none"))
        self.assertEqual(cc.utf16_len("中文😀e\u0301"), 6)
        summary = cc.build_summary({"deterministic": {}, "browser": {}, "epubcheck": {}}, ["boom"], False)
        self.assertEqual(summary["status"], "FAIL")
        incomplete = cc.build_summary({"deterministic": {}, "browser": {}, "epubcheck": {}}, [], True)
        self.assertEqual(incomplete["status"], "INCOMPLETE")
        passed = cc.build_summary({"deterministic": {}, "browser": {"cells_total": 24}, "epubcheck": {"available": True}}, [], False)
        self.assertEqual(passed["status"], "PASS")

    def test_png_and_jpeg_dimensions(self) -> None:
        self.assertEqual(cc.png_dimensions(fake_png(96, 64)), (96, 64))
        self.assertIsNone(cc.png_dimensions(b"not a png"))
        jpeg = b"\xff\xd8\xff\xc0\x00\x11\x08\x00\x50\x00\x80" + b"\x00" * 16
        self.assertEqual(cc.jpeg_dimensions(jpeg), (128, 80))
        self.assertIsNone(cc.jpeg_dimensions(b"\x00\x01"))


if __name__ == "__main__":
    unittest.main()