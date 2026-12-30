"""Offline checks for public Markdown links, sample provenance and README commands."""
from hashlib import sha256
from pathlib import Path
import re
import subprocess
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = {
    "examples/edition/recipes/compact-v1.json": "3b56267f471d3f04723b0c5d5770c161d274322b54fd2a6ea00095c63b2155f6",
    "examples/edition/recipes/reading-v1.json": "752ee029606ad6be070bc5b01927c8b19595afe63c871e376247c44ffc8044bb",
    "examples/chapter/chapter.typ": "d816ea75c2679d8fead35c250ee0709d482fab03cf806bcb8c04fc038cbd76b5",
    "examples/chapter/plate.typ": "2d2a36e28382f22df86b4bf276d56d65511d7ad4acbd700f9a56f2ec2cb67bde",
    "examples/chapter/InkFacetChapter.otf": "6e91571452320041ceab063e4324df2b2b1ba1f282218789f7698395ba3c63a4",
    "examples/chapter/OFL.txt": "6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2",
    "examples/chord.png": "1510f73605b5dec6e9b2d10aadbdb2cdf13238c072cfa6f9244240f217bdf851",
    "examples/mark.png": "1822157fa630ad7bde1afb673afc1b762761387ffb373e2420d61b74e8e4ae91",
    "examples/edition/chord-note.md": "ba2977a52c57a4ba54e32ca31e8e1ad645a890288c1050bccbf1e65ae410d146",
    "examples/edition/bridge.md": "304ee1150fc5a6af69de61f9b940c96bf39a1657195f1e0e51594d8b49091309",
    "examples/edition/mark.png": "1822157fa630ad7bde1afb673afc1b762761387ffb373e2420d61b74e8e4ae91",
    "examples/circle-and-chord.png": "29b3dbdeecee9c94b2ff9c302064adb69f6db4000661c367cd5cdef248342356",
    "examples/fonts/InkFacetSample.otf": "fdc80abd0cefbaa74f1dd411bad7d853a75e6a129d5f5a395a45b79e39997eeb",
    "examples/fonts/OFL.txt": "6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2",
    "examples/edition/chapter-html/chapter.html": "475770f5ba69aade2f5090cbd66d96ed2a986fac4b4163a210d8575c14105e84",
    "examples/edition/chapter-html/chapter.json": "5f4048c26711794e49171cff2657fd3db634885a19d3c4aeade432f1e3b17020",
    "examples/edition/chapter-html/expected.json": "ae3acaabc42da620cc5c367b9d220dd0fb923e1f0e680117737d24c2aa11acbc",
    "examples/edition/chapter-html/multiline.txt": "6c7fa339be49a1f142abff48810e25b7d8890abc2a8ceb0009b6b06b40bc5e0d",
    "examples/edition/chapter-html/tables/a.png": "197b70a24aa3f3784d8e230b61dfa819635444138091dfb59455d6ad619b1b84",
    "examples/edition/chapter-html/tables/b1.jpg": "88810067d18ba63e9164eddeb2968d663455fac88854ee46d0457aef29471f2c",
    "examples/edition/chapter-html/tables/b2.jpg": "6898b1481c384c10ee6564f8dbb38b1eb4f8f5c739e0175df99f7e69713bcf91",
    "examples/edition/chapter-html/tables/c.png": "a309c97d34116dd3be1f98411d17253c9067a02e42816e4f11f57d31e1f70dc7",
    "docs/images/inkfacet-chapter-print.png": "a76abf6715891e047570b16621991fa5e533f4fab26e7974445b0f668f5400f8",
    "docs/images/inkfacet-chapter-web.png": "926cf15e0c0f00c47078edf187c41b263b6ad4fbcf6e9322e7aec5e0e9ec4915",
    "docs/images/inkfacet-chapter-viewer-single.png": "d2d5d4c5c08cdb850d75a0ef806ce0b91c582e57caff8a5150bff67b90538279",
    "docs/images/inkfacet-chapter-viewer-restored.png": "8f4d519aefb4a9cf0dd0d2f587e159bd0661a3ccd6469d9bdd9349b5a09d23ef",
}


def main():
    files = subprocess.check_output(
        ["git", "ls-files", "-z"], cwd=ROOT
    ).decode().split("\0")
    tracked = {ROOT / name for name in files if name}
    errors = []
    for name, digest in FIXTURES.items():
        path = ROOT / name
        if path not in tracked or not path.is_file() or sha256(path.read_bytes()).hexdigest() != digest:
            errors.append(f"Missing or changed fixture {name}. Review its provenance and output.")
    count = 0
    for path in sorted(tracked):
        if path.suffix != ".md":
            continue
        text = path.read_text(encoding="utf8")
        for link in re.findall(r"\]\(([^)\s]+)\)", text):
            url = urlsplit(link)
            if url.scheme or url.netloc or not url.path:
                continue
            count += 1
            target = (path.parent / unquote(url.path)).resolve()
            if target not in tracked or not target.is_file():
                errors.append(f"{path.relative_to(ROOT)} has a broken local link to {link}")
    commands = []
    for name in ("README.md", "README.zh-CN.md"):
        text = (ROOT / name).read_text(encoding="utf8")
        commands.append(re.findall(r"```sh\n(.*?)```", text, re.DOTALL))
    if not commands[0] or commands[0] != commands[1]:
        errors.append("The README command blocks must match across languages.")
    if errors:
        raise SystemExit("\n".join(errors))
    print(f"Checked {count} local links, {len(FIXTURES)} fixture digests and README command parity.")


if __name__ == "__main__":
    main()
