"""Offline checks for the T32 chapter HTML input profile fixtures.

The tests verify independently authored inputs and hand-computed truth. They do
not implement the future chapter HTML parser and do not make the legacy CLI
rejection a permanent assertion: that rejection is recorded as baseline
evidence in the decision record and example README.
"""
from hashlib import sha256
from html import unescape
from html.parser import HTMLParser
import importlib.util
import json
from pathlib import Path
import shutil
import struct
import tempfile
import unittest
import zlib

ROOT = Path(__file__).resolve().parents[2]
FIXTURE_DIR = ROOT / "examples/edition/chapter-html"
EXPECTED_PATH = FIXTURE_DIR / "expected.json"
FONT_PATH = ROOT / "examples/chapter/InkFacetChapter.otf"
VOID_TAGS = {"img", "br", "hr", "meta", "link", "input", "source"}
EXPECTED_FILES = [
    "chapter.html",
    "chapter.json",
    "expected.json",
    "multiline.txt",
    "tables/a.png",
    "tables/b1.jpg",
    "tables/b2.jpg",
    "tables/c.png",
]


class Node:
    __slots__ = ("tag", "attrs", "children", "self_closing")

    def __init__(self, tag, attrs, self_closing=False):
        self.tag = tag
        self.attrs = dict(attrs)
        self.children = []
        self.self_closing = self_closing

    def elements(self):
        return [child for child in self.children if isinstance(child, Node)]

    def raw_text(self):
        return "".join(child for child in self.children if isinstance(child, str))


class FragmentParser(HTMLParser):
    """Token-level parser for the profile. A self-closing tag ends at its token."""

    def __init__(self):
        super().__init__(convert_charrefs=False)
        self.root = Node("#fragment", {})
        self.stack = [self.root]

    def handle_starttag(self, tag, attrs):
        node = Node(tag, attrs)
        self.stack[-1].children.append(node)
        if tag not in VOID_TAGS:
            self.stack.append(node)

    def handle_startendtag(self, tag, attrs):
        self.stack[-1].children.append(Node(tag, attrs, self_closing=True))

    def handle_endtag(self, tag):
        if len(self.stack) == 1 or self.stack[-1].tag != tag:
            raise AssertionError(f"unbalanced end tag </{tag}>")
        self.stack.pop()

    def handle_data(self, data):
        self.stack[-1].children.append(data)

    def handle_entityref(self, name):
        self.stack[-1].children.append(f"&{name};")

    def handle_charref(self, name):
        self.stack[-1].children.append(f"&#{name};")


def parse_fragment(source):
    parser = FragmentParser()
    parser.feed(source)
    parser.close()
    if len(parser.stack) != 1:
        raise AssertionError("unclosed element in fragment")
    return parser.root


def font_codepoints(path):
    data = path.read_bytes()
    if data[:4] not in (b"OTTO", b"\x00\x01\x00\x00"):
        raise AssertionError("expected an OpenType font")
    table_count = struct.unpack(">H", data[4:6])[0]
    tables = {}
    for index in range(table_count):
        record = data[12 + 16 * index : 12 + 16 * (index + 1)]
        tables[record[:4].decode("latin1")] = struct.unpack(">II", record[8:16])
    cmap_offset, _ = tables["cmap"]
    count = struct.unpack(">H", data[cmap_offset + 2 : cmap_offset + 4])[0]
    candidates = []
    for index in range(count):
        _, _, sub_offset = struct.unpack(
            ">HHI", data[cmap_offset + 4 + 8 * index : cmap_offset + 12 + 8 * index]
        )
        base = cmap_offset + sub_offset
        fmt = struct.unpack(">H", data[base : base + 2])[0]
        if fmt in (4, 12):
            candidates.append((fmt, base))
    fmt, base = max(candidates, key=lambda item: item[0])
    codepoints = set()
    if fmt == 12:
        groups = struct.unpack(">I", data[base + 12 : base + 16])[0]
        for index in range(groups):
            start, end, _ = struct.unpack(
                ">III", data[base + 16 + 12 * index : base + 28 + 12 * index]
            )
            codepoints.update(range(start, end + 1))
        return codepoints
    seg_count = struct.unpack(">H", data[base + 6 : base + 8])[0] // 2
    ends = struct.unpack(f">{seg_count}H", data[base + 14 : base + 14 + 2 * seg_count])
    starts = struct.unpack(
        f">{seg_count}H", data[base + 16 + 2 * seg_count : base + 16 + 4 * seg_count]
    )
    deltas = struct.unpack(
        f">{seg_count}h", data[base + 16 + 4 * seg_count : base + 16 + 6 * seg_count]
    )
    range_offset_base = base + 16 + 6 * seg_count
    range_offsets = struct.unpack(
        f">{seg_count}H",
        data[range_offset_base : range_offset_base + 2 * seg_count],
    )
    for index, (start, end, delta, range_offset) in enumerate(
        zip(starts, ends, deltas, range_offsets)
    ):
        for codepoint in range(start, end + 1):
            if codepoint == 0xFFFF:
                continue
            if range_offset == 0:
                glyph = (codepoint + delta) & 0xFFFF
            else:
                address = (
                    range_offset_base + 2 * index + range_offset + 2 * (codepoint - start)
                )
                glyph = struct.unpack(">H", data[address : address + 2])[0]
                if glyph:
                    glyph = (glyph + delta) & 0xFFFF
            if glyph:
                codepoints.add(codepoint)
    return codepoints


def parse_icc_and_chunks(data):
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise AssertionError("bad PNG signature")
    position = 8
    chunks = []
    while position < len(data):
        length = struct.unpack(">I", data[position : position + 4])[0]
        kind = data[position + 4 : position + 8]
        payload = data[position + 8 : position + 8 + length]
        crc = struct.unpack(
            ">I", data[position + 8 + length : position + 12 + length]
        )[0]
        if crc != (zlib.crc32(kind + payload) & 0xFFFFFFFF):
            raise AssertionError(f"bad PNG CRC for {kind!r}")
        chunks.append((kind, payload))
        position += 12 + length
    if position != len(data):
        raise AssertionError("trailing bytes after IEND")
    return chunks


def decode_png(data):
    chunks = parse_icc_and_chunks(data)
    names = [kind for kind, _ in chunks]
    if names != [b"IHDR", b"IDAT", b"IEND"]:
        raise AssertionError(f"unexpected PNG chunk sequence {names!r}")
    ihdr = chunks[0][1]
    width, height, bit_depth, color_type, compression, filter_method, interlace = (
        struct.unpack(">IIBBBBB", ihdr)
    )
    if (bit_depth, color_type, compression, filter_method, interlace) != (8, 2, 0, 0, 0):
        raise AssertionError("fixture PNGs are 8-bit non-interlaced RGB")
    raw = zlib.decompress(b"".join(payload for kind, payload in chunks if kind == b"IDAT"))
    stride = width * 3
    if len(raw) != height * (stride + 1):
        raise AssertionError("unexpected PNG data length")
    rows = []
    previous = bytearray(stride)
    position = 0
    for _ in range(height):
        filter_type = raw[position]
        position += 1
        line = bytearray(raw[position : position + stride])
        position += stride
        for x in range(stride):
            left = line[x - 3] if x >= 3 else 0
            up = previous[x]
            upper_left = previous[x - 3] if x >= 3 else 0
            if filter_type == 0:
                pass
            elif filter_type == 1:
                line[x] = (line[x] + left) & 0xFF
            elif filter_type == 2:
                line[x] = (line[x] + up) & 0xFF
            elif filter_type == 3:
                line[x] = (line[x] + ((left + up) // 2)) & 0xFF
            elif filter_type == 4:
                estimate = left + up - upper_left
                pa, pb, pc = (
                    abs(estimate - left),
                    abs(estimate - up),
                    abs(estimate - upper_left),
                )
                predictor = left if pa <= pb and pa <= pc else up if pb <= pc else upper_left
                line[x] = (line[x] + predictor) & 0xFF
            else:
                raise AssertionError(f"unsupported PNG filter {filter_type}")
        rows.append(bytes(line))
        previous = line
    return {
        "width": width,
        "height": height,
        "bit_depth": bit_depth,
        "color_type": color_type,
        "chunks": names,
        "rows": rows,
    }


def jpeg_markers(data):
    if data[:2] != b"\xff\xd8" or data[-2:] != b"\xff\xd9":
        raise AssertionError("JPEG must start with SOI and end with EOI")
    position = 2
    segments = []
    entropy = None
    while position < len(data):
        if data[position] != 0xFF:
            raise AssertionError("expected JPEG marker")
        while data[position] == 0xFF:
            position += 1
        tag = data[position]
        position += 1
        if tag == 0xD9:
            if position != len(data):
                raise AssertionError("trailing bytes after EOI")
            break
        if 0xD0 <= tag <= 0xD7 or tag in (0xD8, 0x01):
            segments.append((tag, b""))
            continue
        if position + 2 > len(data):
            raise AssertionError("truncated marker")
        length = struct.unpack(">H", data[position : position + 2])[0]
        if length < 2 or position + length > len(data):
            raise AssertionError("invalid marker length")
        payload = data[position + 2 : position + length]
        position += length
        segments.append((tag, payload))
        if tag == 0xDA:
            if entropy is not None:
                raise AssertionError("fixture JPEG must have one scan")
            start = position
            scan = position
            while scan < len(data) - 1:
                if data[scan] == 0xFF:
                    following = data[scan + 1]
                    if following == 0x00 or 0xD0 <= following <= 0xD7:
                        scan += 2
                        continue
                    break
                scan += 1
            else:
                raise AssertionError("missing marker after scan")
            entropy = data[start:scan]
            position = scan
    if entropy is None:
        raise AssertionError("missing entropy scan")
    return segments, entropy


def decode_flat_jpeg(data):
    segments, entropy = jpeg_markers(data)
    quantization = {}
    huffman = {}
    frame = None
    scan = None
    icc = False
    baseline = False
    for tag, payload in segments:
        if tag == 0xE2 and payload.startswith(b"ICC_PROFILE\x00"):
            icc = True
        elif tag == 0xDB:
            position = 0
            while position < len(payload):
                precision = payload[position] >> 4
                table_id = payload[position] & 15
                position += 1
                size = 128 if precision else 64
                if precision:
                    values = [
                        int.from_bytes(payload[position + 2 * index : position + 2 * index + 2], "big")
                        for index in range(64)
                    ]
                else:
                    values = list(payload[position : position + 64])
                quantization[table_id] = values
                position += size
        elif tag == 0xC4:
            position = 0
            while position < len(payload):
                table_class = payload[position] >> 4
                table_id = payload[position] & 15
                position += 1
                counts = list(payload[position : position + 16])
                position += 16
                total = sum(counts)
                symbols = list(payload[position : position + total])
                position += total
                code = 0
                table = {}
                symbol_index = 0
                for length, count in enumerate(counts, 1):
                    for _ in range(count):
                        table[(length, code)] = symbols[symbol_index]
                        symbol_index += 1
                        code += 1
                    code <<= 1
                huffman[(table_class, table_id)] = table
        elif tag in (0xC0, 0xC2):
            precision = payload[0]
            height, width = struct.unpack(">HH", payload[1:5])
            component_count = payload[5]
            components = []
            for index in range(component_count):
                component_id = payload[6 + 3 * index]
                sampling = payload[7 + 3 * index]
                table_id = payload[8 + 3 * index]
                components.append((component_id, sampling >> 4, sampling & 15, table_id))
            frame = {
                "precision": precision,
                "height": height,
                "width": width,
                "components": components,
            }
            baseline = tag == 0xC0
        elif tag == 0xDA:
            component_count = payload[0]
            scan_components = []
            for index in range(component_count):
                component_id = payload[1 + 2 * index]
                tables = payload[2 + 2 * index]
                scan_components.append((component_id, tables >> 4, tables & 15))
            scan = {
                "components": scan_components,
                "spectral": payload[1 + 2 * component_count : 4 + 2 * component_count],
            }
    if not baseline or frame is None or scan is None or entropy is None:
        raise AssertionError("fixture JPEGs must be baseline SOF0 with one scan")
    if icc:
        raise AssertionError("fixture JPEG must not carry an ICC profile")
    if frame["precision"] != 8 or len(frame["components"]) != 3:
        raise AssertionError("fixture JPEGs are 8-bit three-component images")
    for _, horizontal, vertical, _ in frame["components"]:
        if (horizontal, vertical) != (1, 1):
            raise AssertionError("fixture JPEGs use 4:4:4 sampling")
    if scan["spectral"] != b"\x00\x3f\x00":
        raise AssertionError("expected sequential baseline scan")
    stripped = bytearray()
    position = 0
    while position < len(entropy):
        byte = entropy[position]
        if byte == 0xFF:
            if position + 1 >= len(entropy) or entropy[position + 1] != 0x00:
                raise AssertionError("unexpected marker inside entropy data")
            stripped.append(0xFF)
            position += 2
        else:
            stripped.append(byte)
            position += 1
    bits = "".join(f"{byte:08b}" for byte in stripped)

    class Reader:
        def __init__(self, text):
            self.text = text
            self.position = 0

        def bit(self):
            value = int(self.text[self.position])
            self.position += 1
            return value

        def bite(self, count):
            value = 0
            for _ in range(count):
                value = (value << 1) | self.bit()
            return value

        def huffman(self, table):
            code = 0
            for length in range(1, 17):
                code = (code << 1) | self.bit()
                if (length, code) in table:
                    return table[(length, code)]
            raise AssertionError("invalid Huffman code")

        def extend(self, count):
            if count == 0:
                return 0
            value = self.bite(count)
            if value < (1 << (count - 1)):
                value -= (1 << count) - 1
            return value

    reader = Reader(bits)
    width, height = frame["width"], frame["height"]
    if width % 8 or height % 8:
        raise AssertionError("fixture JPEG dimensions align to 8-pixel blocks")
    mcu_columns, mcu_rows = width // 8, height // 8
    previous = {}
    dc_values = {component[0]: {} for component in frame["components"]}
    for my in range(mcu_rows):
        for mx in range(mcu_columns):
            for component_id, dc_table, ac_table in scan["components"]:
                previous.setdefault(component_id, 0)
                category = reader.huffman(huffman[(0, dc_table)])
                previous[component_id] += reader.extend(category)
                dc_values[component_id][(mx, my)] = previous[component_id]
                if reader.huffman(huffman[(1, ac_table)]) != 0x00:
                    raise AssertionError("fixture JPEG blocks must be flat (AC EOB only)")
    if any(bit != "1" for bit in bits[reader.position :]):
        raise AssertionError("unexpected non-padding bits after the last MCU")
    quant_id = {component[0]: component[3] for component in frame["components"]}
    if len(quantization[quant_id[1]]) != 64:
        raise AssertionError("missing luminance quantization table")

    def sample(component_id, x, y):
        value = dc_values[component_id][(x // 8, y // 8)] * quantization[quant_id[component_id]][0]
        return max(0, min(255, round(value / 8 + 128)))

    def pixel(x, y):
        luminance = sample(1, x, y)
        cb = sample(2, x, y)
        cr = sample(3, x, y)
        red = round(luminance + 1.402 * (cr - 128))
        green = round(
            luminance - 0.344136 * (cb - 128) - 0.714136 * (cr - 128)
        )
        blue = round(luminance + 1.772 * (cb - 128))
        return (
            max(0, min(255, red)),
            max(0, min(255, green)),
            max(0, min(255, blue)),
        )

    return {
        "width": width,
        "height": height,
        "bit_depth": frame["precision"],
        "components": len(frame["components"]),
        "baseline": baseline,
        "sampling": "4:4:4",
        "icc": icc,
        "pixel": pixel,
    }


def png_pixel(decoded, x, y):
    row = decoded["rows"][y]
    return tuple(row[3 * x : 3 * x + 3])


def load_check_project_fixtures():
    path = ROOT / "scripts/check-project.py"
    spec = importlib.util.spec_from_file_location("inkfacet_check_project", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.FIXTURES


class ChapterHtmlFixtureTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.expected = json.loads(EXPECTED_PATH.read_text(encoding="utf-8"))
        cls.html_bytes = (FIXTURE_DIR / "chapter.html").read_bytes()
        cls.html = cls.html_bytes.decode("utf-8")
        cls.document = parse_fragment(cls.html)
        cls.wrappers = [
            child for child in cls.document.elements() if child.tag == "div"
        ]
        cls.paragraph_nodes = {}
        cls.group_nodes = {}
        for wrapper in cls.wrappers:
            for child in wrapper.elements():
                if child.tag == "p":
                    cls.paragraph_nodes[child.attrs["id"]] = child
                elif child.tag == "div" and child.attrs.get("role") == "section":
                    cls.group_nodes[child.attrs["id"]] = child

    def test_fixture_digests_and_inventory(self):
        fixtures = load_check_project_fixtures()
        data_files = sorted(
            str(path.relative_to(ROOT))
            for path in FIXTURE_DIR.rglob("*")
            if path.is_file() and path.name != "README.md"
        )
        expected_files = sorted(
            f"examples/edition/chapter-html/{name}" for name in EXPECTED_FILES
        )
        self.assertEqual(data_files, expected_files)
        for relative in expected_files:
            self.assertIn(relative, fixtures)
            self.assertEqual(
                sha256((ROOT / relative).read_bytes()).hexdigest(),
                fixtures[relative],
                relative,
            )
        self.assertEqual(
            self.expected["content"]["sha256"], sha256(self.html_bytes).hexdigest()
        )

    def test_sibling_wrappers_restore_outline_and_blocks(self):
        root_elements = self.document.elements()
        self.assertEqual(len(root_elements), 7)
        self.assertTrue(all(node.tag == "div" for node in root_elements))
        self.assertTrue(self.document.raw_text().strip() == "")
        outline = self.expected["outline"]
        stack = []
        observed = []
        for index, (wrapper, section) in enumerate(zip(self.wrappers, outline)):
            self.assertEqual(wrapper.attrs.get("class"), "ChapterWrap Content")
            self.assertEqual(wrapper.attrs.get("data-id"), section["key"])
            self.assertNotIn("anchor", wrapper.attrs)
            headings = [
                child
                for child in wrapper.elements()
                if child.tag in ("h1", "h2", "h3")
            ]
            self.assertEqual(len(headings), 1, section["key"])
            heading = headings[0]
            self.assertEqual(heading.tag, f"h{section['level']}")
            self.assertEqual(heading.attrs.get("class"), "Chapter")
            self.assertEqual(heading.raw_text(), section["title"])
            self.assertFalse(heading.self_closing)
            while stack and stack[-1][0] >= section["level"]:
                stack.pop()
            parent = stack[-1][1] if stack else None
            self.assertEqual(parent, section["parent"], section["key"])
            stack.append((section["level"], index))
            blocks = [child for child in wrapper.elements() if child is not heading]
            observed_blocks = []
            for block in blocks:
                if block.tag == "p":
                    observed_blocks.append({"kind": "paragraph", "key": block.attrs["id"]})
                elif block.tag == "div" and block.attrs.get("role") == "section":
                    observed_blocks.append({"kind": "group", "key": block.attrs["id"]})
                else:
                    self.fail(f"unexpected block element {block.tag!r} in {section['key']}")
            self.assertEqual(observed_blocks, section["blocks"])
            observed.append(
                {
                    "key": section["key"],
                    "level": section["level"],
                    "parent": parent,
                    "title": heading.raw_text(),
                }
            )
        self.assertEqual(
            [entry["level"] for entry in observed], [1, 2, 2, 3, 3, 3, 2]
        )
        self.assertEqual(
            [entry["parent"] for entry in observed],
            [None, 0, 0, 2, 2, 2, 0],
        )
        self.assertEqual(self.wrappers[0].elements()[0].tag, "h1")

    def test_paragraph_and_group_truth(self):
        counts = self.expected["counts"]
        self.assertEqual(
            counts["paragraphs_per_section"],
            [1, 4, 3, 6, 6, 4, 5],
        )
        self.assertEqual(counts["group_parts"], [1, 2, 1])
        self.assertEqual(counts["group_section_indices"], [1, 5, 5])
        self.assertEqual(counts["levels"], [1, 2, 2, 3, 3, 3, 2])
        self.assertEqual(counts["logical_anchors"], 39)
        self.assertEqual(len(self.paragraph_nodes), 29)
        self.assertEqual(len(self.group_nodes), 3)

        for paragraph in self.expected["paragraphs"]:
            key = paragraph["key"]
            node = self.paragraph_nodes[key]
            self.assertEqual(node.attrs.get("id"), key)
            self.assertIn("anchor", node.attrs)
            self.assertEqual(node.attrs["anchor"], "")
            self.assertFalse(node.self_closing)
            source_text = node.raw_text()
            self.assertEqual(source_text, paragraph["source_text"], key)
            self.assertEqual(unescape(source_text), paragraph["text"], key)
            self.assertTrue(paragraph["text"], key)

        for group in self.expected["groups"]:
            key = group["key"]
            node = self.group_nodes[key]
            self.assertEqual(node.attrs.get("role"), "section")
            self.assertEqual(set(node.attrs.get("class", "").split()), {"section", "figure-center"})
            self.assertIn("anchor", node.attrs)
            self.assertEqual(node.attrs["anchor"], "")
            children = node.elements()
            self.assertEqual(len(children), 2 + group["part_count"], key)
            caption, placeholder, *image_wrappers = children
            self.assertEqual(caption.tag, "h4")
            self.assertEqual(caption.attrs.get("role"), "figure")
            self.assertEqual(set(caption.attrs.get("class", "").split()), {"figure", "tc"})
            self.assertFalse(caption.self_closing)
            self.assertEqual(caption.raw_text(), group["caption"])
            self.assertTrue(caption.raw_text())
            self.assertEqual(placeholder.tag, "h4")
            self.assertEqual(placeholder.attrs, caption.attrs)
            self.assertTrue(placeholder.self_closing)
            self.assertEqual(placeholder.raw_text(), "")
            self.assertEqual(placeholder.elements(), [])
            for part, wrapper in zip(group["parts"], image_wrappers):
                self.assertEqual(wrapper.tag, "div")
                self.assertEqual(wrapper.attrs, {"data-image": "true"})
                self.assertEqual(len(wrapper.elements()), 1)
                image = wrapper.elements()[0]
                self.assertEqual(image.tag, "img")
                self.assertTrue(image.self_closing)
                self.assertEqual(image.attrs.get("src"), "")
                self.assertEqual(image.attrs.get("data-src"), part["path"])
                self.assertEqual(image.attrs.get("type"), "table")
                self.assertEqual(part["width"], self._image_truth(part["path"])["width"])
                self.assertEqual(part["height"], self._image_truth(part["path"])["height"])
        self.assertEqual(
            [group["part_count"] for group in self.expected["groups"]], [1, 2, 1]
        )
        self.assertEqual(
            [part["path"] for group in self.expected["groups"] for part in group["parts"]],
            [
                "tables/a.png",
                "tables/b1.jpg",
                "tables/b2.jpg",
                "tables/c.png",
            ],
        )

    def _image_truth(self, path):
        for image in self.expected["images"]:
            if image["path"] == path:
                return image
        raise KeyError(path)

    def test_omitted_and_empty_only_attribute_rules(self):
        def validate_image_attributes(attributes):
            if "src" not in attributes or "data-src" not in attributes:
                raise ValueError("src and data-src are required")
            source = attributes["src"]
            data_source = attributes["data-src"]
            if not source and not data_source:
                raise ValueError("one of src/data-src must be non-empty")
            if source and data_source and source != data_source:
                raise ValueError("conflicting src and data-src")
            if "type" not in attributes or not attributes["type"]:
                raise ValueError("type is required")
            for optional in ("display", "placement"):
                if optional in attributes and attributes[optional] != "":
                    raise ValueError(f"{optional} may only be omitted or empty")
            return source or data_source

        def validate_anchor(attributes):
            if "id" not in attributes or not attributes["id"]:
                raise ValueError("id must be present and non-empty")
            if "anchor" not in attributes or attributes["anchor"] != "":
                raise ValueError("anchor must be present and empty")
            return True

        display_present = []
        placement_present = []
        for key, node in self.paragraph_nodes.items():
            self.assertTrue(validate_anchor(node.attrs))
            with self.assertRaises(ValueError):
                validate_anchor({"id": key})
            with self.assertRaises(ValueError):
                validate_anchor({"id": key, "anchor": "x"})
        for key, node in self.group_nodes.items():
            self.assertTrue(validate_anchor(node.attrs))
        for group in self.expected["groups"]:
            children = self.group_nodes[group["key"]].elements()[2:]
            for part, wrapper in zip(group["parts"], children):
                attrs = wrapper.elements()[0].attrs
                self.assertEqual(validate_image_attributes(attrs), part["path"])
                if "display" in attrs:
                    display_present.append((part["path"], attrs["display"]))
                if "placement" in attrs:
                    placement_present.append((part["path"], attrs["placement"]))
        self.assertEqual(
            display_present,
            [("tables/a.png", ""), ("tables/b1.jpg", "")],
        )
        self.assertEqual(
            placement_present,
            [("tables/a.png", ""), ("tables/b2.jpg", "")],
        )
        base = {"src": "", "data-src": "tables/a.png", "type": "table"}
        for bad in [
            {"src": "", "data-src": "", "type": "table"},
            {"src": "tables/a.png", "data-src": "tables/c.png", "type": "table"},
            base | {"display": "x"},
            base | {"placement": "x"},
            {"src": "", "type": "table"},
        ]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                validate_image_attributes(bad)
        with self.assertRaises(ValueError):
            validate_anchor({"anchor": ""})

    def test_keys_keep_leading_zeros_and_avoid_sequence_numbers(self):
        section_keys = [section["key"] for section in self.expected["outline"]]
        block_keys = [
            block["key"]
            for section in self.expected["outline"]
            for block in section["blocks"]
        ]
        raw_keys = section_keys + block_keys
        self.assertEqual(len(raw_keys), 39)
        self.assertEqual(len(set(raw_keys)), 39)
        self.assertEqual(
            sorted(key for key in raw_keys if key.startswith("0")),
            self.expected["counts"]["leading_zero_keys"],
        )
        self.assertIn("07", block_keys)
        self.assertIn("7", block_keys)
        self.assertEqual(int("07"), int("7"))
        self.assertEqual(
            self.expected["counts"]["integer_collision_pairs"], [["07", "7"]]
        )
        self.assertNotEqual(section_keys, [str(number) for number in range(1, 8)])
        self.assertNotEqual(block_keys, [str(number) for number in range(1, 33)])
        self.assertNotIn("1", section_keys)
        self.assertNotIn("1", block_keys)
        self.assertEqual(
            self.paragraph_nodes["07"].raw_text(),
            self.expected["paragraphs"][0]["text"],
        )
        self.assertNotEqual(
            self.paragraph_nodes["07"].raw_text(),
            self.paragraph_nodes["7"].raw_text(),
        )

    def test_entities_repeated_sentence_english_and_chinese_punctuation(self):
        texts = [paragraph["text"] for paragraph in self.expected["paragraphs"]]
        source_by_key = {
            paragraph["key"]: paragraph["source_text"]
            for paragraph in self.expected["paragraphs"]
        }
        self.assertIn("&#x5F26;", source_by_key["41"])
        self.assertEqual(self.paragraph_nodes["41"].raw_text(), source_by_key["41"])
        self.assertTrue(self.paragraph_nodes["41"].raw_text().endswith("写作 &#x5F26;。"))
        self.assertIn('"测点 &amp; 读数"', source_by_key["105"])
        self.assertEqual(self.paragraph_nodes["105"].raw_text(), source_by_key["105"])
        decoded_105 = unescape(self.paragraph_nodes["105"].raw_text())
        self.assertIn('"测点 & 读数"', decoded_105)
        for text in texts:
            self.assertEqual(unescape(text), text)
        repeated = self.expected["repeated_sentence"]
        self.assertEqual(repeated["text"], "先记下读数，再复核一次。")
        matching_keys = [
            paragraph["key"]
            for paragraph in self.expected["paragraphs"]
            if paragraph["text"] == repeated["text"]
        ]
        self.assertEqual(matching_keys, ["026", "15"])
        self.assertEqual(sum(text.count(repeated["text"]) for text in texts), 2)
        sections_by_key = {
            paragraph["key"]: paragraph["section"]
            for paragraph in self.expected["paragraphs"]
        }
        self.assertEqual(sections_by_key["026"], 1)
        self.assertEqual(sections_by_key["15"], 4)
        self.assertIn("图中 chord 是两点之间的弦", texts[4])
        self.assertIn("弦，span 表示量弦长的位置", texts[4])
        self.assertIn("这里的 check 只是检查的记号", texts[19])
        for punctuation in "，。、？":
            self.assertTrue(any(punctuation in text for text in texts), punctuation)
        self.assertTrue(any("18 厘米" in text and "16 厘米" in text for text in texts))
        self.assertEqual(self.expected["paragraphs"][4]["text"], texts[4])

    def test_font_covers_all_chapter_text(self):
        codepoints = font_codepoints(FONT_PATH)
        chars = set()
        for section in self.expected["outline"]:
            chars.update(section["title"])
        for paragraph in self.expected["paragraphs"]:
            chars.update(paragraph["text"])
        for group in self.expected["groups"]:
            chars.update(group["caption"])
        missing = sorted(ch for ch in chars if ord(ch) not in codepoints)
        self.assertEqual(missing, [])
        self.assertEqual(self.expected["fonts"]["missing"], [])
        self.assertEqual(self.expected["fonts"]["path"], "examples/chapter/InkFacetChapter.otf")
        self.assertEqual(self.expected["fonts"]["family"], "InkFacet Chapter")

    def test_carriers_decode_to_the_same_content(self):
        expected_content = self.expected["content"]
        self.assertEqual(len(self.html_bytes), expected_content["bytes"])
        self.assertEqual(len(self.html), expected_content["codepoints"])
        self.assertEqual(self.html.count("\n"), expected_content["lines"])
        self.assertEqual(self.html.count("\n"), expected_content["newlines"])
        self.assertEqual(self.html.count('"'), expected_content["quotes"])
        self.assertEqual(self.html.count("\\"), 0)
        self.assertEqual(self.html.count("\r"), 0)
        self.assertTrue(self.html.endswith("\n"))

        chapter_json_bytes = (FIXTURE_DIR / "chapter.json").read_bytes()
        chapter_text = chapter_json_bytes.decode("utf-8")
        self.assertTrue(chapter_text.endswith("\n"))
        self.assertEqual(chapter_json_bytes.count(b"\n"), 1)
        self.assertNotIn(b"\r", chapter_json_bytes)
        envelope = json.loads(chapter_text)
        self.assertIs(type(envelope["Code"]), int)
        self.assertEqual(envelope["Code"], 200)
        self.assertIsNone(envelope["Error"])
        self.assertIs(envelope["IsMult"], False)
        self.assertEqual(list(envelope.keys()), ["Code", "Error", "IsMult", "Data"])
        inner = envelope["Data"]["Data"]
        self.assertEqual(list(inner.keys()), ["Content", "CataParaCount"])
        self.assertIs(type(inner["CataParaCount"]), int)
        self.assertEqual(inner["CataParaCount"], 0)
        self.assertEqual(inner["Content"], self.html)

        json_truth = self.expected["json_truth"]
        prefix = json_truth["content_value_prefix_bytes"]
        self.assertEqual(prefix, len('{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"'))
        chapter_truth = json_truth["chapter.json"]
        self.assertEqual(chapter_truth["bytes"], len(chapter_json_bytes))
        self.assertEqual(chapter_truth["content_value_byte_start"], prefix)
        start = chapter_truth["content_value_byte_start"]
        end = chapter_truth["content_value_byte_end"]
        raw_value = chapter_json_bytes[start:end]
        suffix = b'","CataParaCount":0}}}\n'
        self.assertEqual(chapter_json_bytes[end:], suffix)
        self.assertNotIn(b"\n", raw_value)
        self.assertNotIn(b"\r", raw_value)
        self.assertEqual(raw_value.count(b'\\"'), 250)
        self.assertEqual(raw_value.count(b"\\n"), 66)
        self.assertEqual(raw_value.count(b"\\"), 250 + 66)
        self.assertEqual(
            chapter_truth["content_value_raw_bytes"],
            len(self.html_bytes) + chapter_truth["escaped_quote_count"] + chapter_truth["escaped_lf_count"],
        )
        self.assertEqual(chapter_truth["escaped_quote_count"], self.html.count('"'))
        self.assertEqual(chapter_truth["escaped_lf_count"], self.html.count("\n"))
        self.assertEqual(
            raw_value.replace(b'\\"', b'"').replace(b"\\n", b"\n"),
            self.html_bytes,
        )

        multiline_bytes = (FIXTURE_DIR / "multiline.txt").read_bytes()
        multiline_truth = json_truth["multiline.txt"]
        self.assertEqual(multiline_truth["bytes"], len(multiline_bytes))
        multi_start = multiline_truth["content_value_byte_start"]
        multi_end = multiline_truth["content_value_byte_end"]
        multi_raw = multiline_bytes[multi_start:multi_end]
        self.assertEqual(multiline_bytes[multi_end:], suffix)
        self.assertEqual(multi_start, prefix)
        self.assertGreater(multiline_truth["raw_lf_in_value"], 0)
        self.assertEqual(multiline_truth["raw_crlf_in_value"], 0)
        self.assertNotIn(b"\r", multiline_bytes)
        self.assertGreater(multiline_truth["escaped_lf_count"], 0)
        self.assertEqual(
            multiline_truth["escaped_lf_count"]
            + multiline_truth["raw_lf_in_value"]
            + multiline_truth["raw_crlf_in_value"],
            self.html.count("\n"),
        )
        self.assertEqual(multi_raw.count(b'\\"'), 250)
        self.assertEqual(multi_raw.count(b"\\n"), multiline_truth["escaped_lf_count"])
        self.assertEqual(multi_raw.count(b"\r\n"), multiline_truth["raw_crlf_in_value"])
        self.assertEqual(
            multiline_truth["content_value_raw_bytes"],
            len(self.html_bytes)
            + multiline_truth["escaped_quote_count"]
            + multiline_truth["escaped_lf_count"]
            + multiline_truth["raw_crlf_in_value"],
        )
        self.assertTrue(validate_compat_newlines(multiline_bytes, multi_start))
        decoded = decode_compat_content(multi_raw)
        self.assertEqual(decoded, self.html)
        normalized = decode_compat_to_strict_raw(multi_raw)
        self.assertEqual(normalized, raw_value)

        # The committed carrier avoids raw CRLF because repository .gitattributes
        # has `* text=auto eol=lf`; exercise CRLF compatibility in memory instead.
        crlf_variant = multi_raw.replace(b"\n", b"\r\n", 2)
        self.assertEqual(crlf_variant.count(b"\r\n"), 2)
        self.assertEqual(decode_compat_content(crlf_variant), self.html)
        self.assertEqual(decode_compat_to_strict_raw(crlf_variant), raw_value)
        with self.assertRaises(ValueError):
            decode_compat_content(b"bare\rreturn")

        with self.assertRaises(json.JSONDecodeError) as context:
            json.loads(multiline_bytes.decode("utf-8"))
        self.assertEqual(context.exception.msg, multiline_truth["strict_error_message"])
        self.assertEqual(context.exception.pos, multiline_truth["strict_error_char_offset"])
        first_byte = multiline_bytes.find(b"\n")
        self.assertEqual(first_byte, multiline_truth["first_raw_lf_byte_offset"])
        first_char = len(multiline_bytes[:first_byte].decode("utf-8"))
        self.assertEqual(first_char, multiline_truth["first_raw_lf_char_offset"])
        self.assertEqual(
            1 + multiline_bytes[:first_byte].count(b"\n"),
            multiline_truth["first_raw_lf_line"],
        )
        line_start = multiline_bytes.rfind(b"\n", 0, first_byte) + 1
        self.assertEqual(
            len(multiline_bytes[line_start:first_byte].decode("utf-8")) + 1,
            multiline_truth["first_raw_lf_column"],
        )
        self.assertEqual(multiline_truth["outside_content_raw_controls"], 0)

    def test_body_outside_raw_newline_is_rejected(self):
        chapter_text = (FIXTURE_DIR / "chapter.json").read_text(encoding="utf-8")
        prefix = '{"Code":200,'
        self.assertTrue(chapter_text.startswith(prefix))
        injected = prefix + '"Note":"first\nsecond",' + chapter_text[len(prefix):]
        newline_char = injected.index("\n")
        newline_byte = len(injected[:newline_char].encode("utf-8"))
        with self.assertRaises(json.JSONDecodeError) as context:
            json.loads(injected)
        self.assertEqual(context.exception.pos, newline_char)
        self.assertEqual(context.exception.msg, "Invalid control character at")
        injected_bytes = injected.encode("utf-8")
        marker = b'"Content":"'
        content_start = injected_bytes.index(marker) + len(marker)
        with self.assertRaises(NewlineRuleError) as compat_error:
            validate_compat_newlines(injected_bytes, content_start)
        self.assertIn("outside Content", str(compat_error.exception))
        self.assertEqual(compat_error.exception.offset, newline_byte)

    def test_images_are_static_unprofiled_original_and_ordered(self):
        corner_colors = []
        band_colors = []
        image_truth = {image["path"]: image for image in self.expected["images"]}
        for path in ["tables/a.png", "tables/b1.jpg", "tables/b2.jpg", "tables/c.png"]:
            truth = image_truth[path]
            data = (FIXTURE_DIR / path).read_bytes()
            if truth["format"] == "png":
                decoded = decode_png(data)
                self.assertEqual(decoded["chunks"], [b"IHDR", b"IDAT", b"IEND"])
                self.assertEqual((decoded["width"], decoded["height"]), (truth["width"], truth["height"]))
                self.assertEqual(decoded["bit_depth"], 8)
                self.assertEqual(decoded["color_type"], 2)
                self.assertNotIn(b"iCCP", data)
                self.assertNotIn(b"acTL", data)
                pixel = lambda x, y, decoded=decoded: png_pixel(decoded, x, y)
            else:
                decoded = decode_flat_jpeg(data)
                self.assertTrue(decoded["baseline"])
                self.assertFalse(decoded["icc"])
                self.assertEqual(decoded["sampling"], "4:4:4")
                self.assertEqual((decoded["width"], decoded["height"]), (truth["width"], truth["height"]))
                self.assertEqual(decoded["bit_depth"], 8)
                self.assertEqual(decoded["components"], 3)
                self.assertNotIn(b"ICC_PROFILE", data)
                pixel = decoded["pixel"]
            for sample_name, sample in truth["pixels"].items():
                x, y = sample["at"]
                self.assertEqual(list(pixel(x, y)), sample["rgb"], f"{path} {sample_name}")
            corner_colors.append(tuple(truth["pixels"]["corner"]["rgb"]))
            band_colors.append(tuple(truth["pixels"]["band"]["rgb"]))
            # The colored band and corner mark must be uniform and cover the whole image otherwise.
            background = tuple(truth["pixels"]["background"]["rgb"])
            colors = {
                pixel(x, y)
                for y in range(truth["height"])
                for x in range(truth["width"])
            }
            self.assertEqual(
                colors,
                {
                    tuple(truth["pixels"]["corner"]["rgb"]),
                    tuple(truth["pixels"]["band"]["rgb"]),
                    background,
                },
                path,
            )

        self.assertEqual(len(set(corner_colors)), 4)
        self.assertEqual(len(set(band_colors)), 4)
        group_024 = next(group for group in self.expected["groups"] if group["key"] == "024")
        self.assertEqual([part["path"] for part in group_024["parts"]], ["tables/b1.jpg", "tables/b2.jpg"])
        b1 = image_truth["tables/b1.jpg"]
        b2 = image_truth["tables/b2.jpg"]
        self.assertEqual((b1["width"], b1["height"]), (128, 80))
        self.assertEqual((b2["width"], b2["height"]), (128, 96))
        self.assertNotEqual(b1["pixels"]["corner"]["rgb"], b2["pixels"]["corner"]["rgb"])
        self.assertNotEqual(b1["pixels"]["band"]["rgb"], b2["pixels"]["band"]["rgb"])
        self.assertNotEqual(b1["pixels"]["band"]["at"], b2["pixels"]["band"]["at"])
        # Order assertion: the first part has the orange corner and dark red band;
        # the second part has the purple corner and teal band.
        self.assertEqual(b1["pixels"]["corner"]["rgb"], [242, 153, 0])
        self.assertEqual(b1["pixels"]["band"]["rgb"], [179, 38, 29])
        self.assertEqual(b2["pixels"]["corner"]["rgb"], [122, 31, 162])
        self.assertEqual(b2["pixels"]["band"]["rgb"], [0, 121, 106])

    def test_missing_and_corrupted_continuation_parts_are_temporary(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            copy = Path(temp_dir) / "chapter-html"
            shutil.copytree(FIXTURE_DIR, copy)
            (copy / "tables/b2.jpg").unlink()
            referenced = [
                part["path"]
                for group in self.expected["groups"]
                for part in group["parts"]
            ]
            missing = [path for path in referenced if not (copy / path).is_file()]
            self.assertEqual(missing, ["tables/b2.jpg"])
            owner = next(
                (group["key"], part["part"])
                for group in self.expected["groups"]
                for part in group["parts"]
                if part["path"] == "tables/b2.jpg"
            )
            self.assertEqual(owner, ("024", 2))
            self.assertEqual(len(parse_fragment((copy / "chapter.html").read_text("utf-8")).elements()), 7)
            # Corrupted resource: truncate a PNG to its signature and ensure it is rejected.
            original = (copy / "tables/a.png").read_bytes()
            corrupted = copy / "tables/a.png"
            corrupted.write_bytes(original[:8])
            with self.assertRaises(AssertionError):
                decode_png(corrupted.read_bytes())

    def test_three_end_layout_expectations_match_the_shared_truth(self):
        three_end = self.expected["three_end_expectations"]
        levels = sorted({item["level"] for item in self.expected["outline"]})
        anchors = len(self.expected["outline"]) + sum(
            len(section["blocks"]) for section in self.expected["outline"]
        )
        self.assertEqual(levels, [1, 2, 3])
        self.assertEqual(anchors, 39)
        for end in ("html", "epub"):
            self.assertEqual(three_end[end]["outline_levels"], levels)
            self.assertEqual(three_end[end]["anchors"], anchors)
            self.assertEqual(three_end[end]["captions"], len(self.expected["groups"]))
            self.assertEqual(
                three_end[end]["parts_with_alternative_name"],
                sum(group["part_count"] for group in self.expected["groups"]),
            )
            self.assertEqual(
                three_end[end]["ordered_group_paths"],
                [part["path"] for group in self.expected["groups"] for part in group["parts"]],
            )
        paper = three_end["paper"]
        self.assertTrue(paper["caption_and_first_part_same_column"])
        self.assertTrue(paper["later_parts_may_break_to_next_column_or_page"])
        self.assertTrue(paper["image_scale_proportional_without_crop"])
        self.assertEqual(
            paper["group_parts_in_order"],
            [group["part_count"] for group in self.expected["groups"]],
        )
        self.assertEqual(
            paper["groups_keeping_caption_with_first_part"],
            [group["key"] for group in self.expected["groups"]],
        )
        self.assertEqual(paper["groups_allowing_breaks_after_part"], {"024": [1]})


def decode_compat_content(raw_value):
    text = raw_value.decode("utf-8")
    output = []
    index = 0
    while index < len(text):
        ch = text[index]
        if ch == "\\":
            if index + 1 >= len(text):
                raise ValueError("truncated escape")
            following = text[index + 1]
            if following == '"':
                output.append('"')
            elif following == "n":
                output.append("\n")
            elif following == "\\":
                output.append("\\")
            else:
                raise ValueError(f"unsupported escape \\{following}")
            index += 2
        elif ch == "\r":
            if index + 1 < len(text) and text[index + 1] == "\n":
                output.append("\n")
                index += 2
            else:
                raise ValueError("bare CR inside content is not allowed")
        elif ch == "\n":
            output.append("\n")
            index += 1
        elif ord(ch) < 0x20:
            raise ValueError(f"raw control character U+{ord(ch):04X}")
        elif ch == '"':
            raise ValueError("unescaped quote inside content")
        else:
            output.append(ch)
            index += 1
    return "".join(output)


def decode_compat_to_strict_raw(raw_value):
    text = raw_value.decode("utf-8")
    output = []
    index = 0
    while index < len(text):
        ch = text[index]
        if ch == "\\":
            output.append(text[index : index + 2])
            index += 2
        elif ch == "\r":
            if index + 1 < len(text) and text[index + 1] == "\n":
                output.append("\\n")
                index += 2
            else:
                raise ValueError("bare CR inside content is not allowed")
        elif ch == "\n":
            output.append("\\n")
            index += 1
        else:
            output.append(ch)
            index += 1
    return "".join(output).encode("utf-8")


class NewlineRuleError(ValueError):
    def __init__(self, message, offset):
        super().__init__(message)
        self.offset = offset


def validate_compat_newlines(data, content_start):
    """Allow raw LF/CRLF only inside the Content string value."""
    if not (0 < content_start <= len(data)) or data[content_start - 1] != 0x22:
        raise ValueError("content_start must point just after the opening quote")
    position = 0
    in_string = False
    string_start = None
    while position < len(data):
        byte = data[position]
        if in_string:
            if byte == 0x5C:
                position += 2
                continue
            if byte == 0x22:
                in_string = False
                string_start = None
                position += 1
                continue
            if byte < 0x20:
                is_content = string_start == content_start - 1
                if is_content and byte == 0x0A:
                    position += 1
                    continue
                if (
                    is_content
                    and byte == 0x0D
                    and position + 1 < len(data)
                    and data[position + 1] == 0x0A
                ):
                    position += 2
                    continue
                if not is_content:
                    raise NewlineRuleError(
                        f"raw newline outside Content at offset {position}", position
                    )
                raise NewlineRuleError(
                    f"raw control character inside Content at offset {position}", position
                )
            position += 1
        else:
            if byte == 0x22:
                in_string = True
                string_start = position
                position += 1
                continue
            if byte < 0x20 and byte not in (0x09, 0x0A, 0x0D):
                raise NewlineRuleError(
                    f"raw control character outside strings at offset {position}", position
                )
            position += 1
    if in_string:
        raise NewlineRuleError("unterminated string", len(data))
    return True


if __name__ == "__main__":
    unittest.main()