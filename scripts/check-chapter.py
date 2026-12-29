#!/usr/bin/env python3
"""Independent non-production acceptance checks for chapter editions.

This optional script drives the already-built ``inkfacet`` release executable,
the existing Playwright environment under ``target/mobile-venv`` and optional
external EPUBCheck/reading-system evidence. It is deliberately outside Cargo
and outside the production dependency graph.

Modes:
  --deterministic  Offline, no browser/network: source, three carriers,
                   independent HTML/EPUB checks, print columns/scales,
                   repeated assets, near/over budgets and protected targets.
  (default)        Everything above plus Chromium/WebKit 24-cell real reflow,
                   EPUBCheck results (when installed), viewer headless/RSS
                   measurements, cancellation and preserved-repro handling.

The script never treats a missing browser, EPUBCheck or viewer as a pass: it
continues the remaining independent checks, reports the missing runtime/gap
and exits 2 as incomplete. A real-browser cell is viewport emulation, not a
physical phone; the reading-system smoke test is recorded separately by a
human observer in docs/chapter-validation.md.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import importlib.util
import html
import json
import math
import os
import platform
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time
import zipfile
from dataclasses import dataclass
from html.parser import HTMLParser
from pathlib import Path
from typing import Any
from xml.etree import ElementTree as ET

SCRIPTS_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPTS_DIR.parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))
_epub_spec = importlib.util.spec_from_file_location("check_epub", SCRIPTS_DIR / "check-epub.py")
assert _epub_spec is not None and _epub_spec.loader is not None
check_epub = importlib.util.module_from_spec(_epub_spec)
_epub_spec.loader.exec_module(check_epub)

CHAPTER_DIR = REPO_ROOT / "examples/edition/chapter-html"
EXPECTED_JSON = CHAPTER_DIR / "expected.json"
FONT_DIR = REPO_ROOT / "examples/chapter"
BODY_FONT = "InkFacet Chapter"
EPUB_META = [
    "--epub-id",
    "urn:inkfacet:chapter-validation",
    "--epub-language",
    "zh-CN",
    "--epub-modified",
    "2026-01-01T00:00:00Z",
]
CARRIERS = [
    ("chapter-html", "chapter.html", "chapter-html", []),
    ("chapter-json", "chapter.json", "chapter-json", []),
    ("chapter-multiline", "multiline.txt", "chapter-json", ["--allow-content-newlines"]),
]
BROWSER_WIDTHS = [320, 375, 390, 430]
BROWSER_SCALES = [1.0, 1.5, 2.0]
BROWSER_HEIGHT = 800
PRINT_COMBOS = [(1, 1.25, 5), (1, 2.0, 5), (2, 1.25, 3), (2, 2.0, 3)]
REPEATED_PATHS = ["tables/a.png", "tables/b1.jpg", "tables/b1.jpg", "tables/a.png"]
LONG_COPIES = 4
NEAR_LIMIT_BYTES = 8192
XHTML_NS = "http://www.w3.org/1999/xhtml"
EPUB_NS = "http://www.idpf.org/2007/ops"
OPF_NS = "http://www.idpf.org/2007/opf"
DC_NS = "http://purl.org/dc/elements/1.1/"
VOID_TAGS = {
    "area",
    "base",
    "br",
    "col",
    "embed",
    "hr",
    "img",
    "input",
    "link",
    "meta",
    "param",
    "source",
    "track",
    "wbr",
}


class CheckError(RuntimeError):
    """A required acceptance assertion failed."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise CheckError(message)


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def fmt_scale(scale: float) -> str:
    return f"{scale:g}" if scale != int(scale) else str(int(scale))


def fmt_seconds(seconds: float) -> str:
    if seconds >= 1000:
        return f"{seconds / 1000:.2f} s"
    return f"{seconds:.1f} ms"


def content_id(prefix: str, key: str) -> str:
    return prefix + key.encode("utf-8").hex()


def utf16_len(text: str) -> int:
    return len(text.encode("utf-16-le")) // 2


def normalize_text(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def normalize_body(text: str) -> str:
    return normalize_text(text)


def fixture_path(relative: str) -> Path:
    return CHAPTER_DIR / relative


@dataclass
class HtmlNode:
    tag: str
    attrs: dict[str, str]
    children: list[Any]
    parent: "HtmlNode | None" = None

    def elements(self) -> list["HtmlNode"]:
        out: list[HtmlNode] = []
        for child in self.children:
            if isinstance(child, HtmlNode):
                out.append(child)
                out.extend(child.elements())
        return out

    def direct_elements(self, tag: str | None = None) -> list["HtmlNode"]:
        return [
            child
            for child in self.children
            if isinstance(child, HtmlNode) and (tag is None or child.tag == tag)
        ]

    def text(self) -> str:
        parts: list[str] = []
        for child in self.children:
            parts.append(child.text() if isinstance(child, HtmlNode) else str(child))
        return "".join(parts)


class _HtmlTreeParser(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.root = HtmlNode("#document", {}, [])
        self.stack = [self.root]

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        tag = tag.lower()
        node = HtmlNode(tag, {key.lower(): value or "" for key, value in attrs}, [], self.stack[-1])
        self.stack[-1].children.append(node)
        if tag not in VOID_TAGS:
            self.stack.append(node)

    def handle_startendtag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        tag = tag.lower()
        node = HtmlNode(tag, {key.lower(): value or "" for key, value in attrs}, [], self.stack[-1])
        self.stack[-1].children.append(node)

    def handle_endtag(self, tag: str) -> None:
        tag = tag.lower()
        if tag in VOID_TAGS:
            return
        for index in range(len(self.stack) - 1, 0, -1):
            if self.stack[index].tag == tag:
                del self.stack[index:]
                return

    def handle_data(self, data: str) -> None:
        if data:
            self.stack[-1].children.append(data)


def parse_html_tree(text: str) -> HtmlNode:
    parser = _HtmlTreeParser()
    parser.feed(text)
    parser.close()
    return parser.root


def expected_truth() -> dict[str, Any]:
    truth = json.loads(EXPECTED_JSON.read_text(encoding="utf-8"))
    require(truth["counts"]["logical_anchors"] == 39, "fixture expected logical anchors changed")
    return truth


def image_map(truth: dict[str, Any]) -> dict[str, dict[str, Any]]:
    return {item["path"]: item for item in truth["images"]}


def expected_alt(caption: str, part_count: int, part: int) -> str:
    return caption if part_count == 1 else f"{caption} 第 {part} 片"


def expected_semantics(
    truth: dict[str, Any],
    *,
    copies: int = 1,
    repeated: bool = False,
) -> dict[str, Any]:
    """Build independent expected items for normal, repeated or long sources.

    ``copies > 1`` models the long fixture: the root section appears once and
    the six non-root sections are cloned ``copies`` times with ``rNN-`` keys.
    """
    paragraphs = {item["key"]: item["text"] for item in truth["paragraphs"]}
    groups = {item["key"]: item for item in truth["groups"]}
    images_by_path = image_map(truth)
    sections: list[dict[str, Any]] = []
    items: list[dict[str, Any]] = []
    outline = truth["outline"]
    root_key = outline[0]["key"]

    def emit_section(source: dict[str, Any], prefix: str, parent_id: str | None, parent_index: int | None) -> None:
        key = prefix + source["key"]
        sid = content_id("s", key)
        sections.append(
            {
                "id": sid,
                "key": key,
                "level": source["level"],
                "title": source["title"],
                "parent": parent_index,
            }
        )
        items.append(
            {
                "kind": "section",
                "id": sid,
                "key": key,
                "level": source["level"],
                "title": source["title"],
                "parent": parent_id,
            }
        )
        for block in source["blocks"]:
            block_key = prefix + block["key"]
            if block["kind"] == "paragraph":
                items.append(
                    {
                        "kind": "paragraph",
                        "id": content_id("p", block_key),
                        "key": block_key,
                        "text": paragraphs[block["key"]],
                    }
                )
            else:
                group = groups[block["key"]]
                paths = (
                    [{"tables/b2.jpg": "tables/b1.jpg", "tables/c.png": "tables/a.png"}.get(part["path"], part["path"]) for part in group["parts"]]
                    if repeated
                    else [part["path"] for part in group["parts"]]
                )
                parts = []
                for ordinal, path in enumerate(paths, 1):
                    parts.append(
                        {
                            "part": ordinal,
                            "path": path,
                            "alt": expected_alt(group["caption"], len(paths), ordinal),
                            "image": images_by_path[path],
                        }
                    )
                items.append(
                    {
                        "kind": "figure",
                        "id": content_id("t", block_key),
                        "key": block_key,
                        "caption": group["caption"],
                        "parts": parts,
                    }
                )

    if copies == 1:
        for source in outline:
            parent = source["parent"]
            if parent is None:
                emit_section(source, "", None, None)
            else:
                parent_id = content_id("s", outline[parent]["key"])
                emit_section(source, "", parent_id, parent)
    else:
        # Root heading section is emitted once; non-root sections are cloned.
        root = outline[0]
        emit_section(root, "", None, None)
        root_id = content_id("s", root_key)
        root_index = 0
        for copy_index in range(copies):
            prefix = "" if copy_index == 0 else f"r{copy_index:02d}-"
            copy_start = len(sections)
            local_indices: dict[int, int] = {}
            for source_index in range(1, len(outline)):
                local_indices[source_index] = len(sections)
                source = outline[source_index]
                original_parent = source["parent"]
                if original_parent == 0:
                    parent_id = root_id
                    parent_index = root_index
                else:
                    parent_id = content_id("s", prefix + outline[original_parent]["key"])
                    parent_index = local_indices.get(original_parent, copy_start + original_parent - 1)
                emit_section(source, prefix, parent_id, parent_index)
    return {
        "sections": sections,
        "items": items,
        "anchors": len(items),
        "paragraphs": sum(1 for item in items if item["kind"] == "paragraph"),
        "groups": sum(1 for item in items if item["kind"] == "figure"),
        "parts": sum(len(item["parts"]) for item in items if item["kind"] == "figure"),
        "unique_resources": sorted(
            {part["path"] for item in items if item["kind"] == "figure" for part in item["parts"]}
        ),
        "body_text": normalize_body(
            " ".join(
                item["title"]
                if item["kind"] == "section"
                else item["text"]
                if item["kind"] == "paragraph"
                else item["caption"]
                for item in items
            )
        ),
        "titles": [section["title"] for section in sections],
        "outline_parents": [section["parent"] for section in sections],
    }


def check_css_constraints(css: str) -> list[str]:
    errors: list[str] = []
    for pattern, message in [
        (r"@font-face", "unexpected bundled @font-face"),
        (r"http://|https://", "unexpected external URL"),
        (r"overflow\s*:\s*(hidden|clip)", "forbidden overflow hidden/clip"),
        (r"overflow-x\s*:\s*(hidden|clip)", "forbidden overflow-x hidden/clip"),
        (r"text-overflow\s*:", "forbidden text-overflow"),
        (r"transform\s*:\s*scale", "forbidden transform scale"),
        (r"\bzoom\s*:", "forbidden CSS zoom"),
    ]:
        if re.search(pattern, css, flags=re.IGNORECASE):
            errors.append(message)
    return errors


def outline_from_html_nav(
    root: HtmlNode,
) -> list[tuple[str, int, str, int | None]]:
    navs = [node for node in root.elements() if node.tag == "nav"]
    require(len(navs) == 1, f"expected one nav, found {len(navs)}")
    nav = navs[0]
    require(nav.attrs.get("aria-label") == "目录", "nav aria-label must be 目录")
    top_lists = nav.direct_elements("ol")
    require(len(top_lists) == 1, "nav must have one direct ordered list")
    entries: list[tuple[str, int, str, int | None]] = []

    def walk(ol: HtmlNode, depth: int, parent_index: int | None) -> None:
        require(ol.tag == "ol", "nav child is not ol")
        lis = ol.direct_elements()
        require(lis and all(node.tag == "li" for node in lis), "nav ol may contain only li")
        for li in lis:
            children = li.direct_elements()
            anchors = [child for child in children if child.tag == "a"]
            nested = [child for child in children if child.tag == "ol"]
            require(len(anchors) == 1, "nav li needs one direct link")
            require(len(nested) <= 1, "nav li has multiple nested lists")
            require(len(children) == len(anchors) + len(nested), "nav li has unexpected children")
            anchor = anchors[0]
            href = anchor.attrs.get("href", "")
            require(href.startswith("#") and len(href) > 1, f"bad nav href {href!r}")
            label = normalize_text(anchor.text())
            require(label != "", "nav link has empty label")
            current = len(entries)
            entries.append((href[1:], depth, label, parent_index))
            if nested:
                walk(nested[0], depth + 1, current)

    walk(top_lists[0], 1, None)
    return entries


def html_semantics(root: HtmlNode) -> tuple[list[dict[str, Any]], list[str]]:
    """Extract section/paragraph/figure items in DOM order from generated HTML."""
    items: list[dict[str, Any]] = []
    errors: list[str] = []

    def visit_section(section: HtmlNode, parent_id: str | None) -> None:
        section_id = section.attrs.get("id", "")
        headings = [
            child
            for child in section.direct_elements()
            if child.tag in ("h1", "h2", "h3", "h4", "h5", "h6")
        ]
        if len(headings) != 1:
            errors.append(f"section {section_id} has {len(headings)} direct headings")
            return
        heading = headings[0]
        level = int(heading.tag[1])
        title = normalize_text(heading.text())
        content_id_attr = section.attrs.get("data-content-id", "")
        if content_id_attr != section_id:
            errors.append(f"section data-content-id {content_id_attr!r} != id {section_id!r}")
        labelledby = section.attrs.get("aria-labelledby", "")
        heading_id = heading.attrs.get("id", "")
        if not heading_id or labelledby != heading_id:
            errors.append(f"section {section_id} aria-labelledby does not name its heading")
        items.append(
            {
                "kind": "section",
                "id": section_id,
                "level": level,
                "title": title,
                "parent": parent_id,
            }
        )
        for child in section.direct_elements():
            if child is heading:
                continue
            if child.tag == "section":
                visit_section(child, section_id)
            elif child.tag == "p":
                pid = child.attrs.get("id", "")
                if child.attrs.get("data-content-id", "") != pid:
                    errors.append(f"paragraph data-content-id mismatch at {pid!r}")
                items.append({"kind": "paragraph", "id": pid, "text": normalize_text(child.text())})
            elif child.tag == "figure":
                gid = child.attrs.get("id", "")
                if child.attrs.get("data-content-id", "") != gid:
                    errors.append(f"figure data-content-id mismatch at {gid!r}")
                if child.attrs.get("data-source-kind") != "table":
                    errors.append(f"figure {gid} is not a table figure")
                captions = [part for part in child.direct_elements() if part.tag == "figcaption"]
                images = [part for part in child.direct_elements() if part.tag == "img"]
                if len(captions) != 1:
                    errors.append(f"figure {gid} has {len(captions)} captions")
                    continue
                caption = normalize_text(captions[0].text())
                parts = []
                for image in images:
                    parts.append(
                        {
                            "part": len(parts) + 1,
                            "alt": image.attrs.get("alt", ""),
                            "path": image.attrs.get("data-source-path", ""),
                            "src": image.attrs.get("src", ""),
                            "aria": image.attrs.get("aria-description", ""),
                        }
                    )
                items.append({"kind": "figure", "id": gid, "caption": caption, "parts": parts})
            else:
                errors.append(f"section {section_id} has unexpected child <{child.tag}>")

    main_nodes = [node for node in root.elements() if node.tag == "main"]
    if len(main_nodes) != 1:
        return items, ["expected exactly one main element"]
    main = main_nodes[0]
    direct = main.direct_elements()
    if not direct or any(node.tag not in ("section", "nav") for node in direct):
        errors.append("main may contain only top-level sections and the toc nav")
    for section in direct:
        if section.tag == "section":
            visit_section(section, None)
    return items, errors


def validate_chapter_html(
    html_text: str,
    truth: dict[str, Any],
    assets_dir: Path,
    *,
    copies: int = 1,
    repeated: bool = False,
    label: str = "chapter HTML",
) -> dict[str, Any]:
    expected = expected_semantics(truth, copies=copies, repeated=repeated)
    images_by_path = image_map(truth)
    root = parse_html_tree(html_text)
    # Required document-level contract.
    html_nodes = [node for node in root.elements() if node.tag == "html"]
    require(len(html_nodes) == 1 and html_nodes[0].attrs.get("lang") == "zh-CN", f"{label}: lang must be zh-CN")
    metas = [node for node in root.elements() if node.tag == "meta"]
    require(
        any(
            node.attrs.get("name") == "viewport"
            and "width=device-width" in node.attrs.get("content", "")
            for node in metas
        ),
        f"{label}: missing viewport meta",
    )
    titles = [normalize_text(node.text()) for node in root.elements() if node.tag == "title"]
    require(len(titles) == 1 and titles[0] == expected["titles"][0], f"{label}: wrong document title {titles!r}")
    require(not any(node.tag == "script" for node in root.elements()), f"{label}: unexpected script element")
    require(not any(node.tag == "link" for node in root.elements()), f"{label}: unexpected link element")
    for style in [node.text() for node in root.elements() if node.tag == "style"]:
        css_errors = check_css_constraints(style)
        require(not css_errors, f"{label}: CSS violation: {', '.join(css_errors)}")
    # IDs and anchors.
    all_ids = [node.attrs["id"] for node in root.elements() if "id" in node.attrs]
    require(len(all_ids) == len(set(all_ids)), f"{label}: duplicate DOM id")
    content_nodes = [node for node in root.elements() if "data-content-id" in node.attrs]
    require(len(content_nodes) == expected["anchors"], f"{label}: expected {expected['anchors']} anchors, found {len(content_nodes)}")
    content_ids = [node.attrs.get("data-content-id") for node in content_nodes]
    require(len(set(content_ids)) == len(content_ids), f"{label}: duplicate content anchor")
    require(set(content_ids) == {item["id"] for item in expected["items"]}, f"{label}: content anchor IDs differ")
    # Nested navigation and parent-child relationships.
    nav_entries = outline_from_html_nav(root)
    require(len(nav_entries) == len(expected["sections"]), f"{label}: nav entries count mismatch")
    section_by_id = {section["id"]: index for index, section in enumerate(expected["sections"])}
    for index, ((fragment, depth, nav_label, parent_index), section) in enumerate(
        zip(nav_entries, expected["sections"])
    ):
        require(fragment == section["id"], f"{label}: nav fragment {fragment!r} differs at {index}")
        require(depth == section["level"], f"{label}: nav depth for {fragment} is {depth} != {section['level']}")
        require(nav_label == section["title"], f"{label}: nav label for {fragment} is {nav_label!r}")
        require(parent_index == section["parent"], f"{label}: nav parent for {fragment} is wrong")
    # Semantic body order, captions, parts and exact source image bytes.
    items, errors = html_semantics(root)
    require(not errors, f"{label}: semantic HTML errors: {'; '.join(errors[:5])}")
    require(len(items) == len(expected["items"]), f"{label}: semantic item count differs")
    part_total = 0
    for index, (actual, wanted) in enumerate(zip(items, expected["items"])):
        require(actual["kind"] == wanted["kind"], f"{label}: item {index} kind differs")
        require(actual["id"] == wanted["id"], f"{label}: item {index} id differs")
        if wanted["kind"] == "section":
            require(actual["level"] == wanted["level"], f"{label}: heading level for {wanted['id']}")
            require(actual["title"] == wanted["title"], f"{label}: heading title for {wanted['id']}")
            require(actual["parent"] == wanted["parent"], f"{label}: DOM parent for {wanted['id']} differs")
        elif wanted["kind"] == "paragraph":
            require(actual["text"] == normalize_text(wanted["text"]), f"{label}: paragraph text differs at {wanted['id']}")
        else:
            require(actual["caption"] == wanted["caption"], f"{label}: caption differs at {wanted['id']}")
            require(len(actual["parts"]) == len(wanted["parts"]), f"{label}: part count differs at {wanted['id']}")
            for part, wanted_part in zip(actual["parts"], wanted["parts"]):
                part_total += 1
                src = part["src"]
                require(src.startswith("data:image/"), f"{label}: image is not embedded at {wanted['id']}")
                require(part["alt"] == wanted_part["alt"], f"{label}: alt/title or part order differs at {wanted['id']}")
                require(part["path"] == wanted_part["path"], f"{label}: source path differs at {wanted['id']}")
                require(part["aria"] == "表格图像，不能传达图内单元格。", f"{label}: missing image table aria description")
                match = re.match(r"^data:(image/(?:png|jpeg));base64,(.*)$", src, flags=re.DOTALL)
                require(match is not None, f"{label}: malformed image data URL at {wanted['id']}")
                expected_media = images_by_path[wanted_part["path"]]["media_type"]
                require(match.group(1) == expected_media, f"{label}: image media differs at {wanted['id']}")
                try:
                    decoded = base64.b64decode(match.group(2), validate=True)
                except Exception as error:
                    raise CheckError(f"{label}: invalid base64 image at {wanted['id']}: {error}") from error
                source = (assets_dir / wanted_part["path"]).read_bytes()
                require(decoded == source, f"{label}: embedded bytes differ from {wanted_part['path']}")
    require(part_total == expected["parts"], f"{label}: visible image part count differs")
    # Normalized visible body text (excluding nav and alt attributes).
    mains = [node for node in root.elements() if node.tag == "main"]
    require(len(mains) == 1, f"{label}: main count mismatch")
    main = mains[0]
    visible_parts: list[str] = []

    def collect_visible(node: HtmlNode) -> None:
        if node.tag in ("script", "style", "nav"):
            return
        if node.tag in ("h1", "h2", "h3", "h4", "h5", "h6", "p", "figcaption"):
            visible_parts.append(node.text())
            return
        for child in node.children:
            if isinstance(child, HtmlNode):
                collect_visible(child)

    collect_visible(main)
    normalized_body = normalize_body(" ".join(visible_parts))
    require(normalized_body == expected["body_text"], f"{label}: normalized visible body differs")
    return {
        "anchors": len(content_nodes),
        "sections": len(expected["sections"]),
        "paragraphs": expected["paragraphs"],
        "groups": expected["groups"],
        "parts": part_total,
        "unique_images": len(expected["unique_resources"]),
        "title": titles[0],
        "body_sha256": sha256_bytes(normalized_body.encode("utf-8")),
        "outline_parents": expected["outline_parents"],
    }


def _xhtml(tag: str) -> str:
    return f"{{{XHTML_NS}}}{tag}"


def epub_outline(archive: zipfile.ZipFile, nav_name: str) -> list[tuple[str, int, str, int | None]]:
    nav = ET.fromstring(archive.read(nav_name))
    toc = None
    for candidate in nav.iter(_xhtml("nav")):
        if "toc" in candidate.attrib.get(f"{{{EPUB_NS}}}type", "").split():
            require(toc is None, "EPUB has multiple toc nav elements")
            toc = candidate
    require(toc is not None, "EPUB nav lacks toc")
    top = [child for child in list(toc) if child.tag == _xhtml("ol")]
    require(len(top) == 1, "EPUB toc must have one top-level ol")
    entries: list[tuple[str, int, str, int | None]] = []

    def walk(ol: ET.Element, depth: int, parent_index: int | None) -> None:
        for li in list(ol):
            require(li.tag == _xhtml("li"), "EPUB toc ol may contain only li")
            children = list(li)
            anchors = [child for child in children if child.tag == _xhtml("a")]
            nested = [child for child in children if child.tag == _xhtml("ol")]
            require(len(anchors) == 1 and len(nested) <= 1, "EPUB toc li shape is invalid")
            href = anchors[0].attrib.get("href", "")
            require(href.startswith("content.xhtml#"), f"EPUB nav href is not content.xhtml: {href}")
            label = normalize_text("".join(anchors[0].itertext()))
            require(label != "", "EPUB nav label is empty")
            current = len(entries)
            entries.append((href.split("#", 1)[1], depth, label, parent_index))
            if nested:
                walk(nested[0], depth + 1, current)

    walk(top[0], 1, None)
    return entries


def epub_semantics(body: ET.Element) -> tuple[list[dict[str, Any]], list[str]]:
    items: list[dict[str, Any]] = []
    errors: list[str] = []
    headings = {_xhtml(f"h{level}"): level for level in range(1, 7)}

    def visit_section(section: ET.Element, parent_id: str | None) -> None:
        sid = section.attrib.get("id", "")
        if section.attrib.get("data-content-id", "") != sid:
            errors.append(f"EPUB section data-content-id mismatch at {sid!r}")
        direct = list(section)
        section_headings = [child for child in direct if child.tag in headings]
        if len(section_headings) != 1:
            errors.append(f"EPUB section {sid} must have one direct heading")
            return
        heading = section_headings[0]
        title = normalize_text("".join(heading.itertext()))
        items.append(
            {
                "kind": "section",
                "id": sid,
                "level": headings[heading.tag],
                "title": title,
                "parent": parent_id,
            }
        )
        for child in direct:
            if child is heading:
                continue
            if child.tag == _xhtml("section"):
                visit_section(child, sid)
            elif child.tag == _xhtml("p"):
                pid = child.attrib.get("id", "")
                if child.attrib.get("data-content-id", "") != pid:
                    errors.append(f"EPUB paragraph data-content-id mismatch at {pid!r}")
                items.append(
                    {
                        "kind": "paragraph",
                        "id": pid,
                        "text": normalize_text("".join(child.itertext())),
                    }
                )
            elif child.tag == _xhtml("figure"):
                gid = child.attrib.get("id", "")
                if child.attrib.get("data-content-id", "") != gid:
                    errors.append(f"EPUB figure data-content-id mismatch at {gid!r}")
                captions = [part for part in list(child) if part.tag == _xhtml("figcaption")]
                images = [part for part in list(child) if part.tag == _xhtml("img")]
                if len(captions) != 1:
                    errors.append(f"EPUB figure {gid} must have one figcaption")
                    continue
                parts = []
                for image in images:
                    parts.append(
                        {
                            "part": len(parts) + 1,
                            "alt": image.attrib.get("alt", ""),
                            "src": image.attrib.get("src", ""),
                            "path": image.attrib.get("data-source-path", ""),
                        }
                    )
                items.append(
                    {
                        "kind": "figure",
                        "id": gid,
                        "caption": normalize_text("".join(captions[0].itertext())),
                        "parts": parts,
                    }
                )
            else:
                errors.append(f"EPUB section {sid} has unexpected child {child.tag}")

    top_sections = [child for child in list(body) if child.tag == _xhtml("section")]
    if not top_sections:
        mains = [child for child in list(body) if child.tag == _xhtml("main")]
        if len(mains) == 1:
            top_sections = [child for child in list(mains[0]) if child.tag == _xhtml("section")]
    for section in top_sections:
        visit_section(section, None)
    return items, errors


def validate_chapter_epub(
    path: Path,
    truth: dict[str, Any],
    assets_dir: Path,
    *,
    copies: int = 1,
    repeated: bool = False,
    label: str = "chapter EPUB",
) -> dict[str, Any]:
    expected = expected_semantics(truth, copies=copies, repeated=repeated)
    images_by_path = image_map(truth)
    report = check_epub.validate_package(path)
    require(report["sections"] == len(expected["sections"]), f"{label}: section count differs")
    require(report["images"] == len(expected["unique_resources"]), f"{label}: unique image count differs")
    require(report["table_groups"] == expected["groups"], f"{label}: table group count differs")
    require(report["table_parts"] == expected["parts"], f"{label}: part count differs")
    with zipfile.ZipFile(path) as archive:
        names = set(archive.namelist())
        require("EPUB/package.opf" in names and "EPUB/nav.xhtml" in names and "EPUB/content.xhtml" in names, f"{label}: missing EPUB parts")
        package = ET.fromstring(archive.read("EPUB/package.opf"))
        title = package.find(f".//{{{DC_NS}}}title")
        language = package.find(f".//{{{DC_NS}}}language")
        modified = package.find(f".//{{{OPF_NS}}}meta[@property='dcterms:modified']")
        require(title is not None and normalize_text(title.text or "") == expected["titles"][0], f"{label}: wrong dc:title")
        require(language is not None and (language.text or "") == "zh-CN", f"{label}: wrong dc:language")
        require(modified is not None and modified.text == "2026-01-01T00:00:00Z", f"{label}: wrong dcterms:modified")
        entries = epub_outline(archive, "EPUB/nav.xhtml")
        require(len(entries) == len(expected["sections"]), f"{label}: nav count differs")
        for index, ((fragment, depth, nav_label, parent_index), section) in enumerate(
            zip(entries, expected["sections"])
        ):
            require(fragment == section["id"], f"{label}: nav fragment differs at {index}")
            require(depth == section["level"], f"{label}: nav depth differs for {fragment}")
            require(nav_label == section["title"], f"{label}: nav label differs for {fragment}")
            require(parent_index == section["parent"], f"{label}: nav parent differs for {fragment}")
        content = ET.fromstring(archive.read("EPUB/content.xhtml"))
        body = content.find(_xhtml("body"))
        require(body is not None, f"{label}: content body missing")
        all_ids = [node.attrib["id"] for node in content.iter() if "id" in node.attrib]
        require(len(all_ids) == len(set(all_ids)), f"{label}: duplicate content id")
        content_nodes = [node for node in content.iter() if "data-content-id" in node.attrib]
        require(len(content_nodes) == expected["anchors"], f"{label}: content anchor count differs")
        require(
            {node.attrib["data-content-id"] for node in content_nodes}
            == {item["id"] for item in expected["items"]},
            f"{label}: content anchor IDs differ",
        )
        items, errors = epub_semantics(body)
        require(not errors, f"{label}: semantic errors: {'; '.join(errors[:5])}")
        require(len(items) == len(expected["items"]), f"{label}: semantic item count differs")
        part_total = 0
        for index, (actual, wanted) in enumerate(zip(items, expected["items"])):
            require(actual["kind"] == wanted["kind"], f"{label}: item {index} kind differs")
            require(actual["id"] == wanted["id"], f"{label}: item {index} id differs")
            if wanted["kind"] == "section":
                require(actual["level"] == wanted["level"], f"{label}: heading level differs")
                require(actual["title"] == wanted["title"], f"{label}: heading title differs")
                require(actual["parent"] == wanted["parent"], f"{label}: DOM parent differs")
            elif wanted["kind"] == "paragraph":
                require(actual["text"] == normalize_text(wanted["text"]), f"{label}: paragraph differs at {wanted['id']}")
            else:
                require(actual["caption"] == wanted["caption"], f"{label}: caption differs at {wanted['id']}")
                require(len(actual["parts"]) == len(wanted["parts"]), f"{label}: part count differs at {wanted['id']}")
                for part, wanted_part in zip(actual["parts"], wanted["parts"]):
                    part_total += 1
                    require(part["alt"] == wanted_part["alt"], f"{label}: alt or part order differs at {wanted['id']}")
                    require(part["path"] == wanted_part["path"], f"{label}: source path differs at {wanted['id']}")
                    require(part["src"] == f"images/{wanted_part['path']}", f"{label}: relative image link differs at {wanted['id']}")
                    entry_name = f"EPUB/images/{wanted_part['path']}"
                    require(entry_name in names, f"{label}: missing archive image {entry_name}")
                    require(
                        archive.read(entry_name) == (assets_dir / wanted_part["path"]).read_bytes(),
                        f"{label}: archive image bytes differ for {entry_name}",
                    )
        require(part_total == expected["parts"], f"{label}: part total differs")
        visible: list[str] = []

        def collect(node: ET.Element) -> None:
            if node.tag == _xhtml("nav"):
                return
            if node.tag in {
                _xhtml("h1"),
                _xhtml("h2"),
                _xhtml("h3"),
                _xhtml("h4"),
                _xhtml("h5"),
                _xhtml("h6"),
                _xhtml("p"),
                _xhtml("figcaption"),
            }:
                visible.append("".join(node.itertext()))
                return
            for child in list(node):
                collect(child)

        collect(body)
        normalized_body = normalize_body(" ".join(visible))
        require(normalized_body == expected["body_text"], f"{label}: normalized body differs")
        return {
            "bytes": path.stat().st_size,
            "sha256": sha256_file(path),
            "entries": len(names),
            "sections": report["sections"],
            "images": report["images"],
            "unique_images": len(expected["unique_resources"]),
            "table_groups": report["table_groups"],
            "table_parts": report["table_parts"],
            "title": normalize_text(title.text or ""),
            "body_sha256": sha256_bytes(normalized_body.encode("utf-8")),
            "outline_parents": expected["outline_parents"],
        }


def parse_inspect_output(stdout: str) -> dict[str, Any]:
    values: dict[str, Any] = {}
    for line in stdout.splitlines():
        match = re.match(r"^(levels|sections|nodes|paragraphs|groups|references|unique_resources):\s*(\d+)$", line.strip())
        if match:
            values[match.group(1)] = int(match.group(2))
        elif line.startswith("newline-warning:"):
            values["newline_warning"] = line.split(":", 1)[1].strip()
        elif line.startswith("assets="):
            values["assets"] = line.split("=", 1)[1].strip()
    return values


def run_process(
    command: list[str],
    *,
    cwd: Path = REPO_ROOT,
    timeout: int = 180,
    check: bool = False,
) -> subprocess.CompletedProcess[str]:
    try:
        completed = subprocess.run(
            command,
            cwd=str(cwd),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired as error:
        raise CheckError(f"command timed out after {timeout}s: {' '.join(command)}") from error
    if check and completed.returncode != 0:
        raise CheckError(
            f"command failed ({completed.returncode}): {' '.join(command)}\n"
            f"stdout:\n{completed.stdout}\nstderr:\n{completed.stderr}"
        )
    return completed


def cli_args(cli: Path) -> list[str]:
    return [str(cli)]


def fail_cli(
    cli: Path,
    args: list[str],
    expected_code: int,
    expected_text: str,
    label: str,
) -> tuple[int, str]:
    completed = run_process(cli_args(cli) + args, timeout=180)
    require(
        completed.returncode == expected_code,
        f"{label}: expected exit {expected_code}, got {completed.returncode}; stderr={completed.stderr.strip()[:600]}",
    )
    require(
        expected_text in completed.stderr,
        f"{label}: stderr lacks {expected_text!r}; got {completed.stderr.strip()[:600]}",
    )
    return completed.returncode, completed.stderr.strip()


def single_edition(
    cli: Path,
    input_path: Path,
    input_format: str,
    prefix: Path,
    *,
    extra: list[str] | None = None,
    epub: bool = False,
    columns: int = 1,
    scale: float = 1.25,
    web_scale: float = 1.0,
) -> subprocess.CompletedProcess[str]:
    args = [
        "edition",
        str(input_path),
        "--input-format",
        input_format,
        "--html",
        str(prefix) + ".html",
        "--png",
        str(prefix) + ".png",
        "--columns",
        str(columns),
        "--scale",
        fmt_scale(scale),
        "--web-scale",
        fmt_scale(web_scale),
        "--font-dir",
        str(FONT_DIR),
        "--body-font",
        BODY_FONT,
    ]
    if epub:
        args += ["--epub", str(prefix) + ".epub", *EPUB_META]
    if extra:
        args += extra
    return run_process(cli_args(cli) + args, timeout=180, check=True)


def inspect_structure(
    cli: Path,
    input_path: Path,
    input_format: str,
    *,
    max_input_bytes: int | None = None,
    extra: list[str] | None = None,
) -> subprocess.CompletedProcess[str]:
    args = [
        "inspect",
        str(input_path),
        "--input-format",
        input_format,
        "--assets-dir",
        str(input_path.parent),
        "--structure-only",
    ]
    if max_input_bytes is not None:
        args += ["--max-input-bytes", str(max_input_bytes)]
    if extra:
        args += extra
    return run_process(cli_args(cli) + args, timeout=60)


def png_dimensions(data: bytes) -> tuple[int, int] | None:
    if len(data) < 24 or data[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    width = int.from_bytes(data[16:20], "big")
    height = int.from_bytes(data[20:24], "big")
    return width, height


def jpeg_dimensions(data: bytes) -> tuple[int, int] | None:
    if not data.startswith(b"\xff\xd8"):
        return None
    index = 2
    while index + 4 <= len(data):
        if data[index] != 0xFF:
            index += 1
            continue
        marker = data[index + 1]
        index += 2
        if marker in (0xD8, 0xD9) or 0xD0 <= marker <= 0xD7:
            continue
        if index + 2 > len(data):
            return None
        length = int.from_bytes(data[index : index + 2], "big")
        if length < 2 or index + length > len(data):
            return None
        if marker in (0xC0, 0xC1, 0xC2, 0xC3):
            if index + 7 > len(data):
                return None
            height = int.from_bytes(data[index + 3 : index + 5], "big")
            width = int.from_bytes(data[index + 5 : index + 7], "big")
            return width, height
        index += length
    return None


def validate_source_fixture(truth: dict[str, Any]) -> dict[str, Any]:
    content = truth["content"]
    html_bytes = fixture_path(content["file"]).read_bytes()
    require(len(html_bytes) == content["bytes"], "source chapter.html byte length mismatch")
    require(sha256_bytes(html_bytes) == content["sha256"], "source chapter.html SHA-256 mismatch")
    html_text = html_bytes.decode("utf-8")
    require(len(html_text) == content["codepoints"], "source chapter.html code point count mismatch")
    require(html_text.count("\n") == content["lines"], "source chapter.html line count mismatch")
    json_truth = truth["json_truth"]
    for key, values in json_truth.items():
        if not isinstance(values, dict):
            continue
        path = fixture_path(values["file"])
        raw = path.read_bytes()
        require(len(raw) == values["bytes"], f"source {values['file']} byte length mismatch")
        if values.get("strict"):
            require(json.loads(raw.decode("utf-8"))["Code"] == 200, "strict JSON envelope is invalid")
    images = []
    for item in truth["images"]:
        path = fixture_path(item["path"])
        data = path.read_bytes()
        if item["format"] == "png":
            dims = png_dimensions(data)
        else:
            dims = jpeg_dimensions(data)
        require(dims == (item["width"], item["height"]), f"source image dimensions differ for {item['path']}")
        images.append(
            {
                "path": item["path"],
                "bytes": len(data),
                "sha256": sha256_bytes(data),
                "dimensions": list(dims),
            }
        )
    require(truth["counts"]["outline"] if "outline" in truth["counts"] else True, "unreachable")
    expected = expected_semantics(truth)
    require(expected["anchors"] == 39, "expected semantic anchor count must be 39")
    require(len(expected["sections"]) == 7 and expected["paragraphs"] == 29, "fixture outline/paragraph counts changed")
    require(expected["groups"] == 3 and expected["parts"] == 4, "fixture figure counts changed")
    return {
        "html": {
            "bytes": len(html_bytes),
            "sha256": content["sha256"],
            "bytes_declared": content["bytes"],
            "codepoints": content["codepoints"],
            "lines": content["lines"],
        },
        "json": {
            "bytes": json_truth["chapter.json"]["bytes"],
            "sha256": sha256_file(fixture_path("chapter.json")),
        },
        "multiline": {
            "bytes": json_truth["multiline.txt"]["bytes"],
            "sha256": sha256_file(fixture_path("multiline.txt")),
        },
        "images": images,
        "semantic_anchors": expected["anchors"],
        "outline_parents": expected["outline_parents"],
    }


def make_repeated_html(source_html: str) -> str:
    require(source_html.count("tables/b2.jpg") == 1, "source must contain one b2.jpg reference")
    require(source_html.count("tables/c.png") == 1, "source must contain one c.png reference")
    return source_html.replace("tables/b2.jpg", "tables/b1.jpg").replace("tables/c.png", "tables/a.png")


def make_long_html(source_html: str, copies: int) -> str:
    marker = '<div class="ChapterWrap Content"'
    require(source_html.startswith(marker), "source chapter must start with a ChapterWrap block")
    chunks = re.split(f"(?={re.escape(marker)})", source_html)
    chunks = [chunk for chunk in chunks if chunk.strip()]
    require(len(chunks) == 7, f"source chapter must have seven ChapterWrap blocks, found {len(chunks)}")
    root, rest = chunks[0], chunks[1:]
    output = [root.rstrip("\n")]
    for copy_index in range(copies):
        prefix = "" if copy_index == 0 else f"r{copy_index:02d}-"
        for chunk in rest:
            cloned = chunk
            if prefix:
                cloned = re.sub(r'(data-id|id)="([^"]+)"', lambda m: f'{m.group(1)}="{prefix}{m.group(2)}"', cloned)
            output.append(cloned.rstrip("\n"))
    return "\n".join(output) + "\n"


def make_near_limit_html(source_html: str, size: int) -> str:
    raw = source_html.encode("utf-8")
    require(len(raw) < size, "near-limit target must exceed source bytes")
    padded = raw + b"\n" + b" " * (size - len(raw) - 1)
    require(len(padded) == size, "near-limit padding arithmetic failed")
    return padded.decode("utf-8")


def copy_tables(destination: Path) -> None:
    tables = destination / "tables"
    tables.mkdir(parents=True, exist_ok=True)
    for name in ("a.png", "b1.jpg", "b2.jpg", "c.png"):
        shutil.copyfile(fixture_path(f"tables/{name}"), tables / name)


def validate_print_pngs(pages: list[dict[str, Any]], scale: float, label: str) -> None:
    expected = (525, 744) if abs(scale - 1.25) < 1e-9 else (840, 1190)
    for page in pages:
        data = page["path"].read_bytes()
        require(png_dimensions(data) == expected, f"{label}: {page['name']} dimensions differ from {expected}")
        require(page["bytes"] == len(data), f"{label}: {page['name']} byte count differs")


def parse_book_manifest(book_dir: Path, label: str) -> dict[str, Any]:
    manifest_path = book_dir / "manifest.tsv"
    require(manifest_path.is_file(), f"{label}: missing manifest.tsv")
    raw = manifest_path.read_text(encoding="utf-8")
    require(raw.endswith("\n"), f"{label}: manifest lacks trailing newline")
    lines = raw.split("\n")[:-1]
    require(lines and lines[0] == "format_version\t1", f"{label}: bad format_version")
    fields: dict[str, str] = {}
    index = 1
    while index < len(lines) and "\t" in lines[index]:
        key, value = lines[index].split("\t", 1)
        if key == "page":
            break
        fields[key] = value
        index += 1
    require("page_count" in fields and fields["page_count"].isdigit(), f"{label}: missing page_count")
    page_count = int(fields["page_count"])
    require("index_file" in fields and "index_bytes" in fields, f"{label}: missing index fields")
    require(index < len(lines) and lines[index] == "page\tfile\twidth_px\theight_px\tscale\tbytes", f"{label}: bad page header")
    page_rows = lines[index + 1 :]
    require(len(page_rows) == page_count, f"{label}: manifest page row count differs")
    pages = []
    for number, row in enumerate(page_rows, 1):
        cells = row.split("\t")
        require(len(cells) == 6, f"{label}: malformed page row {row!r}")
        page, name, width, height, scale, size = cells
        require(page == str(number), f"{label}: non-sequential page row {page}")
        require(name == f"page-{number:04}.png", f"{label}: wrong page filename {name}")
        require(width.isdigit() and height.isdigit() and size.isdigit(), f"{label}: bad numeric page fields")
        path = book_dir / name
        require(path.is_file(), f"{label}: missing page file {name}")
        data = path.read_bytes()
        require(len(data) == int(size), f"{label}: page byte size mismatch for {name}")
        require(png_dimensions(data) == (int(width), int(height)), f"{label}: PNG size mismatch for {name}")
        pages.append(
            {
                "number": number,
                "name": name,
                "path": path,
                "width": int(width),
                "height": int(height),
                "scale": scale,
                "bytes": int(size),
                "sha256": sha256_bytes(data),
            }
        )
    index_path = book_dir / fields["index_file"]
    require(index_path.is_file(), f"{label}: missing index_file")
    require(index_path.stat().st_size == int(fields["index_bytes"]), f"{label}: index_bytes mismatch")
    result = {
        "fields": fields,
        "pages": pages,
        "page_count": page_count,
        "index_path": index_path,
        "index_bytes": index_path.stat().st_size,
        "index_sha256": sha256_file(index_path),
    }
    if "epub_file" in fields:
        require("epub_bytes" in fields, f"{label}: epub_file without epub_bytes")
        epub_path = book_dir / fields["epub_file"]
        require(epub_path.is_file(), f"{label}: missing epub_file")
        require(epub_path.stat().st_size == int(fields["epub_bytes"]), f"{label}: epub_bytes mismatch")
        result["epub_path"] = epub_path
        result["epub_bytes"] = epub_path.stat().st_size
        result["epub_sha256"] = sha256_file(epub_path)
    expected_names = {fields["index_file"], "manifest.tsv"} | {page["name"] for page in pages}
    if "epub_file" in fields:
        expected_names.add(fields["epub_file"])
    require(
        {path.name for path in book_dir.iterdir()} == expected_names,
        f"{label}: unexpected or missing files in book directory",
    )
    return result


def directory_snapshot(root: Path) -> dict[str, str]:
    snapshot: dict[str, str] = {}
    for path in sorted(root.rglob("*")):
        if path.is_file():
            snapshot[str(path.relative_to(root))] = sha256_file(path)
        elif path.is_dir():
            snapshot[str(path.relative_to(root)) + "/"] = "dir"
    return snapshot


def book_command(
    cli: Path,
    input_path: Path,
    input_format: str,
    book_dir: Path,
    *,
    columns: int,
    scale: float,
    web_scale: float = 1.0,
    epub: bool = True,
    extra: list[str] | None = None,
) -> list[str]:
    args = [
        "edition",
        str(input_path),
        "--input-format",
        input_format,
        "--book-dir",
        str(book_dir),
        "--columns",
        str(columns),
        "--scale",
        fmt_scale(scale),
        "--web-scale",
        fmt_scale(web_scale),
        "--font-dir",
        str(FONT_DIR),
        "--body-font",
        BODY_FONT,
    ]
    if epub:
        args += ["--epub", "publication.epub", *EPUB_META]
    if extra:
        args += extra
    return cli_args(cli) + args


def deterministic_checks(
    cli: Path,
    work: Path,
    truth: dict[str, Any],
    results: dict[str, Any],
    failures: list[str],
) -> None:
    """Offline, no-network, no-browser checks shared by both modes."""
    def section(name: str, func: Any) -> Any:
        try:
            value = func()
            results.setdefault("deterministic", {})[name] = value
            print(f"PASS {name}")
            return value
        except Exception as error:
            failures.append(f"{name}: {error}")
            print(f"FAIL {name}: {error}")
            return None

    source = section("source.fixture", lambda: validate_source_fixture(truth))
    results["source"] = source

    # Three carriers: strict HTML, strict JSON and compatibility multiline JSON.
    carriers_dir = work / "carriers"
    carriers_dir.mkdir(parents=True, exist_ok=True)

    def three_carriers() -> dict[str, Any]:
        output: dict[str, Any] = {}
        hashes: dict[str, dict[str, str]] = {}
        for name, filename, input_format, extra in CARRIERS:
            prefix = carriers_dir / name
            completed = single_edition(
                cli,
                fixture_path(filename),
                input_format,
                prefix,
                extra=extra,
                epub=True,
                web_scale=1.0,
            )
            warning = completed.stderr.strip()
            if name == "chapter-multiline":
                require("warning: raw line break" in warning or "newline" in warning, "compatible JSON carrier did not warn about newlines")
            html_path = Path(str(prefix) + ".html")
            png_path = Path(str(prefix) + ".png")
            epub_path = Path(str(prefix) + ".epub")
            for suffix, path in (("html", html_path), ("png", png_path), ("epub", epub_path)):
                require(path.is_file() and path.stat().st_size > 0, f"{name}.{suffix} missing")
            html_info = validate_chapter_html(html_path.read_text(encoding="utf-8"), truth, CHAPTER_DIR, label=name)
            epub_info = validate_chapter_epub(epub_path, truth, CHAPTER_DIR, label=name)
            png_dims = png_dimensions(png_path.read_bytes())
            require(png_dims == (525, 744), f"{name}: print PNG dimensions {png_dims} != (525, 744)")
            inspect = inspect_structure(cli, fixture_path(filename), input_format, extra=extra)
            require(inspect.returncode == 0, f"{name}: inspect failed: {inspect.stderr}")
            parsed = parse_inspect_output(inspect.stdout)
            require(parsed.get("sections") == 7, f"{name}: inspect sections != 7")
            require(parsed.get("nodes") == 39, f"{name}: inspect nodes != 39")
            require(parsed.get("paragraphs") == 29, f"{name}: inspect paragraphs != 29")
            require(parsed.get("groups") == 3 and parsed.get("references") == 4 and parsed.get("unique_resources") == 4, f"{name}: inspect group/reference counts differ")
            output[name] = {
                "html_bytes": html_path.stat().st_size,
                "html_sha256": html_info.get("body_sha256"),
                "png_bytes": png_path.stat().st_size,
                "png_dimensions": list(png_dims),
                "epub_bytes": epub_path.stat().st_size,
                "epub_sha256": epub_info["sha256"],
                "inspect": parsed,
                "html": html_info,
                "epub": epub_info,
                "paths": {
                    "html": html_path,
                    "png": png_path,
                    "epub": epub_path,
                },
            }
            hashes[name] = {
                "html": sha256_file(html_path),
                "png": sha256_file(png_path),
                "epub": sha256_file(epub_path),
            }
        baseline = hashes["chapter-html"]
        for name, entry in hashes.items():
            require(entry == baseline, f"{name}: carrier outputs are not byte-identical to strict HTML carrier")
        output["hashes"] = baseline
        return output

    carriers = section("three_carriers.identical_and_independent", three_carriers)

    # Print scales and columns, plus index/EPUB invariance.
    def print_layouts() -> dict[str, Any]:
        require(carriers is not None, "three-carrier baseline unavailable")
        baseline_index = carriers["chapter-html"]["paths"]["html"].read_bytes()
        baseline_epub = carriers["chapter-html"]["paths"]["epub"].read_bytes()
        books_root = work / "books"
        books_root.mkdir(parents=True, exist_ok=True)
        combos: dict[str, Any] = {}
        for columns, scale, expected_pages in PRINT_COMBOS:
            key = f"c{columns}-s{fmt_scale(scale).replace('.', '_')}"
            book_dir = books_root / key
            command = book_command(
                cli,
                fixture_path("chapter.json"),
                "chapter-json",
                book_dir,
                columns=columns,
                scale=scale,
                web_scale=1.0,
                epub=True,
            )
            run_process(command, timeout=180, check=True)
            book = parse_book_manifest(book_dir, key)
            require(book["page_count"] == expected_pages, f"{key}: expected {expected_pages} pages, got {book['page_count']}")
            validate_print_pngs(book["pages"], scale, key)
            require(book["index_path"].read_bytes() == baseline_index, f"{key}: index.html differs from single HTML")
            require(book["epub_path"].read_bytes() == baseline_epub, f"{key}: EPUB differs from single EPUB")
            for page in book["pages"]:
                require(page["scale"] == fmt_scale(scale), f"{key}: manifest scale differs")
            html_info = validate_chapter_html(book["index_path"].read_text(encoding="utf-8"), truth, CHAPTER_DIR, label=key)
            epub_info = validate_chapter_epub(book["epub_path"], truth, CHAPTER_DIR, label=key)
            combos[key] = {
                "columns": columns,
                "scale": scale,
                "page_count": book["page_count"],
                "dimensions": [book["pages"][0]["width"], book["pages"][0]["height"]],
                "total_bytes": sum(page["bytes"] for page in book["pages"]) + book["index_bytes"] + book["epub_bytes"] + (book_dir / "manifest.tsv").stat().st_size,
                "index_sha256": book["index_sha256"],
                "epub_sha256": book["epub_sha256"],
                "page_sha256": [page["sha256"] for page in book["pages"]],
                "book_dir": book_dir,
                "book": book,
                "html": html_info,
                "epub": epub_info,
            }
        return combos

    books = section("print.columns_and_scales", print_layouts)

    # Repeated assets.
    def repeated_assets() -> dict[str, Any]:
        root = work / "repeated"
        root.mkdir(parents=True, exist_ok=True)
        copy_tables(root)
        source = fixture_path("chapter.html").read_text(encoding="utf-8")
        repeated_html = make_repeated_html(source)
        input_path = root / "repeated-input.html"
        input_path.write_text(repeated_html, encoding="utf-8")
        inspect = inspect_structure(cli, input_path, "chapter-html")
        require(inspect.returncode == 0, f"repeated inspect failed: {inspect.stderr}")
        parsed = parse_inspect_output(inspect.stdout)
        require(parsed.get("nodes") == 39 and parsed.get("groups") == 3, "repeated inspect semantic counts differ")
        require(parsed.get("references") == 4 and parsed.get("unique_resources") == 2, f"repeated inspect references: {parsed}")
        prefix = root / "repeated"
        single_edition(cli, input_path, "chapter-html", prefix, epub=True, web_scale=1.0)
        html_info = validate_chapter_html(
            Path(str(prefix) + ".html").read_text(encoding="utf-8"),
            truth,
            root,
            repeated=True,
            label="repeated-assets HTML",
        )
        epub_info = validate_chapter_epub(
            Path(str(prefix) + ".epub"),
            truth,
            root,
            repeated=True,
            label="repeated-assets EPUB",
        )
        with zipfile.ZipFile(Path(str(prefix) + ".epub")) as archive:
            image_entries = [name for name in archive.namelist() if name.startswith("EPUB/images/")]
            require(len(image_entries) == 2, f"repeated EPUB must share two image entries, got {image_entries}")
        html_text = Path(str(prefix) + ".html").read_text(encoding="utf-8")
        require(html_text.count("<img ") == 4, "repeated HTML must display all four occurrences")
        repeat_book_dir = root / "repeated-book"
        run_process(
            book_command(cli, input_path, "chapter-html", repeat_book_dir, columns=2, scale=1.25),
            timeout=180,
            check=True,
        )
        book = parse_book_manifest(repeat_book_dir, "repeated-book")
        require(book["page_count"] >= 1, "repeated book produced no pages")
        validate_chapter_epub(book["epub_path"], truth, root, repeated=True, label="repeated-book EPUB")
        return {
            "inspect": parsed,
            "html": html_info,
            "epub": epub_info,
            "book_pages": book["page_count"],
            "book_bytes": book["epub_bytes"],
            "paths": {"root": root, "input": input_path, "html": Path(str(prefix) + ".html"), "epub": Path(str(prefix) + ".epub")},
        }

    repeated = section("controls.repeated_assets", repeated_assets)

    # Near/over input boundary and source-read parse structure.
    def budget_controls() -> dict[str, Any]:
        root = work / "budgets"
        root.mkdir(parents=True, exist_ok=True)
        copy_tables(root)
        source = fixture_path("chapter.html").read_text(encoding="utf-8")
        near_path = root / "near-limit.html"
        near_path.write_text(make_near_limit_html(source, NEAR_LIMIT_BYTES), encoding="utf-8")
        require(near_path.stat().st_size == NEAR_LIMIT_BYTES, "near-limit input size differs")
        exact = inspect_structure(cli, near_path, "chapter-html", max_input_bytes=NEAR_LIMIT_BYTES)
        require(exact.returncode == 0, f"exact input budget failed: {exact.stderr}")
        over_code, over_err = fail_cli(
            cli,
            [
                "inspect",
                str(near_path),
                "--input-format",
                "chapter-html",
                "--assets-dir",
                str(root),
                "--structure-only",
                "--max-input-bytes",
                str(NEAR_LIMIT_BYTES - 1),
            ],
            3,
            f"{NEAR_LIMIT_BYTES} bytes exceed --max-input-bytes",
            "over-input-budget",
        )
        require(not list(root.glob("near-limit.*.out")), "over-budget input unexpectedly wrote output")
        require(books is not None, "print baseline unavailable for output/page budgets")
        base_key = "c1-s1_25"
        base = books[base_key]
        base_dir: Path = base["book_dir"]
        total = sum(path.stat().st_size for path in base_dir.iterdir() if path.is_file())
        base_snapshot = directory_snapshot(base_dir)
        # Exact page budget passes; one fewer fails without a manifest.
        near_pages = root / "near-pages"
        run_process(
            book_command(
                cli,
                fixture_path("chapter.json"),
                "chapter-json",
                near_pages,
                columns=1,
                scale=1.25,
                extra=["--max-pages", "5"],
            ),
            timeout=180,
            check=True,
        )
        near_pages_manifest = parse_book_manifest(near_pages, "near-pages")
        require(near_pages_manifest["page_count"] == 5, "exact page budget changed page count")
        require(directory_snapshot(near_pages) == base_snapshot, "exact page budget output differs from baseline")
        over_pages = root / "over-pages"
        page_code, page_err = fail_cli(
            cli,
            book_command(
                cli,
                fixture_path("chapter.json"),
                "chapter-json",
                over_pages,
                columns=1,
                scale=1.25,
                extra=["--max-pages", "4"],
            )[1:],
            3,
            "document has 5 pages",
            "over-page-budget",
        )
        require(not over_pages.exists(), "over-page-budget left a book directory")
        # Exact cumulative output budget passes; one byte under fails and rolls back.
        # The CLI reserves a small conservative manifest estimate in addition to
        # the bytes written, so find the actual minimal passing budget instead
        # of assuming it equals the final sum of files.
        probe_root = root / "budget-probe"
        probe_root.mkdir()

        def output_budget_passes(limit: int) -> bool:
            trial = probe_root / f"t{limit}"
            if trial.exists():
                shutil.rmtree(trial)
            command = book_command(
                cli,
                fixture_path("chapter.json"),
                "chapter-json",
                trial,
                columns=1,
                scale=1.25,
                extra=["--max-output-bytes", str(limit)],
            )
            completed = run_process(command, timeout=180)
            if completed.returncode == 0:
                shutil.rmtree(trial, ignore_errors=True)
                return True
            require(not trial.exists(), f"failed output-budget trial left directory at limit {limit}")
            return False

        low = 0
        high = total + 4096
        require(output_budget_passes(high), "high output-budget probe did not pass")
        while low + 1 < high:
            middle = (low + high) // 2
            if output_budget_passes(middle):
                high = middle
            else:
                low = middle
        exact_output_budget = high
        shutil.rmtree(probe_root, ignore_errors=True)
        near_bytes = root / "near-bytes"
        run_process(
            book_command(
                cli,
                fixture_path("chapter.json"),
                "chapter-json",
                near_bytes,
                columns=1,
                scale=1.25,
                extra=["--max-output-bytes", str(exact_output_budget)],
            ),
            timeout=180,
            check=True,
        )
        require(directory_snapshot(near_bytes) == base_snapshot, "exact output budget output differs from baseline")
        over_bytes = root / "over-bytes"
        byte_code, byte_err = fail_cli(
            cli,
            book_command(
                cli,
                fixture_path("chapter.json"),
                "chapter-json",
                over_bytes,
                columns=1,
                scale=1.25,
                extra=["--max-output-bytes", str(exact_output_budget - 1)],
            )[1:],
            4,
            "--max-output-bytes",
            "over-output-budget",
        )
        require(not over_bytes.exists(), "over-output-budget left a book directory or manifest")
        # Protected existing book directory and single-file sentinel are not overwritten or deleted.
        protected_book = root / "protected-book"
        protected_book.mkdir()
        (protected_book / "keep.txt").write_bytes(b"external book sentinel\n")
        protected_before = directory_snapshot(protected_book)
        protected_code, protected_err = fail_cli(
            cli,
            book_command(
                cli,
                fixture_path("chapter.json"),
                "chapter-json",
                protected_book,
                columns=1,
                scale=1.25,
            )[1:],
            5,
            "already exists",
            "protected-book",
        )
        require(directory_snapshot(protected_book) == protected_before, "protected book directory changed after failure")
        require(not (protected_book / "manifest.tsv").exists(), "protected book gained a manifest")
        sentinel_html = root / "protected.html"
        sentinel_bytes = b"keep this single target sentinel\n"
        sentinel_html.write_bytes(sentinel_bytes)
        single_code, single_err = fail_cli(
            cli,
            [
                "edition",
                str(fixture_path("chapter.json")),
                "--input-format",
                "chapter-json",
                "--html",
                str(sentinel_html),
                "--png",
                str(root / "protected.png"),
                "--epub",
                str(root / "protected.epub"),
                *EPUB_META,
                "--font-dir",
                str(FONT_DIR),
                "--body-font",
                BODY_FONT,
            ],
            5,
            "already exists",
            "protected-single-target",
        )
        require(sentinel_html.read_bytes() == sentinel_bytes, "protected HTML sentinel was overwritten or deleted")
        require(not (root / "protected.png").exists() and not (root / "protected.epub").exists(), "failed single export left companion files")
        return {
            "input": {
                "size": NEAR_LIMIT_BYTES,
                "exact_code": exact.returncode,
                "over_code": over_code,
                "over_stderr": over_err,
            },
            "pages": {"exact": 5, "over_code": page_code, "over_stderr": page_err},
            "bytes": {
                "file_sum": total,
                "exact_budget": exact_output_budget,
                "exact_code": 0,
                "over_code": byte_code,
                "over_stderr": byte_err,
            },
            "protected": {
                "book_code": protected_code,
                "book_stderr": protected_err,
                "single_code": single_code,
                "single_stderr": single_err,
            },
            "base_snapshot": base_snapshot,
        }

    budgets = section("controls.budgets_and_protected_targets", budget_controls)

    # Missing continuation image (table 2, part 2) must fail before any output exists.
    def missing_asset_control() -> dict[str, Any]:
        root = work / "missing-asset"
        assets = root / "assets"
        copy_tables(assets)
        missing = assets / "tables" / "b2.jpg"
        missing.unlink()
        out = root / "out"
        out.mkdir(parents=True)
        code, stderr = fail_cli(
            cli,
            [
                "edition",
                str(fixture_path("chapter.json")),
                "--input-format",
                "chapter-json",
                "--assets-dir",
                str(assets),
                "--html",
                str(out / "chapter.html"),
                "--png",
                str(out / "chapter.png"),
                "--epub",
                str(out / "chapter.epub"),
                *EPUB_META,
                "--font-dir",
                str(FONT_DIR),
                "--body-font",
                BODY_FONT,
            ],
            3,
            'figure image "tables/b2.jpg": No such file or directory',
            "missing-continuation-asset",
        )
        require(not any(out.iterdir()), "missing continuation asset left outputs or partial files")
        inspect = run_process(
            cli_args(cli)
            + [
                "inspect",
                str(fixture_path("chapter.json")),
                "--input-format",
                "chapter-json",
                "--assets-dir",
                str(assets),
                "--structure-only",
            ],
            timeout=120,
        )
        # --structure-only skips assets; the full inspect must report the missing part
        # and stay read-only.
        inspect_full = run_process(
            cli_args(cli)
            + [
                "inspect",
                str(fixture_path("chapter.json")),
                "--input-format",
                "chapter-json",
                "--assets-dir",
                str(assets),
            ],
            timeout=120,
        )
        require(inspect.returncode == 0, f"structure-only inspect unexpectedly failed: {inspect.stderr}")
        require(inspect_full.returncode == 3, f"full inspect exit {inspect_full.returncode} != 3")
        require("tables/b2.jpg" in inspect_full.stdout + inspect_full.stderr, "full inspect did not name missing tables/b2.jpg")
        require(not any(out.iterdir()), "missing-asset checks created output files")
        return {
            "exit_code": code,
            "stderr": stderr,
            "inspect_exit_code": inspect_full.returncode,
            "inspect_excerpt": [line for line in inspect_full.stdout.splitlines() if "b2.jpg" in line][:2],
            "outputs": 0,
        }

    missing_asset = section("controls.missing_asset", missing_asset_control)
    results["controls"] = {"repeated": repeated, "budgets": budgets, "missing_asset": missing_asset}

    # Long chapter deterministic artifact and independent validation (no timing yet).
    def long_chapter() -> dict[str, Any]:
        root = work / "long"
        root.mkdir(parents=True, exist_ok=True)
        copy_tables(root)
        source = fixture_path("chapter.html").read_text(encoding="utf-8")
        long_path = root / "long-input.html"
        long_path.write_text(make_long_html(source, LONG_COPIES), encoding="utf-8")
        inspect = inspect_structure(cli, long_path, "chapter-html")
        require(inspect.returncode == 0, f"long inspect failed: {inspect.stderr}")
        parsed = parse_inspect_output(inspect.stdout)
        long_expected = expected_semantics(truth, copies=LONG_COPIES)
        require(parsed.get("sections") == len(long_expected["sections"]), f"long sections differ: {parsed}")
        require(parsed.get("nodes") == long_expected["anchors"], f"long nodes differ: {parsed}")
        require(parsed.get("paragraphs") == long_expected["paragraphs"], f"long paragraphs differ: {parsed}")
        require(parsed.get("groups") == long_expected["groups"], f"long groups differ: {parsed}")
        require(parsed.get("references") == sum(len(item["parts"]) for item in long_expected["items"] if item["kind"] == "figure"), f"long references differ: {parsed}")
        require(parsed.get("unique_resources") == len(long_expected["unique_resources"]), f"long unique resources differ: {parsed}")
        prefix = root / "long"
        single_edition(cli, long_path, "chapter-html", prefix, epub=True, web_scale=1.0)
        html_info = validate_chapter_html(
            Path(str(prefix) + ".html").read_text(encoding="utf-8"),
            truth,
            root,
            copies=LONG_COPIES,
            label="long HTML",
        )
        epub_info = validate_chapter_epub(
            Path(str(prefix) + ".epub"),
            truth,
            root,
            copies=LONG_COPIES,
            label="long EPUB",
        )
        long_book_dir = root / "long-book"
        run_process(
            book_command(cli, long_path, "chapter-html", long_book_dir, columns=2, scale=1.25),
            timeout=180,
            check=True,
        )
        book = parse_book_manifest(long_book_dir, "long-book")
        require(book["page_count"] > 0, "long book produced no pages")
        validate_chapter_epub(book["epub_path"], truth, root, copies=LONG_COPIES, label="long-book EPUB")
        return {
            "copies": LONG_COPIES,
            "inspect": parsed,
            "html": html_info,
            "epub": epub_info,
            "book_pages": book["page_count"],
            "book_dir": long_book_dir,
            "book": book,
            "paths": {"root": root, "input": long_path, "prefix": prefix},
        }

    long_info = section("long_chapter.structure_and_book", long_chapter)
    results["long"] = long_info

    # Quick deterministic boundary proof on the exact source size.
    def source_boundary() -> dict[str, Any]:
        size = fixture_path("chapter.json").stat().st_size
        exact = inspect_structure(cli, fixture_path("chapter.json"), "chapter-json", max_input_bytes=size)
        require(exact.returncode == 0, f"source exact input budget failed: {exact.stderr}")
        over = inspect_structure(cli, fixture_path("chapter.json"), "chapter-json", max_input_bytes=size - 1)
        require(over.returncode == 3 and f"{size} bytes exceed --max-input-bytes" in over.stderr, "source over input budget behavior differs")
        return {"bytes": size, "exact_code": exact.returncode, "over_code": over.returncode}

    section("controls.source_input_boundary", source_boundary)


# ---------------------------------------------------------------------------
# Full-mode measurements: viewer headless, RSS, cancellation and browser matrix.
# ---------------------------------------------------------------------------


def time_prefix() -> tuple[list[str], str]:
    time_bin = shutil.which("time") or "/usr/bin/time"
    if sys.platform == "darwin" and Path("/usr/bin/time").exists():
        return ["/usr/bin/time", "-l"], "darwin"
    if Path(time_bin).exists():
        return [time_bin, "-v"], "gnu"
    return [], "none"


def parse_peak_rss(stderr: str, kind: str) -> int | None:
    if kind == "darwin":
        match = re.search(r"(\d+)\s+maximum resident set size", stderr)
        return int(match.group(1)) if match else None
    if kind == "gnu":
        match = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", stderr)
        return int(match.group(1)) * 1024 if match else None
    return None


@dataclass
class MeasuredResult:
    command: list[str]
    returncode: int
    wall_ms: float
    stdout: str
    stderr: str
    rss_bytes: int | None
    timed_out: bool = False


def run_measured(
    command: list[str],
    *,
    cwd: Path = REPO_ROOT,
    timeout: float = 180.0,
) -> MeasuredResult:
    prefix, kind = time_prefix()
    full = prefix + command
    start = time.perf_counter()
    try:
        completed = subprocess.run(
            full,
            cwd=str(cwd),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
        wall_ms = (time.perf_counter() - start) * 1000.0
        return MeasuredResult(
            command=command,
            returncode=completed.returncode,
            wall_ms=wall_ms,
            stdout=completed.stdout,
            stderr=completed.stderr,
            rss_bytes=parse_peak_rss(completed.stderr, kind),
        )
    except subprocess.TimeoutExpired as error:
        wall_ms = (time.perf_counter() - start) * 1000.0
        stdout = error.stdout.decode() if isinstance(error.stdout, bytes) else (error.stdout or "")
        stderr = error.stderr.decode() if isinstance(error.stderr, bytes) else (error.stderr or "")
        return MeasuredResult(command=command, returncode=-999, wall_ms=wall_ms, stdout=stdout, stderr=stderr, rss_bytes=None, timed_out=True)


def host_read_measurement(input_path: Path, used_paths: list[str]) -> dict[str, Any]:
    assets = [CHAPTER_DIR / relative for relative in used_paths]
    fonts = sorted(path for path in FONT_DIR.iterdir() if path.is_file())
    total = input_path.stat().st_size + sum(path.stat().st_size for path in assets) + sum(path.stat().st_size for path in fonts)
    samples: list[float] = []
    for _ in range(5):
        start = time.perf_counter()
        _ = input_path.read_bytes()
        for path in assets:
            _ = path.read_bytes()
        for path in fonts:
            _ = path.read_bytes()
        samples.append((time.perf_counter() - start) * 1000.0)
    return {"bytes": total, "median_ms": round(statistics.median(samples), 3), "samples_ms": [round(value, 3) for value in samples]}


def viewer_path(explicit: str | None) -> Path | None:
    candidates: list[Path] = []
    if explicit:
        candidates.append(Path(explicit))
    env = os.environ.get("INKFACET_VIEWER")
    if env:
        candidates.append(Path(env))
    candidates += [
        REPO_ROOT / "target/viewer/release/inkfacet-viewer",
        REPO_ROOT / "target/viewer/debug/inkfacet-viewer",
    ]
    for candidate in candidates:
        path = candidate if candidate.is_absolute() else REPO_ROOT / candidate
        if path.is_file() and os.access(path, os.X_OK):
            return path
    return None


def parse_viewer_output(text: str, result: dict[str, Any] | None = None) -> dict[str, Any]:
    info: dict[str, Any] = result if result is not None else {}
    first_frame = re.search(r"First frame ready in ([0-9.]+)\s*(ns|µs|ms|s)", text)
    if first_frame:
        value = float(first_frame.group(1))
        unit = first_frame.group(2)
        factor = {"ns": 1e-6, "µs": 1e-3, "ms": 1.0, "s": 1000.0}[unit]
        info["first_frame_ms"] = round(value * factor, 3)
    local = re.search(
        r"Local (\S+) edition: .*? \| (\d+) pages, (\d+) column, (\d+) source bytes, (\d+) image snapshot",
        text,
    )
    if local:
        info["format"] = local.group(1)
        info["pages"] = int(local.group(2))
        info["columns"] = int(local.group(3))
        info["source_bytes"] = int(local.group(4))
        info["snapshots"] = int(local.group(5))
    anchors = re.search(r"layout anchors: (\d+)", text)
    if anchors:
        info["layout_anchors"] = int(anchors.group(1))
    memory = re.search(r"memory: (.*)", text)
    if memory:
        info["memory"] = memory.group(1).strip()
    web = re.findall(r"Web (\d+)%: (\d+) bytes \(print compiles (\d+)\)", text)
    if web:
        info["web"] = [{"scale": int(scale), "bytes": int(bytes_), "print_compiles": int(compiles)} for scale, bytes_, compiles in web]
    stats_line = next((line for line in text.splitlines() if line.strip().startswith("Stats {")), None)
    if stats_line is not None:
        info["stats"] = {key: int(value) for key, value in re.findall(r"(\w+):\s*(\d+)", stats_line)}
    frames = []
    for match in re.finditer(r"page (\d+)/(\d+) at ([0-9.]+) px/pt, (\d+)x(\d+),.*?retained (\d+) B", text):
        frames.append(
            {
                "page": int(match.group(1)),
                "pages": int(match.group(2)),
                "zoom": float(match.group(3)),
                "width": int(match.group(4)),
                "height": int(match.group(5)),
                "retained": int(match.group(6)),
            }
        )
    if frames:
        info["frames"] = frames
    info["all_frames_retained_max"] = max((frame["retained"] for frame in frames), default=None)
    return info


def parse_captured_viewer_lines(timed_lines: list[tuple[float, str]]) -> dict[str, Any]:
    text = "\n".join(line for _, line in timed_lines)
    info = parse_viewer_output(text)
    frame_times: list[tuple[float, int, float]] = []
    for timestamp, line in timed_lines:
        match = re.search(r"page (\d+)/(\d+) at ([0-9.]+) px/pt", line)
        if match:
            frame_times.append((timestamp, int(match.group(1)), float(match.group(3))))
    warm: list[float] = []
    jumps: list[float] = []
    zooms: list[float] = []
    for (t0, page0, zoom0), (t1, page1, zoom1) in zip(frame_times, frame_times[1:]):
        gap = (t1 - t0) * 1000.0
        warm.append(gap)
        if page1 != page0:
            jumps.append(gap)
        elif zoom1 != zoom0:
            zooms.append(gap)
    if warm:
        info["warm_frame_median_ms"] = round(statistics.median(warm), 3)
        info["warm_frame_max_ms"] = round(max(warm), 3)
    if jumps:
        info["page_jump_median_ms"] = round(statistics.median(jumps), 3)
    if zooms:
        info["zoom_switch_median_ms"] = round(statistics.median(zooms), 3)
    return info


def run_viewer_probe(viewer: Path, input_path: Path, input_format: str) -> tuple[MeasuredResult, list[tuple[float, str]]]:
    prefix, kind = time_prefix()
    command = [
        str(viewer),
        "--headless",
        str(input_path),
        "--input-format",
        input_format,
        "--font-dir",
        str(FONT_DIR),
        "--body-font",
        BODY_FONT,
    ]
    start = time.perf_counter()
    proc = subprocess.Popen(
        prefix + command,
        cwd=str(REPO_ROOT),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )
    timed_lines: list[tuple[float, str]] = []
    assert proc.stdout is not None and proc.stderr is not None
    for line in proc.stdout:
        timed_lines.append(((time.perf_counter() - start), line.rstrip("\n")))
    try:
        proc.wait(timeout=240)
        stderr = proc.stderr.read()
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
        stderr = proc.stderr.read()
        return (
            MeasuredResult(
                command=command,
                returncode=-999,
                wall_ms=(time.perf_counter() - start) * 1000.0,
                stdout="\n".join(line for _, line in timed_lines),
                stderr=stderr or "",
                rss_bytes=None,
                timed_out=True,
            ),
            timed_lines,
        )
    wall_ms = (time.perf_counter() - start) * 1000.0
    result = MeasuredResult(
        command=command,
        returncode=proc.returncode,
        wall_ms=wall_ms,
        stdout="\n".join(line for _, line in timed_lines),
        stderr=stderr,
        rss_bytes=parse_peak_rss(stderr, kind),
    )
    return result, timed_lines


def _reset_child_signals() -> None:
    # Some hosted shells inherit blocked SIGTERM/SIGINT; restore normal child
    # signal delivery so cancellation measurements exercise real termination.
    signal.pthread_sigmask(signal.SIG_UNBLOCK, {signal.SIGTERM, signal.SIGINT})
    signal.signal(signal.SIGTERM, signal.SIG_DFL)
    signal.signal(signal.SIGINT, signal.SIG_DFL)


def cancel_viewer_probe(viewer: Path, input_path: Path, input_format: str) -> dict[str, Any]:
    command = [
        str(viewer),
        "--headless",
        str(input_path),
        "--input-format",
        input_format,
        "--font-dir",
        str(FONT_DIR),
        "--body-font",
        BODY_FONT,
    ]
    start = time.perf_counter()
    proc = subprocess.Popen(
        command,
        cwd=str(REPO_ROOT),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
        preexec_fn=_reset_child_signals,
    )
    seen_first = False
    assert proc.stdout is not None and proc.stderr is not None
    deadline = time.perf_counter() + 30.0
    while time.perf_counter() < deadline:
        line = proc.stdout.readline()
        if not line:
            break
        if "First frame ready" in line or "page 1/" in line:
            seen_first = True
            break
    cancel_start = time.perf_counter()
    proc.terminate()
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait(timeout=5)
    elapsed_ms = (time.perf_counter() - cancel_start) * 1000.0
    stderr = proc.stderr.read()
    return {
        "seen_first_frame": seen_first,
        "cancel_latency_ms": round(elapsed_ms, 3),
        "wall_to_cancel_ms": round((time.perf_counter() - start) * 1000.0, 3),
        "returncode": proc.returncode,
        "stderr_excerpt": stderr.strip()[:240],
    }


def cancel_book_export(cli: Path, long_html: Path, book_dir: Path) -> dict[str, Any]:
    command = book_command(cli, long_html, "chapter-html", book_dir, columns=1, scale=2.0, web_scale=1.0, epub=True)
    start = time.perf_counter()
    proc = subprocess.Popen(
        command,
        cwd=str(REPO_ROOT),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        preexec_fn=_reset_child_signals,
    )
    time.sleep(0.08)
    if proc.poll() is None:
        proc.terminate()
    try:
        _, stderr = proc.communicate(timeout=15)
    except subprocess.TimeoutExpired:
        proc.kill()
        _, stderr = proc.communicate(timeout=5)
    wall_ms = (time.perf_counter() - start) * 1000.0
    return {
        "terminated": proc.returncode != 0,
        "returncode": proc.returncode,
        "wall_ms": round(wall_ms, 3),
        "stderr_excerpt": stderr.strip()[:240],
        "book_dir_exists": book_dir.exists(),
        "manifest_exists": (book_dir / "manifest.tsv").exists(),
    }


def measure_variants(
    cli: Path,
    viewer: Path | None,
    work: Path,
    results: dict[str, Any],
    failures: list[str],
) -> None:
    variants: list[tuple[str, Path, str]] = [("normal", fixture_path("chapter.json"), "chapter-json")]
    repeated = results.get("controls", {}).get("repeated")
    long_info = results.get("long")
    if repeated:
        variants.append(("repeated", repeated["paths"]["input"], "chapter-html"))
    if long_info:
        variants.append(("long", long_info["paths"]["input"], "chapter-html"))
    output: dict[str, Any] = {}
    for name, input_path, input_format in variants:
        try:
            entry: dict[str, Any] = {"input": str(input_path), "format": input_format}
            used_assets = ["tables/a.png", "tables/b1.jpg"] if name == "repeated" else ["tables/a.png", "tables/b1.jpg", "tables/b2.jpg", "tables/c.png"]
            entry["host_read"] = host_read_measurement(input_path, used_assets)
            inspect_res = run_measured(cli_args(cli) + ["inspect", str(input_path), "--input-format", input_format, "--assets-dir", str(input_path.parent), "--structure-only"])
            require(inspect_res.returncode == 0, f"{name}: measured inspect failed: {inspect_res.stderr[:300]}")
            entry["inspect"] = {
                "wall_ms": round(inspect_res.wall_ms, 3),
                "rss_bytes": inspect_res.rss_bytes,
                "structure": parse_inspect_output(inspect_res.stdout),
            }
            single_dir = work / "measure" / name / "single"
            single_dir.mkdir(parents=True, exist_ok=True)
            single_cmd = cli_args(cli) + [
                "edition",
                str(input_path),
                "--input-format",
                input_format,
                "--html",
                str(single_dir / "out.html"),
                "--png",
                str(single_dir / "out.png"),
                "--epub",
                str(single_dir / "out.epub"),
                *EPUB_META,
                "--columns",
                "1",
                "--scale",
                "1.25",
                "--web-scale",
                "1.0",
                "--font-dir",
                str(FONT_DIR),
                "--body-font",
                BODY_FONT,
            ]
            # Use a unique output dir per sample; measure single compile and page jump
            # through one command using the real CLI and OS time report.
            single_res = run_measured(single_cmd)
            require(single_res.returncode == 0, f"{name}: measured single export failed: {single_res.stderr[:300]}")
            entry["compile"] = {
                "wall_ms": round(single_res.wall_ms, 3),
                "rss_bytes": single_res.rss_bytes,
                "outputs": {
                    "html_bytes": (single_dir / "out.html").stat().st_size,
                    "png_bytes": (single_dir / "out.png").stat().st_size,
                    "epub_bytes": (single_dir / "out.epub").stat().st_size,
                },
            }
            # Book export timing (compile + all pages + publication).
            book_dir = work / "measure" / name / "book"
            book_cmd = book_command(cli, input_path, input_format, book_dir, columns=1, scale=1.25, web_scale=1.0, epub=True)
            book_res = run_measured(book_cmd)
            require(book_res.returncode == 0, f"{name}: measured book failed: {book_res.stderr[:300]}")
            book_info = parse_book_manifest(book_dir, f"{name}-measure-book")
            entry["book"] = {
                "wall_ms": round(book_res.wall_ms, 3),
                "rss_bytes": book_res.rss_bytes,
                "pages": book_info["page_count"],
                "bytes": sum(path.stat().st_size for path in book_dir.iterdir() if path.is_file()),
            }
            # Direct jump to the last physical page measured as a fresh single-page export.
            last_page_dir = work / "measure" / name / "jump"
            last_page_dir.mkdir(parents=True, exist_ok=True)
            jump_cmd = cli_args(cli) + [
                "edition",
                str(input_path),
                "--input-format",
                input_format,
                "--html",
                str(last_page_dir / "out.html"),
                "--png",
                str(last_page_dir / "out.png"),
                "--page",
                str(book_info["page_count"]),
                "--columns",
                "1",
                "--scale",
                "1.25",
                "--web-scale",
                "1.0",
                "--font-dir",
                str(FONT_DIR),
                "--body-font",
                BODY_FONT,
            ]
            jump_res = run_measured(jump_cmd)
            require(jump_res.returncode == 0, f"{name}: measured page jump failed: {jump_res.stderr[:300]}")
            entry["page_jump"] = {
                "page": book_info["page_count"],
                "wall_ms": round(jump_res.wall_ms, 3),
                "rss_bytes": jump_res.rss_bytes,
                "png_bytes": (last_page_dir / "out.png").stat().st_size,
            }
            if viewer is not None:
                viewer_res, timed_lines = run_viewer_probe(viewer, input_path, input_format)
                require(viewer_res.returncode == 0 and not viewer_res.timed_out, f"{name}: viewer headless failed: {viewer_res.stderr[:400]}")
                viewer_info = parse_captured_viewer_lines(timed_lines)
                viewer_info["wall_ms"] = round(viewer_res.wall_ms, 3)
                viewer_info["rss_bytes"] = viewer_res.rss_bytes
                require(viewer_info.get("pages") == book_info["page_count"], f"{name}: viewer page count {viewer_info.get('pages')} != book {book_info['page_count']}")
                frames = viewer_info.get("frames", [])
                require(len(frames) == viewer_info["pages"] * 2, f"{name}: viewer delivered {len(frames)} frames, expected {viewer_info['pages'] * 2}")
                stats = viewer_info.get("stats")
                require(stats is not None and stats["delivered"] == len(frames), f"{name}: viewer stats missing or delivered differs")
                require(stats["cancellations"] == 0 and stats["replacements"] == 0 and stats["discarded"] == 0, f"{name}: sequential probe cancellation/replacement/discard non-zero: {stats}")
                require(stats["peak_output"] <= 1024 * 1024, f"{name}: peak_output exceeds terminal 1 MiB cap: {stats['peak_output']}")
                require(stats["peak_retained"] <= 2 * 1024 * 1024, f"{name}: peak_retained exceeds 2 MiB cap: {stats['peak_retained']}")
                require(viewer_info.get("all_frames_retained_max", 0) <= 2 * 1024 * 1024, f"{name}: frame retained bytes exceed cap")
                if name == "repeated":
                    require(viewer_info.get("snapshots") == 2, f"repeated viewer snapshots: {viewer_info.get('snapshots')}")
                entry["viewer"] = viewer_info
            output[name] = entry
            print(f"PASS measurement.{name}: single={entry['compile']['wall_ms']:.1f} ms book={entry['book']['wall_ms']:.1f} ms" + (f" viewer_first={entry['viewer'].get('first_frame_ms')} ms" if viewer else " viewer=skipped"))
        except Exception as error:
            failures.append(f"measurement.{name}: {error}")
            print(f"FAIL measurement.{name}: {error}")
            output[name] = {"error": str(error)}
    # Cancellation controls.
    if long_info:
        try:
            if viewer is not None:
                viewer_cancel = cancel_viewer_probe(viewer, long_info["paths"]["input"], "chapter-html")
                require(viewer_cancel["seen_first_frame"], "viewer cancellation did not observe the first frame")
                require(viewer_cancel["returncode"] != 0, "viewer cancellation exited successfully")
                output["cancellation_viewer"] = viewer_cancel
                print(f"PASS control.cancel_viewer: {viewer_cancel['cancel_latency_ms']:.1f} ms")
            cancel_dir = work / "measure" / "cancel-book"
            book_cancel = cancel_book_export(cli, long_info["paths"]["input"], cancel_dir)
            require(book_cancel["terminated"], "book cancellation did not terminate an in-flight export")
            require(not book_cancel["manifest_exists"], "cancelled book export left a success manifest")
            output["cancellation_book"] = book_cancel
            print(f"PASS control.cancel_book: rc={book_cancel['returncode']} wall={book_cancel['wall_ms']:.1f} ms")
        except Exception as error:
            failures.append(f"measurement.cancellation: {error}")
            print(f"FAIL measurement.cancellation: {error}")
    results["measurements"] = output


# ---------------------------------------------------------------------------
# Browser matrix: Chromium and WebKit x 4 widths x 3 scales = 24 cells.
# ---------------------------------------------------------------------------

CHAPTER_BROWSER_JS = r"""
async (cfg) => {
  const checks = [];
  const metrics = {};
  const check = (name, ok, detail) => checks.push({name, ok: !!ok, detail: detail === undefined ? null : detail});
  const near = (a, b, tol = 0.75) => Math.abs(a - b) <= tol;
  const round = (value, places = 2) => {
    const factor = Math.pow(10, places);
    return Math.round(value * factor) / factor;
  };
  const escapeRe = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

  await Promise.resolve(document.fonts.ready);
  const images = [...document.images];
  for (const img of images) {
    try {
      if (typeof img.decode === "function") await img.decode();
    } catch (error) {
      img.__decodeError = String(error);
    }
  }

  const de = document.documentElement;
  const body = document.body;
  const main = document.querySelector("main");
  const all = [...document.querySelectorAll("[id]")];
  const ids = all.map((node) => node.id);
  check("structure.unique_ids", new Set(ids).size === ids.length, {ids: ids.length, unique: new Set(ids).size});
  const contentNodes = [...document.querySelectorAll("[data-content-id]")];
  const contentIds = contentNodes.map((node) => node.getAttribute("data-content-id"));
  check(
    "structure.anchors_and_order",
    contentNodes.length === cfg.anchors
      && contentIds.every((id, index) => id === cfg.content_ids[index])
      && new Set(contentIds).size === contentIds.length,
    {count: contentNodes.length, expected: cfg.anchors, first: contentIds.slice(0, 3)}
  );
  const navLinks = [...document.querySelectorAll("nav a")];
  check(
    "structure.nav_links",
    navLinks.length === cfg.outline.length
      && navLinks.every((link, index) => link.getAttribute("href") === "#" + cfg.outline[index].id
        && link.textContent.trim() === cfg.outline[index].title
        && link.closest("li").querySelectorAll(":scope > ol").length === (cfg.outline[index].children ? 1 : 0)),
    {count: navLinks.length, expected: cfg.outline.length}
  );
  const paragraphs = [...document.querySelectorAll("main p[data-content-id]")];
  const paragraphOk = paragraphs.length === cfg.paragraphs.length
    && paragraphs.every((node, index) => node.id === cfg.paragraphs[index].id
      && node.textContent === cfg.paragraphs[index].text);
  check("structure.paragraphs", paragraphOk, {count: paragraphs.length, expected: cfg.paragraphs.length});
  const figures = [...document.querySelectorAll("figure[data-source-kind='table']")];
  const figureOk = figures.length === cfg.groups.length && figures.every((figure, index) => {
    const expected = cfg.groups[index];
    const caption = figure.querySelector("figcaption");
    const parts = [...figure.querySelectorAll("img")];
    return figure.id === expected.id
      && caption && caption.textContent.trim() === expected.caption
      && parts.length === expected.parts.length
      && parts.every((img, partIndex) => {
        const wanted = expected.parts[partIndex];
        return img.getAttribute("alt") === wanted.alt
          && img.getAttribute("data-source-path") === wanted.path
          && img.getAttribute("data-source-kind") === "table"
          && img.getAttribute("aria-description") === "表格图像，不能传达图内单元格。";
      });
  });
  check("structure.figures_captions_parts", figureOk, {count: figures.length, expected: cfg.groups.length});
  check("structure.title", document.title === cfg.title && document.documentElement.lang === "zh-CN", {
    title: document.title,
    lang: document.documentElement.lang,
  });

  const layout = {};
  layout.doc_scroll_width = de.scrollWidth;
  layout.doc_client_width = de.clientWidth;
  layout.inner_width = innerWidth;
  layout.body_scroll_width = body.scrollWidth;
  layout.main_scroll_width = main ? main.scrollWidth : null;
  layout.main_client_width = main ? main.clientWidth : null;
  layout.scroll_height = de.scrollHeight;
  layout.inner_height = innerHeight;
  check(
    "layout.no_document_horizontal_overflow",
    de.scrollWidth <= de.clientWidth + 1
      && de.scrollWidth <= innerWidth + 1
      && body.scrollWidth <= de.clientWidth + 1
      && main && main.scrollWidth <= main.clientWidth + 1,
    layout
  );
  const maxX = Math.max(innerWidth, de.clientWidth);
  const visibleElements = [...document.querySelectorAll("main h1, main h2, main h3, main p, main figure, main figcaption, main img")];
  const hidden = [];
  const outside = [];
  for (const node of visibleElements) {
    const style = getComputedStyle(node);
    const rect = node.getBoundingClientRect();
    if (style.display === "none" || style.visibility === "hidden" || parseFloat(style.opacity) === 0 || rect.width <= 0 || rect.height <= 0) {
      hidden.push({tag: node.tagName, id: node.id, display: style.display, visibility: style.visibility, width: round(rect.width), height: round(rect.height)});
    }
    if (rect.right > maxX + 2 || rect.left < -2) {
      outside.push({tag: node.tagName, id: node.id, left: round(rect.left), right: round(rect.right)});
    }
  }
  check("layout.visible_elements_not_clipped", hidden.length === 0 && outside.length === 0, {hidden: hidden.slice(0, 4), outside: outside.slice(0, 4), checked: visibleElements.length});
  check("layout.scrollable_long_page", de.scrollHeight > innerHeight + 20, {scroll_height: de.scrollHeight, viewport: innerHeight});
  const scrollProbe = await (async () => {
    const before = scrollY;
    const maxScroll = Math.max(0, de.scrollHeight - innerHeight);
    window.scrollTo(0, maxScroll);
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const reached = scrollY;
    window.scrollTo(0, 0);
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    return {before: round(before), max: round(maxScroll), reached: round(reached), returned: round(scrollY)};
  })();
  metrics.scroll = scrollProbe;
  check("layout.scroll_reaches_bottom_and_returns", scrollProbe.max > 0 && scrollProbe.reached >= scrollProbe.max - 2 && scrollProbe.returned <= 1, scrollProbe);

  const imageDetails = [];
  let imageOk = images.length === cfg.images.length;
  const tolerance = (format) => (format === "jpeg" ? 24 : 0);
  const canvas = document.createElement("canvas");
  for (let index = 0; index < images.length; index += 1) {
    const img = images[index];
    const wanted = cfg.images[index];
    const rect = img.getBoundingClientRect();
    const style = getComputedStyle(img);
    const detail = {
      path: img.getAttribute("data-source-path"),
      natural_width: img.naturalWidth,
      natural_height: img.naturalHeight,
      width: round(rect.width),
      height: round(rect.height),
      top: round(rect.top),
      decode_error: img.__decodeError || null,
      samples: [],
    };
    let ok = !img.__decodeError
      && img.complete
      && img.naturalWidth === wanted.width
      && img.naturalHeight === wanted.height
      && rect.width > 0 && rect.height > 0
      && rect.left >= -2 && rect.right <= maxX + 2
      && style.display !== "none" && style.visibility !== "hidden" && parseFloat(style.opacity) !== 0
      && detail.path === wanted.path;
    try {
      canvas.width = img.naturalWidth;
      canvas.height = img.naturalHeight;
      const ctx = canvas.getContext("2d", {willReadFrequently: true});
      ctx.drawImage(img, 0, 0);
      for (const sample of wanted.samples) {
        const data = ctx.getImageData(sample.at[0], sample.at[1], 1, 1).data;
        const actual = [data[0], data[1], data[2]];
        const diff = Math.max(Math.abs(actual[0] - sample.rgb[0]), Math.abs(actual[1] - sample.rgb[1]), Math.abs(actual[2] - sample.rgb[2]));
        detail.samples.push({name: sample.name, at: sample.at, expected: sample.rgb, actual, max_diff: diff});
        if (diff > tolerance(wanted.format)) ok = false;
      }
    } catch (error) {
      detail.canvas_error = String(error);
      ok = false;
    }
    if (!ok) imageOk = false;
    imageDetails.push(detail);
  }
  check("images.decode_visible_and_pixel_markers", imageOk, {expected: cfg.images.length, images: imageDetails});

  const bodyStyle = getComputedStyle(body);
  const h1 = document.querySelector("main h1");
  const h2 = document.querySelector("main h2");
  const h3 = document.querySelector("main h3");
  const caption = document.querySelector("figcaption");
  const sizes = {
    body: parseFloat(bodyStyle.fontSize),
    h1: h1 ? parseFloat(getComputedStyle(h1).fontSize) : null,
    h2: h2 ? parseFloat(getComputedStyle(h2).fontSize) : null,
    h3: h3 ? parseFloat(getComputedStyle(h3).fontSize) : null,
    caption: caption ? parseFloat(getComputedStyle(caption).fontSize) : null,
  };
  const family = bodyStyle.fontFamily.replace(/["']/g, "").trim();
  check(
    "fonts.computed_scale_and_family",
    near(sizes.body, cfg.body_px)
      && near(sizes.h1, cfg.h1_px)
      && near(sizes.h2, cfg.h2_px)
      && near(sizes.h3, cfg.h3_px)
      && near(sizes.caption, cfg.caption_px)
      && family.includes(cfg.body_font)
      && family.toLowerCase().includes("serif"),
    {sizes, expected: {body: cfg.body_px, h1: cfg.h1_px, h2: cfg.h2_px, h3: cfg.h3_px, caption: cfg.caption_px}, family, document_fonts_check: document.fonts.check('16px "' + cfg.body_font + '"')}
  );

  function textSignature(fontSpec, text, width = 160, height = 48) {
    const probe = document.createElement("canvas");
    probe.width = width;
    probe.height = height;
    const ctx = probe.getContext("2d", {willReadFrequently: true});
    ctx.fillStyle = "#fff";
    ctx.fillRect(0, 0, width, height);
    ctx.fillStyle = "#000";
    ctx.font = fontSpec;
    ctx.textBaseline = "top";
    ctx.fillText(text, 2, 2);
    const pixels = ctx.getImageData(0, 0, width, height).data;
    let hash = 2166136261;
    let ink = 0;
    for (let index = 0; index < pixels.length; index += 4) {
      if (pixels[index] < 250) ink += 1;
      hash = Math.imul(hash ^ pixels[index], 16777619) >>> 0;
    }
    return {hash, ink};
  }
  const fontSpec = `${Math.max(16, Math.round(cfg.body_px))}px ${bodyStyle.fontFamily}`;
  const visibleChars = new Map();
  for (const node of document.querySelectorAll("main h1, main h2, main h3, main p, main figcaption")) {
    for (const ch of node.textContent) {
      if (!/\s/u.test(ch)) visibleChars.set(ch, fontSpec);
    }
  }
  const sentinel = textSignature(fontSpec, "\u{10FFFF}");
  const missingGlyphs = [];
  for (const ch of visibleChars.keys()) {
    const signature = textSignature(fontSpec, ch);
    if (signature.ink === 0 || (signature.hash === sentinel.hash && signature.ink === sentinel.ink)) {
      missingGlyphs.push(ch);
    }
  }
  check("fonts.glyph_coverage_no_tofu", missingGlyphs.length === 0 && visibleChars.size >= 100, {
    tested: visibleChars.size,
    missing: missingGlyphs.slice(0, 12),
    sentinel_ink: sentinel.ink,
  });

  const rangeParagraph = document.getElementById(cfg.range.id);
  let rangeOk = false;
  let rangeDetail = null;
  if (rangeParagraph && rangeParagraph.firstChild && rangeParagraph.firstChild.nodeType === Node.TEXT_NODE) {
    const textNode = rangeParagraph.firstChild;
    const range = document.createRange();
    range.setStart(textNode, cfg.range.start_utf16);
    range.setEnd(textNode, cfg.range.end_utf16);
    const rects = [...range.getClientRects()].filter((rect) => rect.width > 0.01 && rect.height > 0.01);
    const box = range.getBoundingClientRect();
    const container = rangeParagraph.getBoundingClientRect();
    const inside = rects.length > 0 && rects.every((rect) => rect.left >= container.left - 2
      && rect.right <= container.right + 2
      && rect.top >= container.top - 4
      && rect.bottom <= container.bottom + 4
      && rect.left >= -2 && rect.right <= maxX + 2);
    rangeOk = textNode.data.length === cfg.range.text_utf16_len
      && range.toString() === cfg.range.quote
      && range.startOffset === cfg.range.start_utf16
      && range.endOffset === cfg.range.end_utf16
      && rects.length > 0 && box.height > 0 && inside;
    rangeDetail = {
      paragraph_id: rangeParagraph.id,
      text_utf16_len: textNode.data.length,
      expected_utf16_len: cfg.range.text_utf16_len,
      start_utf16: cfg.range.start_utf16,
      end_utf16: cfg.range.end_utf16,
      selected: range.toString(),
      expected_quote: cfg.range.quote,
      rect_count: rects.length,
      rect_height: round(box.height),
      inside,
    };
  }
  check("ranges.second_occurrence_utf16_and_rects", rangeOk, rangeDetail);

  // A temporary DOM probe proves UTF-16 surrogate/combining offsets without
  // treating it as chapter source text; it is removed before layout checks finish.
  const probe = document.createElement("span");
  probe.textContent = cfg.unicode_probe.text;
  probe.style.cssText = "position:absolute;left:0;top:0;opacity:0;pointer-events:none;white-space:pre;";
  document.body.appendChild(probe);
  const probeNode = probe.firstChild;
  const probeRange = document.createRange();
  probeRange.setStart(probeNode, cfg.unicode_probe.emoji_start);
  probeRange.setEnd(probeNode, cfg.unicode_probe.emoji_end);
  const emojiSelected = probeRange.toString();
  const emojiRects = [...probeRange.getClientRects()].filter((rect) => rect.width > 0.01 && rect.height > 0.01).length;
  probeRange.setStart(probeNode, cfg.unicode_probe.combining_start);
  probeRange.setEnd(probeNode, cfg.unicode_probe.combining_end);
  const combiningSelected = probeRange.toString();
  const combiningRects = [...probeRange.getClientRects()].filter((rect) => rect.width > 0.01 && rect.height > 0.01).length;
  const probeLength = probeNode.data.length;
  probe.remove();
  check(
    "ranges.utf16_surrogate_and_combining_conversion",
    probeLength === cfg.unicode_probe.text_utf16_len
      && emojiSelected === cfg.unicode_probe.emoji
      && emojiRects > 0
      && combiningSelected === cfg.unicode_probe.combining
      && combiningRects > 0,
    {probe_length: probeLength, expected_length: cfg.unicode_probe.text_utf16_len, emoji: emojiSelected, emoji_rects: emojiRects, combining: combiningSelected, combining_rects: combiningRects}
  );

  metrics.layout = layout;
  metrics.images = imageDetails;
  metrics.fonts = {body_family: bodyStyle.fontFamily, sizes, visible_chars: visibleChars.size, missing: missingGlyphs.length, document_fonts_check: document.fonts.check('16px "' + cfg.body_font + '"')};
  metrics.range = rangeDetail;
  metrics.unicode_probe = {emoji: emojiSelected, combining: combiningSelected, text_utf16_len: probeLength};
  return {checks, metrics};
}
"""


def browser_config(scale: float, truth: dict[str, Any]) -> dict[str, Any]:
    expected = expected_semantics(truth)
    paragraphs = {item["id"]: item["text"] for item in expected["items"] if item["kind"] == "paragraph"}
    groups = [item for item in expected["items"] if item["kind"] == "figure"]
    images = []
    for group in groups:
        for part in group["parts"]:
            item = part["image"]
            images.append(
                {
                    "path": part["path"],
                    "alt": part["alt"],
                    "width": item["width"],
                    "height": item["height"],
                    "format": item["format"],
                    "samples": [
                        {"name": name, **point}
                        for name, point in item["pixels"].items()
                        if name in ("corner", "background", "band")
                    ],
                }
            )
    repeated = truth["repeated_sentence"]
    repeated_key = repeated["paragraph_keys"][1]
    repeated_id = content_id("p", repeated_key)
    repeated_text = paragraphs[repeated_id]
    quote = repeated["text"]
    start_char = repeated_text.index(quote)
    end_char = start_char + len(quote)
    probe_text = "中文\U0001F600e\u0301"
    emoji = "\U0001F600"
    combining = "e\u0301"
    emoji_start = utf16_len(probe_text[: probe_text.index(emoji)])
    emoji_end = emoji_start + utf16_len(emoji)
    combining_start = utf16_len(probe_text[: probe_text.index(combining)])
    combining_end = combining_start + utf16_len(combining)
    outline = []
    for index, section in enumerate(expected["sections"]):
        has_child = any(other["parent"] == index for other in expected["sections"])
        outline.append(
            {
                "id": section["id"],
                "level": section["level"],
                "title": section["title"],
                "parent": section["parent"],
                "children": has_child,
            }
        )
    return {
        "width": 0,
        "height": BROWSER_HEIGHT,
        "scale": scale,
        "body_px": 12.0 * scale * (96.0 / 72.0),
        "h1_px": 20.0 * scale * (96.0 / 72.0),
        "h2_px": 16.0 * scale * (96.0 / 72.0),
        "h3_px": 13.6 * scale * (96.0 / 72.0),
        "caption_px": 10.0 * scale * (96.0 / 72.0),
        "title": expected["titles"][0],
        "anchors": expected["anchors"],
        "content_ids": [item["id"] for item in expected["items"]],
        "outline": outline,
        "paragraphs": [{"id": item["id"], "text": item["text"]} for item in expected["items"] if item["kind"] == "paragraph"],
        "groups": [
            {
                "id": group["id"],
                "caption": group["caption"],
                "parts": [{"alt": part["alt"], "path": part["path"]} for part in group["parts"]],
            }
            for group in groups
        ],
        "images": images,
        "range": {
            "id": repeated_id,
            "quote": quote,
            "start_utf16": utf16_len(repeated_text[:start_char]),
            "end_utf16": utf16_len(repeated_text[:end_char]),
            "text_utf16_len": utf16_len(repeated_text),
        },
        "unicode_probe": {
            "text": probe_text,
            "text_utf16_len": utf16_len(probe_text),
            "emoji": emoji,
            "emoji_start": emoji_start,
            "emoji_end": emoji_end,
            "combining": combining,
            "combining_start": combining_start,
            "combining_end": combining_end,
        },
        "body_font": BODY_FONT,
    }


def run_browser_matrix(
    cli: Path,
    work: Path,
    truth: dict[str, Any],
    results: dict[str, Any],
    failures: list[str],
) -> tuple[bool, bool]:
    """Return (completed, incomplete)."""
    try:
        from playwright.sync_api import sync_playwright
    except ImportError as error:
        print(f"SKIP browser: Playwright Python package is unavailable ({error})")
        results["browser"] = {"skipped": "Playwright Python package is unavailable", "cells": 0}
        return False, True
    try:
        from importlib.metadata import version as package_version

        playwright_version = package_version("playwright")
    except Exception:
        playwright_version = None
    # Generate the three scale-specific offline HTML files and move them away
    # from the fixture tree so no relative asset/font file can satisfy requests.
    generated = work / "browser-generated"
    moved = work / "browser-moved"
    generated.mkdir(parents=True, exist_ok=True)
    moved.mkdir(parents=True, exist_ok=True)
    html_paths: dict[float, Path] = {}
    for scale in BROWSER_SCALES:
        slug = fmt_scale(scale).replace(".", "_")
        prefix = generated / f"chapter-web{slug}"
        single_edition(
            cli,
            fixture_path("chapter.json"),
            "chapter-json",
            prefix,
            web_scale=scale,
            columns=1,
            scale=1.25,
            epub=False,
        )
        source_html = Path(str(prefix) + ".html")
        dest = moved / f"chapter-web{slug}.html"
        shutil.copyfile(source_html, dest)
        html_paths[scale] = dest
    # Independent pre-browser checks of each scale-specific HTML.
    for scale, path in html_paths.items():
        validate_chapter_html(path.read_text(encoding="utf-8"), truth, CHAPTER_DIR, label=f"browser-web{fmt_scale(scale)}")

    mobile_spec = importlib.util.spec_from_file_location("check_mobile", SCRIPTS_DIR / "check-mobile.py")
    assert mobile_spec is not None and mobile_spec.loader is not None
    check_mobile = importlib.util.module_from_spec(mobile_spec)
    sys.modules.setdefault("check_mobile", check_mobile)
    mobile_spec.loader.exec_module(check_mobile)

    font_probe = check_mobile.local_font_probe(
        [BODY_FONT, "Songti SC", "STSong", "PingFang SC", "Hiragino Sans GB", "Noto Serif CJK SC", "New Kaiti SC"]
    )
    named_absent = (
        font_probe.get("families", {}).get(BODY_FONT, False) is False
        if font_probe.get("method") in ("CoreText", "fc-list")
        else None
    )
    fallback_present = any(
        value
        for name, value in font_probe.get("families", {}).items()
        if name != BODY_FONT
    )
    server, server_url = check_mobile.start_local_server(moved)
    # WebKit resets keep-alive connections when a context closes; that is not a
    # check failure and should not print a socketserver traceback over the report.
    server.handle_error = lambda request, client_address: None
    engines = ["chromium", "webkit"]
    all_results: dict[str, Any] = {
        "playwright_version": playwright_version,
        "engines": {},
        "font_probe": font_probe,
        "cells_total": 0,
        "cells_expected": 24,
        "incomplete": False,
    }
    cells_seen = 0
    assertions = 0
    failed_cells: list[str] = []
    try:
        for engine in engines:
            try:
                with sync_playwright() as playwright:
                    browser_type = playwright.chromium if engine == "chromium" else playwright.webkit
                    browser = browser_type.launch(headless=True)
                    engine_info: dict[str, Any] = {
                        "version": browser.version,
                        "user_agent": None,
                        "platform_fonts": [],
                        "cells": [],
                    }
                    for width in BROWSER_WIDTHS:
                        for scale in BROWSER_SCALES:
                            cells_seen += 1
                            cell: dict[str, Any] = {
                                "engine": engine,
                                "width": width,
                                "height": BROWSER_HEIGHT,
                                "scale": scale,
                                "checks": [],
                                "metrics": {},
                                "error": None,
                            }
                            context = None
                            try:
                                context = browser.new_context(
                                    viewport={"width": width, "height": BROWSER_HEIGHT},
                                    device_scale_factor=1.0,
                                    locale="zh-CN",
                                )
                                page = context.new_page()
                                page.set_default_timeout(45000)
                                page.set_default_navigation_timeout(45000)
                                page_errors: list[str] = []
                                console_errors: list[str] = []
                                blocked: list[str] = []
                                requests: list[str] = []
                                page.on("pageerror", lambda exc: page_errors.append(str(exc)))
                                page.on(
                                    "console",
                                    lambda message: console_errors.append(message.text)
                                    if message.type == "error"
                                    else None,
                                )
                                allowed_url = f"{server_url}/{html_paths[scale].name}"

                                def route_handler(route: Any) -> None:
                                    request = route.request
                                    url = request.url
                                    if url.startswith("data:") or url.startswith("blob:"):
                                        route.continue_()
                                        return
                                    if url == allowed_url and request.method == "GET":
                                        requests.append(url)
                                        route.continue_()
                                        return
                                    blocked.append(f"{request.method} {url}")
                                    route.abort()

                                context.route("**/*", route_handler)
                                page.goto(allowed_url, wait_until="load")
                                if engine_info["user_agent"] is None:
                                    engine_info["user_agent"] = page.evaluate("navigator.userAgent")
                                cfg = browser_config(scale, truth)
                                cfg["width"] = width
                                evaluated = page.evaluate(CHAPTER_BROWSER_JS, cfg)
                                cell["checks"].extend(evaluated["checks"])
                                cell["metrics"] = evaluated.get("metrics", {})

                                # Tab reaches all seven navigation links in outline order. WebKit on macOS
# uses Option+Tab (Alt+Tab) for links unless Safari's "Tab highlights each
# item" preference is enabled; both are real keyboard navigation paths.
                                page.evaluate(
                                    "() => { window.scrollTo(0, 0); document.body.tabIndex = -1; document.body.focus({preventScroll: true}); }"
                                )
                                tab_key = "Tab" if engine == "chromium" else "Alt+Tab"
                                tab_order = []
                                tab_ok = True
                                for index, section in enumerate(expected_semantics(truth)["sections"]):
                                    page.keyboard.press(tab_key)
                                    active = page.evaluate(
                                        """() => {
                                          const el = document.activeElement;
                                          if (!el) return null;
                                          const rect = el.getBoundingClientRect();
                                          return {tag: el.tagName, href: el.getAttribute('href'), text: el.textContent.trim(), width: rect.width, height: rect.height};
                                        }"""
                                    )
                                    tab_order.append(active)
                                    if not active or active.get("tag") != "A" or active.get("href") != f"#{section['id']}" or active.get("text") != section["title"] or active.get("width", 0) <= 0 or active.get("height", 0) <= 0:
                                        tab_ok = False
                                cell["checks"].append({"name": "keyboard.tab_nav_order", "ok": tab_ok, "detail": {"key": tab_key, "order": tab_order}})
                                # Keyboard activation of a nested section target.
                                page.evaluate("document.querySelector('a[href=\"#s3038\"]').focus()")
                                page.keyboard.press("Enter")
                                page.wait_for_timeout(80)
                                anchor = page.evaluate(
                                    """() => {
                                      const target = document.getElementById('s3038');
                                      const rect = target ? target.getBoundingClientRect() : null;
                                      return {hash: location.hash, top: rect ? rect.top : null, scroll_y: scrollY, viewport: innerHeight, visible: !!rect && rect.top >= -5 && rect.top < innerHeight};
                                    }"""
                                )
                                anchor_ok = anchor["hash"] == "#s3038" and anchor["visible"] and anchor["scroll_y"] > 0
                                cell["checks"].append({"name": "keyboard.enter_anchor_jump", "ok": anchor_ok, "detail": anchor})

                                network_ok = (
                                    not blocked
                                    and not page_errors
                                    and not console_errors
                                    and requests == [allowed_url]
                                )
                                cell["checks"].append(
                                    {
                                        "name": "network.moved_offline_local_only",
                                        "ok": network_ok,
                                        "detail": {"requests": requests, "blocked": blocked, "page_errors": page_errors, "console_errors": console_errors},
                                    }
                                )
                                if engine == "chromium":
                                    platform_fonts = check_mobile.chromium_platform_fonts(context, page, "#p3037")
                                    if platform_fonts is not None:
                                        engine_info["platform_fonts"].append(
                                            {
                                                "width": width,
                                                "scale": scale,
                                                "fonts": platform_fonts,
                                            }
                                        )
                                        custom_fonts = [item for item in platform_fonts if item.get("custom")]
                                        cell["checks"].append(
                                            {
                                                "name": "fonts.actual_platform_fallback",
                                                "ok": bool(platform_fonts) and not custom_fonts,
                                                "detail": platform_fonts,
                                            }
                                        )
                            except Exception as error:
                                cell["error"] = f"{type(error).__name__}: {error}"
                            finally:
                                if context is not None:
                                    try:
                                        context.close()
                                    except Exception:
                                        pass
                            cell["ok"] = (
                                cell["error"] is None
                                and bool(cell["checks"])
                                and all(item.get("ok") for item in cell["checks"])
                            )
                            assertions += len(cell["checks"])
                            if not cell["ok"]:
                                failed_cells.append(f"{engine}/{width}@{fmt_scale(scale)}x")
                            engine_info["cells"].append(cell)
                            status = "PASS" if cell["ok"] else "FAIL"
                            layout = cell["metrics"].get("layout", {})
                            print(
                                f"{status} browser.{engine} {width}x{BROWSER_HEIGHT}@{fmt_scale(scale)}x "
                                f"checks={sum(1 for item in cell['checks'] if item.get('ok'))}/{len(cell['checks'])} "
                                f"doc={layout.get('doc_scroll_width', '?')}/{layout.get('doc_client_width', '?')}"
                                + (f" error={cell['error']}" if cell["error"] else "")
                            )
                            if not cell["ok"]:
                                for item in cell["checks"]:
                                    if not item.get("ok"):
                                        detail = json.dumps(item.get("detail"), ensure_ascii=False, default=str)
                                        print(f"  - {item['name']}: {detail[:1000]}")
                    # Cross-scale reflow invariant: higher Web scale grows the page at fixed width.
                    cells = engine_info["cells"]
                    for width in BROWSER_WIDTHS:
                        heights = {
                            cell["scale"]: cell["metrics"].get("layout", {}).get("scroll_height")
                            for cell in cells
                            if cell["width"] == width
                        }
                        if all(heights.get(scale) is not None for scale in BROWSER_SCALES):
                            ordered = [heights[scale] for scale in BROWSER_SCALES]
                            scale_ok = ordered[0] < ordered[1] < ordered[2]
                            if not scale_ok:
                                failed_cells.append(f"{engine}/{width}@reflow")
                                failures.append(f"browser reflow height did not grow at {engine}/{width}: {heights}")
                            engine_info.setdefault("reflow_heights", {})[str(width)] = heights
                    browser.close()
                    all_results["engines"][engine] = engine_info
            except Exception as error:
                removed = [cell for cell in failed_cells if cell.startswith(f"{engine}/")]
                for name in removed:
                    failed_cells.remove(name)
                all_results["incomplete"] = True
                all_results["engines"][engine] = {"error": f"{type(error).__name__}: {error}"}
                print(f"SKIP browser.{engine}: {error}")
                failures.append(f"browser.{engine} unavailable: {error}")
    finally:
        server.shutdown()
        server.server_close()
    all_results["cells_total"] = cells_seen
    all_results["assertions_total"] = assertions
    all_results["failed_cells"] = failed_cells
    all_results["named_font_absent"] = named_absent
    all_results["fallback_family_present"] = fallback_present
    if cells_seen != 24:
        all_results["incomplete"] = True
    if failed_cells:
        failures.append(f"browser failed cells: {', '.join(failed_cells)}")
    elif cells_seen == 24:
        print(f"PASS browser.matrix: 24/24 cells, {assertions} assertions")
    results["browser"] = all_results
    return (cells_seen == 24 and not failed_cells), all_results["incomplete"]


def run_epubcheck(
    epub_paths: list[tuple[str, Path]],
    results: dict[str, Any],
    failures: list[str],
) -> bool:
    jar = os.environ.get("INKFACET_EPUBCHECK")
    candidates = [
        Path(jar) if jar else None,
        Path("/tmp/inkfacet-t27-tools/epubcheck-5.4.0/epubcheck.jar"),
    ]
    jar_path = next((path for path in candidates if path and path.is_file()), None)
    java = shutil.which("java")
    if jar_path is None or java is None:
        reason = "java unavailable" if java is None else "EPUBCheck jar unavailable"
        print(f"SKIP epubcheck: {reason}")
        results["epubcheck"] = {"available": False, "reason": reason}
        return False
    version = run_process([java, "-jar", str(jar_path), "--version"], timeout=60)
    version_text = (version.stdout + version.stderr).strip()
    java_version = run_process([java, "-version"], timeout=30)
    java_text = (java_version.stdout + java_version.stderr).strip().splitlines()[:2]
    reports = []
    ok = version.returncode == 0 and "EPUBCheck" in version_text
    for label, path in epub_paths:
        completed = run_process([java, "-jar", str(jar_path), str(path)], timeout=120)
        output = (completed.stdout + "\n" + completed.stderr).strip()
        passed = (
            completed.returncode == 0
            and "No errors or warnings detected." in output
            and "Messages: 0 fatals / 0 errors / 0 warnings / 0 infos" in output
        )
        reports.append(
            {
                "label": label,
                "path": str(path),
                "bytes": path.stat().st_size,
                "sha256": sha256_file(path),
                "returncode": completed.returncode,
                "passed": passed,
                "output_excerpt": output.splitlines()[-8:],
            }
        )
        if not passed:
            ok = False
            failures.append(f"epubcheck {label}: exit {completed.returncode}: {output[-500:]}")
            print(f"FAIL epubcheck.{label}: exit {completed.returncode}")
        else:
            print(f"PASS epubcheck.{label}: 0 fatals/errors/warnings")
    results["epubcheck"] = {
        "available": True,
        "jar": str(jar_path),
        "jar_sha256": sha256_file(jar_path),
        "version": version_text.splitlines()[0] if version_text else "",
        "version_raw": version_text,
        "java": java_text,
        "packages": reports,
    }
    return ok


def print_measurement_table(results: dict[str, Any]) -> None:
    measurements = results.get("measurements", {})
    variants = [name for name in ("normal", "repeated", "long") if isinstance(measurements.get(name), dict) and "viewer" in measurements[name]]
    if not variants:
        return
    print("\n=== Long-chapter/resource measurements (RSS from OS time report) ===")
    print("variant\tpages\tinput_read_ms\tinspect_ms\tcompile_ms\tbook_ms\tjump_export_ms\tfirst_frame_ms\twarm_frame_ms\tviewer_jump_ms\tviewer_rss_mib\tmanaged_buffers")
    for name in variants:
        entry = measurements[name]
        viewer = entry["viewer"]
        print(
            "\t".join(
                [
                    name,
                    str(entry["book"]["pages"]),
                    f"{entry['host_read']['median_ms']:.3f}",
                    f"{entry['inspect']['wall_ms']:.3f}",
                    f"{entry['compile']['wall_ms']:.3f}",
                    f"{entry['book']['wall_ms']:.3f}",
                    f"{entry['page_jump']['wall_ms']:.3f}",
                    f"{viewer.get('first_frame_ms', float('nan')):.3f}",
                    f"{viewer.get('warm_frame_median_ms', float('nan')):.3f}",
                    f"{viewer.get('page_jump_median_ms', float('nan')):.3f}",
                    f"{(viewer.get('rss_bytes') or 0) / (1024 * 1024):.2f}",
                    viewer.get("memory", "n/a"),
                ]
            )
        )
    if measurements.get("cancellation_viewer"):
        cancel = measurements["cancellation_viewer"]
        print(
            f"cancel_viewer: seen_first={cancel['seen_first_frame']} rc={cancel['returncode']} "
            f"latency={cancel['cancel_latency_ms']:.1f} ms wall_to_cancel={cancel['wall_to_cancel_ms']:.1f} ms"
        )
    if measurements.get("cancellation_book"):
        cancel = measurements["cancellation_book"]
        print(
            f"cancel_book: terminated={cancel['terminated']} rc={cancel['returncode']} wall={cancel['wall_ms']:.1f} ms "
            f"book_dir={cancel['book_dir_exists']} manifest={cancel['manifest_exists']}"
        )


def build_summary(results: dict[str, Any], failures: list[str], incomplete: bool) -> dict[str, Any]:
    browser = results.get("browser", {})
    summary = {
        "status": "FAIL" if failures else ("INCOMPLETE" if incomplete else "PASS"),
        "failures": failures,
        "incomplete": incomplete,
        "deterministic": results.get("deterministic", {}),
        "browser": {
            "cells": browser.get("cells_total", 0),
            "expected": 24,
            "assertions": browser.get("assertions_total", 0),
            "failed_cells": browser.get("failed_cells", []),
            "engines": list(browser.get("engines", {}).keys()),
            "skipped": browser.get("skipped"),
        },
        "epubcheck": {
            "available": results.get("epubcheck", {}).get("available", False),
            "version": results.get("epubcheck", {}).get("version"),
            "packages": len(results.get("epubcheck", {}).get("packages", [])),
        },
        "read_system_smoke": "recorded separately in docs/chapter-validation.md; not emulated here",
    }
    return summary


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="check-chapter.py",
        description=(
            "Independent chapter-edition acceptance checks. The full mode drives real "
            "Chromium/WebKit at 320–430 px and 100/150/200% (24 cells), checks three "
            "carriers, print columns/scales, EPUB structure/EPUBCheck, repeated assets, "
            "near/over budgets and viewer headless/RSS/cancellation measurements."
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("--cli", type=Path, default=REPO_ROOT / "target/release/inkfacet", help="built inkfacet CLI (default: target/release/inkfacet)")
    parser.add_argument("--viewer", type=Path, default=None, help="optional desktop-feature viewer binary for headless measurements (auto-detected under target/viewer)")
    parser.add_argument("--deterministic", action="store_true", help="offline deterministic positive/negative checks only; no browser/network/external tools")
    parser.add_argument("--keep-artifacts", action="store_true", help="keep the temporary output directory even on success")
    parser.add_argument("--report", type=Path, default=None, help="optional path for a JSON report (kept separate from the temporary directory)")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv if argv is not None else sys.argv[1:])
    cli = args.cli if args.cli.is_absolute() else REPO_ROOT / args.cli
    if not cli.is_file() or not os.access(cli, os.X_OK):
        print(f"error: inkfacet CLI not found or not executable: {cli}", file=sys.stderr)
        return 2
    truth = expected_truth()
    work = Path(tempfile.mkdtemp(prefix="inkfacet-chapter-"))
    results: dict[str, Any] = {
        "mode": "deterministic" if args.deterministic else "full",
        "environment": {
            "date_local": time.strftime("%Y-%m-%d %H:%M:%S %z"),
            "platform": platform.platform(),
            "python": sys.version.replace("\n", " "),
            "cli": str(cli),
            "cli_sha256": sha256_file(cli),
            "cwd": str(REPO_ROOT),
        },
        "inputs": {
            "chapter_dir": str(CHAPTER_DIR),
            "fixture_sha256": {
                name: sha256_file(CHAPTER_DIR / name)
                for name in ("chapter.html", "chapter.json", "multiline.txt", "expected.json")
            },
            "long_copies": LONG_COPIES,
            "near_limit_bytes": NEAR_LIMIT_BYTES,
        },
    }
    failures: list[str] = []
    incomplete = False
    try:
        print(f"work directory: {work}")
        print(f"CLI: {cli} sha256={results['environment']['cli_sha256'][:16]}")
        deterministic_checks(cli, work, truth, results, failures)
        if not args.deterministic:
            viewer = viewer_path(str(args.viewer) if args.viewer else None)
            if viewer is None:
                print("SKIP viewer measurements: no desktop-feature viewer binary found (build release examples/viewer or pass --viewer)")
                results["measurements"] = {"skipped": "viewer binary unavailable"}
                incomplete = True
            else:
                measure_variants(cli, viewer, work, results, failures)
            if failures:
                # Continue browser/EPUBCheck when possible so separated observations remain complete.
                pass
            browser_ok, browser_incomplete = run_browser_matrix(cli, work, truth, results, failures)
            incomplete = incomplete or browser_incomplete or not browser_ok
            epub_paths: list[tuple[str, Path]] = []
            carriers = results.get("deterministic", {}).get("three_carriers.identical_and_independent")
            if carriers and isinstance(carriers, dict) and "paths" in carriers["chapter-html"]:
                epub_paths.append(("carriers", carriers["chapter-html"]["paths"]["epub"]))
            books = results.get("deterministic", {}).get("print.columns_and_scales")
            if isinstance(books, dict):
                for key, value in books.items():
                    if isinstance(value, dict) and "book" in value:
                        epub_paths.append((key, value["book"]["epub_path"]))
            repeated = results.get("controls", {}).get("repeated")
            if repeated:
                epub_paths.append(("repeated", repeated["paths"]["epub"]))
            long_info = results.get("long")
            if long_info:
                epub_paths.append(("long", Path(str(long_info["paths"]["prefix"]) + ".epub")))
            if not run_epubcheck(epub_paths, results, failures):
                incomplete = True
            print_measurement_table(results)
        else:
            # Deterministic mode has no external/browser measurements.
            results["browser"] = {"skipped": "deterministic mode", "cells_total": 0}
            results["epubcheck"] = {"available": False, "reason": "deterministic mode"}
        summary = build_summary(results, failures, incomplete)
        results["summary"] = summary
        if args.report:
            report_path = args.report if args.report.is_absolute() else REPO_ROOT / args.report
            report_path.parent.mkdir(parents=True, exist_ok=True)
            report_path.write_text(json.dumps(results, ensure_ascii=False, indent=2, default=str) + "\n", encoding="utf-8")
            print(f"report: {report_path}")
        print("\n=== Summary ===")
        print(json.dumps(summary, ensure_ascii=False, default=str))
        if failures:
            print(f"FAILED: {len(failures)} check(s); minimal repro preserved in {work}")
            for failure in failures:
                print(f"  - {failure}")
            try:
                (work / "repro.txt").write_text("\n".join(failures) + "\n", encoding="utf-8")
            except OSError:
                pass
            return 1
        if incomplete:
            print(f"INCOMPLETE: a required runtime/tool is missing; artifacts kept in {work}")
            return 2
        if args.keep_artifacts:
            print(f"artifacts kept: {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)
        return 0
    except Exception as error:
        failures.append(f"fatal: {type(error).__name__}: {error}")
        print(f"FATAL: {failures[-1]}; artifacts kept in {work}")
        try:
            (work / "repro.txt").write_text("\n".join(failures) + "\n", encoding="utf-8")
        except OSError:
            pass
        return 1


if __name__ == "__main__":
    raise SystemExit(main())