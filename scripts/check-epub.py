#!/usr/bin/env python3
"""Independently check deterministic EPUB 3.3 packages with the Python standard library.

The checker parses the ZIP container, XML declarations, OPF manifest/spine,
navigation targets, internal links and resource closure without importing
InkFacet code. It is a structural companion to EPUBCheck, not a replacement for
that independent EPUB validator.
"""

from __future__ import annotations

import argparse
import io
import posixpath
import re
import struct
import sys
import zipfile
import zlib
from pathlib import Path
from xml.etree import ElementTree as ET

MIMETYPE = b"application/epub+zip"
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
XHTML_NS = "http://www.w3.org/1999/xhtml"
EPUB_NS = "http://www.idpf.org/2007/ops"
OPF_NS = "http://www.idpf.org/2007/opf"
DC_NS = "http://purl.org/dc/elements/1.1/"
CONTAINER_NS = "urn:oasis:names:tc:opendocument:xmlns:container"
XML_NS = "http://www.w3.org/XML/1998/namespace"
MATHML_NS = "http://www.w3.org/1998/Math/MathML"
UTC_RE = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$")
SAFE_NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*(?:/[A-Za-z0-9][A-Za-z0-9._-]*)*$")
ID_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9._-]*$")


def q(namespace: str, local: str) -> str:
    return f"{{{namespace}}}{local}"


def fail(message: str) -> None:
    raise ValueError(message)


def require(condition: bool, message: str) -> None:
    if not condition:
        fail(message)


def parse_xml(archive: zipfile.ZipFile, name: str) -> ET.Element:
    raw = archive.read(name)
    require(b"<!ENTITY" not in raw, f"{name}: entity declarations are forbidden")
    try:
        return ET.fromstring(raw)
    except ET.ParseError as error:
        fail(f"{name}: XML is not well-formed: {error}")


HEADING_TAGS = {q(XHTML_NS, f"h{level}") for level in range(1, 7)}
HEADING_LEVELS = {tag: int(tag.rsplit("}", 1)[1][1:]) for tag in HEADING_TAGS}


def collect_nav_entries(
    toc: ET.Element,
    content_href: str,
    ids: set[str],
) -> list[tuple[str, int, str]]:
    top_lists = [child for child in toc if child.tag == q(XHTML_NS, "ol")]
    require(len(top_lists) == 1, "toc navigation must contain one top-level ordered list")
    entries: list[tuple[str, int, str]] = []
    visited_lists = 0

    def walk_list(ol: ET.Element, depth: int) -> None:
        nonlocal visited_lists
        visited_lists += 1
        children = list(ol)
        require(children, "toc navigation list is empty")
        require(all(child.tag == q(XHTML_NS, "li") for child in children),
                "toc ordered list may contain only li elements")
        for li in children:
            require((li.text or "").strip() == "", "toc li contains stray text")
            item_children = list(li)
            anchors = [child for child in item_children if child.tag == q(XHTML_NS, "a")]
            nested = [child for child in item_children if child.tag == q(XHTML_NS, "ol")]
            require(len(anchors) == 1, "toc li must contain exactly one direct link")
            require(len(nested) <= 1, "toc li may contain at most one nested ordered list")
            require(len(item_children) == len(anchors) + len(nested),
                    "toc li contains unexpected child elements")
            anchor = anchors[0]
            if nested:
                require(item_children.index(anchor) < item_children.index(nested[0]),
                        "toc nested list must follow its parent link")
            require((anchor.tail or "").strip() == "" and (nested[0].tail or "").strip() == ""
                    if nested else (anchor.tail or "").strip() == "",
                    "toc link contains stray text")
            href = anchor.attrib.get("href", "")
            require(href.startswith(content_href + "#"),
                    f"nav link does not point into content.xhtml: {href}")
            fragment = href.split("#", 1)[1]
            require(fragment and fragment in ids, f"nav link target is missing: {href}")
            label = "".join(anchor.itertext()).strip()
            require(label != "", "nav link has no label")
            entries.append((fragment, depth, label))
            if nested:
                walk_list(nested[0], depth + 1)

    walk_list(top_lists[0], 1)
    all_lists = sum(1 for _ in toc.iter(q(XHTML_NS, "ol")))
    require(visited_lists == all_lists, "toc navigation has stray ordered lists")
    return entries


def check_local_headers(data: bytes, infos: list[zipfile.ZipInfo]) -> None:
    for index, info in enumerate(infos):
        offset = info.header_offset
        require(offset + 30 <= len(data), f"local header for {info.filename} is truncated")
        (
            signature,
            version,
            flags,
            method,
            dos_time,
            dos_date,
            crc,
            compressed,
            uncompressed,
            name_length,
            extra_length,
        ) = struct.unpack_from("<IHHHHHIIIHH", data, offset)
        require(signature == 0x04034B50, f"bad local header signature for {info.filename}")
        require(version == 20, f"{info.filename}: unexpected version-needed field")
        require(flags == 0, f"{info.filename}: flags must be zero")
        require(method == zipfile.ZIP_STORED, f"{info.filename}: entry is not stored")
        require((dos_time, dos_date) == (0, 0x0021), f"{info.filename}: timestamp is not fixed")
        require(extra_length == 0, f"{info.filename}: local extra field is not empty")
        name = data[offset + 30 : offset + 30 + name_length]
        require(name == info.filename.encode("ascii"), f"{info.filename}: local name mismatch")
        require(crc == info.CRC, f"{info.filename}: CRC mismatch in local header")
        require(compressed == info.compress_size == info.file_size == uncompressed,
                f"{info.filename}: stored sizes disagree")
        if index == 0:
            require(offset == 0, "mimetype is not the first local file record")
            require(info.filename == "mimetype", "mimetype is not the first entry")
            require(crc == (zlib.crc32(MIMETYPE) & 0xFFFFFFFF), "mimetype CRC is wrong")
            require(compressed == len(MIMETYPE) == uncompressed == 20, "mimetype size is wrong")
            require(data[offset + 30 + name_length : offset + 30 + name_length + 20] == MIMETYPE,
                    "mimetype content is not exact")


def check_archive(path: Path) -> tuple[zipfile.ZipFile, bytes, list[zipfile.ZipInfo], list[str]]:
    data = path.read_bytes()
    require(len(data) >= 22 and data.startswith(b"PK\x03\x04"), "not a minimally sized ZIP archive")
    (
        eocd_signature,
        disk,
        central_disk,
        entries_disk,
        entries_total,
        central_size,
        central_offset,
        comment_length,
    ) = struct.unpack_from("<IHHHHIIH", data, len(data) - 22)
    require(eocd_signature == 0x06054B50, "missing end-of-central-directory record")
    require(disk == 0 and central_disk == 0 and entries_disk == entries_total, "multi-disk ZIP is unsupported")
    require(comment_length == 0, "archive comment must be empty")
    require(central_offset + central_size == len(data) - 22, "central directory bounds are inconsistent")
    require(data[central_offset : central_offset + 4] == b"PK\x01\x02", "central directory signature missing")

    archive = zipfile.ZipFile(io.BytesIO(data))
    bad = archive.testzip()
    require(bad is None, f"testzip reported CRC failure in {bad}")
    infos = archive.infolist()
    require(infos, "archive has no entries")
    require(len(infos) == entries_total, "central directory entry count mismatch")
    names = [info.filename for info in infos]
    require(len(set(names)) == len(names), "duplicate archive paths")
    require(names[0] == "mimetype", "mimetype must be the first archive entry")
    require(all(SAFE_NAME_RE.match(name) for name in names), "unsafe archive path")
    check_local_headers(data, infos)

    for info in infos:
        require(info.compress_type == zipfile.ZIP_STORED, f"{info.filename}: not stored")
        require(info.flag_bits == 0, f"{info.filename}: ZIP flags must be zero")
        require(info.extra == b"" and info.comment == b"", f"{info.filename}: metadata must be empty")
        require(info.date_time == (1980, 1, 1, 0, 0, 0), f"{info.filename}: timestamp is not fixed")
        payload = archive.read(info)
        require(len(payload) == info.file_size == info.compress_size,
                f"{info.filename}: stored payload size mismatch")
        require((zlib.crc32(payload) & 0xFFFFFFFF) == info.CRC,
                f"{info.filename}: CRC-32 mismatch")
        require(info.create_system == 0 or info.create_system == 3,
                f"{info.filename}: unexpected creator system")
    require(archive.read("mimetype") == MIMETYPE, "mimetype content must be exact without whitespace")
    return archive, data, infos, names


def validate_package(path: Path) -> dict[str, object]:
    archive, _data, _infos, names = check_archive(path)
    with archive:
        container = parse_xml(archive, "META-INF/container.xml")
        require(container.tag == q(CONTAINER_NS, "container"), "container root namespace is wrong")
        require(container.attrib.get("version") == "1.0", "container version must be 1.0")
        rootfiles = container.findall(q(CONTAINER_NS, "rootfiles"))
        require(len(rootfiles) == 1, "container must contain one rootfiles element")
        rootfile = rootfiles[0].find(q(CONTAINER_NS, "rootfile"))
        require(rootfile is not None, "container is missing its rootfile")
        require(rootfile.attrib.get("full-path") == "EPUB/package.opf", "rootfile path is not EPUB/package.opf")
        require(
            rootfile.attrib.get("media-type") == "application/oebps-package+xml",
            "rootfile media type is not application/oebps-package+xml",
        )
        require("EPUB/package.opf" in names, "container rootfile is missing from the archive")

        package = parse_xml(archive, "EPUB/package.opf")
        require(package.tag == q(OPF_NS, "package"), "package root namespace is wrong")
        require(package.attrib.get("version") == "3.0", "package version must be 3.0")
        unique = package.attrib.get("unique-identifier")
        require(unique is not None and unique != "", "package has no unique-identifier")
        metadata = package.find(q(OPF_NS, "metadata"))
        require(metadata is not None, "package is missing metadata")
        identifiers = metadata.findall(q(DC_NS, "identifier"))
        require(len(identifiers) >= 1, "package is missing dc:identifier")
        require(
            any(item.attrib.get("id") == unique and (item.text or "").strip() for item in identifiers),
            "unique-identifier does not identify a non-empty dc:identifier",
        )
        titles = metadata.findall(q(DC_NS, "title"))
        require(any((item.text or "").strip() for item in titles), "package is missing dc:title")
        languages = metadata.findall(q(DC_NS, "language"))
        require(any((item.text or "").strip() for item in languages), "package is missing dc:language")
        modified_nodes = [
            item for item in metadata.findall(q(OPF_NS, "meta"))
            if item.attrib.get("property") == "dcterms:modified"
        ]
        require(len(modified_nodes) == 1, "package must have exactly one dcterms:modified")
        modified = (modified_nodes[0].text or "").strip()
        require(UTC_RE.match(modified) is not None, "dcterms:modified must be UTC YYYY-MM-DDThh:mm:ssZ")

        manifest = package.find(q(OPF_NS, "manifest"))
        require(manifest is not None, "package is missing manifest")
        manifest_by_id: dict[str, ET.Element] = {}
        manifest_by_path: dict[str, ET.Element] = {}
        media_by_path: dict[str, str] = {}
        for item in manifest.findall(q(OPF_NS, "item")):
            item_id = item.attrib.get("id", "")
            href = item.attrib.get("href", "")
            media_type = item.attrib.get("media-type", "")
            require(ID_RE.match(item_id) is not None, "manifest item has an invalid id")
            require(item_id not in manifest_by_id, f"duplicate manifest id {item_id}")
            require(href and "\\" not in href and "?" not in href and "#" not in href,
                    f"manifest item {item_id} has an unsafe href")
            require(not href.startswith("/") and ".." not in href.split("/"), f"manifest item {item_id} escapes package")
            require(media_type != "", f"manifest item {item_id} has no media type")
            target = posixpath.normpath(posixpath.join("EPUB", href))
            require(target.startswith("EPUB/") and target in names, f"manifest resource missing: {target}")
            require(target not in manifest_by_path, f"duplicate manifest resource {target}")
            manifest_by_id[item_id] = item
            manifest_by_path[target] = item
            media_by_path[target] = media_type

        nav_items = [
            item for item in manifest_by_id.values()
            if "nav" in item.attrib.get("properties", "").split()
        ]
        require(len(nav_items) == 1, "manifest must have exactly one nav item")
        nav_target = posixpath.normpath(posixpath.join("EPUB", nav_items[0].attrib["href"]))
        content_items = [
            item for item in manifest_by_id.values()
            if "nav" not in item.attrib.get("properties", "").split()
            and item.attrib.get("media-type") == "application/xhtml+xml"
        ]
        require(len(content_items) == 1, "manifest must have one content XHTML document")
        content_item = content_items[0]
        content_target = posixpath.normpath(posixpath.join("EPUB", content_item.attrib["href"]))
        require(media_by_path[nav_target] == "application/xhtml+xml", "nav media type is wrong")
        require(media_by_path[content_target] == "application/xhtml+xml", "content media type is wrong")
        for target, media in media_by_path.items():
            if target not in (nav_target, content_target):
                require(media in ("image/png", "image/jpeg") and target.startswith("EPUB/images/"),
                        f"unexpected manifest resource {target} ({media})")
                payload = archive.read(target)
                if media == "image/jpeg":
                    require(target.lower().endswith((".jpg", ".jpeg")) and
                            payload.startswith(b"\xff\xd8\xff") and payload.endswith(b"\xff\xd9"),
                            f"{target}: JPEG media mismatch")
                else:
                    require(not target.lower().endswith((".jpg", ".jpeg")) and payload.startswith(PNG_SIGNATURE),
                            f"{target}: PNG media mismatch")

        spine = package.find(q(OPF_NS, "spine"))
        require(spine is not None, "package is missing spine")
        itemrefs = spine.findall(q(OPF_NS, "itemref"))
        require(len(itemrefs) == 1, "spine must contain exactly one document")
        idref = itemrefs[0].attrib.get("idref", "")
        require(idref in manifest_by_id, f"spine references unknown manifest id {idref}")
        require(idref == content_item.attrib["id"],
                "spine must reference the single content document")

        expected = {"mimetype", "META-INF/container.xml", "EPUB/package.opf"} | set(manifest_by_path)
        require(set(names) == expected, "archive contains unreferenced or missing resources")

        content = parse_xml(archive, content_target)
        require(content.tag == q(XHTML_NS, "html"), "content root is not XHTML")
        content_lang = content.attrib.get(q(XML_NS, "lang"))
        require(content_lang and content.attrib.get("lang") == content_lang,
                "content language attributes are missing or disagree")
        head = content.find(q(XHTML_NS, "head"))
        require(head is not None and head.find(q(XHTML_NS, "title")) is not None,
                "content document is missing a title")
        title_node = head.find(q(XHTML_NS, "title"))
        require((title_node.text or "").strip() != "", "content title is empty")
        body = content.find(q(XHTML_NS, "body"))
        require(body is not None, "content document is missing body")

        ids: set[str] = set()
        for element in content.iter():
            element_id = element.attrib.get("id")
            if element_id is not None:
                require(ID_RE.match(element_id) is not None and element_id not in ids,
                        f"duplicate or invalid content id {element_id}")
                ids.add(element_id)
            data_content_id = element.attrib.get("data-content-id")
            if data_content_id is not None:
                require(data_content_id == element_id,
                        f"data-content-id does not match id: {data_content_id}")
        for attribute in ("aria-labelledby", "aria-describedby"):
            for element in content.iter():
                reference_list = element.attrib.get(attribute)
                if reference_list is not None:
                    tokens = reference_list.split()
                    require(bool(tokens) and all(token in ids for token in tokens),
                            f"{attribute} references a missing id")

        sections_order: list[tuple[str, int]] = []
        heading_level_by_section: dict[str, int] = {}
        heading_text_by_section: dict[str, str] = {}

        def visit_sections(parent: ET.Element, depth: int) -> None:
            for child in parent:
                if child.tag == q(XHTML_NS, "section"):
                    section_id = child.attrib.get("id")
                    require(section_id is not None, "content section is missing an id")
                    sections_order.append((section_id, depth))
                    headings = [item for item in child if item.tag in HEADING_TAGS]
                    require(len(headings) == 1,
                            f"section {section_id} must have exactly one direct heading")
                    heading = headings[0]
                    heading_level_by_section[section_id] = HEADING_LEVELS[heading.tag]
                    text = "".join(heading.itertext()).strip()
                    require(text != "", f"section {section_id} has an empty heading")
                    heading_text_by_section[section_id] = text
                    visit_sections(child, depth + 1)
                else:
                    visit_sections(child, depth)

        visit_sections(body, 0)
        chapter_style = (
            any(depth > 0 for _, depth in sections_order)
            or any(level in (1, 3) for level in heading_level_by_section.values())
            or any(
                figure.attrib.get("data-source-kind") == "table"
                for figure in body.iter(q(XHTML_NS, "figure"))
            )
        )
        if chapter_style:
            require(len(sections_order) >= 1, "chapter content has no sections")
            for section_id, depth in sections_order:
                require(depth < 3 and heading_level_by_section[section_id] == depth + 1,
                        f"section {section_id} heading level does not match hierarchy depth")

        math_elements = [element for element in content.iter() if element.tag == q(MATHML_NS, "math")]
        for math in math_elements:
            require(math.attrib.get("display") in ("inline", "block"),
                    "MathML display must be inline or block")
            require(math.attrib.get("aria-label", "").strip() != "", "MathML is missing aria-label")
            for descendant in math.iter():
                require(descendant.tag.startswith(f"{{{MATHML_NS}}}"),
                        "MathML subtree leaves the MathML namespace")
        has_math = bool(math_elements)
        content_properties = content_item.attrib.get("properties", "").split()
        if has_math:
            require("mathml" in content_properties, "manifest content item is missing properties=mathml")
        else:
            require("mathml" not in content_properties,
                    "manifest content item declares properties=mathml without MathML")

        image_sources: set[str] = set()
        for element in body.iter():
            href = element.attrib.get("href")
            if href is not None:
                require(href.startswith("#") and len(href) > 1, f"unexpected href {href}")
                require(href[1:] in ids, f"content link target is missing: {href}")
            src = element.attrib.get("src")
            if src is not None:
                require(element.tag == q(XHTML_NS, "img"), "unexpected src attribute outside img")
                require(element.attrib.get("alt", "").strip() != "", "img is missing alt text")
                require(not src.startswith("/") and "\\" not in src and ".." not in src.split("/")
                        and ":" not in src, f"unsafe image source {src}")
                target = posixpath.normpath(posixpath.join("EPUB", src))
                require(target in manifest_by_path, f"image source is not in manifest: {src}")
                require(media_by_path[target] in ("image/png", "image/jpeg"), f"invalid image media: {src}")
                image_sources.add(target)
        manifest_images = {
            target for target in manifest_by_path if target not in (nav_target, content_target)
        }
        require(image_sources == manifest_images, "manifest images and content image sources disagree")

        table_groups = 0
        table_parts = 0
        for figure in body.iter(q(XHTML_NS, "figure")):
            if figure.attrib.get("data-source-kind") != "table":
                continue
            table_groups += 1
            figure_id = figure.attrib.get("id")
            require(figure_id is not None, "table figure is missing an id")
            children = list(figure)
            figcaptions = [child for child in children if child.tag == q(XHTML_NS, "figcaption")]
            images = [child for child in children if child.tag == q(XHTML_NS, "img")]
            require(len(figcaptions) == 1,
                    f"table figure {figure_id} must have exactly one figcaption")
            require(len(children) == 1 + len(images),
                    f"table figure {figure_id} contains unexpected children")
            caption = "".join(figcaptions[0].itertext()).strip()
            require(caption != "", f"table figure {figure_id} has an empty caption")
            require(images, f"table figure {figure_id} has no image parts")
            part_count = figure.attrib.get("data-part-count")
            if part_count is not None:
                require(part_count.isdigit() and int(part_count) > 0,
                        f"table figure {figure_id} has an invalid part count")
                require(int(part_count) == len(images),
                        f"table figure {figure_id} is missing or has extra parts")
            for ordinal, image in enumerate(images, 1):
                table_parts += 1
                alt = image.attrib.get("alt", "").strip()
                expected_alt = caption if len(images) == 1 else f"{caption} 第 {ordinal} 片"
                require(alt == expected_alt,
                        f"table figure {figure_id} part {ordinal} has wrong alt text or order")
                source_path = image.attrib.get("data-source-path")
                if source_path is not None:
                    require(
                        source_path != ""
                        and not source_path.startswith("/")
                        and "\\" not in source_path
                        and ".." not in source_path.split("/")
                        and ":" not in source_path,
                        f"table figure {figure_id} part {ordinal} has an unsafe source path",
                    )
                    require(
                        image.attrib.get("src") == f"images/{source_path}",
                        f"table figure {figure_id} part {ordinal} is not a relative image link",
                    )

        nav = parse_xml(archive, nav_target)
        require(nav.tag == q(XHTML_NS, "html"), "nav root is not XHTML")
        nav_head = nav.find(q(XHTML_NS, "head"))
        require(nav_head is not None and nav_head.find(q(XHTML_NS, "title")) is not None,
                "nav document is missing a title")
        nav_ids: set[str] = set()
        for element in nav.iter():
            element_id = element.attrib.get("id")
            if element_id is not None:
                require(ID_RE.match(element_id) is not None and element_id not in nav_ids,
                        f"duplicate or invalid nav id {element_id}")
                nav_ids.add(element_id)
        toc = None
        for candidate in nav.iter(q(XHTML_NS, "nav")):
            if "toc" in candidate.attrib.get(q(EPUB_NS, "type"), "").split():
                require(toc is None, "multiple toc nav elements")
                toc = candidate
        require(toc is not None, "nav document has no epub:type=toc navigation")
        nav_entries = collect_nav_entries(toc, content_item.attrib["href"], ids)
        nav_targets = [fragment for fragment, _, _ in nav_entries]
        require(nav_targets, "nav has no links")
        require(len(set(nav_targets)) == len(nav_targets), "nav has duplicate targets")
        section_ids = {section_id for section_id, _ in sections_order}
        require(set(nav_targets) == section_ids, "nav targets do not match content sections")
        require(nav_targets == [section_id for section_id, _ in sections_order],
                "nav order does not match content section order")
        for (fragment, nav_depth, label), (_, section_depth) in zip(nav_entries, sections_order):
            require(nav_depth == section_depth + 1,
                    f"nav depth for {fragment} does not match section hierarchy")
            require(label == heading_text_by_section[fragment],
                    f"nav label for {fragment} does not match its section heading")

        return {
            "path": path,
            "size": len(_data),
            "entries": names,
            "math_inline": sum(1 for item in math_elements if item.attrib.get("display") == "inline"),
            "math_block": sum(1 for item in math_elements if item.attrib.get("display") == "block"),
            "sections": len(sections_order),
            "images": len(image_sources),
            "table_groups": table_groups,
            "table_parts": table_parts,
        }


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Independently check deterministic EPUB 3.3 packages with Python's standard library."
    )
    parser.add_argument("epubs", nargs="+", metavar="EPUB", help="EPUB package file to inspect")
    args = parser.parse_args()
    failed = False
    for entry in args.epubs:
        path = Path(entry)
        try:
            report = validate_package(path)
        except (OSError, zipfile.BadZipFile, ValueError) as error:
            failed = True
            print(f"FAIL {path}: {error}", file=sys.stderr)
            continue
        print(
            f"PASS {path}: {report['size']} bytes, {len(report['entries'])} entries, "
            f"{report['sections']} sections, {report['images']} images, "
            f"MathML inline={report['math_inline']} block={report['math_block']}"
        )
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())