#!/usr/bin/env python3
"""Draws the holiday marks: the sofa from sofa.png with something for the day on or over it.

Nothing here touches the sofa's own pixels. Each thing is drawn in the sofa's manner, soft and
lit from the upper left, and laid over or behind it on a taller canvas, so fireworks have sky
to burst in. make.py writes the pictures; run this file alone for a sheet to look them over:

    python3 design/logo/holidays.py /tmp/holidays.png
"""
import math
import os
import sys

import numpy as np
from PIL import Image, ImageDraw

# How much taller than the sofa the canvas is, as a share of the sofa's height, all of it above.
HEADROOM = 0.6
# Masks are drawn this many times larger and brought down, which smooths their edges.
FINE = 3
# The sofa's light comes from the upper left.
LIGHT = (-0.55, -0.83)

HOLIDAYS = ("new_year", "lunar_new_year", "valentines", "easter", "halloween", "diwali", "christmas")


def blur(a, sigma):
    """A Gaussian blur of a 2D array, by its transform, with the edges held."""
    if sigma <= 0:
        return a
    pad = int(sigma * 3) + 1
    p = np.pad(a, pad, mode="edge")
    fy = np.fft.fftfreq(p.shape[0])[:, None]
    fx = np.fft.rfftfreq(p.shape[1])[None, :]
    gain = np.exp(-2 * (math.pi * sigma) ** 2 * (fx * fx + fy * fy))
    out = np.fft.irfft2(np.fft.rfft2(p) * gain, s=p.shape)
    return out[pad:-pad, pad:-pad]


class Canvas:
    """The sofa on its taller canvas, premultiplied, with what is drawn on it."""

    def __init__(self, sofa_pre):
        self.sh, self.w = sofa_pre.shape[:2]
        self.head = round(self.sh * HEADROOM)
        self.h = self.sh + self.head
        self.px = np.zeros((self.h, self.w, 4))
        self.sofa = sofa_pre
        self.behind = np.zeros((self.h, self.w, 4))

    def mask(self, draw):
        """A coverage mask from `draw(d, s)`, which draws white on a PIL canvas `s` times larger."""
        im = Image.new("L", (self.w * FINE, self.h * FINE), 0)
        draw(ImageDraw.Draw(im), FINE)
        return np.array(im.resize((self.w, self.h), Image.LANCZOS)).astype(np.float64) / 255

    def lay(self, rgb, alpha, behind=False):
        """Lays a colour, one for all or one a pixel, over what is there through `alpha`."""
        target = self.behind if behind else self.px
        a = np.clip(alpha, 0, 1)[..., None]
        colour = np.broadcast_to(np.asarray(rgb, dtype=np.float64), (self.h, self.w, 3))
        target[..., :3] = colour * a + target[..., :3] * (1 - a)
        target[..., 3:4] = 255 * a + target[..., 3:4] * (1 - a)

    def plush(self, mask, lit, shade, puff=18.0, depth=1.0, behind=False, rim=0.0):
        """Fills a mask as a soft, padded thing: `lit` where it faces the light, `shade` away from it."""
        height = blur(mask, puff) * mask
        gy, gx = np.gradient(height)
        facing = -(gx * LIGHT[0] + gy * LIGHT[1]) * puff * 2.4 * depth
        # The middle of a shape faces the viewer, and sits between the two colours.
        t = np.clip(0.52 + facing, 0, 1)
        ys = np.linspace(0, 1, self.h)[:, None]
        cols = np.where(mask.any(axis=0))[0]
        rows = np.where(mask.any(axis=1))[0]
        if len(rows):
            # A little of the sofa's own fall of light from upper left to lower right.
            fall = (np.clip((np.arange(self.h)[:, None] - rows.min()) / max(1, rows.max() - rows.min()), 0, 1) * 0.6
                    + np.clip((np.arange(self.w)[None, :] - cols.min()) / max(1, cols.max() - cols.min()), 0, 1) * 0.4)
            t = np.clip(t - (fall - 0.5) * 0.35, 0, 1)
        lit, shade = np.asarray(lit, dtype=np.float64), np.asarray(shade, dtype=np.float64)
        colour = shade + (lit - shade) * t[..., None]
        if rim:
            edge = np.clip(mask - blur(mask, 6), 0, 1) * rim
            colour = colour * (1 - edge[..., None] * 0.5)
        self.lay(colour, mask, behind)

    def shadow(self, mask, dx=10, dy=22, sigma=16, strength=0.34, colour=(120, 20, 45)):
        """A soft shadow a thing casts on the sofa under and to the right of it."""
        cast = np.roll(np.roll(mask, dy, axis=0), dx, axis=1)
        cast = blur(cast, sigma) * strength
        on_sofa = np.zeros((self.h, self.w))
        on_sofa[self.head:, :] = self.sofa[..., 3] / 255
        self.lay(colour, cast * on_sofa)

    def glow(self, mask, colour, sigma=24, strength=0.8, behind=False):
        """Light spilling from a bright thing."""
        self.lay(colour, blur(mask, sigma) * strength, behind)

    def result(self):
        """The whole picture, premultiplied: what is behind, the sofa, then what is on it."""
        out = self.behind.copy()
        out[..., :3] *= out[..., 3:4] / 255
        sofa = np.zeros_like(out)
        sofa[self.head:, :] = self.sofa
        out = sofa + out * (1 - sofa[..., 3:4] / 255)
        top = self.px.copy()
        top[..., :3] *= top[..., 3:4] / 255
        return top + out * (1 - top[..., 3:4] / 255)

    # Places are given as shares of the sofa: x across its width, y down its height from the
    # top of its back, so anything above the sofa has a y below zero.
    def at(self, x, y):
        return x * self.w, self.head + y * self.sh

    def ellipse(self, cx, cy, rx, ry, turn=0.0):
        """A mask of an ellipse, by its centre and radii in shares of the sofa's width, turned in degrees."""
        x0, y0 = self.at(cx, cy)
        rx, ry = rx * self.w, ry * self.w
        ys, xs = np.mgrid[0:self.h, 0:self.w]
        c, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))
        u = (xs - x0) * c + (ys - y0) * s
        v = -(xs - x0) * s + (ys - y0) * c
        d = np.sqrt((u / rx) ** 2 + (v / ry) ** 2)
        return np.clip((1 - d) * min(rx, ry) * 0.9 + 0.5, 0, 1)

    def polygon(self, points):
        pts = [self.at(x, y) for x, y in points]
        return self.mask(lambda d, s: d.polygon([(x * s, y * s) for x, y in pts], fill=255))

    def stroke(self, points, width):
        """A mask of a round-ended line through points, `width` a share of the sofa's width."""
        pts = [self.at(x, y) for x, y in points]
        w = width * self.w

        def draw(d, s):
            d.line([(x * s, y * s) for x, y in pts], fill=255, width=max(1, round(w * s)), joint="curve")
            for x, y in (pts[0], pts[-1]):
                d.ellipse([(x - w / 2) * s, (y - w / 2) * s, (x + w / 2) * s, (y + w / 2) * s], fill=255)

        return self.mask(draw)


def halloween(c):
    """A carved pumpkin on the seat, lit from inside."""
    cx, cy = 0.365, 0.415
    lit, shade, crease = (255, 176, 66), (214, 78, 18), (150, 48, 12)
    # The stem first, so the pumpkin's shoulders cover its foot.
    stem = c.stroke([(cx + 0.004, cy - 0.215), (cx + 0.012, cy - 0.275), (cx + 0.04, cy - 0.3)], 0.034)
    c.plush(stem, (150, 190, 96), (58, 104, 52), puff=7)
    whole = np.zeros((c.h, c.w))
    lobes = [(-0.105, 0.062, 0.118), (0.105, 0.062, 0.118), (-0.056, 0.074, 0.126), (0.056, 0.074, 0.126), (0.0, 0.08, 0.13)]
    for dx, rx, ry in lobes:
        whole = np.maximum(whole, c.ellipse(cx + dx, cy, rx, ry))
    c.shadow(whole, dx=14, dy=30, sigma=22, strength=0.42)
    for dx, rx, ry in lobes:
        lobe = c.ellipse(cx + dx, cy, rx, ry)
        # Each rib is its own padded shape, and the creases between them fall dark.
        c.lay(crease, np.clip(blur(lobe, 5) * 1.2, 0, 1) * whole * 0.5)
        c.plush(lobe, lit, shade, puff=26, depth=1.15)
    face = np.zeros((c.h, c.w))
    for side in (-1, 1):
        face = np.maximum(face, c.polygon([(cx + side * 0.03, cy - 0.06), (cx + side * 0.082, cy - 0.062), (cx + side * 0.058, cy - 0.118)]))
    face = np.maximum(face, c.polygon([(cx - 0.012, cy - 0.01), (cx + 0.012, cy - 0.01), (cx, cy - 0.04)]))
    mouth = [(-0.095, 0.03), (-0.06, 0.05), (-0.04, 0.03), (-0.015, 0.058), (0.0, 0.036), (0.02, 0.058), (0.042, 0.03), (0.062, 0.05), (0.095, 0.03),
             (0.07, 0.085), (0.03, 0.1), (0.012, 0.082), (-0.012, 0.082), (-0.03, 0.1), (-0.07, 0.085)]
    face = np.maximum(face, c.polygon([(cx + x, cy + y) for x, y in mouth]))
    c.glow(face, (255, 214, 92), sigma=14, strength=0.75)
    c.lay((96, 28, 6), face)
    c.lay((255, 226, 120), blur(face, 5) * face * 1.25)


def christmas(c):
    """A Santa hat hung on the corner of the back."""
    red, deep = (244, 64, 60), (146, 10, 30)
    fur, fur_shade = (255, 252, 246), (190, 196, 220)
    a, b = (0.112, 0.225), (0.356, -0.02)
    aspect = c.w / c.sh
    # The hat is a horn that thins along a curve: up from the band, over, and down to its bobble.
    p0, p1, p2, p3 = (0.236, 0.07), (0.2, -0.3), (0.37, -0.42), (0.5, -0.15)
    body = np.zeros((c.h, c.w))
    steps = 48
    for i in range(steps + 1):
        t = i / steps
        k = [(1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t ** 3]
        x = sum(w * p[0] for w, p in zip(k, (p0, p1, p2, p3)))
        y = sum(w * p[1] for w, p in zip(k, (p0, p1, p2, p3)))
        r = 0.112 * (1 - t) ** 1.15 + 0.022
        body = np.maximum(body, c.ellipse(x, y, r, r))
    # Nothing of it hangs below the band.
    (ax, ay), (bx, by) = c.at(*a), c.at(*b)
    ys, xs = np.mgrid[0:c.h, 0:c.w]
    above = ((bx - ax) * (ys - ay) - (by - ay) * (xs - ax)) < 0
    body = body * np.clip(blur(above.astype(np.float64), 2), 0, 1)
    c.shadow(body, dx=12, dy=26, sigma=18, strength=0.28)
    c.plush(body, red, deep, puff=34, depth=1.15)
    band = c.stroke([a, (0.2, 0.125), (0.285, 0.035), b], 0.078)
    c.shadow(band, dx=8, dy=20, sigma=14, strength=0.36)
    c.plush(band, fur, fur_shade, puff=15, depth=1.3)
    bobble = c.ellipse(p3[0] + 0.006, p3[1] + 0.05, 0.046, 0.046)
    c.shadow(bobble, dx=8, dy=18, sigma=12, strength=0.3)
    c.plush(bobble, fur, fur_shade, puff=17, depth=1.3)


def new_year(c):
    """Fireworks bursting in the sky over the sofa."""
    bursts = [((0.23, -0.305), 0.14, 14, (255, 214, 110)), ((0.6, -0.345), 0.118, 12, (255, 128, 178)), ((0.86, -0.225), 0.1, 10, (120, 232, 222))]
    for (cx, cy), reach, rays, colour in bursts:
        sparks = np.zeros((c.h, c.w))
        for i in range(rays):
            angle = 2 * math.pi * (i + 0.5) / rays
            ux, uy = math.cos(angle), math.sin(angle)
            # Each ray is a streak that widens outwards and ends in a spark. The sofa is wider
            # than tall, so a ray's reach is measured in widths both ways.
            far = reach * (0.82 if i % 2 else 1.0)
            aspect = c.w / c.sh
            near = far * 0.34
            p0 = (cx + ux * near, cy + uy * near * aspect)
            p1 = (cx + ux * far, cy + uy * far * aspect)
            px, py = -uy * 0.007, ux * 0.007 * aspect
            sparks = np.maximum(sparks, c.polygon([p0, (p1[0] + px, p1[1] + py), (p1[0] - px, p1[1] - py)]))
            sparks = np.maximum(sparks, c.ellipse(p1[0], p1[1], 0.0125, 0.0125))
        c.glow(sparks, colour, sigma=20, strength=0.55, behind=True)
        c.lay(colour, sparks, behind=True)
        c.lay((255, 255, 255), blur(sparks, 2) * sparks * 0.35, behind=True)


def valentines(c):
    """A heart cushion on the seat, and two small hearts drifting up."""

    def heart(cx, cy, size, turn=0.0):
        lobes = np.zeros((c.h, c.w))
        aspect = c.w / c.sh
        t, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))

        def at(dx, dy):
            return cx + (dx * t - dy * s) * size, cy + (dx * s + dy * t) * size * aspect

        for side in (-1, 1):
            x, y = at(side * 0.5, -0.32)
            lobes = np.maximum(lobes, c.ellipse(x, y, size * 0.56, size * 0.56))
        point = c.polygon([at(-1.0, -0.12), at(1.0, -0.12), at(0.0, 1.05)])
        return np.clip(blur(np.maximum(lobes, point), 2.5) * 1.5 - 0.25, 0, 1)

    # It sits towards the sofa's lighter end, where red shows best against the apricot.
    big = heart(0.39, 0.36, 0.125, turn=-8)
    c.shadow(big, dx=16, dy=30, sigma=20, strength=0.5)
    c.plush(big, (255, 84, 104), (132, 0, 36), puff=30, depth=1.3)
    c.lay((255, 240, 240), blur(c.ellipse(0.335, 0.265, 0.03, 0.017, turn=-30), 6) * 0.6)
    for cx, cy, size, turn, lit, shade in ((0.66, -0.17, 0.062, 14, (255, 150, 178), (214, 44, 96)), (0.5, -0.36, 0.04, -10, (255, 120, 140), (190, 20, 62))):
        small = heart(cx, cy, size, turn)
        c.glow(small, lit, sigma=16, strength=0.25, behind=True)
        c.plush(small, lit, shade, puff=14, depth=1.2, behind=True)


def easter(c):
    """Three painted eggs side by side on the seat."""

    def egg(cx, cy, r, turn):
        # An egg is a circle below its middle and a narrower dome above it.
        x0, y0 = c.at(cx, cy)
        rr = r * c.w
        ys, xs = np.mgrid[0:c.h, 0:c.w]
        co, si = math.cos(math.radians(turn)), math.sin(math.radians(turn))
        u = ((xs - x0) * co + (ys - y0) * si) / rr
        v = (-(xs - x0) * si + (ys - y0) * co) / rr
        tall = np.where(v < 0, 1.42, 1.0)
        d = np.sqrt(u * u + (v / tall) ** 2)
        return np.clip((1 - d) * rr * 0.9 + 0.5, 0, 1), u, v

    eggs = [
        (0.335, 0.4, 0.066, -8, (186, 244, 220), (48, 160, 144), (255, 255, 255), "bands"),
        (0.5, 0.42, 0.074, 4, (255, 240, 168), (232, 168, 54), (255, 112, 142), "zigzag"),
        (0.665, 0.4, 0.066, 10, (222, 200, 255), (120, 90, 204), (255, 240, 150), "dots"),
    ]
    for cx, cy, r, turn, lit, shade, paint, pattern in eggs:
        shape, u, v = egg(cx, cy, r, turn)
        c.shadow(shape, dx=12, dy=26, sigma=18, strength=0.4)
        c.plush(shape, lit, shade, puff=24, depth=1.2)
        if pattern == "bands":
            marks = ((np.abs(v + 0.55) < 0.11) | (np.abs(v - 0.2) < 0.13)).astype(np.float64)
        elif pattern == "zigzag":
            wave = np.abs(((u * 2.6) % 1.0) - 0.5) * 0.7
            marks = ((np.abs(v + 0.3 - wave) < 0.1) | (np.abs(v - 0.42 - wave) < 0.1)).astype(np.float64)
        else:
            marks = np.zeros_like(u)
            for du, dv in ((-0.45, -0.55), (0.3, -0.75), (0.5, -0.1), (-0.15, -0.05), (-0.5, 0.45), (0.2, 0.5)):
                marks = np.maximum(marks, ((u - du) ** 2 + (v - dv) ** 2 < 0.03).astype(np.float64))
        # The paint takes the egg's own light, so it wraps round with it.
        lightness = blur(shape, 24) * shape
        gy, gx = np.gradient(lightness)
        facing = np.clip(0.9 - (gx * LIGHT[0] + gy * LIGHT[1]) * 50, 0.72, 1)
        c.lay(np.asarray(paint)[None, None, :] * facing[..., None], blur(marks, 1.5) * shape * 0.92)


def lunar_new_year(c):
    """Three red paper lanterns on a cord strung over the sofa, the largest in the middle."""
    gold, gold_shade = (255, 220, 120), (190, 120, 24)
    red, deep, crease = (255, 104, 76), (150, 8, 26), (110, 4, 20)
    aspect = c.w / c.sh

    def cord_at(x):
        # The cord sags a little between the top corners.
        return -0.585 + 0.045 * (1 - (2 * x - 1) ** 2)

    cord = c.stroke([(x / 20, cord_at(x / 20)) for x in range(-1, 22)], 0.008)
    c.lay(gold_shade, cord, behind=True)
    c.lay(gold, np.clip(cord - np.roll(cord, 2, axis=0), 0, 1) * 0.8, behind=True)

    for cx, r in ((0.5, 0.086), (0.2, 0.062), (0.8, 0.062)):
        ry = r * 0.8
        top = cord_at(cx)
        cy = top + (r * 0.34 + ry) * aspect
        # A short string from the cord to the lantern's top cap.
        c.lay(gold_shade, c.stroke([(cx, top), (cx, cy - ry * aspect)], 0.006), behind=True)
        body = c.ellipse(cx, cy, r, ry)
        c.glow(body, (255, 140, 80), sigma=30, strength=0.3, behind=True)
        c.plush(body, red, deep, puff=30 * r / 0.086, depth=1.2, behind=True)
        # The candle inside warms the middle of the paper.
        c.lay((255, 176, 92), blur(c.ellipse(cx - r * 0.1, cy - ry * 0.05 * aspect, r * 0.5, ry * 0.55), 22 * r / 0.086) * body * 0.3, behind=True)
        # The ribs under the paper run from cap to cap, closer together towards the sides.
        ribs = np.zeros((c.h, c.w))
        for share in (0.34, 0.66, 0.9):
            inner = c.ellipse(cx, cy, r * share, ry * 0.985)
            ribs = np.maximum(ribs, np.clip(inner - blur(inner, 1.6), 0, 1) * 3.0)
        middle = c.stroke([(cx, cy - ry * aspect), (cx, cy + ry * aspect)], 0.0035)
        ribs = np.maximum(ribs, middle)
        c.lay(crease, np.clip(blur(ribs, 1.2), 0, 1) * body * 0.5, behind=True)
        for sign, wide in ((-1, 0.5), (1, 0.44)):
            y = cy + sign * ry * aspect * 0.98
            cap = c.stroke([(cx - r * wide, y), (cx + r * wide, y)], r * 0.3)
            c.plush(cap, gold, gold_shade, puff=7, depth=1.2, behind=True)
        # Under the lantern, a knot and a tassel that fans out a little as it falls.
        foot = cy + ry * aspect * 0.98
        knot = c.ellipse(cx, foot + r * 0.36 * aspect, r * 0.14, r * 0.14)
        c.plush(knot, gold, gold_shade, puff=5, behind=True)
        y0, y1 = foot + r * 0.5 * aspect, foot + r * 1.2 * aspect
        tassel = c.polygon([(cx - r * 0.1, y0), (cx + r * 0.1, y0), (cx + r * 0.2, y1), (cx - r * 0.2, y1)])
        tassel = np.clip(blur(tassel, 2) * 1.5 - 0.25, 0, 1)
        c.plush(tassel, (255, 96, 70), (160, 10, 30), puff=8, depth=1.2, behind=True)
        band = c.stroke([(cx - r * 0.12, y0 + r * 0.12 * aspect), (cx + r * 0.12, y0 + r * 0.12 * aspect)], r * 0.13)
        c.plush(band, gold, gold_shade, puff=4, behind=True)


def diwali(c):
    """Three clay lamps burning along the top of the sofa's back."""
    clay, clay_shade = (232, 142, 84), (128, 52, 28)
    gold = (255, 214, 120)
    aspect = c.w / c.sh
    ys = np.mgrid[0:c.h, 0:c.w][0]
    for cx, r in ((0.5, 0.084), (0.29, 0.068), (0.71, 0.068)):
        # The lamp's lip sits a little above the sofa, and its bowl rests on the back.
        lip = -0.012 - r * 0.42 * aspect
        _, lip_px = c.at(cx, lip)
        flame_top = lip - r * 1.75 * aspect
        flame = np.zeros((c.h, c.w))
        steps = 40
        for i in range(steps):
            t = i / steps
            # A flame is widest low down and draws to a point, leaning a touch.
            wide = r * 0.34 * math.sin(math.pi * min(1.0, t * 1.25 + 0.12)) ** 0.8 * (1 - t) ** 0.6
            if wide < 0.004:
                continue
            y = lip - r * 0.1 * aspect + (flame_top - lip) * t
            x = cx + r * 0.06 * math.sin(t * 2.4)
            flame = np.maximum(flame, c.ellipse(x, y, wide, wide))
        halo = blur(flame, 60 * r / 0.084)
        c.lay((255, 132, 44), np.clip(halo * 2.6, 0, 0.6), behind=True)
        c.glow(flame, (255, 176, 70), sigma=14 * r / 0.084, strength=0.85)
        c.lay((255, 156, 44), flame)
        # The heart of the flame burns paler than its edge.
        core = np.clip(blur(flame, 7 * r / 0.084) * 2.2 - 1.05, 0, 1) * flame
        c.lay((255, 244, 190), core)
        # The bowl is the lower half of a round shape, pinched to a spout at one side.
        bowl = c.ellipse(cx, lip, r, r * 0.62) * np.clip((ys - lip_px) / 2.0 + 0.5, 0, 1)
        spout = c.polygon([(cx + r * 0.72, lip), (cx + r * 1.28, lip - r * 0.06 * aspect), (cx + r * 0.8, lip + r * 0.3 * aspect)])
        bowl = np.clip(blur(np.maximum(bowl, spout), 1.5) * 1.4 - 0.2, 0, 1)
        c.shadow(bowl, dx=8, dy=16, sigma=12, strength=0.34)
        c.plush(bowl, clay, clay_shade, puff=16 * r / 0.07, depth=1.25)
        # The oil inside catches the flame, and a painted band runs round the bowl.
        oil = c.ellipse(cx, lip + r * 0.03 * aspect, r * 0.86, r * 0.13)
        c.lay((120, 44, 20), oil * 0.9)
        c.lay(gold, blur(c.ellipse(cx, lip + r * 0.03 * aspect, r * 0.4, r * 0.07), 3) * 0.85)
        dots = np.zeros((c.h, c.w))
        for k in range(-2, 3):
            dots = np.maximum(dots, c.ellipse(cx + k * r * 0.3, lip + (r * 0.3 - abs(k) * r * 0.045) * aspect, r * 0.06, r * 0.06))
        c.lay(gold, dots * bowl)


def kids(c):
    """A teddy bear sitting on the seat, for Kids mode."""
    cx, seat, z = 0.5, 0.61, 1.16
    k = c.w / c.sh * z
    lit, shade = (238, 184, 120), (148, 88, 46)
    cream, cream_shade = (255, 236, 200), (216, 168, 116)
    dark = (64, 36, 26)

    def part(dx, up, rx, ry, turn=0.0):
        # Placed from the middle of the bear and up from the seat, both in shares of the sofa's width.
        return c.ellipse(cx + dx * z, seat - up * k, rx * z, ry * z, turn)

    body = part(0, 0.105, 0.088, 0.1)
    head = part(0, 0.262, 0.086, 0.08)
    ears = [part(side * 0.066, 0.326, 0.034, 0.034) for side in (-1, 1)]
    arms = [part(side * 0.092, 0.135, 0.034, 0.062, side * 24) for side in (-1, 1)]
    feet = [part(side * 0.078, 0.036, 0.046, 0.05, side * -10) for side in (-1, 1)]
    whole = np.maximum.reduce([body, head, *ears, *arms, *feet])
    c.shadow(whole, dx=14, dy=26, sigma=20, strength=0.42)
    for ear, side in zip(ears, (-1, 1)):
        c.plush(ear, lit, shade, puff=12)
        c.plush(part(side * 0.066, 0.324, 0.018, 0.018), cream, cream_shade, puff=8)
    c.plush(body, lit, shade, puff=26, depth=1.1)
    c.plush(part(0, 0.1, 0.05, 0.062), cream, cream_shade, puff=20, depth=0.6)
    for arm in arms:
        c.lay(shade, np.clip(blur(arm, 5) * 1.2, 0, 1) * body * 0.45)
        c.plush(arm, lit, shade, puff=14, depth=1.1)
    for foot, side in zip(feet, (-1, 1)):
        c.lay(shade, np.clip(blur(foot, 5) * 1.2, 0, 1) * body * 0.45)
        c.plush(foot, lit, shade, puff=16, depth=1.1)
        c.plush(part(side * 0.078, 0.034, 0.027, 0.03, side * -10), cream, cream_shade, puff=12, depth=0.5)
    c.lay(shade, np.clip(blur(head, 6) * 1.2, 0, 1) * body * 0.5)
    c.plush(head, lit, shade, puff=26, depth=1.1)
    c.plush(part(0, 0.236, 0.04, 0.032), cream, cream_shade, puff=14, depth=0.7)
    c.lay(dark, part(0, 0.25, 0.015, 0.011))
    c.lay(dark, c.stroke([(cx, seat - 0.24 * k), (cx, seat - 0.226 * k)], 0.005 * z))
    c.lay(dark, c.stroke([(cx - 0.014 * z, seat - 0.222 * k), (cx, seat - 0.216 * k), (cx + 0.014 * z, seat - 0.222 * k)], 0.005 * z))
    for side in (-1, 1):
        c.lay(dark, part(side * 0.036, 0.282, 0.0105, 0.0115))
        c.lay((255, 255, 255), part(side * 0.036 - 0.003, 0.286, 0.0034, 0.0034) * 0.9)


DRAW = {"kids": kids, "new_year": new_year, "lunar_new_year": lunar_new_year, "valentines": valentines, "easter": easter, "halloween": halloween, "diwali": diwali, "christmas": christmas}


def render(sofa_pre, which):
    """The mark for one holiday as a premultiplied picture, `1 + HEADROOM` times the sofa's height."""
    canvas = Canvas(sofa_pre)
    DRAW[which](canvas)
    return canvas.result()


def sheet(path):
    """Every mark at the About page's size and the top bar's, on the darkest wall, to look over."""
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import make
    pre = make.load_sofa()
    names = [n for n in ("kids",) + HOLIDAYS if n in DRAW]
    big, small = 520, 112
    row = round(big * pre.shape[0] * (1 + HEADROOM) / pre.shape[1]) + 30
    column = big + small + 90
    out = Image.new("RGBA", (column * 2, row * ((len(names) + 1) // 2)), (22, 16, 34, 255))
    for i, name in enumerate(names):
        marked = render(pre, name)
        for width, x in ((big, 20), (small, big + 50)):
            out.alpha_composite(make.sofa_at(marked, width), (x + column * (i % 2), (i // 2) * row + 15))
    out.convert("RGB").save(path)


if __name__ == "__main__":
    sheet(sys.argv[1] if len(sys.argv) > 1 else "holidays.png")
