"""Cuts the static font instances the design uses from the variable Bricolage Grotesque and
Figtree files, and gives each the Cyrillic letters of Onest at its own weight (all OFL). Run
from the repo root with a venv that has fonttools:
    python tools/fonts/instance.py design/fonts/BricolageGrotesque.ttf design/fonts/Figtree.ttf design/fonts/Onest.ttf
Writes into android/core/design/src/main/res/font/. Run woff2.py after it for the phone."""
import os
import sys
import tempfile
from fontTools import subset
from fontTools.merge import Merger
from fontTools.ttLib import TTFont
from fontTools.ttLib.scaleUpem import scale_upem
from fontTools.varLib import instancer

OUT = os.path.join(os.path.dirname(__file__), "..", "..", "android", "core", "design", "src", "main", "res", "font")
STYLES = {
    "bricolage_display_xl": (0, dict(wght=700, opsz=96, wdth=100)),
    "bricolage_display_l": (0, dict(wght=650, opsz=48, wdth=100)),
    "bricolage_headline": (0, dict(wght=600, opsz=34, wdth=100)),
    "bricolage_clock": (0, dict(wght=500, opsz=40, wdth=100)),
    "figtree_semibold": (1, dict(wght=600)),
    "figtree_medium": (1, dict(wght=500)),
    "figtree_regular": (1, dict(wght=400)),
}
# Cyrillic and its supplement, and the two signs Russian text uses that Figtree lacks.
CYRILLIC = set(range(0x0400, 0x0530)) | {0x2116, 0x20BD}


def cyrillic(source, weight, into):
    """Onest's Cyrillic at `weight`, sized so its lowercase is as tall as `into`'s, as a font
    that shares none of `into`'s characters."""
    font = instancer.instantiateVariableFont(TTFont(source), dict(wght=weight), inplace=False, updateFontNames=False)
    wanted = sorted((CYRILLIC & set(font.getBestCmap())) - set(into.getBestCmap()))
    options = subset.Options(layout_features=["kern", "mark", "mkmk", "ccmp"], notdef_outline=False, name_IDs=[], glyph_names=True)
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=wanted)
    cutter.subset(font)
    upem = into["head"].unitsPerEm
    height = into["OS/2"].sxHeight / upem
    theirs = font["OS/2"].sxHeight / font["head"].unitsPerEm
    scale_upem(font, round(upem * height / theirs))
    # The outlines are now drawn for the size they take on the other font's grid.
    font["head"].unitsPerEm = upem
    return font, len(wanted)


def main(sources):
    for name, (src_index, axes) in STYLES.items():
        static = instancer.instantiateVariableFont(TTFont(sources[src_index]), axes, inplace=False, updateFontNames=False)
        added, count = cyrillic(sources[2], axes["wght"], static)
        out = os.path.join(OUT, name + ".ttf")
        with tempfile.TemporaryDirectory() as work:
            parts = [os.path.join(work, "latin.ttf"), os.path.join(work, "cyrillic.ttf")]
            static.save(parts[0])
            added.save(parts[1])
            merged = Merger().merge(parts)
        # The first font's metrics and names are the merged font's.
        for table in ("OS/2", "hhea", "name", "post"):
            if table in ("OS/2", "hhea"):
                for field in ("sTypoAscender", "sTypoDescender", "sTypoLineGap", "usWinAscent", "usWinDescent", "sxHeight", "sCapHeight") if table == "OS/2" else ("ascent", "descent", "lineGap"):
                    setattr(merged[table], field, getattr(static[table], field))
        merged["name"] = static["name"]
        merged.save(out)
        print(f"{out}: {os.path.getsize(out)} bytes, {count} Cyrillic characters")


if __name__ == "__main__":
    main(sys.argv[1:4])
