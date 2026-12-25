"""Writes the phone page's fonts as WOFF2 from the app's own instances. Run it after
instance.py whenever those change, from the repo root with a venv that has fonttools and brotli:
    python tools/fonts/woff2.py
Reads android/core/design/src/main/res/font/ and writes into companion/public/fonts/."""
import os
from fontTools.ttLib import TTFont

ROOT = os.path.join(os.path.dirname(__file__), "..", "..")
FROM = os.path.join(ROOT, "android", "core", "design", "src", "main", "res", "font")
OUT = os.path.join(ROOT, "companion", "public", "fonts")
FONTS = {
    "bricolage_display_l": "bricolage-display",
    "bricolage_headline": "bricolage-headline",
    "figtree_regular": "figtree-regular",
    "figtree_medium": "figtree-medium",
    "figtree_semibold": "figtree-semibold",
}

def main():
    for source, name in FONTS.items():
        plain = TTFont(os.path.join(FROM, source + ".ttf"))
        out = os.path.join(OUT, name + ".woff2")
        # The font keeps the date it was made, so the same instance always packs to the same file.
        packed = TTFont(os.path.join(FROM, source + ".ttf"), recalcTimestamp=False)
        packed.flavor = "woff2"
        packed.save(out)
        # The packed font must read back with the same glyphs, outlines, widths and characters.
        back = TTFont(out)
        assert back.getGlyphOrder() == plain.getGlyphOrder(), name
        assert back["hmtx"].metrics == plain["hmtx"].metrics, name
        assert back["cmap"].getBestCmap() == plain["cmap"].getBestCmap(), name
        assert all(back["glyf"][glyph] == plain["glyf"][glyph] for glyph in plain.getGlyphOrder()), name
        print(f"{out}: {os.path.getsize(out)} bytes")

if __name__ == "__main__":
    main()
