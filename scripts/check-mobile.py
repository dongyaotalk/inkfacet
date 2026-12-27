#!/usr/bin/env python3
"""Validate responsive Chinese math HTML editions in real Chromium and WebKit.

This is an optional, reproducible browser-validation entry point. It is not
used by ``scripts/check.sh`` and it does not add any browser tooling to the
production Cargo dependencies. Playwright is expected to live in an isolated
development environment (for example a throw-away virtualenv), not in the
repository's build graph.

The script exports the public chord-note and bridge fixtures through the real
``inkfacet edition`` CLI into a temporary directory, serves those files from a
localhost-only HTTP server, blocks every non-local request, and then measures
the emitted HTML in actual Chromium and WebKit engines.

Typical isolated setup::

    python3 -m venv target/mobile-venv
    target/mobile-venv/bin/python -m pip install playwright
    target/mobile-venv/bin/playwright install chromium webkit
    CARGO_BUILD_JOBS=1 cargo build --locked -p inkfacet-cli
    target/mobile-venv/bin/python scripts/check-mobile.py

Alternatively activate the virtualenv and run ``python3 scripts/check-mobile.py``.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[1]
CHORD_MD = Path("examples/edition/chord-note.md")
BRIDGE_MD = Path("examples/edition/bridge.md")
FONT_DIR = Path("examples/chapter")
BODY_FONT = "InkFacet Chapter"
CHORD_TITLES = ["第一节 弦的中点", "第二节 求弦长"]
BRIDGE_TITLES = [
    "一 · 留下可以复查的记号",
    "二 · 把看不见的圆心放回图中",
    "三 · 在木板上交叉检验",
    "四 · 弦取得太短会怎样",
    "五 · 让每个读数都有位置",
    "六 · 把结论交给下一组",
]
LONG_TITLES = ["一 · 留下可以复查的记号"]
LONG_SOURCE = """## 一 · 留下可以复查的记号 {#sec-long}

$$ a + b + c + d + e + f + g + h + i + j + k + l + m + n + o + p + q + r + s + t + u + v + w + x + y + z + A + B + C + D + E + F $$ {#eq-long alt="r 等于半弦平方加弓高平方除以两倍弓高，也等于弦长平方除以八倍弓高加半弓高。"}
"""
REPEATED_QUOTE = "先求半弦长，再求弦长。"
UNICODE_PROBE_TEXT = "中文\U0001F600e\u0301重复句：先求半弦长，再求弦长。"

BASE_WIDTHS = [320, 375, 390, 430]
BASE_SCALES = [1.0, 1.5, 2.0]
DESKTOP = (1280, 900)
NOFONT_WIDTHS = [320, 390]
NOFONT_SCALE = 2.0
LONG_WIDTHS = [320, 1280]
LONG_SCALE = 2.0
SOURCE_FILES = {
    "chord-note": CHORD_MD,
    "bridge": BRIDGE_MD,
}


def fmt_scale(scale: float) -> str:
    return f"{scale:g}" if scale != int(scale) else str(int(scale))


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def read_fixture_ids(markdown: Path) -> tuple[list[str], list[str]]:
    text = markdown.read_text(encoding="utf-8")
    content_ids = re.findall(r"\{#([A-Za-z0-9-]+)", text)
    titles = re.findall(r"^## (.+?) \{#", text, flags=re.MULTILINE)
    return content_ids, titles


def expected_fixture_meta() -> dict[str, dict[str, Any]]:
    meta: dict[str, dict[str, Any]] = {}
    for kind, relative in SOURCE_FILES.items():
        content_ids, titles = read_fixture_ids(REPO_ROOT / relative)
        expected_titles = CHORD_TITLES if kind == "chord-note" else BRIDGE_TITLES
        if titles != expected_titles:
            raise SystemExit(
                f"fixture title mismatch for {relative}: {titles!r} != {expected_titles!r}"
            )
        heading_ids = [f"_if_heading_{section_id}" for section_id in content_ids if section_id.startswith("sec-")]
        meta[kind] = {
            "titles": titles,
            "sections": len(titles),
            "content_ids": content_ids,
            "unique_ids": len(set(content_ids + heading_ids)),
            "images": 1 if kind == "chord-note" else 0,
            "inline_math": 0 if kind == "chord-note" else 18,
            "block_math": 1 if kind == "chord-note" else 5,
            "formulas": 1 if kind == "chord-note" else 5,
            "formula_alts": 1 if kind == "chord-note" else 5,
            "notes": 1 if kind == "chord-note" else 0,
            "links": 2 if kind == "chord-note" else 0,
            "heading_ids": heading_ids,
        }
    long_ids = ["sec-long", "eq-long"]
    meta["long-formula"] = {
        "titles": LONG_TITLES,
        "sections": 1,
        "content_ids": long_ids,
        "unique_ids": 3,
        "images": 0,
        "inline_math": 0,
        "block_math": 1,
        "formulas": 1,
        "formula_alts": 1,
        "notes": 0,
        "links": 0,
        "heading_ids": ["_if_heading_sec-long"],
    }
    return meta


def unicode_probe_config() -> dict[str, Any]:
    text = UNICODE_PROBE_TEXT
    cases: list[dict[str, Any]] = []
    for key, substring in [
        ("chinese", "中文"),
        ("supplementary", "\U0001F600"),
        ("combining", "e\u0301"),
        ("repeated_sentence", REPEATED_QUOTE),
        ("mixed_prefix", "中文\U0001F600e\u0301重复句"),
    ]:
        start = text.index(substring)
        end = start + len(substring)
        prefix = text[:start]
        through = text[:end]
        cases.append(
            {
                "key": key,
                "substring": substring,
                "start_utf8": len(prefix.encode("utf-8")),
                "end_utf8": len(through.encode("utf-8")),
                "start_utf16": len(prefix.encode("utf-16-le")) // 2,
                "end_utf16": len(through.encode("utf-16-le")) // 2,
            }
        )
    return {
        "text": text,
        "total_utf8": len(text.encode("utf-8")),
        "total_utf16": len(text.encode("utf-16-le")) // 2,
        "cases": cases,
    }


def local_font_probe(names: list[str]) -> dict[str, Any]:
    """Query CoreText directly so a missing CSS font is not mistaken for coverage."""
    result: dict[str, Any] = {"method": "unavailable", "families": {}}
    if sys.platform != "darwin":
        fc_list = shutil.which("fc-list")
        if fc_list:
            try:
                out = subprocess.run(
                    [fc_list, ":", "family"],
                    capture_output=True,
                    text=True,
                    timeout=20,
                    check=False,
                ).stdout
                families = set()
                for line in out.splitlines():
                    families.update(part.strip() for part in line.split(",") if part.strip())
                result = {
                    "method": "fc-list",
                    "families": {name: name in families for name in names},
                }
            except Exception as exc:  # pragma: no cover - platform fallback
                result["error"] = str(exc)
        return result

    try:
        import ctypes

        cf = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
        ct = ctypes.CDLL("/System/Library/Frameworks/CoreText.framework/CoreText")
        cf.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
        cf.CFStringCreateWithCString.restype = ctypes.c_void_p
        cf.CFStringGetCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_long, ctypes.c_uint32]
        cf.CFStringGetCString.restype = ctypes.c_bool
        cf.CFRelease.argtypes = [ctypes.c_void_p]
        ct.CTFontCreateWithName.argtypes = [ctypes.c_void_p, ctypes.c_double, ctypes.c_void_p]
        ct.CTFontCreateWithName.restype = ctypes.c_void_p
        ct.CTFontCopyFamilyName.argtypes = [ctypes.c_void_p]
        ct.CTFontCopyFamilyName.restype = ctypes.c_void_p
        utf8_encoding = 0x08000100

        def family_for(name: str) -> str | None:
            requested = cf.CFStringCreateWithCString(None, name.encode("utf-8"), utf8_encoding)
            if not requested:
                return None
            font = ct.CTFontCreateWithName(requested, 16.0, None)
            copied = ct.CTFontCopyFamilyName(font) if font else None
            actual = None
            if copied:
                buffer = ctypes.create_string_buffer(512)
                if cf.CFStringGetCString(copied, buffer, len(buffer), utf8_encoding):
                    actual = buffer.value.decode("utf-8", errors="replace")
            for ref in (requested, font, copied):
                if ref:
                    cf.CFRelease(ref)
            return actual

        families = {}
        for name in names:
            actual = family_for(name)
            families[name] = actual is not None and actual.casefold() == name.casefold()
        result = {"method": "CoreText", "families": families}
    except Exception as exc:  # pragma: no cover - platform fallback
        result["error"] = str(exc)
    return result


def run_cli(cli: Path, args: list[str], repo: Path, timeout: int = 180) -> subprocess.CompletedProcess[str]:
    command = [str(cli), *args]
    try:
        completed = subprocess.run(
            command,
            cwd=str(repo),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(f"CLI timed out after {timeout}s: {' '.join(command)}") from exc
    if completed.returncode != 0:
        raise RuntimeError(
            f"CLI failed ({completed.returncode}): {' '.join(command)}\n"
            f"stdout:\n{completed.stdout}\nstderr:\n{completed.stderr}"
        )
    return completed


def export_single(
    cli: Path,
    repo: Path,
    input_path: Path,
    html_path: Path,
    png_path: Path,
    scale: float,
    *,
    custom_font: bool = True,
) -> None:
    html_path.parent.mkdir(parents=True, exist_ok=True)
    png_path.parent.mkdir(parents=True, exist_ok=True)
    args = [
        "edition",
        str(input_path),
        "--html",
        str(html_path),
        "--png",
        str(png_path),
        "--columns",
        "2",
        "--web-scale",
        fmt_scale(scale),
    ]
    if custom_font:
        args += ["--font-dir", str(FONT_DIR), "--body-font", BODY_FONT]
    run_cli(cli, args, repo)
    if not html_path.is_file() or html_path.stat().st_size == 0:
        raise RuntimeError(f"CLI did not produce HTML: {html_path}")


def validate_generated_html(
    html_path: Path,
    meta: dict[str, Any],
    scale: float,
    *,
    font_mode: str,
    expect_custom_font: bool,
) -> dict[str, Any]:
    text = html_path.read_text(encoding="utf-8")
    errors: list[str] = []

    def require(condition: bool, message: str) -> None:
        if not condition:
            errors.append(message)

    require(text.startswith("<!doctype html>\n<html lang=\"zh-CN\">"), "missing HTML doctype/lang")
    require("http://" not in text and "https://" not in text, "external URL found in HTML")
    require("<script" not in text.lower(), "unexpected script element in HTML")
    require("@font-face" not in text, "unexpected bundled @font-face in HTML")
    require(
        '<meta name="viewport" content="width=device-width, initial-scale=1">' in text,
        "missing viewport meta",
    )
    require(
        ".formula { box-sizing: border-box; max-width: 100%; overflow-x: auto; overscroll-behavior-x: contain;"
        in text,
        "missing formula overflow guard",
    )
    require(
        ".formula math { display: block; width: max-content; min-width: 100%; max-width: none;"
        in text,
        "missing formula max-content sizing",
    )
    for forbidden in ("overflow: hidden", "overflow-x: hidden", "overflow: clip", "text-overflow:", "transform: scale", "zoom:"):
        require(forbidden not in text, f"forbidden CSS found: {forbidden}")
    body_pt = fmt_scale(12 * scale)
    heading_pt = fmt_scale(20 * scale)
    note_pt = fmt_scale(10 * scale)
    require(f"font-size: {body_pt}pt;" in text, f"missing body font-size {body_pt}pt")
    require(f"font-size: {heading_pt}pt;" in text, f"missing heading font-size {heading_pt}pt")
    require(f"font-size: {note_pt}pt;" in text, f"missing note font-size {note_pt}pt")
    if expect_custom_font:
        require(f'font-family: "{BODY_FONT}", serif' in text, "missing custom-font family stack")
    else:
        require(BODY_FONT not in text, "no-font control still names InkFacet Chapter")

    require(text.count("<section ") == meta["sections"], "section count mismatch")
    require(text.count("<details ") == meta["notes"], "details count mismatch")
    require(text.count("<img ") == meta["images"], "image count mismatch")
    require(text.count("<math display=\"inline\"") == meta["inline_math"], "inline math count mismatch")
    require(text.count("<math display=\"block\"") == meta["block_math"], "block math count mismatch")
    require(text.count('class="formula"') == meta["formulas"], "formula count mismatch")
    require(text.count('<span class="formula-alt">') == meta["formula_alts"], "formula alt count mismatch")
    require(text.count("<a ") == meta["links"], "link count mismatch")
    if meta["links"]:
        require(text.count('tabindex="0"') >= meta["links"] + meta["formulas"], "missing tabindex on links/formulas")

    ids = re.findall(r'\sid="([^"]+)"', text)
    expected_ids = set(meta["content_ids"] + meta["heading_ids"])
    require(len(ids) == len(set(ids)), "duplicate element IDs in emitted HTML")
    require(len(ids) == meta["unique_ids"], f"unexpected ID count {len(ids)} != {meta['unique_ids']}")
    require(set(ids) == expected_ids, "emitted ID set differs from fixture IDs")
    content_ids = re.findall(r'data-content-id="([^"]+)"', text)
    require(content_ids == meta["content_ids"], "content ID order/set mismatch")

    h2_titles = re.findall(r"<h2[^>]*>([^<]*)</h2>", text)
    require(h2_titles == meta["titles"], f"heading titles differ: {h2_titles!r}")
    for section_id in [item for item in meta["content_ids"] if item.startswith("sec-")]:
        require(
            f'aria-labelledby="_if_heading_{section_id}"' in text,
            f"section {section_id} missing aria-labelledby",
        )
        require(
            f'<h2 id="_if_heading_{section_id}">' in text,
            f"section {section_id} missing heading id",
        )
    if meta["images"]:
        require('src="data:image/png;base64,' in text, "chord image is not embedded")
    if not errors:
        return {"ok": True, "bytes": len(text.encode("utf-8")), "sha256": sha256_bytes(text.encode("utf-8"))}
    raise RuntimeError(f"generated HTML validation failed for {html_path.name}:\n  - " + "\n  - ".join(errors))


class QuietHandler(SimpleHTTPRequestHandler):
    def log_message(self, format: str, *args: Any) -> None:  # noqa: A002 - stdlib signature
        return


def start_local_server(root: Path) -> tuple[ThreadingHTTPServer, str]:
    handler = partial(QuietHandler, directory=str(root))
    server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, f"http://127.0.0.1:{server.server_address[1]}"


PAGE_CHECK_JS = r"""
async (cfg) => {
  const checks = [];
  const metrics = {};
  const check = (name, ok, detail) => checks.push({name, ok: !!ok, detail: detail === undefined ? null : detail});
  const near = (a, b, tol = 0.75) => Math.abs(a - b) <= tol;
  const round = (value, places = 2) => {
    const factor = Math.pow(10, places);
    return Math.round(value * factor) / factor;
  };

  await Promise.resolve(document.fonts.ready);
  const images = [...document.images];
  for (const img of images) {
    try {
      if (typeof img.decode === "function") {
        await img.decode();
      }
    } catch (error) {
      img.__decodeError = String(error);
    }
  }

  const de = document.documentElement;
  const body = document.body;
  const main = document.querySelector("main");
  const allIdElements = [...document.querySelectorAll("[id]")];
  const allIds = allIdElements.map((el) => el.id);
  const duplicateIds = [...new Set(allIds.filter((id, index) => allIds.indexOf(id) !== index))];
  const contentElements = [...document.querySelectorAll("[data-content-id]")];
  const contentIds = contentElements.map((el) => el.getAttribute("data-content-id"));
  const missingContent = cfg.content_ids.filter((id) => !contentIds.includes(id));
  const extraContent = contentIds.filter((id) => !cfg.content_ids.includes(id));
  const contentMismatch = contentElements.filter((el) => el.id !== el.getAttribute("data-content-id")).map((el) => el.id);
  check("structure.unique_ids", duplicateIds.length === 0 && allIds.length === cfg.unique_ids, {
    id_count: allIds.length,
    expected: cfg.unique_ids,
    duplicates: duplicateIds,
  });
  check("structure.content_ids", missingContent.length === 0 && extraContent.length === 0 && contentIds.length === cfg.content_ids.length && contentMismatch.length === 0, {
    count: contentIds.length,
    expected: cfg.content_ids.length,
    missing: missingContent,
    extra: extraContent,
    mismatch: contentMismatch,
  });

  const sections = [...document.querySelectorAll("section")];
  const headings = [...document.querySelectorAll("h2")];
  const titles = headings.map((heading) => heading.textContent);
  const ariaOk = sections.length === cfg.sections && sections.every((section) => {
    const labelledBy = section.getAttribute("aria-labelledby");
    const heading = labelledBy ? document.getElementById(labelledBy) : null;
    return !!heading && heading.tagName === "H2" && heading.textContent.trim().length > 0
      && !!section.id && document.getElementById(section.id) === section && heading.closest("section") === section;
  });
  check("structure.headings", sections.length === cfg.sections && JSON.stringify(titles) === JSON.stringify(cfg.titles) && ariaOk, {
    section_count: sections.length,
    titles,
    aria_labelledby_ok: ariaOk,
  });

  const links = [...document.querySelectorAll("a")];
  const badLinks = links.filter((link) => {
    const href = link.getAttribute("href") || "";
    if (!href.startsWith("#")) return true;
    let target = href.slice(1);
    try { target = decodeURIComponent(target); } catch (_) { return true; }
    return !document.getElementById(target);
  });
  check("structure.links", links.length === cfg.links && badLinks.length === 0, {
    count: links.length,
    expected: cfg.links,
    bad: badLinks.map((link) => link.getAttribute("href")),
  });

  const detailsElements = [...document.querySelectorAll("details")];
  check("structure.notes", detailsElements.length === cfg.notes, { count: detailsElements.length, expected: cfg.notes });

  const blockMaths = [...document.querySelectorAll('math[display="block"]')];
  const inlineMaths = [...document.querySelectorAll('math[display="inline"]')];
  const formulas = [...document.querySelectorAll(".formula")];
  const formulaAlts = [...document.querySelectorAll(".formula-alt")];
  check("structure.math_counts", inlineMaths.length === cfg.inline_math && blockMaths.length === cfg.block_math && formulas.length === cfg.formulas && formulaAlts.length === cfg.formula_alts, {
    inline: inlineMaths.length,
    block: blockMaths.length,
    formulas: formulas.length,
    formula_alts: formulaAlts.length,
    expected: { inline: cfg.inline_math, block: cfg.block_math, formulas: cfg.formulas, formula_alts: cfg.formula_alts },
  });

  const imageDetails = [];
  let imagesOk = images.length === cfg.images;
  for (const img of images) {
    const rect = img.getBoundingClientRect();
    const ok = !img.__decodeError && img.complete && img.naturalWidth > 0 && img.naturalHeight > 0
      && rect.width > 0 && rect.height > 0 && rect.left >= -1 && rect.right <= innerWidth + 1
      && (img.getAttribute("src") || "").startsWith("data:image/png;base64,")
      && !!img.getAttribute("alt");
    if (!ok) imagesOk = false;
    imageDetails.push({
      natural_width: img.naturalWidth,
      natural_height: img.naturalHeight,
      rendered_width: round(rect.width),
      rendered_height: round(rect.height),
      decode_error: img.__decodeError || null,
      alt: img.getAttribute("alt"),
    });
  }
  if (images.length === 1) {
    const figcap = document.querySelector("figcaption");
    if (!figcap || figcap.textContent !== images[0].getAttribute("alt")
      || images[0].naturalWidth !== 12 || images[0].naturalHeight !== 12) {
      imagesOk = false;
    }
  }
  check("images.decode_and_layout", imagesOk, { expected: cfg.images, images: imageDetails });

  const bodyStyle = getComputedStyle(body);
  const headingStyle = headings.length ? getComputedStyle(headings[0]) : null;
  const styleText = [...document.querySelectorAll("style")].map((style) => style.textContent).join("\n");
  const normalizedBodyFamily = bodyStyle.fontFamily.replace(/["']/g, "").trim();
  const normalizedHeadingFamily = headingStyle ? headingStyle.fontFamily.replace(/["']/g, "").trim() : "";
  const hasCustomFamily = (family) => family.split(",").map((item) => item.trim()).includes("InkFacet Chapter")
    && family.toLowerCase().includes("serif");
  const fontModeOk = cfg.font_mode === "custom-name"
    ? hasCustomFamily(normalizedBodyFamily) && !!headingStyle && hasCustomFamily(normalizedHeadingFamily)
    : normalizedBodyFamily === "serif" && !styleText.includes("InkFacet Chapter");
  const noteElements = [...document.querySelectorAll(".note summary, figcaption, .formula-alt")];
  const noteSizes = noteElements.map((el) => parseFloat(getComputedStyle(el).fontSize));
  const sizeOk = near(parseFloat(bodyStyle.fontSize), cfg.body_px)
    && (!headingStyle || near(parseFloat(headingStyle.fontSize), cfg.heading_px))
    && (noteSizes.length === 0 || noteSizes.every((size) => near(size, cfg.note_px)));
  check("fonts.computed_sizes_and_family", fontModeOk && sizeOk, {
    font_mode: cfg.font_mode,
    body_family: bodyStyle.fontFamily,
    heading_family: headingStyle ? headingStyle.fontFamily : null,
    body_px: parseFloat(bodyStyle.fontSize),
    heading_px: headingStyle ? parseFloat(headingStyle.fontSize) : null,
    note_px: noteSizes,
    expected: { body: cfg.body_px, heading: cfg.heading_px, note: cfg.note_px },
    font_mode_ok: fontModeOk,
    size_ok: sizeOk,
  });

  function textSignature(fontSpec, text, width = 160, height = 48) {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    ctx.clearRect(0, 0, width, height);
    ctx.font = fontSpec;
    ctx.fillStyle = "#000";
    ctx.textBaseline = "alphabetic";
    ctx.fillText(text, 4, 34);
    const data = ctx.getImageData(0, 0, width, height).data;
    let ink = 0;
    let hash = 2166136261;
    for (let i = 0; i < data.length; i += 4) {
      if (data[i + 3] > 0) ink += 1;
      hash ^= data[i];
      hash = Math.imul(hash, 16777619);
      hash ^= data[i + 3];
      hash = Math.imul(hash, 16777619);
    }
    return { ink, hash: hash >>> 0 };
  }
  function glyphSignature(fontSpec, character) {
    return textSignature(fontSpec, character, 40, 48);
  }

  const sampleText = "中文字符 InkFacet 0123";
  const customAsSerif = textSignature(`32px "InkFacet Chapter", serif`, sampleText);
  const plainSerif = textSignature("32px serif", sampleText);
  const customAsMono = textSignature(`32px "InkFacet Chapter", monospace`, "InkFacet Chapter 0123");
  const plainMono = textSignature("32px monospace", "InkFacet Chapter 0123");
  const namedFontAbsent = cfg.font_mode === "custom-name"
    ? (customAsSerif.hash === plainSerif.hash && customAsMono.hash === plainMono.hash && plainSerif.ink > 0)
    : true;
  const fontCheckApi = document.fonts.check('16px "InkFacet Chapter"', "汉字");
  check("fonts.named_font_fallback_is_real", namedFontAbsent, {
    font_mode: cfg.font_mode,
    named_font_absent: namedFontAbsent,
    document_fonts_check_api: fontCheckApi,
    custom_serif_signature: customAsSerif,
    plain_serif_signature: plainSerif,
  });

  const visibleChars = new Set();
  function collectText(node) {
    if (node.nodeType === Node.TEXT_NODE) {
      for (const ch of node.data) {
        if (!/\s/.test(ch)) visibleChars.add(ch);
      }
      return;
    }
    if (node.nodeType === Node.ELEMENT_NODE) {
      if (["math", "script", "style"].includes(node.localName)) return;
      for (const child of node.childNodes) collectText(child);
    }
  }
  for (const root of document.querySelectorAll("main")) collectText(root);
  const bodyFontSpec = `32px ${bodyStyle.fontFamily}`;
  const bodySentinel = glyphSignature(bodyFontSpec, "\u{10FFFF}");
  const missingGlyphs = [];
  for (const ch of visibleChars) {
    const signature = glyphSignature(bodyFontSpec, ch);
    if (signature.ink === 0 || (signature.hash === bodySentinel.hash && signature.ink === bodySentinel.ink)) {
      missingGlyphs.push(ch);
    }
  }
  const formulaChars = new Set();
  for (const formula of formulas) {
    for (const leaf of formula.querySelectorAll("mi, mn, mo, ms, mtext")) {
      for (const ch of leaf.textContent) {
        if (!/\s/.test(ch)) formulaChars.add(ch);
      }
    }
  }
  let mathMissingGlyphs = [];
  let mathTested = 0;
  if (blockMaths.length) {
    const mathFontSpec = `32px ${getComputedStyle(blockMaths[0]).fontFamily}`;
    const mathSentinel = glyphSignature(mathFontSpec, "\u{10FFFF}");
    for (const ch of formulaChars) {
      mathTested += 1;
      const signature = glyphSignature(mathFontSpec, ch);
      if (signature.ink === 0 || (signature.hash === mathSentinel.hash && signature.ink === mathSentinel.ink)) {
        mathMissingGlyphs.push(ch);
      }
    }
  }
  check("fonts.glyph_coverage_no_tofu", missingGlyphs.length === 0 && mathMissingGlyphs.length === 0 && visibleChars.size >= 20, {
    body_characters_tested: visibleChars.size,
    body_missing: missingGlyphs,
    math_characters_tested: mathTested,
    math_missing: mathMissingGlyphs,
    body_font_spec: bodyFontSpec,
    sentinel: bodySentinel,
  });

  const viewportMeta = document.querySelector('meta[name="viewport"]');
  const viewportOk = !!viewportMeta && viewportMeta.content.includes("width=device-width")
    && innerWidth === cfg.width && near(window.devicePixelRatio, cfg.dpr, 0.01);
  check("layout.viewport", viewportOk, {
    inner_width: innerWidth,
    inner_height: innerHeight,
    device_pixel_ratio: window.devicePixelRatio,
    viewport_meta: viewportMeta ? viewportMeta.content : null,
  });

  check("layout.document_overflow", de.scrollWidth <= de.clientWidth + 1 && de.scrollWidth <= innerWidth + 1 && body.scrollWidth <= de.clientWidth + 1 && main.scrollWidth <= main.clientWidth + 1, {
    inner_width: innerWidth,
    client_width: de.clientWidth,
    scroll_width: de.scrollWidth,
    body_scroll_width: body.scrollWidth,
    main_scroll_width: main.scrollWidth,
    main_client_width: main.clientWidth,
  });
  const outOfView = [];
  for (const el of document.querySelectorAll("body *")) {
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) continue;
    if (el.closest(".formula")) continue;
    if (rect.right > innerWidth + 1 || rect.left < -1) {
      outOfView.push({
        tag: el.tagName,
        id: el.id || null,
        left: round(rect.left),
        right: round(rect.right),
        width: round(rect.width),
      });
    }
  }
  const badFormulaBoxes = formulas.filter((formula) => {
    const rect = formula.getBoundingClientRect();
    return rect.left < -1 || rect.right > innerWidth + 1;
  }).map((formula) => formula.id);
  check("layout.no_uncontained_horizontal_overflow", outOfView.length === 0 && badFormulaBoxes.length === 0, {
    uncontained: outOfView.slice(0, 8),
    formula_boxes: badFormulaBoxes,
  });

  let clippingCss = false;
  for (const el of document.querySelectorAll("html, body, main, section, figure.formula, p, h2")) {
    const style = getComputedStyle(el);
    if (["hidden", "clip"].includes(style.overflowX) || ["hidden", "clip"].includes(style.overflowY)) {
      clippingCss = true;
    }
  }
  const shrunk = [body, main, ...formulas, ...blockMaths].some((el) => {
    const style = getComputedStyle(el);
    const transform = style.transform;
    const zoom = style.zoom;
    return (transform && transform !== "none") || (zoom && zoom !== "1" && zoom !== "normal");
  });
  const styleForbidden = /overflow(?:-x)?\s*:\s*(?:hidden|clip)/i.test(styleText)
    || /text-overflow\s*:/i.test(styleText) || /(?:transform\s*:\s*scale|zoom\s*:)/i.test(styleText);
  check("layout.no_clipping_or_type_shrinking", !clippingCss && !shrunk && !styleForbidden, {
    clipping_css: clippingCss,
    transform_or_zoom: shrunk,
    forbidden_style_text: styleForbidden,
  });

  const formulaDetails = [];
  const formulaFailures = [];
  for (const formula of formulas) {
    const style = getComputedStyle(formula);
    const rect = formula.getBoundingClientRect();
    const math = formula.querySelector('math[display="block"]');
    const alt = formula.querySelector(".formula-alt");
    const item = {
      id: formula.id || null,
      client_width: formula.clientWidth,
      scroll_width: formula.scrollWidth,
      overflow_x: style.overflowX,
    };
    const failures = [];
    const fail = (message) => failures.push(message);
    if (!["auto", "scroll"].includes(style.overflowX)) fail("overflow-x is not local scrolling");
    if (["hidden", "clip"].includes(style.overflowY)) fail("overflow-y clips content");
    if (rect.left < -1 || rect.right > innerWidth + 1) fail("formula box leaves viewport");
    if (!math || !alt) {
      fail("missing block math or visible alt");
    } else {
      const mathStyle = getComputedStyle(math);
      if (!near(parseFloat(mathStyle.fontSize), cfg.body_px)) fail("formula font-size changed");
      if (mathStyle.transform && mathStyle.transform !== "none") fail("formula transform applied");
      if (!math.getAttribute("aria-label")) fail("missing visible formula aria-label");
      if (alt.textContent !== math.getAttribute("aria-label")) fail("formula alt text mismatch");
      if (!(alt.offsetWidth > 0 && alt.offsetHeight > 0)) fail("formula alt hidden");
      const leaves = [...math.querySelectorAll("mi, mn, mo, ms, mtext")].filter((el) => el.textContent.trim().length > 0);
      if (!leaves.length) {
        fail("formula has no MathML leaves");
      } else {
        formula.scrollLeft = 0;
        const firstRect = leaves[0].getBoundingClientRect();
        const firstVisible = firstRect.width > 0 && firstRect.height > 0
          && firstRect.left >= rect.left - 1 && firstRect.right <= rect.right + 1
          && firstRect.top >= rect.top - 2 && firstRect.bottom <= rect.bottom + 2;
        formula.scrollLeft = formula.scrollWidth;
        const reachedScrollLeft = formula.scrollLeft;
        const maxScroll = Math.max(0, formula.scrollWidth - formula.clientWidth);
        const lastRect = leaves[leaves.length - 1].getBoundingClientRect();
        const lastVisible = lastRect.width > 0 && lastRect.height > 0
          && lastRect.left >= rect.left - 1 && lastRect.right <= rect.right + 1
          && lastRect.top >= rect.top - 2 && lastRect.bottom <= rect.bottom + 2;
        const scrollOk = maxScroll <= 1 ? true : (reachedScrollLeft >= maxScroll - 1 && reachedScrollLeft > 0 && formula.scrollLeft > 0);
        item.max_scroll = round(maxScroll);
        item.reached_scroll_left = round(reachedScrollLeft);
        item.first_visible = firstVisible;
        item.last_visible = lastVisible;
        item.leaf_count = leaves.length;
        if (!firstVisible) fail("first formula leaf not visible at scrollLeft=0");
        if (!lastVisible) fail("last formula leaf not visible at local scroll end");
        if (!scrollOk) fail("local scroll did not reach the end");
        formula.scrollLeft = 0;
      }
    }
    if (failures.length) {
      item.failures = failures;
      formulaFailures.push(item);
    }
    formulaDetails.push(item);
  }
  const overflowingFormulas = formulaDetails.filter((item) => (item.max_scroll || 0) > 1);
  if (cfg.formula_must_scroll && overflowingFormulas.length === 0) {
    formulaFailures.push({ id: "*", failures: ["control expected at least one locally overflowing formula"] });
  }
  check("layout.formulas", formulaFailures.length === 0 && formulaDetails.length === cfg.formulas, {
    count: formulaDetails.length,
    overflowing: overflowingFormulas.length,
    max_scroll_width: Math.max(0, ...formulaDetails.map((item) => item.scroll_width || 0)),
    max_client_width: Math.max(0, ...formulaDetails.map((item) => item.client_width || 0)),
    failures: formulaFailures,
    details: formulaDetails,
  });

  const inlineFailures = [];
  let inlineMaxRight = 0;
  for (const math of inlineMaths) {
    const rect = math.getBoundingClientRect();
    inlineMaxRight = Math.max(inlineMaxRight, rect.right);
    const style = getComputedStyle(math);
    const ok = rect.width > 0 && rect.height > 0 && rect.left >= -1 && rect.right <= innerWidth + 1
      && !!math.getAttribute("aria-label") && math.childElementCount > 0
      && near(parseFloat(style.fontSize), cfg.body_px) && (!style.transform || style.transform === "none");
    if (!ok) {
      inlineFailures.push({
        label: math.getAttribute("aria-label"),
        left: round(rect.left),
        right: round(rect.right),
        width: round(rect.width),
        height: round(rect.height),
        font_size: style.fontSize,
      });
    }
  }
  check("layout.inline_math", inlineFailures.length === 0 && inlineMaths.length === cfg.inline_math, {
    count: inlineMaths.length,
    expected: cfg.inline_math,
    max_right: round(inlineMaxRight),
    failures: inlineFailures.slice(0, 8),
  });

  metrics.structure = {
    ids: allIds.length,
    content_ids: contentIds.length,
    sections: sections.length,
    headings: titles,
    links: links.length,
    notes: detailsElements.length,
    inline_math: inlineMaths.length,
    block_math: blockMaths.length,
    formulas: formulas.length,
    images: imageDetails,
  };
  metrics.viewport = {
    width: innerWidth,
    height: innerHeight,
    dpr: window.devicePixelRatio,
  };
  metrics.layout = {
    inner_width: innerWidth,
    client_width: de.clientWidth,
    scroll_width: de.scrollWidth,
    body_scroll_width: body.scrollWidth,
    main_scroll_width: main.scrollWidth,
    overflowing_formulas: overflowingFormulas.length,
    max_formula_scroll_width: Math.max(0, ...formulaDetails.map((item) => item.scroll_width || 0)),
    max_formula_client_width: Math.max(0, ...formulaDetails.map((item) => item.client_width || 0)),
    inline_math: inlineMaths.length,
  };
  metrics.fonts = {
    body_family: bodyStyle.fontFamily,
    heading_family: headingStyle ? headingStyle.fontFamily : null,
    body_px: parseFloat(bodyStyle.fontSize),
    heading_px: headingStyle ? parseFloat(headingStyle.fontSize) : null,
    note_px: noteSizes,
    document_fonts_check: fontCheckApi,
    named_font_absent: namedFontAbsent,
    body_characters_tested: visibleChars.size,
    body_missing: missingGlyphs,
    math_characters_tested: mathTested,
    math_missing: mathMissingGlyphs,
    sentinel: bodySentinel,
  };
  return { checks, metrics };
}
"""


RANGE_CHECK_JS = r"""
(cfg) => {
  const checks = [];
  const metrics = {};
  const check = (name, ok, detail) => checks.push({name, ok: !!ok, detail: detail === undefined ? null : detail});
  const round = (value, places = 2) => {
    const factor = Math.pow(10, places);
    return Math.round(value * factor) / factor;
  };
  const encoder = new TextEncoder();
  const utf8Len = (text) => encoder.encode(text).length;

  function flattenLogical(element) {
    const segments = [];
    for (const child of element.childNodes) {
      if (child.nodeType === Node.TEXT_NODE) {
        if (child.data.length) segments.push({ kind: "text", text: child.data, node: child });
      } else if (child.nodeType === Node.ELEMENT_NODE) {
        const tag = child.localName;
        if (tag === "a") {
          for (const linkChild of child.childNodes) {
            if (linkChild.nodeType === Node.TEXT_NODE) {
              if (linkChild.data.length) {
                segments.push({ kind: "link", text: linkChild.data, node: linkChild, element: child });
              }
            } else if (linkChild.nodeType !== Node.COMMENT_NODE) {
              throw new Error("unexpected element inside reference link");
            }
          }
        } else if (tag === "math") {
          segments.push({
            kind: "math",
            text: child.getAttribute("aria-label") || "",
            element: child,
          });
        } else if (tag !== "script" && tag !== "style") {
          throw new Error(`unexpected inline child element: ${tag}`);
        }
      }
    }
    return segments;
  }

  function mapLogicalBytes(element, startByte, endByte) {
    const segments = flattenLogical(element);
    const logical = segments.map((segment) => segment.text).join("");
    const totalBytes = utf8Len(logical);
    if (startByte < 0 || endByte > totalBytes || startByte > endByte) {
      throw new Error(`byte range out of bounds: ${startByte}..${endByte} of ${totalBytes}`);
    }
    function boundary(byteOffset, side) {
      let segmentStart = 0;
      for (const segment of segments) {
        const byteLength = utf8Len(segment.text);
        const segmentEnd = segmentStart + byteLength;
        if (byteOffset >= segmentStart && byteOffset <= segmentEnd) {
          if (segment.kind === "math") {
            const parent = segment.element.parentNode;
            const index = [...parent.childNodes].indexOf(segment.element);
            if (byteOffset === segmentStart) return { node: parent, offset: index };
            if (byteOffset === segmentEnd) return { node: parent, offset: index + 1 };
            // A MathML formula is an atomic accessible-name segment. A range
            // boundary inside its alt text expands to the whole formula element.
            return side === "start"
              ? { node: parent, offset: index }
              : { node: parent, offset: index + 1 };
          }
          const textNode = segment.node;
          if (byteOffset === segmentStart) return { node: textNode, offset: 0 };
          if (byteOffset === segmentEnd) return { node: textNode, offset: textNode.data.length };
          let consumedBytes = 0;
          let consumedUtf16 = 0;
          for (const ch of textNode.data) {
            const charBytes = utf8Len(ch);
            if (consumedBytes + charBytes > byteOffset - segmentStart) {
              throw new Error("UTF-8 offset is not on a code point boundary");
            }
            consumedBytes += charBytes;
            consumedUtf16 += ch.length;
            if (consumedBytes === byteOffset - segmentStart) {
              return { node: textNode, offset: consumedUtf16 };
            }
          }
          throw new Error("failed to map UTF-8 offset inside text segment");
        }
        segmentStart = segmentEnd;
      }
      if (byteOffset === totalBytes && segments.length) {
        const last = segments[segments.length - 1];
        if (last.kind === "math") {
          const parent = last.element.parentNode;
          return { node: parent, offset: [...parent.childNodes].indexOf(last.element) + 1 };
        }
        return { node: last.node, offset: last.node.data.length };
      }
      throw new Error(`UTF-8 offset ${byteOffset} is outside logical text`);
    }
    const startBoundary = boundary(startByte, "start");
    const endBoundary = boundary(endByte, "end");
    const range = document.createRange();
    range.setStart(startBoundary.node, startBoundary.offset);
    range.setEnd(endBoundary.node, endBoundary.offset);
    return { range, logical, segments, startBoundary, endBoundary };
  }

  function rectStats(range, container) {
    const rawRects = [...range.getClientRects()];
    const rects = rawRects.filter((rect) => rect.width > 0.01 && rect.height > 0.01);
    const containerRect = container.getBoundingClientRect();
    const box = range.getBoundingClientRect();
    const within = rects.length > 0 && rects.every((rect) => rect.left >= containerRect.left - 2
      && rect.right <= containerRect.right + 2
      && rect.top >= containerRect.top - 4
      && rect.bottom <= containerRect.bottom + 4);
    const maxX = Math.max(innerWidth, document.documentElement.clientWidth);
    const horizontal = rects.length > 0 && rects.every((rect) => rect.left >= -2 && rect.right <= maxX + 2);
    return {
      rect_count: rects.length,
      width: round(box.width),
      height: round(box.height),
      within_container: within,
      horizontal_in_viewport: horizontal,
      first_rect: rects.length ? {
        left: round(rects[0].left),
        top: round(rects[0].top),
        width: round(rects[0].width),
        height: round(rects[0].height),
      } : null,
    };
  }

  function quoteRange(element, quote) {
    const segments = flattenLogical(element);
    const logical = segments.map((segment) => segment.text).join("");
    const index = logical.indexOf(quote);
    if (index < 0) return null;
    const startByte = utf8Len(logical.slice(0, index));
    const endByte = utf8Len(logical.slice(0, index + quote.length));
    const mapped = mapLogicalBytes(element, startByte, endByte);
    const stats = rectStats(mapped.range, element);
    const fragment = mapped.range.cloneContents();
    return {
      logical,
      start_byte: startByte,
      end_byte: endByte,
      start_boundary_kind: mapped.startBoundary.node.nodeType === Node.TEXT_NODE ? "text" : "element",
      end_boundary_kind: mapped.endBoundary.node.nodeType === Node.TEXT_NODE ? "text" : "element",
      math_in_range: fragment.querySelectorAll("math").length,
      stats,
    };
  }

  if (cfg.input === "bridge") {
    try {
      const pTriangle = document.getElementById("p-triangle");
      const pError = document.getElementById("p-error");
      const pSamples = document.getElementById("p-samples");
      const segTriangle = flattenLogical(pTriangle);
      const logTriangle = segTriangle.map((segment) => segment.text).join("");
      const naiveTriangle = pTriangle.textContent;
      const segError = flattenLogical(pError);
      const logError = segError.map((segment) => segment.text).join("");
      const naiveError = pError.textContent;
      const segSamples = flattenLogical(pSamples);
      const logSamples = segSamples.map((segment) => segment.text).join("");
      const naiveSamples = pSamples.textContent;
      const logicalChecksOk = logTriangle.includes("把半径记成 r，第一段就长 r 减 h。在直角三角形 点 O、点 M、点 B 中")
        && !logTriangle.includes("r-h") && !logTriangle.includes("OMB")
        && naiveTriangle.includes("r-h") && naiveTriangle.includes("OMB") && !naiveTriangle.includes("点 O、点 M、点 B")
        && logError.includes("且 0 小于 e 小于 h") && !logError.includes("0<e<h") && naiveError.includes("0<e<h")
        && logSamples.includes("记成 x_i，实测高度记成 y_i") && !logSamples.includes("记成 xi")
        && naiveSamples.includes("记成 xi");
      check("ranges.no_mathml_descendants_in_logical_text", logicalChecksOk, {
        triangle_logical_excerpt: logTriangle.slice(-90),
        triangle_naive_excerpt: naiveTriangle.slice(-70),
        error_logical_excerpt: logError.slice(-50),
        samples_logical_excerpt: logSamples.slice(0, 90),
      });
      let inlineSegments = 0;
      let missingLabels = 0;
      for (const paragraph of document.querySelectorAll("p")) {
        for (const segment of flattenLogical(paragraph)) {
          if (segment.kind === "math") {
            inlineSegments += 1;
            if (!segment.element.getAttribute("aria-label")) missingLabels += 1;
          }
        }
      }
      check("ranges.inline_math_atomic_segments", inlineSegments === cfg.inline_math_count && missingLabels === 0, {
        inline_math_segments: inlineSegments,
        expected: cfg.inline_math_count,
        missing_labels: missingLabels,
      });
      const quoteCases = [
        {
          key: "p-triangle",
          element: pTriangle,
          quote: "第一段就长 r 减 h。在直角三角形 点 O、点 M、点 B 中",
          math_count: 2,
        },
        {
          key: "p-error",
          element: pError,
          quote: "假定弓高的读数可能比真实值多或少 e，且 0 小于 e 小于 h",
          math_count: 2,
        },
        {
          key: "p-samples",
          element: pSamples,
          quote: "把第 i 个位置记成 x_i，实测高度记成 y_i",
          math_count: 3,
        },
      ];
      metrics.quotes = [];
      for (const item of quoteCases) {
        const resolved = quoteRange(item.element, item.quote);
        const ok = !!resolved && resolved.stats.rect_count > 0 && resolved.stats.within_container
          && resolved.stats.horizontal_in_viewport && resolved.math_in_range === item.math_count;
        check(`ranges.logical_range_${item.key}`, ok, {
          quote: item.quote,
          result: resolved ? {
            start_byte: resolved.start_byte,
            end_byte: resolved.end_byte,
            start_boundary_kind: resolved.start_boundary_kind,
            end_boundary_kind: resolved.end_boundary_kind,
            math_in_range: resolved.math_in_range,
            stats: resolved.stats,
          } : null,
        });
        metrics.quotes.push({
          key: item.key,
          found: !!resolved,
          stats: resolved ? resolved.stats : null,
          math_in_range: resolved ? resolved.math_in_range : null,
        });
      }
    } catch (error) {
      check("ranges.bridge_projection", false, String(error));
    }
  }

  if (cfg.input === "chord-note") {
    try {
      const quote = cfg.repeated_quote;
      const findRepeated = () => {
        const hits = [];
        for (const paragraph of document.querySelectorAll("p[data-content-id]")) {
          const segments = flattenLogical(paragraph);
          const logical = segments.map((segment) => segment.text).join("");
          let from = 0;
          while (true) {
            const index = logical.indexOf(quote, from);
            if (index < 0) break;
            const startByte = utf8Len(logical.slice(0, index));
            const endByte = utf8Len(logical.slice(0, index + quote.length));
            const mapped = mapLogicalBytes(paragraph, startByte, endByte);
            hits.push({
              id: paragraph.id,
              logical,
              start_byte: startByte,
              end_byte: endByte,
              stats: rectStats(mapped.range, paragraph),
            });
            from = index + quote.length;
          }
        }
        return hits;
      };
      const initial = findRepeated();
      check("ranges.repeated_quote_initial", initial.length === 2
        && initial[0].id === "p-open" && initial[1].id === "p-close"
        && initial.every((hit) => hit.logical === quote && hit.stats.rect_count > 0
          && hit.stats.within_container && hit.stats.horizontal_in_viewport), {
        hits: initial.map((hit) => ({ id: hit.id, logical: hit.logical, start_byte: hit.start_byte, end_byte: hit.end_byte, stats: hit.stats })),
      });

      const pClose = document.getElementById("p-close");
      const topBefore = pClose.getBoundingClientRect().top;
      const firstSection = document.querySelector("section");
      const heading = firstSection.querySelector("h2");
      const inserted = document.createElement("p");
      inserted.id = "p-prepended";
      inserted.setAttribute("data-content-id", "p-prepended");
      inserted.textContent = "开头新增的段落，用来验证重复句在前插新段后仍能找到原来的位置。";
      firstSection.insertBefore(inserted, heading.nextSibling);
      const afterInsertion = findRepeated();
      const topAfter = pClose.getBoundingClientRect().top;
      const idsAfterInsertion = [...document.querySelectorAll("[id]")].map((el) => el.id);
      const duplicateAfterInsertion = idsAfterInsertion.filter((id, index) => idsAfterInsertion.indexOf(id) !== index);
      const insertedClose = afterInsertion.find((hit) => hit.id === "p-close");
      const insertionOk = afterInsertion.length === 2 && afterInsertion[0].id === "p-open"
        && afterInsertion[1].id === "p-close" && duplicateAfterInsertion.length === 0
        && topAfter > topBefore + 1 && !!insertedClose && insertedClose.stats.rect_count > 0
        && insertedClose.stats.within_container && insertedClose.stats.horizontal_in_viewport
        && document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1;
      check("ranges.repeated_quote_after_insertion", insertionOk, {
        top_before: round(topBefore),
        top_after: round(topAfter),
        hits: afterInsertion.map((hit) => ({ id: hit.id, stats: hit.stats })),
        duplicate_ids: duplicateAfterInsertion,
        scroll_width: document.documentElement.scrollWidth,
        client_width: document.documentElement.clientWidth,
      });

      const originalBodyFontSize = getComputedStyle(document.body).fontSize;
      document.body.style.fontSize = `${parseFloat(originalBodyFontSize) * 1.5}px`;
      const afterScale = findRepeated();
      const scaledClose = afterScale.find((hit) => hit.id === "p-close");
      const scaleOk = afterScale.length === 2 && afterScale[0].id === "p-open"
        && afterScale[1].id === "p-close" && !!scaledClose && !!insertedClose
        && scaledClose.stats.rect_count > 0 && scaledClose.stats.within_container
        && scaledClose.stats.horizontal_in_viewport
        && scaledClose.stats.height > insertedClose.stats.height + 0.5
        && document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1;
      check("ranges.repeated_quote_after_live_scale", scaleOk, {
        original_body_font: originalBodyFontSize,
        scaled_body_font: getComputedStyle(document.body).fontSize,
        before_height: insertedClose ? insertedClose.stats.height : null,
        after_height: scaledClose ? scaledClose.stats.height : null,
        hits: afterScale.map((hit) => ({ id: hit.id, stats: hit.stats })),
        scroll_width: document.documentElement.scrollWidth,
        client_width: document.documentElement.clientWidth,
      });
      document.body.style.fontSize = "";

      const probeParagraph = document.createElement("p");
      probeParagraph.id = "p-unicode-probe";
      probeParagraph.textContent = cfg.unicode_probe.text;
      document.querySelector("main").appendChild(probeParagraph);
      const textNode = probeParagraph.firstChild;
      function utf8BoundaryToUtf16(node, byteOffset) {
        let consumedBytes = 0;
        let consumedUtf16 = 0;
        if (byteOffset === 0) return 0;
        for (const ch of node.data) {
          const charBytes = utf8Len(ch);
          if (consumedBytes + charBytes > byteOffset) {
            throw new Error(`UTF-8 byte offset ${byteOffset} splits a code point`);
          }
          consumedBytes += charBytes;
          consumedUtf16 += ch.length;
          if (consumedBytes === byteOffset) return consumedUtf16;
        }
        if (consumedBytes === byteOffset) return consumedUtf16;
        throw new Error(`UTF-8 byte offset ${byteOffset} is out of range`);
      }
      const totalUtf16 = utf8BoundaryToUtf16(textNode, cfg.unicode_probe.total_utf8);
      check("ranges.unicode_total_conversion", totalUtf16 === cfg.unicode_probe.total_utf16
        && textNode.data.length === cfg.unicode_probe.total_utf16
        && cfg.unicode_probe.total_utf8 !== cfg.unicode_probe.total_utf16, {
        total_utf8: cfg.unicode_probe.total_utf8,
        expected_utf16: cfg.unicode_probe.total_utf16,
        converted_utf16: totalUtf16,
        dom_string_length: textNode.data.length,
      });
      metrics.unicode_cases = [];
      for (const probe of cfg.unicode_probe.cases) {
        const startUtf16 = utf8BoundaryToUtf16(textNode, probe.start_utf8);
        const endUtf16 = utf8BoundaryToUtf16(textNode, probe.end_utf8);
        const range = document.createRange();
        range.setStart(textNode, startUtf16);
        range.setEnd(textNode, endUtf16);
        const selected = range.toString();
        const stats = rectStats(range, probeParagraph);
        const ok = startUtf16 === probe.start_utf16 && endUtf16 === probe.end_utf16
          && selected === probe.substring && stats.rect_count > 0
          && stats.within_container && stats.horizontal_in_viewport;
        check(`ranges.unicode_${probe.key}`, ok, {
          substring: probe.substring,
          start_utf8: probe.start_utf8,
          start_utf16_expected: probe.start_utf16,
          start_utf16_actual: startUtf16,
          end_utf8: probe.end_utf8,
          end_utf16_expected: probe.end_utf16,
          end_utf16_actual: endUtf16,
          selected,
          stats,
        });
        metrics.unicode_cases.push({
          key: probe.key,
          ok,
          start_utf8: probe.start_utf8,
          start_utf16: startUtf16,
          end_utf8: probe.end_utf8,
          end_utf16: endUtf16,
          stats,
        });
      }
    } catch (error) {
      check("ranges.chord_projection", false, String(error));
    }
  }

  return { checks, metrics };
}
"""


def reset_focus(page: Any) -> None:
    page.evaluate(
        """() => {
          window.scrollTo(0, 0);
          for (const details of document.querySelectorAll('details')) details.open = false;
          if (location.hash) history.replaceState(null, '', location.pathname);
          document.body.tabIndex = -1;
          document.body.focus({ preventScroll: true });
        }"""
    )


def active_info(page: Any) -> dict[str, Any]:
    return page.evaluate(
        """() => {
          const el = document.activeElement;
          if (!el) return { tag: null };
          return {
            tag: el.tagName,
            id: el.id || null,
            href: el.getAttribute ? el.getAttribute('href') : null,
            text: (el.textContent || '').trim().slice(0, 16),
          };
        }"""
    )


def check_interactions(page: Any, cell: "Cell", url: str, timeout_ms: int) -> list[dict[str, Any]]:
    page.set_default_timeout(timeout_ms)
    checks: list[dict[str, Any]] = []

    def record(name: str, ok: bool, detail: Any = None) -> None:
        checks.append({"name": name, "ok": bool(ok), "detail": detail})

    if cell.input_key == "chord-note":
        reset_focus(page)
        initial_open = page.eval_on_selector("#note-measure", "el => el.open")
        page.click("#note-measure summary")
        open_after_click = page.eval_on_selector("#note-measure", "el => el.open")
        body_visible = page.eval_on_selector(
            "#note-measure p",
            """el => {
              const rect = el.getBoundingClientRect();
              return rect.width > 0 && rect.height > 0 && el.textContent.length > 0
                && rect.right <= innerWidth + 1 && rect.left >= -1;
            }""",
        )
        page.click("#note-measure summary")
        closed_after_click = not page.eval_on_selector("#note-measure", "el => el.open")
        record(
            "interactions.details_click_toggle",
            initial_open is False and open_after_click is True and body_visible and closed_after_click,
            {
                "initial_open": initial_open,
                "open_after_click": open_after_click,
                "body_visible": body_visible,
                "closed_after_click": closed_after_click,
            },
        )

        reset_focus(page)
        tab_sequence = []
        for _ in range(8):
            page.keyboard.press("Tab")
            tab_sequence.append(active_info(page))
            if len(tab_sequence) >= 4:
                break
        expected_prefix = [
            {"tag": "A", "href": "#sec-formula"},
            {"tag": "SUMMARY"},
            {"tag": "FIGURE", "id": "eq-chord"},
            {"tag": "A", "href": "#sec-chord"},
        ]
        tab_ok = len(tab_sequence) >= 4 and all(
            all(item.get(key) == value for key, value in expected.items())
            for item, expected in zip(tab_sequence[:4], expected_prefix)
        )
        record("interactions.keyboard_tab_order", tab_ok, {"sequence": tab_sequence[:5], "expected_prefix": expected_prefix})

        reset_focus(page)
        summary_focused = False
        for _ in range(6):
            page.keyboard.press("Tab")
            info = active_info(page)
            if info.get("tag") == "SUMMARY":
                summary_focused = True
                break
        enter_open = False
        enter_closed = False
        if summary_focused:
            page.keyboard.press("Enter")
            enter_open = page.eval_on_selector("#note-measure", "el => el.open")
            page.keyboard.press("Enter")
            enter_closed = not page.eval_on_selector("#note-measure", "el => el.open")
        record(
            "interactions.keyboard_summary_enter",
            summary_focused and enter_open is True and enter_closed is True,
            {"summary_focused": summary_focused, "open_after_enter": enter_open, "closed_after_second_enter": enter_closed},
        )

        for href, label in [("#sec-formula", "second"), ("#sec-chord", "first")]:
            reset_focus(page)
            focused = False
            for _ in range(8):
                page.keyboard.press("Tab")
                info = active_info(page)
                if info.get("tag") == "A" and info.get("href") == href:
                    focused = True
                    break
            hash_before = page.evaluate("location.hash")
            if focused:
                page.keyboard.press("Enter")
            page.wait_for_timeout(50)
            hash_after = page.evaluate("location.hash")
            target_visible = page.evaluate(
                """(href) => {
                  const target = document.querySelector(href);
                  if (!target) return false;
                  const rect = target.getBoundingClientRect();
                  return rect.width > 0 && rect.bottom > 0 && rect.top < innerHeight;
                }""",
                href,
            )
            record(
                f"interactions.keyboard_link_enter_{label}",
                focused and hash_before != href and hash_after == href and target_visible,
                {
                    "href": href,
                    "focused": focused,
                    "hash_before": hash_before,
                    "hash_after": hash_after,
                    "target_visible": target_visible,
                },
            )
        reset_focus(page)
    elif cell.input_key == "bridge":
        reset_focus(page)
        tab_sequence = []
        for _ in range(6):
            page.keyboard.press("Tab")
            tab_sequence.append(active_info(page))
            if len(tab_sequence) >= 5:
                break
        expected_ids = ["eq-pythagoras", "eq-radius-forms", "eq-height", "eq-error", "eq-rmse"]
        actual_ids = [item.get("id") for item in tab_sequence[:5]]
        record(
            "interactions.keyboard_formula_tab_order",
            actual_ids == expected_ids and all(item.get("tag") == "FIGURE" for item in tab_sequence[:5]),
            {"sequence": tab_sequence[:5], "expected_ids": expected_ids},
        )
        reset_focus(page)
    elif cell.input_key == "long-formula":
        reset_focus(page)
        page.keyboard.press("Tab")
        info = active_info(page)
        record(
            "interactions.long_formula_keyboard_focus",
            info.get("tag") == "FIGURE" and info.get("id") == "eq-long",
            {"active": info},
        )
        reset_focus(page)
    return checks


def chromium_platform_fonts(context: Any, page: Any, selector: str) -> list[dict[str, Any]] | None:
    try:
        session = context.new_cdp_session(page)
        session.send("DOM.enable")
        session.send("CSS.enable")
        document = session.send("DOM.getDocument")
        found = session.send(
            "DOM.querySelector",
            {"nodeId": document["root"]["nodeId"], "selector": selector},
        )
        node_id = found.get("nodeId", 0)
        if not node_id:
            session.detach()
            return None
        fonts = session.send("CSS.getPlatformFontsForNode", {"nodeId": node_id}).get("fonts", [])
        session.detach()
        return [
            {
                "family": item.get("familyName"),
                "postscript": item.get("postScriptName"),
                "custom": item.get("isCustomFont"),
                "glyphs": item.get("glyphCount"),
            }
            for item in fonts
        ]
    except Exception:
        return None


def make_cells(
    engines: list[str],
    meta: dict[str, dict[str, Any]],
    html_paths: dict[tuple[str, str, float], Path],
    nofont_paths: dict[tuple[str, float], Path],
    long_path: Path,
) -> list["Cell"]:
    cells: list[Cell] = []

    def add(
        engine: str,
        mode: str,
        input_key: str,
        width: int,
        height: int,
        scale: float,
        html_path: Path,
        font_mode: str,
        *,
        formula_must_scroll: bool = False,
        screenshot: bool = False,
    ) -> None:
        cells.append(
            Cell(
                engine=engine,
                mode=mode,
                input_key=input_key,
                width=width,
                height=height,
                scale=scale,
                html_path=html_path,
                font_mode=font_mode,
                formula_must_scroll=formula_must_scroll,
                screenshot=screenshot,
            )
        )

    for engine in engines:
        for input_key in ("chord-note", "bridge"):
            for scale in BASE_SCALES:
                path = html_paths[(input_key, "custom", scale)]
                for width in BASE_WIDTHS:
                    add(
                        engine,
                        "base",
                        input_key,
                        width,
                        800,
                        scale,
                        path,
                        "custom-name",
                        screenshot=(width == 320 and scale == 2.0),
                    )
        for input_key in ("chord-note", "bridge"):
            for scale in BASE_SCALES:
                add(
                    engine,
                    "desktop",
                    input_key,
                    DESKTOP[0],
                    DESKTOP[1],
                    scale,
                    html_paths[(input_key, "custom", scale)],
                    "custom-name",
                )
        for input_key in ("chord-note", "bridge"):
            for width in NOFONT_WIDTHS:
                add(
                    engine,
                    "nofont",
                    input_key,
                    width,
                    800,
                    NOFONT_SCALE,
                    nofont_paths[(input_key, NOFONT_SCALE)],
                    "generic-serif",
                )
        for width in LONG_WIDTHS:
            add(
                engine,
                "long",
                "long-formula",
                width,
                900 if width == DESKTOP[0] else 800,
                LONG_SCALE,
                long_path,
                "custom-name",
                formula_must_scroll=True,
            )
    return cells


@dataclass
class Cell:
    engine: str
    mode: str
    input_key: str
    width: int
    height: int
    scale: float
    html_path: Path
    font_mode: str
    formula_must_scroll: bool = False
    screenshot: bool = False


def cell_config(cell: Cell, meta: dict[str, dict[str, Any]], unicode_cfg: dict[str, Any]) -> dict[str, Any]:
    fixture_meta = meta[cell.input_key]
    return {
        "input": cell.input_key,
        "mode": cell.mode,
        "font_mode": cell.font_mode,
        "width": cell.width,
        "height": cell.height,
        "dpr": 1.0,
        "scale": cell.scale,
        "sections": fixture_meta["sections"],
        "titles": fixture_meta["titles"],
        "content_ids": fixture_meta["content_ids"],
        "unique_ids": fixture_meta["unique_ids"],
        "images": fixture_meta["images"],
        "inline_math": fixture_meta["inline_math"],
        "block_math": fixture_meta["block_math"],
        "formulas": fixture_meta["formulas"],
        "formula_alts": fixture_meta["formula_alts"],
        "notes": fixture_meta["notes"],
        "links": fixture_meta["links"],
        "body_px": 12.0 * cell.scale * (96.0 / 72.0),
        "heading_px": 20.0 * cell.scale * (96.0 / 72.0),
        "note_px": 10.0 * cell.scale * (96.0 / 72.0),
        "formula_must_scroll": cell.formula_must_scroll,
        "repeated_quote": REPEATED_QUOTE,
        "unicode_probe": unicode_cfg,
        "inline_math_count": fixture_meta["inline_math"],
    }


def png_dimensions(data: bytes) -> tuple[int, int] | None:
    if len(data) < 24 or data[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    width = int.from_bytes(data[16:20], "big")
    height = int.from_bytes(data[20:24], "big")
    return width, height


def run_browser_cells(
    engine: str,
    cells: list[Cell],
    meta: dict[str, dict[str, Any]],
    unicode_cfg: dict[str, Any],
    server_url: str,
    tmp_root: Path,
    timeout_ms: int,
    keep_artifacts: bool,
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    try:
        from playwright.sync_api import Error as PlaywrightError
        from playwright.sync_api import sync_playwright
    except ImportError as exc:  # pragma: no cover - handled by main preflight too
        raise RuntimeError("Playwright is not installed in this interpreter") from exc

    results: list[dict[str, Any]] = []
    engine_info: dict[str, Any] = {"engine": engine}
    browser = None
    playwright_cm = sync_playwright()
    playwright = playwright_cm.start()
    try:
        browser_type = playwright.chromium if engine == "chromium" else playwright.webkit
        browser = browser_type.launch(headless=True)
        engine_info["version"] = browser.version
        engine_info["user_agent"] = None
        engine_info["actual_fonts"] = {}
        screenshot_dir = tmp_root / "screenshots"
        screenshot_dir.mkdir(parents=True, exist_ok=True)
        for cell in cells:
            cfg = cell_config(cell, meta, unicode_cfg)
            cell_result: dict[str, Any] = {
                "cell": cell,
                "checks": [],
                "metrics": {},
                "error": None,
                "blocked_requests": [],
                "requests": [],
                "page_errors": [],
                "console_errors": [],
                "screenshot": None,
            }
            context = None
            page = None
            try:
                context = browser.new_context(
                    viewport={"width": cell.width, "height": cell.height},
                    device_scale_factor=1.0,
                    locale="zh-CN",
                )
                page = context.new_page()
                page.set_default_timeout(timeout_ms)
                page.set_default_navigation_timeout(timeout_ms)
                page_errors: list[str] = cell_result["page_errors"]
                console_errors: list[str] = cell_result["console_errors"]
                blocked_requests: list[str] = cell_result["blocked_requests"]
                requests: list[tuple[str, str]] = cell_result["requests"]
                page.on("pageerror", lambda exc: page_errors.append(str(exc)))
                page.on(
                    "console",
                    lambda message: console_errors.append(message.text) if message.type == "error" else None,
                )
                base_prefix = server_url + "/"

                def route_handler(route: Any) -> None:
                    request = route.request
                    url = request.url
                    if url.startswith("data:") or url.startswith("blob:"):
                        route.continue_()
                        return
                    if url.startswith(base_prefix):
                        if request.method != "GET":
                            blocked_requests.append(f"{request.method} {url}")
                            route.abort()
                            return
                        requests.append((request.method, url))
                        route.continue_()
                        return
                    blocked_requests.append(f"{request.method} {url}")
                    route.abort()

                context.route("**/*", route_handler)
                relative = cell.html_path.relative_to(tmp_root).as_posix()
                url = f"{server_url}/{relative}"
                page.goto(url, wait_until="load")
                page_info = page.evaluate(PAGE_CHECK_JS, cfg)
                cell_result["checks"].extend(page_info["checks"])
                cell_result["metrics"].update(page_info.get("metrics", {}))
                if engine_info["user_agent"] is None:
                    engine_info["user_agent"] = page.evaluate("navigator.userAgent")
                if engine == "chromium" and cell.input_key not in engine_info["actual_fonts"] and cell.mode == "base":
                    selectors = {
                        "chord-note": ("#p-open", "#eq-chord math mi"),
                        "bridge": ("#p-error", "#eq-error math mi"),
                    }[cell.input_key]
                    engine_info["actual_fonts"][cell.input_key] = {
                        "paragraph": chromium_platform_fonts(context, page, selectors[0]),
                        "formula": chromium_platform_fonts(context, page, selectors[1]),
                    }
                if cell.screenshot:
                    screenshot_path = screenshot_dir / f"{engine}-{cell.input_key}-{cell.width}-{fmt_scale(cell.scale)}.png"
                    screenshot_bytes = page.screenshot(path=str(screenshot_path), full_page=False)
                    dims = png_dimensions(screenshot_bytes)
                    cell_result["screenshot"] = {
                        "path": str(screenshot_path.relative_to(tmp_root)),
                        "bytes": len(screenshot_bytes),
                        "dimensions": dims,
                        "valid_png": dims is not None and len(screenshot_bytes) > 1000,
                    }
                interaction_checks = check_interactions(page, cell, url, timeout_ms)
                cell_result["checks"].extend(interaction_checks)
                page.evaluate("window.scrollTo(0, 0);")
                range_info = page.evaluate(RANGE_CHECK_JS, cfg)
                cell_result["checks"].extend(range_info["checks"])
                cell_result["metrics"]["ranges"] = range_info.get("metrics", {})

                network_ok = not blocked_requests and not page_errors and not console_errors and all(
                    method == "GET" and url.startswith(base_prefix) and url.endswith(".html")
                    for method, url in requests
                )
                cell_result["checks"].append(
                    {
                        "name": "network.local_only",
                        "ok": network_ok,
                        "detail": {
                            "requests": [url for _, url in requests],
                            "blocked": blocked_requests,
                            "page_errors": page_errors,
                            "console_errors": console_errors,
                        },
                    }
                )
                if cell_result["screenshot"] is not None and not cell_result["screenshot"]["valid_png"]:
                    cell_result["checks"].append(
                        {"name": "screenshot.captured", "ok": False, "detail": cell_result["screenshot"]}
                    )
                elif cell_result["screenshot"] is not None:
                    cell_result["checks"].append(
                        {"name": "screenshot.captured", "ok": True, "detail": cell_result["screenshot"]}
                    )
            except Exception as exc:
                cell_result["error"] = f"{type(exc).__name__}: {exc}"
            finally:
                if context is not None:
                    try:
                        context.close()
                    except Exception:
                        pass
            cell_result["ok"] = cell_result["error"] is None and all(
                check_item.get("ok") for check_item in cell_result["checks"]
            ) and bool(cell_result["checks"])
            results.append(cell_result)
    finally:
        if browser is not None:
            try:
                browser.close()
            except Exception:
                pass
        try:
            playwright_cm.__exit__(None, None, None)
        except Exception:
            pass
    return engine_info, results


def summarize_cell(cell_result: dict[str, Any]) -> str:
    cell: Cell = cell_result["cell"]
    checks = cell_result["checks"]
    passed = sum(1 for item in checks if item.get("ok"))
    metrics = cell_result.get("metrics", {})
    layout = metrics.get("layout", {})
    ranges = metrics.get("ranges", {})
    fonts = metrics.get("fonts", {})
    parts = [
        f"[{cell.engine}] {'PASS' if cell_result['ok'] else 'FAIL'}",
        cell.mode,
        cell.input_key,
        f"{cell.width}x{cell.height}@{fmt_scale(cell.scale)}x",
        f"checks={passed}/{len(checks)}",
    ]
    if layout:
        parts.append(
            f"doc={layout.get('scroll_width')}/{layout.get('client_width')} "
            f"overflow={layout.get('overflowing_formulas', 0)}/{metrics.get('structure', {}).get('formulas', 0)}"
        )
        if metrics.get("structure", {}).get("block_math", 0):
            parts.append(
                f"formulaScroll={layout.get('max_formula_scroll_width', 0):.0f}/"
                f"{layout.get('max_formula_client_width', 0):.0f}"
            )
        parts.append(
            f"inline={layout.get('inline_math', 0)}"
        )
    if fonts:
        parts.append(
            f"glyphs={fonts.get('body_characters_tested', 0)}"
            f"({'missing:' + ''.join(fonts.get('body_missing', [])) if fonts.get('body_missing') else 'ok'})"
        )
        if fonts.get("math_characters_tested"):
            parts.append(f"mathGlyphs={fonts.get('math_characters_tested')}")
    if ranges.get("quotes"):
        ok_quotes = sum(1 for quote in ranges["quotes"] if quote.get("found") and quote.get("stats", {}).get("rect_count", 0) > 0)
        parts.append(f"logicalRanges={ok_quotes}/{len(ranges['quotes'])}")
    if ranges.get("unicode_cases"):
        ok_unicode = sum(1 for item in ranges["unicode_cases"] if item.get("ok"))
        parts.append(f"unicodeRanges={ok_unicode}/{len(ranges['unicode_cases'])}")
    if cell_result.get("screenshot"):
        parts.append(f"screenshot={cell_result['screenshot'].get('bytes')}B")
    if cell_result["error"]:
        parts.append(f"error={cell_result['error']}")
    return " ".join(parts)


def print_failures(cell_result: dict[str, Any]) -> None:
    cell: Cell = cell_result["cell"]
    failed = [item for item in cell_result["checks"] if not item.get("ok")]
    print(f"  FAIL cell {cell.engine}/{cell.mode}/{cell.input_key}/{cell.width}@{fmt_scale(cell.scale)}x")
    if cell_result["error"]:
        print(f"    error: {cell_result['error']}")
    for item in failed:
        detail = json.dumps(item.get("detail"), ensure_ascii=False, default=str)
        if len(detail) > 1400:
            detail = detail[:1400] + "...<truncated>"
        print(f"    - {item['name']}: {detail}")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="check-mobile.py",
        description=(
            "Run real Chromium and WebKit layout/typography/DOM-range validation for the "
            "chord-note and bridge HTML editions (48 base cells plus desktop, no-font, and "
            "long-formula controls)."
        ),
        epilog=(
            "Prerequisites in an isolated development environment:\n"
            "  python3 -m venv target/mobile-venv\n"
            "  target/mobile-venv/bin/python -m pip install playwright\n"
            "  target/mobile-venv/bin/playwright install chromium webkit\n"
            "  CARGO_BUILD_JOBS=1 cargo build --locked -p inkfacet-cli\n"
            "  target/mobile-venv/bin/python scripts/check-mobile.py\n\n"
            "Playwright and downloaded browsers stay outside Cargo dependencies and "
            "outside regular offline scripts/check.sh runs."
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--cli",
        type=Path,
        default=Path(os.environ.get("INKFACET_CLI", "target/debug/inkfacet")),
        help="path to the built inkfacet CLI (default: target/debug/inkfacet or INKFACET_CLI)",
    )
    parser.add_argument(
        "--engine",
        choices=["chromium", "webkit", "both"],
        default="both",
        help="browser engine(s) to run sequentially (default: both)",
    )
    parser.add_argument(
        "--timeout-ms",
        type=int,
        default=45000,
        help="per-page timeout in milliseconds (default: 45000)",
    )
    parser.add_argument(
        "--keep-artifacts",
        action="store_true",
        help="keep generated HTML/screenshots in the temporary directory for inspection",
    )
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    cli = args.cli
    if not cli.is_absolute():
        cli = REPO_ROOT / cli
    if not cli.is_file():
        print(
            f"error: inkfacet CLI not found at {cli}\n"
            "Build it first with: CARGO_BUILD_JOBS=1 cargo build --locked -p inkfacet-cli",
            file=sys.stderr,
        )
        return 2
    if not os.access(cli, os.X_OK):
        print(f"error: inkfacet CLI is not executable: {cli}", file=sys.stderr)
        return 2

    try:
        from importlib.metadata import version as package_version

        playwright_version = package_version("playwright")
    except Exception:
        playwright_version = None
    try:
        from playwright.sync_api import sync_playwright  # noqa: F401
    except ImportError:
        print(
            "error: the Playwright Python package is not installed in this interpreter.\n"
            "Install it in an isolated development environment, for example:\n"
            "  python3 -m venv target/mobile-venv\n"
            "  target/mobile-venv/bin/python -m pip install playwright\n"
            "  target/mobile-venv/bin/playwright install chromium webkit",
            file=sys.stderr,
        )
        return 2

    meta = expected_fixture_meta()
    unicode_cfg = unicode_probe_config()
    local_fonts = local_font_probe(
        [
            BODY_FONT,
            "Songti SC",
            "STSong",
            "PingFang SC",
            "Hiragino Sans GB",
            "Noto Serif CJK SC",
            "Arial Unicode MS",
            "New Computer Modern Math",
        ]
    )
    engines = ["chromium", "webkit"] if args.engine == "both" else [args.engine]

    if args.keep_artifacts:
        tmp_dir = Path(tempfile.mkdtemp(prefix="inkfacet-mobile-"))
        cleanup_ctx = None
    else:
        cleanup_ctx = tempfile.TemporaryDirectory(prefix="inkfacet-mobile-")
        tmp_dir = Path(cleanup_ctx.name)
    tmp_root = tmp_dir

    server = None
    try:
        html_dir = tmp_root / "html"
        png_dir = tmp_root / "png"
        html_dir.mkdir(parents=True, exist_ok=True)
        png_dir.mkdir(parents=True, exist_ok=True)
        print("InkFacet mobile edition real-browser validation")
        print(f"Repository: {REPO_ROOT}")
        print(
            f"Platform: {platform.platform()} | macOS {platform.mac_ver()[0] or 'n/a'} | "
            f"machine={platform.machine()} | Python {platform.python_version()}"
        )
        print(f"CLI: {cli}")
        print(f"Playwright: {playwright_version or 'unknown'} | Engine order: {', '.join(engines)} (sequential)")
        print(f"Local font environment: method={local_fonts.get('method')} families={local_fonts.get('families')}")
        if local_fonts.get("error"):
            print(f"Local font probe error: {local_fonts['error']}")
        print("Device note: desktop browser viewport emulation at DPR=1, locale=zh-CN; not a physical phone.")
        print("")

        html_paths: dict[tuple[str, str, float], Path] = {}
        generation_info: list[str] = []
        html_hashes: dict[tuple[str, str, float], dict[str, Any]] = {}
        for input_key, relative in SOURCE_FILES.items():
            input_path = REPO_ROOT / relative
            for scale in BASE_SCALES:
                slug = fmt_scale(scale).replace(".", "_")
                html_path = html_dir / f"{input_key}-scale-{slug}.html"
                png_path = png_dir / f"{input_key}-scale-{slug}.png"
                export_single(cli, REPO_ROOT, input_path, html_path, png_path, scale, custom_font=True)
                info = validate_generated_html(
                    html_path,
                    meta[input_key],
                    scale,
                    font_mode="custom-name",
                    expect_custom_font=True,
                )
                html_paths[(input_key, "custom", scale)] = html_path
                html_hashes[(input_key, "custom", scale)] = info
                generation_info.append(
                    f"{input_key}@{fmt_scale(scale)}x: {info['bytes']}B sha256={info['sha256'][:12]}"
                )

        # Control with the named custom family removed from the emitted stylesheet.
        nofont_paths: dict[tuple[str, float], Path] = {}
        for input_key in SOURCE_FILES:
            source_path = html_paths[(input_key, "custom", NOFONT_SCALE)]
            original = source_path.read_text(encoding="utf-8")
            pattern = re.compile(r'font-family:\s*"InkFacet Chapter",\s*serif;')
            replaced, count = pattern.subn("font-family: serif;", original)
            if count < 2 or BODY_FONT in replaced:
                raise RuntimeError(f"failed to derive no-font control for {input_key}: replaced={count}")
            nofont_path = html_dir / f"{input_key}-scale-{fmt_scale(NOFONT_SCALE).replace('.', '_')}-nofont.html"
            nofont_path.write_text(replaced, encoding="utf-8")
            info = validate_generated_html(
                nofont_path,
                meta[input_key],
                NOFONT_SCALE,
                font_mode="generic-serif",
                expect_custom_font=False,
            )
            nofont_paths[(input_key, NOFONT_SCALE)] = nofont_path
            generation_info.append(
                f"{input_key}@2x-nofont-control: {info['bytes']}B replaced_font_decls={count}"
            )

        long_source_path = tmp_root / "sources" / "long-formula.md"
        long_source_path.parent.mkdir(parents=True, exist_ok=True)
        long_source_path.write_text(LONG_SOURCE, encoding="utf-8")
        long_html = html_dir / "long-formula-scale-2.html"
        long_png = png_dir / "long-formula-scale-2.png"
        export_single(cli, REPO_ROOT, long_source_path, long_html, long_png, LONG_SCALE, custom_font=True)
        long_info = validate_generated_html(
            long_html,
            meta["long-formula"],
            LONG_SCALE,
            font_mode="custom-name",
            expect_custom_font=True,
        )
        generation_info.append(
            f"long-formula@2x-control: {long_info['bytes']}B sha256={long_info['sha256'][:12]}"
        )

        server, server_url = start_local_server(tmp_root)
        print("Generated HTML (real CLI, temporary directory):")
        for line in generation_info:
            print(f"  - {line}")

        # T25 regression: book-dir index.html must equal single-page book output byte for byte.
        book_scale = 1.5
        book_dir = tmp_root / "book-bridge"
        book_args = [
            "edition",
            str(BRIDGE_MD),
            "--book-dir",
            str(book_dir),
            "--columns",
            "2",
            "--web-scale",
            fmt_scale(book_scale),
            "--font-dir",
            str(FONT_DIR),
            "--body-font",
            BODY_FONT,
        ]
        run_cli(cli, book_args, REPO_ROOT)
        book_index = book_dir / "index.html"
        single_bridge = html_paths[("bridge", "custom", book_scale)]
        if not book_index.is_file():
            raise RuntimeError("book-dir regression: index.html missing")
        book_bytes = book_index.read_bytes()
        single_bytes = single_bridge.read_bytes()
        manifest_path = book_dir / "manifest.tsv"
        if not manifest_path.is_file():
            raise RuntimeError("book-dir regression: manifest.tsv missing")
        manifest_lines = manifest_path.read_text(encoding="utf-8").splitlines()
        page_header = manifest_lines[4] if len(manifest_lines) > 4 else ""
        page_rows = manifest_lines[5:] if len(manifest_lines) > 5 else []
        expected_manifest_prefix = [
            "format_version\t1",
            "page_count\t4",
            f"index_file\tindex.html",
            f"index_bytes\t{len(book_bytes)}",
        ]
        book_ok = (
            book_bytes == single_bytes
            and all(line.startswith(prefix) for line, prefix in zip(
                [manifest_lines[0], manifest_lines[1], manifest_lines[2], manifest_lines[3]],
                expected_manifest_prefix,
            ))
            and page_header.startswith("page\tfile\twidth_px\theight_px\tscale\tbytes")
            and len(page_rows) == 4
            and all((book_dir / f"page-{index:04d}.png").is_file() for index in range(1, 5))
        )
        print(
            f"T25 book-dir regression: {'PASS' if book_ok else 'FAIL'} "
            f"(bridge@150% index.html {len(book_bytes)}B sha256={sha256_bytes(book_bytes)[:12]} "
            f"equals single-page HTML={book_bytes == single_bytes}; pages={len(page_rows)})"
        )
        if not book_ok:
            raise RuntimeError(
                "book-dir index.html does not match single-page HTML or manifest/pages are incomplete"
            )
        print("")

        cells = make_cells(engines, meta, html_paths, nofont_paths, long_html)
        all_results: list[dict[str, Any]] = []
        engine_infos: list[dict[str, Any]] = []
        for engine in engines:
            engine_cells = [cell for cell in cells if cell.engine == engine]
            print(f"Running {len(engine_cells)} cells in {engine} ...", flush=True)
            started = time.monotonic()
            engine_info, results = run_browser_cells(
                engine,
                engine_cells,
                meta,
                unicode_cfg,
                server_url,
                tmp_root,
                args.timeout_ms,
                args.keep_artifacts,
            )
            elapsed = time.monotonic() - started
            engine_infos.append(engine_info)
            all_results.extend(results)
            passed = sum(1 for item in results if item["ok"])
            print(
                f"Engine {engine}: version={engine_info.get('version')} "
                f"UA={engine_info.get('user_agent')} cells={passed}/{len(results)} elapsed={elapsed:.1f}s"
            )
            if engine_info.get("actual_fonts"):
                print(f"  Chromium CDP actual platform fonts: {json.dumps(engine_info['actual_fonts'], ensure_ascii=False)}")
            print("")
            for item in results:
                print(summarize_cell(item))
                if not item["ok"]:
                    print_failures(item)
            print("")

        base_results = [item for item in all_results if item["cell"].mode == "base"]
        desktop_results = [item for item in all_results if item["cell"].mode == "desktop"]
        nofont_results = [item for item in all_results if item["cell"].mode == "nofont"]
        long_results = [item for item in all_results if item["cell"].mode == "long"]
        groups = [
            ("base (2 engines x 2 inputs x 4 widths x 3 scales)", base_results),
            ("desktop (1280x900)", desktop_results),
            ("no-font fallback controls", nofont_results),
            ("long-formula controls", long_results),
        ]
        print("Summary by group:")
        total_checks = 0
        passed_checks = 0
        failed_checks = []
        for label, group in groups:
            passed_cells = sum(1 for item in group if item["ok"])
            print(f"  {label}: {passed_cells}/{len(group)} cells passed")
        for item in all_results:
            for check_item in item["checks"]:
                total_checks += 1
                if check_item.get("ok"):
                    passed_checks += 1
                else:
                    failed_checks.append(
                        {
                            "cell": (
                                f"{item['cell'].engine}/{item['cell'].mode}/"
                                f"{item['cell'].input_key}/{item['cell'].width}@{fmt_scale(item['cell'].scale)}x"
                            ),
                            "check": check_item.get("name"),
                            "detail": check_item.get("detail"),
                        }
                    )
        failed_cells = [item for item in all_results if not item["ok"]]
        print(f"Total cells: {len(all_results) - len(failed_cells)}/{len(all_results)} passed")
        print(f"Total assertions: {passed_checks}/{total_checks} passed")
        print("Physical devices: NOT VERIFIED (no iOS Safari / Android Chrome physical device attached).")
        print("WebKit result is Playwright WebKit desktop engine simulation, not a real iPhone test.")
        if args.keep_artifacts:
            print(f"Artifacts kept in: {tmp_root}")

        if failed_cells:
            print(
                f"RESULT: FAIL ({len(failed_cells)} cells / {len(failed_checks)} assertions failed)",
                file=sys.stderr,
            )
            return 1
        print("RESULT: PASS")
        return 0
    except RuntimeError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    except Exception as exc:
        print(f"error: unexpected failure: {type(exc).__name__}: {exc}", file=sys.stderr)
        return 2
    finally:
        if server is not None:
            try:
                server.shutdown()
                server.server_close()
            except Exception:
                pass
        if cleanup_ctx is not None:
            cleanup_ctx.cleanup()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))