"""Draws LucideFine.ttf: the icons Sabiko uses, with thinner lines than those
of the font in the crate `lucide-icons`, in the same places.

    fine.py CRATE ICONS

CRATE is the crate's folder, ICONS `lucide-react/dist/esm/icons` from npm. It
needs `fonttools` and `skia-pathops`.
"""

import json
import re
import sys
from pathlib import Path as File

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path
from pathops import LineCap, LineJoin, Path

LINE = 1.5  # Lucide's own are 2 wide, in a square of 24.
SQUARE = 24
UNITS = 1000


def used_icons(crate, sources):
    """The icons in the sources: their codes in the font, and their names."""
    icons = (crate / "src/icon.rs").read_text()
    codes = dict(re.findall(r"Icon::(\w+) => '\\u\{(\w+)\}'", icons))
    names = dict(re.findall(r'Self::(\w+) => "([\w-]+)"', icons))
    used = set()
    for file in sources.rglob("*.rs"):
        used.update(re.findall(r"\bIcon::([A-Z]\w+)", file.read_text()))
    return {int(codes[icon], 16): names[icon] for icon in sorted(used) if icon in codes}


def shapes_of(icons, name):
    """What an icon is made of, like `["circle", {"cx": "12", …}]`."""
    source = (icons / f"{name}.mjs").read_text()
    if "node: [" not in source:
        return shapes_of(icons, re.search(r"from '\./([\w-]+)\.mjs'", source)[1])
    source = source[source.index("node: [") + 6 :]
    depth = 0
    for end, letter in enumerate(source):
        depth += {"[": 1, "]": -1}.get(letter, 0)
        if depth == 0:
            break
    source = re.sub(r"([{,]\s*)([A-Za-z][\w-]*)\s*:", r'\1"\2":', source[: end + 1])
    return json.loads(re.sub(r",(\s*[\]}])", r"\1", source))


def path_of(kind, shape):
    """A shape as an SVG path."""

    def number(name):
        return float(shape.get(name, 0))

    if kind == "path":
        return shape["d"]
    if kind == "line":
        return f"M{number('x1')} {number('y1')}L{number('x2')} {number('y2')}"
    if kind in ("polyline", "polygon"):
        return f"M{shape['points']}" + ("Z" if kind == "polygon" else "")
    if kind in ("circle", "ellipse"):
        x, y = number("cx"), number("cy")
        rx, ry = number("r") or number("rx"), number("r") or number("ry")
        half = f"A{rx} {ry} 0 1 1"
        return f"M{x - rx} {y}{half} {x + rx} {y}{half} {x - rx} {y}Z"
    if kind == "rect":
        x, y, r = number("x"), number("y"), number("rx") or number("ry")
        right, bottom = x + number("width"), y + number("height")
        turn = f"A{r} {r} 0 0 1" if r else "L"
        return (
            f"M{x + r} {y}H{right - r}{turn} {right} {y + r}V{bottom - r}"
            f"{turn} {right - r} {bottom}H{x + r}{turn} {x} {bottom - r}"
            f"V{y + r}{turn} {x + r} {y}Z"
        )
    raise ValueError(kind)


def draw(shapes):
    whole = Path()
    for kind, shape in shapes:
        inside = Path()
        parse_path(path_of(kind, shape), inside.getPen())
        line = Path(inside)
        line.stroke(LINE, LineCap.ROUND_CAP, LineJoin.ROUND_JOIN, 4)
        line.convertConicsToQuads(0.05)
        line.simplify(fix_winding=True)
        whole.addPath(line)
        if shape.get("fill", "none") != "none":
            inside.convertConicsToQuads(0.05)
            whole.addPath(inside)
    whole.simplify(fix_winding=True)
    glyph = TTGlyphPen(None)
    scale = UNITS / SQUARE
    turned = (scale, 0, 0, -scale, 0, UNITS)
    whole.draw(TransformPen(Cu2QuPen(glyph, 0.8), turned))
    return glyph.glyph()


def main(crate, icons):
    here = File(__file__).resolve().parent
    used = used_icons(File(crate), here.parents[1] / "src")
    empty = TTGlyphPen(None).glyph()
    glyphs = {".notdef": empty} | {
        name: draw(shapes_of(File(icons), name)) for name in used.values()
    }
    font = FontBuilder(UNITS, isTTF=True)
    font.setupGlyphOrder(list(glyphs))
    font.setupCharacterMap(used)
    font.setupGlyf(glyphs)
    font.setupHorizontalMetrics(
        {name: (UNITS, getattr(glyph, "xMin", 0)) for name, glyph in glyphs.items()}
    )
    font.setupHorizontalHeader(ascent=UNITS, descent=0)
    font.setupNameTable({"familyName": "Lucide Fine", "styleName": "Regular"})
    font.setupOS2(sTypoAscender=UNITS, usWinAscent=UNITS, usWinDescent=0)
    font.setupPost(keepGlyphNames=False)
    font.save(here / "LucideFine.ttf")


main(*sys.argv[1:])
