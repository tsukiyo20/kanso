#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Rebuilds assets/fonts/SukimaSerifSC-Regular.woff2 from Noto Serif SC.

The book face is Noto Serif SC, subset to the characters a Chinese novel
almost always uses and renamed, so a system's own Noto Serif SC is never
mistaken for it. See assets/fonts/README.md for the provenance and license.

    python3 -m venv /tmp/fontenv
    /tmp/fontenv/bin/pip install fonttools brotli
    /tmp/fontenv/bin/python scripts/subset-font.py NotoSerifSC-Regular.otf
"""

import sys

from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont

# The family and full name the subset registers under.
FAMILY = "Sukima Serif SC"
POSTSCRIPT = "SukimaSerifSC-Regular"

# The blocks every book needs: ASCII, Latin-1, general punctuation, CJK
# symbols and punctuation, and halfwidth and fullwidth forms.
BLOCKS = [(0x20, 0x7E), (0xA0, 0xFF), (0x2000, 0x206F), (0x3000, 0x303F), (0xFF00, 0xFFEF)]


def characters() -> str:
    """Every character the face covers: GB 2312 and the blocks above."""
    found = {chr(code) for start, end in BLOCKS for code in range(start, end + 1)}
    for code in range(0x4E00, 0xA000):
        character = chr(code)
        try:
            character.encode("gb2312")
        except UnicodeEncodeError:
            continue
        found.add(character)
    return "".join(sorted(found))


def main(source: str, output: str) -> None:
    font = TTFont(source)
    options = Options()
    options.layout_features = ["*"]
    options.hinting = False
    options.name_IDs = ["*"]
    options.name_legacy = True
    options.name_languages = ["*"]
    subsetter = Subsetter(options=options)
    subsetter.populate(text=characters())
    subsetter.subset(font)

    # Rename the subset: it is not the font it was cut from, and a family
    # named Noto Serif SC could be the full one already installed.
    names = {
        1: FAMILY,
        3: f"{FAMILY} 1.000",
        4: FAMILY,
        6: POSTSCRIPT,
        16: FAMILY,
        17: "Regular",
    }
    # Every record, whatever its language: a system asks for its own
    # language's name first, and the source has Chinese, Japanese and Korean
    # ones as well as English. Renaming only the English records leaves the
    # font registered under its old name on a Chinese system.
    for record in font["name"].names:
        if record.nameID in names:
            record.string = names[record.nameID]
    if "CFF " in font:
        font["CFF "].cff.fontNames = [POSTSCRIPT]

    font.flavor = "woff2"
    font.save(output)
    print(f"wrote {output}: {len(font.getGlyphOrder())} glyphs, family {FAMILY}")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: subset-font.py NotoSerifSC-Regular.otf")
    main(sys.argv[1], "assets/fonts/SukimaSerifSC-Regular.woff2")
