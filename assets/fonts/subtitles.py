"""Makes Subtitles.ttf from Inter.ttf: the weight Aniko's subtitles have, in a
file of its own, as mpv only shows the thinnest of a font with several.

    subtitles.py

It needs `fonttools`.
"""

from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

FAMILY = "Inter Subtitles"
WEIGHT = 600

here = Path(__file__).parent
font = instancer.instantiateVariableFont(TTFont(here / "Inter.ttf"), {"wght": WEIGHT})
names = font["name"]
for number, name in [(1, FAMILY), (4, FAMILY), (6, FAMILY.replace(" ", ""))]:
    names.setName(name, number, 3, 1, 0x409)
for number in (3, 16, 17, 25):
    names.removeNames(nameID=number)
font.save(here / "Subtitles.ttf")
