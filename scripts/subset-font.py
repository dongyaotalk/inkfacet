"""Make the demo's static OFL font from a verified local copy of Noto Serif CJK SC."""
import hashlib
from pathlib import Path
import sys

from fontTools import subset
from fontTools.ttLib import TTFont

source = Path(sys.argv[1])
expected = "2a2eae2628df83556c54018c41e20fa532c1b862c5256ae8b3f23feb918d12ca"
if hashlib.sha256(source.read_bytes()).hexdigest() != expected:
    raise SystemExit("Unexpected font. Check examples/fonts/README.md.")
font = TTFont(source, recalcTimestamp=False)
options = subset.Options()
options.layout_features = []
options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
options.notdef_outline = True
subsetter = subset.Subsetter(options=options)
subsetter.populate(text="圆与弦心到的距离越短，长。墨棱几何图形半径⊥√²−·" +
                   "".join(map(chr, range(32, 127))))
subsetter.subset(font)
names = {1: "InkFacet Sample", 3: "InkFacetSample-Regular-1",
         4: "InkFacet Sample Regular", 6: "InkFacetSample-Regular"}
for record in font["name"].names:
    if record.nameID in names:
        record.string = names[record.nameID].encode(record.getEncoding())
cff = font["CFF "].cff
top = cff.topDictIndex[0]
cff.fontNames[0] = names[6]
top.FamilyName = names[1]
top.FullName = names[4]
font.save(Path(__file__).resolve().parents[1] / "examples/fonts/InkFacetSample.otf")
