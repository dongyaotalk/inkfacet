"""Mac/Linux full-page and viewport measurements."""
import csv
import os
from pathlib import Path
import platform
import re
import shutil
import statistics as stats
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
ROUTES = ("official", "owned", "crop", "window", "region", "chapter", "official-chapter", "scroll", "giant")
COLUMNS = """trial route mode pt_w pt_h px_w px_h resources_B glyphs surfaces_B
compile_ns import_ns prepare_ns release_ns batch_ns warm_ns png_ns
peak_rss_B compile_heap_B setup_heap_B retained_heap_B retained_rss_B
batch_extra_B warm_extra_B png_extra_B cli_ns cli_peak_rss_B""".split()


def build(tmp):
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target/reference")).resolve()
    os.environ.update(CARGO_TARGET_DIR=str(target), RAYON_NUM_THREADS="1", LC_ALL="C")
    for name, cwd, binary, flags in [
        ("cli", ROOT, "inkfacet", ["-p", "inkfacet-cli"]),
        ("plain", ROOT / "tools/reference", "inkfacet-reference", []),
        ("heap", ROOT / "tools/reference", "inkfacet-reference", ["--features", "peak_alloc"]),
    ]:
        subprocess.run(["cargo", "build", "--release", "--locked", *flags], cwd=cwd, check=True)
        shutil.copy2(target / "release" / binary, tmp / name)
    chapter = (ROOT / "examples/chapter/chapter.typ").read_text(encoding="utf8")
    _, body = chapter.split("\n#set text(", 1)
    (tmp / "scroll.typ").write_text(
        "#set page(width:416.6pt,height:auto,margin:(x:32pt,y:36pt))\n#set text(" + body,
        encoding="utf8",
    )


def process(tmp, command):
    if platform.system() == "Darwin":
        flags, pattern, unit = ["-l"], r"(\d+)\s+maximum resident set size", 1
    elif platform.system() == "Linux":
        flags, pattern, unit = ["-f", "peak=%M"], r"peak=(\d+)", 1024
    else:
        raise SystemExit("Use macOS or Linux")
    start = time.perf_counter_ns()
    p = subprocess.run(["/usr/bin/time", *flags, *command], cwd=tmp, capture_output=True, text=True)
    elapsed = time.perf_counter_ns() - start
    if p.returncode:
        raise SystemExit(p.stderr)
    rss = int(re.search(pattern, p.stderr)[1]) * unit
    assert rss > 0
    return p.stdout.strip().split("\t"), rss, elapsed


def collect(tmp, dest):
    build(tmp)
    with dest.open("x", encoding="utf8", newline="") as out:
        table = csv.writer(out, delimiter="\t", lineterminator="\n")
        table.writerow(COLUMNS)
        for trial in range(1, 6):
            for route in ROUTES:
                for mode in (["fixed"] if route == "giant" else ["fixed", "zoom"]):
                    print(trial, route, mode, flush=True)
                    args = ["--m0c", route, mode]
                    normal, peak, _ = process(tmp, [tmp / "plain", *args])
                    heap, _, _ = process(tmp, [tmp / "heap", *args])
                    cli_ns = cli_rss = "-"
                    if mode == "fixed" and route in ("owned", "chapter"):
                        chapter = route == "chapter"
                        src = ROOT / "examples" / ("chapter/chapter.typ" if chapter else "chord.typ")
                        extra = ["--page", "4", "--font-dir", src.parent] if chapter else []
                        path = tmp / f"{route}-{trial}.png"
                        _, cli_rss, cli_ns = process(tmp, [tmp / "cli", "render", src, path, *extra])
                        assert path.stat().st_size > 0
                    row = [trial, route, mode, *normal, peak, *heap, cli_ns, cli_rss]
                    assert len(row) == len(COLUMNS)
                    table.writerow(row)
                    out.flush()


def summarize(raw, dest):
    with raw.open(encoding="utf8") as src:
        rows = list(csv.DictReader(src, delimiter="\t"))
    expected = {(route, mode) for route in ROUTES for mode in ("fixed", "zoom")
                if (route, mode) != ("giant", "zoom")}
    assert len(rows) == 85 and {(r["route"], r["mode"]) for r in rows} == expected
    for r in rows:
        assert int(r["peak_rss_B"]) > 0 and int(r["retained_rss_B"]) > 0
        if r["route"] in ("owned", "region", "chapter", "scroll", "giant"):
            target = int(r["px_w"]) * int(r["px_h"]) * 4
            assert target <= int(r["surfaces_B"]) <= target + 304 * 304 * 5
            assert int(r["setup_heap_B"]) >= int(r["resources_B"]) > 0
        if r["route"] == "giant":
            assert int(r["surfaces_B"]) == 1510656
    with dest.open("x", encoding="utf8", newline="") as out:
        table = csv.writer(out, delimiter="\t", lineterminator="\n")
        stages = ["compile_ns", "import_ns", "prepare_ns", "release_ns"]
        memory = ["surfaces_B", "compile_heap_B", "setup_heap_B", "retained_heap_B", "retained_rss_B",
                  "peak_rss_B", "png_extra_B"]
        table.writerow(["route", "mode", *[s[:-2]+"ms" for s in stages], "first_ms", "png_ms",
                        "total1_ms", "total5_ms", "total20_ms", "warm_ms", "p95_ms",
                        *memory, "first_extra_B", "warm_extra_B", "max_extra_B", "cli_ms", "cli_peak_rss_B"])
        for route, mode in dict.fromkeys((r["route"], r["mode"]) for r in rows):
            group = [r for r in rows if (r["route"], r["mode"]) == (route, mode)]
            assert [r["trial"] for r in group] == list("12345")
            def series(row, column):
                values = list(map(int, row[column].split(",")))
                assert len(values) == (20 if column.startswith("batch") else 50)
                return values
            def median(key):
                return stats.median(int(r[key]) for r in group)
            def total(r, n):
                return sum(int(r[k]) for k in stages) + sum(series(r, "batch_ns")[:n])
            warm = sorted(v for r in group for v in series(r, "warm_ns"))
            warm_heap = [v for r in group for v in series(r, "warm_extra_B")]
            batch_heap = [v for r in group for v in series(r, "batch_extra_B")]
            assert len(warm) == 250 and min(warm) > 0 and min(warm_heap) > 0
            nanos = [*(median(k) for k in stages), stats.median(series(r, "batch_ns")[0] for r in group),
                     median("png_ns"), *(stats.median(total(r, n) for r in group) for n in (1, 5, 20)),
                     stats.median(warm), warm[237]]
            cli = [f"{median('cli_ns')/1e6:.3f}", median("cli_peak_rss_B")] if group[0]["cli_ns"] != "-" else ["-", "-"]
            table.writerow([route, mode, *(f"{n/1e6:.3f}" for n in nanos), *(median(k) for k in memory),
                            stats.median(series(r, "batch_extra_B")[0] for r in group),
                            stats.median(warm_heap), max(max(batch_heap), max(warm_heap)), *cli])


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "--summarize":
        summarize(Path(sys.argv[2]), Path(sys.argv[3]))
    elif len(sys.argv) == 2:
        output = Path(sys.argv[1]).resolve()
        output.mkdir()
        with tempfile.TemporaryDirectory() as directory:
            collect(Path(directory), output / "m0c.tsv")
        summarize(output / "m0c.tsv", output / "m0c-summary.tsv")
    else:
        raise SystemExit("m0c.py NEW_DIRECTORY | m0c.py --summarize RAW NEW_SUMMARY")
