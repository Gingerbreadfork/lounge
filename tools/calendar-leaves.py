#!/usr/bin/env python3
"""
Draws the Calendar plugin's pictures: a calendar's leaf for each day of the month, which a tile
shows beside an event.

    python3 tools/calendar-leaves.py

Writes plugins/calendar/assets/day-01.png to day-31.png, with the number in the app's own
typeface. Needs Pillow.
"""
import os
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FONT = os.path.join(ROOT, "android/core/design/src/main/res/font/figtree_semibold.ttf")
OUT = os.path.join(ROOT, "plugins/calendar/assets")
# Drawn large and scaled down, which smooths the edges.
SIZE, SCALE = 144, 4
PAPER, BAND, INK = (244, 239, 232, 255), (214, 73, 62, 255), (34, 24, 30, 255)


def leaf(day):
    side = SIZE * SCALE
    picture = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    # The paper, with a band across its top as a tear-off calendar has.
    shape = Image.new("L", (side, side), 0)
    ImageDraw.Draw(shape).rounded_rectangle((0, 0, side - 1, side - 1), radius=side * 0.2, fill=255)
    sheet = Image.new("RGBA", (side, side), PAPER)
    ImageDraw.Draw(sheet).rectangle((0, 0, side, side * 0.26), fill=BAND)
    picture.paste(sheet, (0, 0), shape)
    font = ImageFont.truetype(FONT, int(side * 0.52))
    draw = ImageDraw.Draw(picture)
    text = str(day)
    left, top, right, bottom = draw.textbbox((0, 0), text, font=font)
    # The number sits in the middle of the paper below the band.
    x = (side - (right - left)) / 2 - left
    y = side * 0.26 + (side * 0.74 - (bottom - top)) / 2 - top
    draw.text((x, y), text, font=font, fill=INK)
    return picture.resize((SIZE, SIZE), Image.LANCZOS)


def main():
    os.makedirs(OUT, exist_ok=True)
    for day in range(1, 32):
        leaf(day).save(os.path.join(OUT, f"day-{day:02}.png"), optimize=True)
    print(f"{OUT}: 31 leaves")


if __name__ == "__main__":
    main()
