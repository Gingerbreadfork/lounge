"""Draws the README's pictures as SVGs, from the app's own fonts, icons and colours.

    python3 tools/readme-art.py [name ...] [--freeze SECONDS --out DIR]

Each picture goes to docs/readme/<name>.svg; with no names, all of them. Five move (hero, glance,
themes, remote, sandbox) and one is still (scenes). Text is written as outlines, since an SVG shown as an
image cannot load a font, and photographs are embedded from docs/readme/art: the made-up films'
artwork, and one capture of each screensaver scene taken on a TV in the Dusk theme. --freeze
writes each moving picture stopped at that moment of its loop, for looking at a single frame.
Needs fonttools.
"""
import base64
import os
import re
import subprocess
import sys

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DESIGN = os.path.join(ROOT, "android/core/design/src/main")
OUT = os.path.join(ROOT, "docs/readme")
ART = os.path.join(OUT, "art")


def num(v):
    return ("%.1f" % v).rstrip("0").rstrip(".").replace("-0", "0") if abs(v) >= 0.05 else "0"


class Face:
    """One of the app's fonts, for writing a line of text as a path."""

    def __init__(self, name):
        self.font = TTFont(os.path.join(DESIGN, "res/font", name + ".ttf"))
        self.glyphs = self.font.getGlyphSet()
        self.cmap = self.font.getBestCmap()
        self.upm = self.font["head"].unitsPerEm
        self.weight = self.font["OS/2"].usWeightClass
        self.other = None

    def glyph(self, c):
        """The glyph for `c` and the units its em has. A character the app's font lacks, such as
        a Chinese one, comes from this machine's own font, as it does from the TV's on a TV."""
        if ord(c) in self.cmap:
            return self.glyphs, self.glyphs[self.cmap[ord(c)]], self.upm
        if self.other is None:
            self.other = Fallback(self.weight)
        return self.other.glyphs, self.other.glyphs[self.other.cmap[ord(c)]], self.other.upm

    def width(self, text, size, tracking=0.0):
        def advance(c):
            _, glyph, upm = self.glyph(c)
            return glyph.width * (size / upm) + tracking * size

        return sum(advance(c) for c in text) - tracking * size

    def path(self, text, size, x, y, tracking=0.0, anchor="start"):
        """The outlines of `text` with its baseline at y. `tracking` is in ems."""
        if anchor != "start":
            w = self.width(text, size, tracking)
            x -= w if anchor == "end" else w / 2
        commands = []
        for c in text:
            glyphs, glyph, upm = self.glyph(c)
            scale = size / upm
            pen = SVGPathPen(glyphs, ntos=num)
            glyph.draw(TransformPen(pen, (scale, 0, 0, -scale, x, y)))
            commands.append(pen.getCommands())
            x += glyph.width * scale + tracking * size
        return "".join(commands)


class Fallback:
    """This machine's font for Chinese, found by fontconfig, at a weight."""

    def __init__(self, weight):
        found = subprocess.run(["fc-match", "--format=%{file}\n%{index}", ":lang=zh-cn"], capture_output=True, text=True).stdout.split("\n")
        if len(found) != 2 or not os.path.exists(found[0]):
            sys.exit("a line has a character the app's fonts lack, and fontconfig names no font for Chinese")
        font = TTFont(found[0], fontNumber=int(found[1]) & 0xFFFF)
        self.glyphs = font.getGlyphSet(location={"wght": weight}) if "fvar" in font else font.getGlyphSet()
        self.cmap = font.getBestCmap()
        self.upm = font["head"].unitsPerEm


STYLES = {
    "display": ("bricolage_display_xl", 72, -0.02),
    "displayL": ("bricolage_display_l", 48, -0.015),
    "headline": ("bricolage_headline", 34, -0.01),
    "clock": ("bricolage_clock", 40, 0),
    "title": ("figtree_semibold", 28, 0),
    "body": ("figtree_regular", 26, 0),
    "meta": ("figtree_medium", 24, 0),
    "caption": ("figtree_medium", 22, 0.01),
}
FACES = {}


def face(name):
    if name not in FACES:
        FACES[name] = Face(name)
    return FACES[name]


def text(s, style, x, y, fill, anchor="start", size=None, extra=""):
    """A line in one of the app's type styles, as outlines with its baseline at y."""
    name, default, tracking = STYLES[style]
    d = face(name).path(s, size or default, x, y, tracking, anchor)
    return f'<path d="{d}" fill="{fill}"{extra}/>'


def text_width(s, style, size=None):
    name, default, tracking = STYLES[style]
    return face(name).width(s, size or default, tracking)


def themes():
    """Every theme's colours, in the order Settings lists them, read from Colors.kt."""
    source = open(os.path.join(DESIGN, "kotlin/tv/lounge/design/Colors.kt")).read()
    out = {}
    for name, base, body in re.findall(r"val (\w+) = (?:LoungeColors|(\w+)\.copy)\((.*?)\n        \)", source, re.S):
        colours = dict(out[base]) if base else {}
        colours.update({k: "#" + v[2:] for k, v in re.findall(r"(\w+) = Color\(0x([0-9A-Fa-f]{8})\)", body)})
        colours.setdefault("horizon", colours["velvet"])
        out[name] = colours
    return out


def icon(name, x, y, size, colour):
    """One of the app's icons from Icons.kt, on its 28-unit grid."""
    source = open(os.path.join(DESIGN, "kotlin/tv/lounge/design/Icons.kt")).read()
    body = re.search(r'icon\("%s"\) \{(.*?)\n        \}\n    \}' % name, source, re.S).group(1)
    letters = {"moveTo": "M", "lineTo": "L", "curveTo": "C", "close": "Z"}
    paths = []
    for kind, builder in re.findall(r"\b(stroke|fill) \{(.*?)\}", body, re.S):
        parts = []
        for fn, args in re.findall(r"(moveTo|lineTo|arcTo|curveTo|close)\(([^)]*)\)", builder):
            a = [v.strip().rstrip("f") for v in args.split(",")] if args.strip() else []
            if fn == "arcTo":
                parts.append(f"A{a[0]} {a[1]} {a[2]} {int(a[3] == 'true')} {int(a[4] == 'true')} {a[5]} {a[6]}")
            else:
                parts.append(letters[fn] + " ".join(a))
        d = " ".join(parts)
        paths.append(f'<path d="{d}" fill="{colour}"/>' if kind == "fill" else f'<path d="{d}" fill="none" stroke="{colour}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>')
    return f'<g transform="translate({num(x)} {num(y)}) scale({size / 28:.4g})">{"".join(paths)}</g>'


def picture(path):
    data = base64.b64encode(open(path, "rb").read()).decode()
    kind = "png" if path.endswith(".png") else "jpeg"
    return f"data:image/{kind};base64,{data}"


def keyframes(name, loop, stops):
    """A CSS animation from (seconds, declarations) stops over a loop of `loop` seconds."""
    body = " ".join(f"{t / loop * 100:.2f}% {{{css}}}" for t, css in stops)
    return f"@keyframes {name} {{{body}}}"


def sheet(loop, rules, frames, freeze):
    """The stylesheet: every animation runs the same loop, and stops for people who ask for less motion."""
    css = [f".m{{animation-duration:{loop}s;animation-iteration-count:infinite;animation-timing-function:cubic-bezier(.3,0,.2,1)}}"]
    css += rules + frames
    if freeze is None:
        css.append("@media (prefers-reduced-motion:reduce){.m{animation:none!important}}")
    else:
        css.append(f".m{{animation-play-state:paused!important;animation-delay:-{freeze}s!important}}")
    return "<style>" + "".join(css) + "</style>"


ON_LIGHT = "#1A1016"


HOME_W, HOME_H = 1920, 964
FILMS = [
    dict(key="a", art="static-bloom", light="#B464A4", title="Static Bloom", by="2025, Tomas Ilunga", left="1 hour 6 minutes left", seen=0.37),
    dict(key="b", art="mother-of-moths", light="#B49A64", title="Mother of Moths", by="2026, Saoirse Kell", left="37 minutes left", seen=0.69),
]


def home(LOOP, to_b, to_a, small=False):
    """
    The home screen on the app's own 1920-wide grid, with focus on the second film of the strip. At
    `to_b` seconds focus steps left to the first, and at `to_a` back again. Returns the definitions,
    the drawing, the style rules, the keyframes, and the function that times a change between the two.
    """
    c = themes()["Dusk"]
    W, H = HOME_W, HOME_H
    films = FILMS

    def on(key, lead=0.0, fade=0.5, shown="opacity:1", hidden="opacity:0"):
        """Stops for something that is `shown` while the film `key` is in focus."""
        if key == "a":
            return [(0, shown), (to_b + lead, shown), (to_b + lead + fade, hidden), (to_a + lead, hidden), (to_a + lead + fade, shown), (LOOP, shown)]
        return [(0, hidden), (to_b + lead, hidden), (to_b + lead + fade, shown), (to_a + lead, shown), (to_a + lead + fade, hidden), (LOOP, hidden)]

    defs, body, rules, frames = [], [], [], []
    defs.append('<clipPath id="stage"><rect x="704" y="136" width="1120" height="630" rx="24"/></clipPath>')
    defs.append(f'<linearGradient id="wall" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{c["velvet"]}"/><stop offset="1" stop-color="{c["horizon"]}"/></linearGradient>')
    defs.append('<radialGradient id="vignette" cx=".5" cy=".5" r=".72"><stop offset=".6" stop-color="#1A1016" stop-opacity="0"/><stop offset="1" stop-color="#1A1016" stop-opacity=".45"/></radialGradient>')
    for f in films:
        defs.append(f'<radialGradient id="spill-{f["key"]}"><stop offset="0" stop-color="{f["light"]}" stop-opacity=".4"/><stop offset=".55" stop-color="{f["light"]}" stop-opacity=".14"/><stop offset="1" stop-color="{f["light"]}" stop-opacity="0"/></radialGradient>')
        defs.append(f'<radialGradient id="glow-{f["key"]}"><stop offset="0" stop-color="{f["light"]}" stop-opacity=".5"/><stop offset="1" stop-color="{f["light"]}" stop-opacity="0"/></radialGradient>')
        defs.append(f'<image id="art-{f["key"]}" width="1120" height="630" href="{picture(os.path.join(ART, f["art"] + ("-small" if small else "") + ".jpg"))}"/>')

    body.append(f'<rect width="{W}" height="{H}" fill="url(#wall)"/>')
    # The light on the wall: one wash for each film, and the one in focus is lit.
    for i, f in enumerate(films):
        k = f["key"]
        tile_x = 56 + 256 * (1 - i) + 116
        body.append(
            f'<g class="m" id="light-{k}" opacity="{1 - i}">'
            f'<ellipse cx="700" cy="440" rx="760" ry="520" fill="url(#spill-{k})"/>'
            f'<ellipse cx="1300" cy="460" rx="780" ry="470" fill="url(#spill-{k})" opacity=".55"/>'
            f'<ellipse cx="{tile_x}" cy="866" rx="250" ry="150" fill="url(#glow-{k})"/></g>'
        )
        rules.append(f"#light-{k}{{animation-name:light-{k}}}")
        frames.append(keyframes(f"light-{k}", LOOP, on(k, fade=0.9)))

    # The top bar, as one group.
    bar = [f'<image x="96" y="61" width="58" height="31.3" href="{picture(os.path.join(ART, "sofa.png"))}"/>', text("Lounge", "headline", 166, 88, c["limelight"], size=29)]
    for name, label, x in [("search", "Search", 976), ("mic", "Speak", 1148), ("tv", "TV controls", 1311), ("settings", "Settings", 1533)]:
        bar += [icon(name, x, 65, 26, c["dust"]), text(label, "meta", x + 38, 86, c["dust"])]
    bar.append(text("12:10", "clock", 1824, 92, c["limelight"], anchor="end"))
    body.append(f'<g id="top-bar">{"".join(bar)}</g>')

    # The playbill: what the Stage says about the film in focus.
    body.append(text("Nightfall", "meta", 96, 159, c["dust"]))
    body.append(text("Continue watching", "meta", 96, 366, c["dust"]))
    body.append(text("You were watching this", "caption", 96, 756, c["dust"]))
    body.append(f'<rect x="96" y="632" width="420" height="5" rx="2.5" fill="{c["limelight"]}" opacity=".24"/>')
    for i, f in enumerate(films):
        k = f["key"]
        label_w = text_width("Continue", "title")
        parts = [
            text(f["title"], "display", 94, 522, c["limelight"]),
            text(f["by"], "body", 96, 580, c["limelight"]),
            text(f["left"], "meta", 96, 614, c["dust"]),
            f'<rect x="96" y="632" width="{num(420 * f["seen"])}" height="5" rx="2.5" fill="{c["houselight"]}"/>',
            f'<rect x="96" y="662" width="{num(label_w + 64)}" height="56" rx="28" fill="{f["light"]}"/>',
            text("Continue", "title", 128, 700, ON_LIGHT),
        ]
        body.append(f'<g class="m" id="copy-{k}" opacity="{1 - i}">{"".join(parts)}</g>')
        rules.append(f"#copy-{k}{{animation-name:copy-{k}}}")
        frames.append(keyframes(f"copy-{k}", LOOP, on(k, lead=0.12 if k == "b" else 0.0, fade=0.34, shown="opacity:1;transform:translateY(0)", hidden="opacity:0;transform:translateY(10px)")))

    # The Stage's picture.
    body.append(f'<g clip-path="url(#stage)"><use href="#art-a" x="704" y="136"/><g class="m" id="art-top" opacity="0"><use href="#art-b" x="704" y="136"/><rect x="704" y="136" width="1120" height="630" fill="url(#vignette)"/></g></g>')
    rules.append("#art-top{animation-name:art-top}")
    frames.append(keyframes("art-top", LOOP, on("b", fade=0.6)))

    # The strip: six to carry on with, and the TV's own controls.
    # Each tile is drawn about its own middle, so growing it needs no origin.
    defs.append('<clipPath id="tile"><rect x="-116" y="-65" width="232" height="130" rx="12"/></clipPath>')
    for i in range(6):
        if i < 2:
            k = "ba"[i]
            seen = films[1 - i]["seen"]
            inner = (
                f'<use href="#art-{k}" transform="translate(-116 -65.25) scale({232 / 1120:.5f})"/>'
                f'<rect x="-100" y="48" width="200" height="4" rx="2" fill="{c["limelight"]}" opacity=".3"/>'
                f'<rect x="-100" y="48" width="{num(200 * seen)}" height="4" rx="2" fill="{c["houselight"]}"/>'
            )
        else:
            inner = f'<image x="-116" y="-65" width="232" height="130" href="{picture(os.path.join(ART, f"strip-{i + 1}.jpg"))}"/>'
        dim = f'<rect class="m" id="dim-{i}" x="-116" y="-65" width="232" height="130" fill="#000" opacity="{[0.14, 0, 0.14, 0.22, 0.22, 0.22][i]}"/>'
        body.append(f'<g transform="translate({56 + 256 * i + 116} 863)"><g class="m" id="tile-{i}" clip-path="url(#tile)">{inner}{dim}</g></g>')
    # Focus on a tile: it grows a little, and its neighbours keep more of their light than the rest.
    grow, rest = "transform:scale(1.06)", "transform:scale(1)"
    rules.append("#tile-0{animation-name:tile-0}#tile-1{animation-name:tile-1;transform:scale(1.06)}")
    frames.append(keyframes("tile-0", LOOP, on("b", fade=0.24, shown=grow, hidden=rest)))
    frames.append(keyframes("tile-1", LOOP, on("a", fade=0.24, shown=grow, hidden=rest)))
    for i, (when_a, when_b) in enumerate([(0.14, 0), (0, 0.14), (0.14, 0.22)]):
        rules.append(f"#dim-{i}{{animation-name:dim-{i}}}")
        frames.append(keyframes(f"dim-{i}", LOOP, on("a", fade=0.3, shown=f"opacity:{when_a}", hidden=f"opacity:{when_b}")))
    # The rim, which steps from one tile to the next.
    body.append(f'<rect class="m" id="rim" x="{56 + 256 - 7 + 1.5}" y="{798 - 4 + 1.5}" width="{246 - 3}" height="{138 - 3}" rx="12.5" fill="none" stroke="{c["limelight"]}" stroke-opacity=".62" stroke-width="3"/>')
    rules.append("#rim{animation-name:rim}")
    frames.append(keyframes("rim", LOOP, on("a", fade=0.24, shown="transform:translateX(0)", hidden="transform:translateX(-256px)")))

    body.append(f'<rect x="1592" y="798" width="232" height="130" rx="12" fill="{c["curtain"]}"/>')
    body.append(icon("tv", 1610, 847, 28, c["houselight"]))
    body.append(text("TV controls", "title", 1654, 860, c["limelight"]))
    body.append(text("Living room", "meta", 1654, 891, c["dust"]))

    return defs, body, rules, frames, on


def during(loop, spans, shown="opacity:1", hidden="opacity:0", fade=0.3):
    """Stops for something that is `shown` in each (start, end) span of the loop and `hidden` outside them."""
    stops = [(0, hidden)]
    for start, end in spans:
        stops += [(start, hidden), (start + fade, shown), (end, shown), (end + fade, hidden)]
    return stops + [(loop, hidden)]


def stepping(loop, steps, end, settle=0.2):
    """Stops for a value that changes at each (time, declarations) step, holds the last until `end`, then goes back to the first."""
    stops = [(0, steps[0][1])]
    for (at, css), (until, _) in zip(steps, steps[1:] + [(end, None)]):
        stops += [(at + settle, css), (until, css)]
    return stops + [(end + settle, steps[0][1]), (loop, steps[0][1])]


ROW = [
    dict(art="hymn-for-the-drowned", light="#38B7C0"),
    dict(art="cinder-saints", light="#F0762C"),
    dict(art="neon-vigil", light="#E052A4"),
    dict(art="carrion-bloom", light="#A6C64E"),
    dict(art="sign-off", light="#B48A52"),
]


def hero(freeze=None):
    """
    A turn round the home screen: focus runs along the strip and the wall takes each film's colour,
    the Stage lowers to the rows, a tile's menu opens, and the lights go down into the screensaver.
    """
    c = themes()["Dusk"]
    W, H, LOOP = 1920, 1080, 18.0
    left_at, right_at = 1.5, 2.8
    lower, moves, menu, back, raise_at = 4.0, [5.0, 5.8, 6.6], 7.5, 9.2, 9.8
    idle, saver, second, ends = 11.0, 11.8, 14.2, 17.2
    defs, up, rules, frames, _ = home(LOOP, left_at, right_at)
    bar = next(part for part in up if part.startswith('<g id="top-bar">'))
    up = [part for part in up[1:] if part is not bar]
    body = []

    def moving(ident, stops, shape):
        rules.append(f"#{ident}{{animation-name:{ident}}}")
        frames.append(keyframes(ident, LOOP, stops))
        return shape

    defs.append(f'<clipPath id="screen"><rect width="{W}" height="{H}" rx="30"/></clipPath>')
    body.append(f'<rect width="{W}" height="{H}" fill="url(#wall)"/>')

    # The row under the strip, which shows its top edge while the Stage is up.
    up.append(text("Continue watching", "headline", 96, 992, c["limelight"], extra=' opacity=".6"'))
    defs.append('<clipPath id="peek"><rect width="384" height="216" rx="12"/></clipPath>')
    for i in range(5):
        ref = ["#art-b", "#art-a"][i] if i < 2 else None
        inner = f'<use href="{ref}" transform="scale({384 / 1120:.5f})"/>' if ref else f'<image width="384" height="216" href="{picture(os.path.join(ART, f"strip-{i + 1}.jpg"))}"/>'
        up.append(f'<g transform="translate({96 + 408 * i} 1018)" clip-path="url(#peek)" opacity=".8">{inner}</g>')

    # With the Stage up: everything home() drew, which leaves upward when focus goes down into the rows.
    seen, gone = "opacity:1;transform:translateY(0)", "opacity:0;transform:translateY(-70px)"
    body.append(moving("up", [(0, seen), (lower, seen), (lower + 0.4, gone), (raise_at, gone), (raise_at + 0.45, seen), (LOOP, seen)], f'<g class="m" id="up">{"".join(up)}</g>'))

    # The top bar stays through both, under the dimming a menu brings.
    body.append(bar)

    # With the Stage lowered: its band, and the rows under it.
    down = []
    spans = list(zip([lower] + moves, moves + [raise_at]))
    for f, (film, span) in enumerate(zip(ROW, spans)):
        defs.append(f'<radialGradient id="row-light-{f}"><stop offset="0" stop-color="{film["light"]}" stop-opacity=".46"/><stop offset=".5" stop-color="{film["light"]}" stop-opacity=".15"/><stop offset="1" stop-color="{film["light"]}" stop-opacity="0"/></radialGradient>')
        down.append(moving(f"row-light-{f}", during(LOOP, [span], fade=0.35), f'<ellipse class="m" id="row-light-{f}" cx="{288 + 408 * f}" cy="540" rx="720" ry="470" fill="url(#row-light-{f})" opacity="0"/>'))
    defs.append(f'<radialGradient id="band-light" cx=".58" cy=".5" r=".6"><stop offset="0" stop-color="{FILMS[0]["light"]}" stop-opacity=".62"/><stop offset="1" stop-color="{FILMS[0]["light"]}" stop-opacity="0"/></radialGradient>')
    defs.append('<linearGradient id="band-warm" x1="0" x2="1"><stop offset=".55" stop-color="#C8764E" stop-opacity="0"/><stop offset="1" stop-color="#C8764E" stop-opacity=".42"/></linearGradient>')
    down.append(f'<rect x="96" y="136" width="1728" height="200" rx="24" fill="{c["curtain"]}"/><rect x="96" y="136" width="1728" height="200" rx="24" fill="url(#band-light)"/><rect x="96" y="136" width="1728" height="200" rx="24" fill="url(#band-warm)"/>')
    down.append(text(FILMS[0]["title"], "displayL", 143, 230, c["limelight"]))
    down.append(f'<rect x="144" y="270" width="300" height="5" rx="2.5" fill="{c["limelight"]}" opacity=".24"/><rect x="144" y="270" width="{num(300 * FILMS[0]["seen"])}" height="5" rx="2.5" fill="{c["houselight"]}"/>')
    down.append(text(FILMS[0]["left"], "meta", 466, 281, c["dust"]))
    down.append(text("Just added", "headline", 96, 400, c["limelight"]))
    down.append(text("After midnight", "headline", 96, 706, c["limelight"], extra=' opacity=".6"'))

    defs.append('<clipPath id="wide"><rect x="-192" y="-108" width="384" height="216" rx="12"/></clipPath>')
    focus = list(zip([lower] + moves, range(4)))
    for i, film in enumerate(ROW):
        w = 192 if i == 4 else 384
        defs.append(f'<image id="row-{i}" x="-192" y="-108" width="{w}" height="216" href="{picture(os.path.join(ART, film["art"] + ".jpg"))}"/>')
        shade = lambda f: 0 if f == i else 0.14 if abs(f - i) == 1 else 0.22
        dim = moving(f"shade-{i}", stepping(LOOP, [(at, f"opacity:{shade(f)}") for at, f in focus], raise_at + 0.5), f'<rect class="m" id="shade-{i}" x="-192" y="-108" width="384" height="216" fill="#000" opacity="{shade(0)}"/>')
        tile = f'<g class="m" id="wide-{i}" clip-path="url(#wide)"><use href="#row-{i}"/>{dim}</g>'
        if i < 4:
            tile = moving(f"wide-{i}", during(LOOP, [spans[i]], shown="transform:scale(1.06)", hidden="transform:scale(1)", fade=0.2), tile)
        down.append(f'<g transform="translate({288 + 408 * i} 534)">{tile}</g>')
    down.append(moving("wide-rim", stepping(LOOP, [(at, f"transform:translateX({408 * f}px)") for at, f in focus], raise_at + 0.5),
        f'<rect class="m" id="wide-rim" x="{96 - 11.5 + 1.5}" y="{426 - 6.5 + 1.5}" width="{407 - 3}" height="{229 - 3}" rx="12.5" fill="none" stroke="{c["limelight"]}" stroke-opacity=".62" stroke-width="3"/>'))
    defs.append('<clipPath id="poster"><rect width="208" height="312" rx="12"/></clipPath>')
    for i in range(8):
        down.append(f'<g transform="translate({96 + 232 * i} 732)" clip-path="url(#poster)"><image width="{200 if i == 7 else 208}" height="312" preserveAspectRatio="none" href="{picture(os.path.join(ART, "posters", f"{i + 1}.jpg"))}"/><rect width="208" height="312" fill="#000" opacity=".22"/></g>')

    # Holding OK on a tile: the room dims and its menu opens beside it.
    held = [(menu, back)]
    down.append(moving("hush", during(LOOP, held, shown="opacity:.5", fade=0.22), f'<rect class="m" id="hush" width="{W}" height="{H}" fill="{c["velvet"]}" opacity="0"/>'))
    tx = 288 + 408 * 3
    down.append(moving("held", during(LOOP, held, fade=0.22),
        f'<g class="m" id="held" opacity="0"><g transform="translate({tx} 534) scale(1.06)"><use href="#row-3" clip-path="url(#wide)"/></g>'
        f'<rect x="{tx - 203.5 + 1.5}" y="{534 - 114.5 + 1.5}" width="404" height="226" rx="12.5" fill="none" stroke="{c["limelight"]}" stroke-opacity=".62" stroke-width="3"/></g>'))
    mx, my, mw = tx - 204 - 24 - 372, 434, 372
    card = [
        f'<rect x="{mx}" y="{my}" width="{mw}" height="204" rx="22" fill="{c["curtain"]}" stroke="{c["curtainEdge"]}"/>',
        text("Carrion Bloom", "title", mx + 26, my + 50, c["limelight"]),
        f'<rect x="{mx + 12}" y="{my + 72}" width="{mw - 24}" height="58" rx="16" fill="{c["curtainEdge"]}"/>',
        icon("pin", mx + 30, my + 87, 28, c["houselight"]),
        text("Pin to Stage", "title", mx + 76, my + 111, c["limelight"]),
        icon("hide", mx + 30, my + 147, 28, c["dust"]),
        text("Hide", "title", mx + 76, my + 171, c["limelight"]),
    ]
    down.append(moving("menu", during(LOOP, held, shown="opacity:1;transform:translateX(0)", hidden="opacity:0;transform:translateX(18px)", fade=0.22), f'<g class="m" id="menu" opacity="0">{"".join(card)}</g>'))
    body.append(moving("down", during(LOOP, [(lower, raise_at)], shown="opacity:1;transform:translateY(0)", hidden="opacity:0;transform:translateY(90px)", fade=0.45), f'<g class="m" id="down" opacity="0">{"".join(down)}</g>'))

    # The house lights: up when Lounge opens, and down once the remote has been left alone.
    body.append(moving("house", [(0, "opacity:1"), (1.0, "opacity:0"), (idle, "opacity:0"), (idle + 0.8, "opacity:.4"), (ends + 0.4, "opacity:.4"), (ends + 0.41, "opacity:1"), (LOOP, "opacity:1")],
        f'<rect class="m" id="house" width="{W}" height="{H}" fill="#07050F" opacity="0"/>'))

    # The screensaver: two of its scenes in turn, with the clock in a corner.
    scenes_shown = [("aurora", "Aurora", saver, second), ("eclipse", "Eclipse", second, ends)]
    night = [f'<rect width="{W}" height="{H}" fill="#07050F"/>']
    for n, (key, name, start, end) in enumerate(scenes_shown):
        stops = [(0, "opacity:0;transform:scale(1)"), (start - 0.05, "opacity:0;transform:scale(1)"), (start + 1.0, "opacity:1;transform:scale(1.008)"), (ends, "opacity:1;transform:scale(1.05)"), (ends + 0.4, "opacity:0;transform:scale(1.05)"), (LOOP, "opacity:0;transform:scale(1)")]
        night.append(f'<g transform="translate({W / 2} {H / 2})">' + moving(f"scene-{n}", stops, f'<image class="m" id="scene-{n}" x="{-W / 2}" y="{-H / 2}" width="{W}" height="{H}" opacity="0" href="{picture(os.path.join(ART, "scenes", key + "-wide.jpg"))}"/>') + "</g>")
    words = [text("12:10", "clock", 104, 928, c["limelight"]), text("Lounge", "meta", 104, 998, c["dust"])]
    for n, (key, name, start, end) in enumerate(scenes_shown):
        words.append(moving(f"scene-name-{n}", during(LOOP, [(start + 0.5, end)], fade=0.4), f'<g class="m" id="scene-name-{n}" opacity="0">{text(name, "meta", 104, 968, c["limelight"])}</g>'))
    night.append(moving("saver-words", during(LOOP, [(saver + 0.5, ends)], fade=0.4), f'<g class="m" id="saver-words" opacity="0">{"".join(words)}</g>'))
    body.append(moving("night", [(0, "opacity:0"), (saver, "opacity:0"), (saver + 1.0, "opacity:1"), (ends + 0.4, "opacity:1"), (LOOP, "opacity:0")], f'<g class="m" id="night" opacity="0">{"".join(night)}</g>'))

    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" aria-labelledby="t">'
        f"<title id=\"t\">Lounge on a TV. Focus moves along the strip under the Stage and the picture, the title and the colour of the light on the wall change with it. Focus goes down, the Stage lowers to a band, and the light follows focus along a row of new films. Holding OK opens a tile\u2019s menu. Left alone, the lights go down and the screensaver shows two of its scenes.</title>"
        f'{sheet(LOOP, rules, frames, freeze)}<defs>{"".join(defs)}</defs><g clip-path="url(#screen)">{"".join(body)}</g></svg>\n'
    )


def remote(freeze=None):
    """The phone's Remote page beside the TV: a press on the phone moves focus on the TV."""
    c = themes()["Dusk"]
    W, H, LOOP = 1920, 800, 9.0
    left_at, right_at, lag = 2.2, 6.4, 0.3
    defs, scene, rules, frames, on = home(LOOP, left_at + lag, right_at + lag, small=True)
    body = []
    defs.append(f'<clipPath id="room"><rect width="{W}" height="{H}" rx="30"/></clipPath>')
    defs.append(f'<linearGradient id="room-wall" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#0C0919"/><stop offset="1" stop-color="#120B1E"/></linearGradient>')
    body.append(f'<rect width="{W}" height="{H}" fill="url(#room-wall)"/>')

    # The TV on the wall, and the light it throws round itself.
    k, tx, ty = 0.6, 668, 111
    tw, th = HOME_W * k, HOME_H * k
    for f in FILMS:
        body.append(f'<ellipse class="m" id="throw-{f["key"]}" cx="{num(tx + tw / 2)}" cy="{num(ty + th / 2)}" rx="{num(tw * 0.78)}" ry="{num(th * 0.95)}" fill="url(#glow-{f["key"]})" opacity="{0.5 if f["key"] == "a" else 0}"/>')
        rules.append(f'#throw-{f["key"]}{{animation-name:throw-{f["key"]}}}')
        frames.append(keyframes(f'throw-{f["key"]}', LOOP, on(f["key"], fade=0.9, shown="opacity:.5", hidden="opacity:0")))
    body.append(f'<rect x="{tx - 9}" y="{ty - 9}" width="{num(tw + 18)}" height="{num(th + 18)}" rx="20" fill="#030208"/>')
    defs.append(f'<clipPath id="tv"><rect x="{tx}" y="{ty}" width="{num(tw)}" height="{num(th)}" rx="12"/></clipPath>')
    body.append(f'<g clip-path="url(#tv)"><g transform="translate({tx} {ty}) scale({k})">{"".join(scene)}</g></g>')

    # The phone, on its Remote page.
    px, py, pw, ph = 196, 60, 330, 680
    body.append(f'<rect x="{px - 7}" y="{py - 7}" width="{pw + 14}" height="{ph + 14}" rx="52" fill="#030208"/>')
    body.append(f'<rect x="{px}" y="{py}" width="{pw}" height="{ph}" rx="46" fill="{c["velvet"]}"/>')
    body.append(f'<rect x="{px + 0.5}" y="{py + 0.5}" width="{pw - 1}" height="{ph - 1}" rx="45.5" fill="none" stroke="{c["curtainEdge"]}"/>')
    body.append(text("Living room", "meta", px + 26, py + 62, c["dust"], size=16))
    body.append(text("Remote", "displayL", px + 25, py + 100, c["limelight"], size=34))
    cx, cy, key, gap = px + pw / 2, py + 250, 78, 9
    arrows = {"up": (0, -1), "down": (0, 1), "left": (-1, 0), "right": (1, 0)}
    for name, (dx, dy) in arrows.items():
        kx, ky = cx + dx * (key + gap), cy + dy * (key + gap)
        body.append(f'<rect x="{num(kx - key / 2)}" y="{num(ky - key / 2)}" width="{key}" height="{key}" rx="24" fill="{c["curtain"]}" stroke="{c["curtainEdge"]}"/>')
        if name in ("left", "right"):
            at = left_at if name == "left" else right_at
            body.append(f'<rect class="m" id="press-{name}" x="{num(kx - key / 2)}" y="{num(ky - key / 2)}" width="{key}" height="{key}" rx="24" fill="{c["limelight"]}" opacity="0"/>')
            rules.append(f"#press-{name}{{animation-name:press-{name}}}")
            frames.append(keyframes(f"press-{name}", LOOP, [(0, "opacity:0"), (at - 0.02, "opacity:0"), (at + 0.06, "opacity:.34"), (at + 0.5, "opacity:0"), (LOOP, "opacity:0")]))
        if dx:
            tip = f"M{num(kx - dx * 11)} {num(ky)} L{num(kx + dx * 11)} {num(ky)} M{num(kx + dx * 2)} {num(ky - 9)} L{num(kx + dx * 11)} {num(ky)} L{num(kx + dx * 2)} {num(ky + 9)}"
        else:
            tip = f"M{num(kx)} {num(ky - dy * 11)} L{num(kx)} {num(ky + dy * 11)} M{num(kx - 9)} {num(ky + dy * 2)} L{num(kx)} {num(ky + dy * 11)} L{num(kx + 9)} {num(ky + dy * 2)}"
        body.append(f'<path d="{tip}" fill="none" stroke="{c["limelight"]}" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>')
    # OK is lit like the TV's own primary button, in the light of what is in focus.
    for f in FILMS:
        body.append(f'<circle class="m" id="ok-{f["key"]}" cx="{num(cx)}" cy="{num(cy)}" r="{key / 2}" fill="{f["light"]}" opacity="{1 if f["key"] == "a" else 0}"/>')
        rules.append(f'#ok-{f["key"]}{{animation-name:ok-{f["key"]}}}')
        frames.append(keyframes(f'ok-{f["key"]}', LOOP, on(f["key"], fade=0.6)))
    body.append(text("OK", "title", cx, cy + 9, ON_LIGHT, anchor="middle", size=25))
    by = cy + key * 1.5 + gap + 38
    widths = [("Back", 92), ("Home", 96), ("Menu", 92)]
    bx = px + (pw - sum(w for _, w in widths) - 2 * 9) / 2
    for label, w in widths:
        body.append(f'<rect x="{num(bx)}" y="{num(by)}" width="{w}" height="46" rx="23" fill="{c["curtain"]}" stroke="{c["curtainEdge"]}"/>')
        body.append(text(label, "title", bx + w / 2, by + 30, c["limelight"], anchor="middle", size=18))
        bx += w + 9
    fy = by + 74
    # The page carries on under the phone's edge.
    defs.append(f'<clipPath id="phone"><rect x="{px}" y="{py}" width="{pw}" height="{ph}" rx="46"/></clipPath>')
    card = [
        f'<rect x="{px + 16}" y="{num(fy)}" width="{pw - 32}" height="{num(py + ph - fy + 40)}" rx="26" fill="{c["curtain"]}"/>',
        text("Type on the TV", "meta", px + 34, fy + 38, c["dust"], size=16),
        f'<rect x="{px + 32}" y="{num(fy + 56)}" width="{pw - 64}" height="48" rx="14" fill="{c["velvet"]}" stroke="{c["curtainEdge"]}"/>',
        text("Lands in the TV\u2019s focused field", "meta", px + 48, fy + 86, c["dust"], size=15, extra=' opacity=".7"'),
    ]
    body.append(f'<g clip-path="url(#phone)">{"".join(card)}</g>')

    # A press on its way from the phone to the TV.
    y0 = cy
    x0, x1 = px + pw + 22, tx - 26
    body.append(f'<path d="M{x0} {num(y0)} H{x1}" stroke="{c["curtainEdge"]}" stroke-width="2" stroke-dasharray="2 10" stroke-linecap="round"/>')
    body.append(f'<circle class="m" id="press" cx="{x0}" cy="{num(y0)}" r="6" fill="{c["limelight"]}" opacity="0"/>')
    rules.append("#press{animation-name:press}")
    stops = [(0, "opacity:0;transform:translateX(0)")]
    for at in (left_at, right_at):
        stops += [(at, "opacity:0;transform:translateX(0)"), (at + 0.04, "opacity:1;transform:translateX(0)"), (at + lag - 0.04, f"opacity:1;transform:translateX({x1 - x0}px)"), (at + lag, f"opacity:0;transform:translateX({x1 - x0}px)")]
    stops.append((LOOP, f"opacity:0;transform:translateX({x1 - x0}px)"))
    frames.append(keyframes("press", LOOP, stops))

    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" aria-labelledby="t">'
        f'<title id="t">A phone showing Lounge\u2019s Remote page beside a TV on Lounge\u2019s home screen. A press on the phone\u2019s left arrow moves focus on the TV to the film before, and the TV\u2019s picture and light change; a press on the right arrow moves it back.</title>'
        f'{sheet(LOOP, rules, frames, freeze)}<defs>{"".join(defs)}</defs><g clip-path="url(#room)">{"".join(body)}</g></svg>\n'
    )


def sandbox(freeze=None):
    """What a plugin may reach and what it brings: it fetches, publishes, and is stopped at the wall."""
    c = themes()["Dusk"]
    W, H, LOOP = 1920, 770, 10.0
    defs, body, rules, frames = [], [], [], []
    defs.append(f'<clipPath id="room"><rect width="{W}" height="{H}" rx="30"/></clipPath>')
    defs.append(f'<linearGradient id="wall" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{c["velvet"]}"/><stop offset="1" stop-color="{c["horizon"]}"/></linearGradient>')
    defs.append(f'<radialGradient id="warm"><stop offset="0" stop-color="{c["houselight"]}" stop-opacity=".2"/><stop offset="1" stop-color="{c["houselight"]}" stop-opacity="0"/></radialGradient>')
    body.append(f'<rect width="{W}" height="{H}" fill="url(#wall)"/>')
    body.append('<ellipse cx="960" cy="330" rx="620" ry="400" fill="url(#warm)"/>')

    def moving(ident, stops, shape):
        rules.append(f"#{ident}{{animation-name:{ident}}}")
        frames.append(keyframes(ident, LOOP, stops))
        return shape

    # The sandbox, with the plugin in it and the three things it has of its own.
    sx, sy, sw, sh = 650, 150, 620, 400
    body.append(text("The sandbox", "headline", sx, sy - 28, c["limelight"]))
    body.append(text("fuel and memory, both capped", "meta", sx + sw, sy - 28, c["dust"], anchor="end"))
    body.append(f'<rect x="{sx}" y="{sy}" width="{sw}" height="{sh}" rx="30" fill="{c["velvet"]}" fill-opacity=".55" stroke="{c["houselight"]}" stroke-width="3" stroke-dasharray="2 12" stroke-linecap="round"/>')
    body.append(f'<rect x="{sx + 50}" y="{sy + 50}" width="{sw - 100}" height="140" rx="22" fill="{c["curtain"]}" stroke="{c["curtainEdge"]}"/>')
    body.append(f'<g transform="translate({sx + 82} {sy + 86}) scale(2.4)"><path d="M11 5.5 a3 3 0 0 1 6 0 V8 h4.5 a1.5 1.5 0 0 1 1.5 1.5 V13 h-2.5 a3 3 0 0 0 0 6 H23 v3.5 a1.5 1.5 0 0 1 -1.5 1.5 H6.5 A1.5 1.5 0 0 1 5 22.500 V9.500 A1.5 1.5 0 0 1 6.5 8 H11 Z" fill="none" stroke="{c["houselight"]}" stroke-width="1.4" stroke-linejoin="round"/></g>')
    body.append(text("A plugin", "headline", sx + 174, sy + 112, c["limelight"]))
    body.append(text("WebAssembly, in a signed bundle", "meta", sx + 175, sy + 152, c["dust"]))
    px = sx + 50
    for label in ["Its own store", "Its settings", "A log"]:
        w = text_width(label, "meta") + 48
        body.append(f'<rect x="{num(px)}" y="{sy + 236}" width="{num(w)}" height="54" rx="27" fill="none" stroke="{c["curtainEdge"]}" stroke-width="2"/>')
        body.append(text(label, "meta", px + 24, sy + 271, c["limelight"]))
        px += w + 14
    body.append(text("and nothing else of the TV", "meta", sx + 50, sy + 344, c["dust"]))

    # Left: the hosts its manifest names, through the one door.
    body.append(text("The hosts its manifest names", "meta", 96, sy + 78, c["dust"]))
    for i, label in enumerate(["Your media server", "A service you sign in to"]):
        y = sy + 100 + 84 * i
        body.append(f'<rect x="96" y="{y}" width="414" height="64" rx="16" fill="{c["curtain"]}" stroke="{c["curtainEdge"]}"/>')
        body.append(f'<circle cx="128" cy="{y + 32}" r="6" fill="{c["signal"]}"/>')
        body.append(text(label, "title", 150, y + 41, c["limelight"], size=26))
    door = sy + 132
    body.append(f'<rect x="{sx - 6}" y="{door - 26}" width="12" height="52" fill="{c["velvet"]}"/>')
    body.append(f'<path d="M{sx} {door - 26} v-1 M{sx} {door + 26} v1" stroke="{c["houselight"]}" stroke-width="5" stroke-linecap="round"/>')
    body.append(f'<path d="M510 {door} H{sx + 50}" stroke="{c["curtainEdge"]}" stroke-width="2"/>')
    there, back = 1.0, 2.2
    body.append(moving("fetch", [(0, "opacity:0;transform:translateX(0)"), (there, "opacity:0;transform:translateX(0)"), (there + 0.05, "opacity:1;transform:translateX(0)"), (there + 0.9, "opacity:1;transform:translateX(-190px)"), (back, "opacity:1;transform:translateX(-190px)"), (back + 0.9, "opacity:1;transform:translateX(0)"), (back + 1.0, "opacity:0;transform:translateX(0)"), (LOOP, "opacity:0;transform:translateX(0)")],
        f'<circle class="m" id="fetch" cx="{sx + 50}" cy="{door}" r="7" fill="{c["signal"]}" opacity="0"/>'))

    # Right: what it brings to the home screen, arriving once it has fetched.
    ox = 1400
    body.append(f'<path d="M{sx + sw - 50} {door} H{ox - 34} m-12 -10 l12 10 l-12 10" fill="none" stroke="{c["curtainEdge"]}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>')
    arrive = 3.6
    rows = [("Tiles, in rows of its own", sy - 28), ("Spotlights on the Stage", sy + 150), ("Channels in the guide", sy + 328)]
    for n, (label, y) in enumerate(rows):
        parts = [text(label, "meta", ox, y, c["dust"])]
        if n == 0:
            for i in range(3):
                defs.append(f'<clipPath id="out-{i}"><rect x="{ox + 146 * i}" y="{y + 22}" width="132" height="74" rx="9"/></clipPath>')
                parts.append(f'<image x="{ox + 146 * i}" y="{y + 22}" width="132" height="74" clip-path="url(#out-{i})" href="{picture(os.path.join(ART, f"strip-{i + 3}.jpg"))}"/>')
        elif n == 1:
            defs.append(f'<clipPath id="out-stage"><rect x="{ox + 246}" y="{y + 22}" width="178" height="100" rx="12"/></clipPath>')
            parts.append(f'<rect x="{ox}" y="{y + 22}" width="424" height="100" rx="12" fill="{c["curtain"]}"/>')
            parts.append(f'<image x="{ox + 246}" y="{y + 22}" width="178" height="100" preserveAspectRatio="xMidYMid slice" clip-path="url(#out-stage)" href="{picture(os.path.join(ART, "strip-6.jpg"))}"/>')
            parts.append(f'<rect x="{ox + 22}" y="{y + 46}" width="150" height="14" rx="7" fill="{c["limelight"]}"/>')
            parts.append(f'<rect x="{ox + 22}" y="{y + 72}" width="96" height="8" rx="4" fill="{c["dust"]}" opacity=".7"/>')
            parts.append(f'<rect x="{ox + 22}" y="{y + 94}" width="70" height="14" rx="7" fill="{c["houselight"]}"/>')
        else:
            parts.append(f'<rect x="{ox}" y="{y + 22}" width="104" height="60" rx="10" fill="{c["curtain"]}"/>')
            parts.append(f'<circle cx="{ox + 28}" cy="{y + 52}" r="6" fill="{c["ember"]}"/>')
            parts.append(text("Live", "meta", ox + 44, y + 60, c["limelight"], size=22))
            for x0, w0 in [(114, 190), (314, 110)]:
                parts.append(f'<rect x="{ox + x0}" y="{y + 22}" width="{w0}" height="60" rx="10" fill="{c["curtain"]}"/>')
                parts.append(f'<rect x="{ox + x0 + 16}" y="{y + 46}" width="{w0 - 60}" height="10" rx="5" fill="{c["dust"]}" opacity=".7"/>')
        at = arrive + 0.35 * n
        body.append(moving(f"out-row-{n}", [(0, "opacity:1;transform:translateX(0)"), (there - 0.4, "opacity:1;transform:translateX(0)"), (there, "opacity:0;transform:translateX(-18px)"), (at, "opacity:0;transform:translateX(-18px)"), (at + 0.5, "opacity:1;transform:translateX(0)"), (LOOP, "opacity:1;transform:translateX(0)")],
            f'<g class="m" id="out-row-{n}">{"".join(parts)}</g>'))

    # Below: what it cannot reach. One try goes as far as the wall.
    fy = 690
    body.append(f'<path d="M96 {fy - 62} H{W - 96}" stroke="{c["curtainEdge"]}"/>')
    body.append(text("Out of reach", "meta", 96, fy, c["dust"]))
    x = 330
    reach = {}
    for label in ["Android", "The file system", "Sockets", "Other plugins"]:
        body.append(f'<path d="M{x} {fy - 20} l16 16 m0 -16 l-16 16" stroke="{c["ember"]}" stroke-width="3" stroke-linecap="round"/>')
        body.append(text(label, "title", x + 30, fy, c["limelight"], size=26))
        reach[label] = x
        x += text_width(label, "title", 26) + 30 + 64
    tx = sx + sw - 90
    tries = 6.4
    body.append(moving("try", [(0, "opacity:0;transform:translateY(0)"), (tries, "opacity:0;transform:translateY(0)"), (tries + 0.05, "opacity:1;transform:translateY(0)"), (tries + 0.7, f"opacity:1;transform:translateY({sy + sh - (sy + 190) - 12}px)"), (tries + 1.3, f"opacity:1;transform:translateY({sy + sh - (sy + 190) - 12}px)"), (tries + 1.7, f"opacity:0;transform:translateY({sy + sh - (sy + 190) - 12}px)"), (LOOP, "opacity:0;transform:translateY(0)")],
        f'<circle class="m" id="try" cx="{tx}" cy="{sy + 190}" r="7" fill="{c["ember"]}" opacity="0"/>'))
    body.append(moving("wall-says-no", [(0, "opacity:0"), (tries + 0.66, "opacity:0"), (tries + 0.76, "opacity:1"), (tries + 1.3, "opacity:1"), (tries + 1.9, "opacity:0"), (LOOP, "opacity:0")],
        f'<path class="m" id="wall-says-no" d="M{tx - 70} {sy + sh} H{tx + 70}" stroke="{c["ember"]}" stroke-width="5" stroke-linecap="round" opacity="0"/>'))

    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" aria-labelledby="t">'
        f'<title id="t">A plugin inside a sandbox. It has a store of its own, its settings and a log. Through one door it fetches from the hosts its manifest names, and what it fetches becomes tiles in rows of its own, spotlights on the Stage and channels in the guide. Android, the file system, sockets and other plugins are out of its reach: a try at them stops at the sandbox wall.</title>'
        f'{sheet(LOOP, rules, frames, freeze)}<defs>{"".join(defs)}</defs><g clip-path="url(#room)">{"".join(body)}</g></svg>\n'
    )


SCENES = "Ink Current Rain Smoke Embers Shallows Lava Aurora Silk Curtain Moonpath City Record Eclipse Gravity Orbit Tide Lanterns Snow Palace Matinee Noir Jellyfish Dunes".split() + ["Toy Theatre", "Koi", "Deco", "Night Train", "Bounce"]


def scenes(freeze=None):
    """The screensaver's twenty-nine scenes, each as the TV draws it in the Dusk theme. A still picture."""
    c = themes()["Dusk"]
    W, margin, gap, across = 1920, 56, 20, 5
    w = (W - 2 * margin - (across - 1) * gap) / across
    h = w * 9 / 16
    pitch = h + 66
    rows = -(-(len(SCENES) + 1) // across)
    H = round(margin + rows * pitch + 10)
    defs = [f'<clipPath id="room"><rect width="{W}" height="{H}" rx="30"/></clipPath>', f'<clipPath id="cell"><rect width="{num(w)}" height="{num(h)}" rx="14"/></clipPath>']
    body = [f'<rect width="{W}" height="{H}" fill="{c["velvet"]}"/>']
    for i, name in enumerate(SCENES + ["Mix"]):
        x, y = margin + (i % across) * (w + gap), margin + (i // across) * pitch
        if name == "Mix":
            body.append(f'<rect x="{num(x)}" y="{num(y)}" width="{num(w)}" height="{num(h)}" rx="14" fill="{c["curtain"]}" stroke="{c["curtainEdge"]}"/>')
            body.append(text("Every scene in", "meta", x + w / 2, y + h / 2 - 6, c["dust"], anchor="middle"))
            body.append(text("shuffled order", "meta", x + w / 2, y + h / 2 + 26, c["dust"], anchor="middle"))
        else:
            body.append(f'<g transform="translate({num(x)} {num(y)})"><image width="{num(w)}" height="{num(h)}" clip-path="url(#cell)" href="{picture(os.path.join(ART, "scenes", name.lower().replace(" ", "-") + ".jpg"))}"/></g>')
        body.append(text(name, "title", x + 4, y + h + 38, c["limelight"], size=26))
    names = ", ".join(SCENES[:-1]) + " and " + SCENES[-1]
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" aria-labelledby="t">'
        f'<title id="t">The screensaver\u2019s twenty-nine scenes as the TV draws them, each with the clock in a lower corner: {names}. A thirtieth choice, Mix, shows every scene in shuffled order.</title>'
        f'<defs>{"".join(defs)}</defs><g clip-path="url(#room)">{"".join(body)}</g></svg>\n'
    )


THEMES = [
    ("Dusk", "Dusk", "Indigo night, coral lamp"),
    ("House", "House", "Warm plum, tungsten light"),
    ("Hearth", "Hearth", "Umber walls, firelight"),
    ("Opera", "Opera", "Red velvet and gilt"),
    ("Marquee", "Marquee", "Navy, marquee bulbs"),
    ("GreenRoom", "Green room", "Deep green, brass lamp"),
    ("Moonlight", "Moonlight", "Cool slate, moonlight"),
    ("Graphite", "Graphite", "No colour, warm white"),
    ("Cabaret", "Cabaret", "Black violet, pink neon"),
    ("Aquarium", "Aquarium", "Deep teal, a fish tank\u2019s glow"),
    ("Absinthe", "Absinthe", "Dark olive, green-gold glow"),
    ("Ultraviolet", "Ultraviolet", "Near black, a blacklight"),
    ("Blackout", "Blackout", "True black for OLED panels"),
    ("HighContrast", "High contrast", "Bolder text and edges"),
]


def look(freeze=None):
    """The fourteen themes in turn: the walls and the lamp change and nothing else does."""
    palettes = themes()
    W, H, STEP, FADE = 1920, 640, 2.4, 0.6
    LOOP = STEP * len(THEMES)
    first = palettes["Dusk"]
    defs, body, rules, frames = [], [], [], []

    # Everything painted in a theme's colour takes it from `color`, which each role animates.
    for role in ["velvet", "horizon", "curtain", "curtainEdge", "houselight", "dust", "limelight", "ember", "signal"]:
        stops = []
        for i, (key, _, _) in enumerate(THEMES):
            stops += [(i * STEP, f"color:{palettes[key][role]}"), ((i + 1) * STEP - FADE, f"color:{palettes[key][role]}")]
        stops.append((LOOP, f"color:{first[role]}"))
        rules.append(f".{role}{{color:{first[role]};animation-name:{role}}}")
        frames.append(keyframes(role, LOOP, stops))

    defs.append(f'<clipPath id="room"><rect width="{W}" height="{H}" rx="30"/></clipPath>')
    defs.append('<linearGradient id="far" x1="0" y1="0" x2="1" y2="1"><stop offset=".3" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#fff"/></linearGradient>')
    defs.append('<radialGradient id="lamp"><stop offset="0" stop-color="#fff" stop-opacity=".42"/><stop offset=".5" stop-color="#fff" stop-opacity=".13"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>')
    defs.append(f'<mask id="far-mask"><rect width="{W}" height="{H}" fill="url(#far)"/></mask>')
    defs.append('<mask id="lamp-mask"><ellipse cx="1370" cy="250" rx="760" ry="470" fill="url(#lamp)"/></mask>')

    body.append(f'<rect class="m velvet" width="{W}" height="{H}" fill="currentColor"/>')
    body.append(f'<rect class="m horizon" width="{W}" height="{H}" fill="currentColor" mask="url(#far-mask)"/>')
    body.append(f'<rect class="m houselight" width="{W}" height="{H}" fill="currentColor" mask="url(#lamp-mask)"/>')

    # The name and the line under it, as Settings words them.
    for i, (key, name, line) in enumerate(THEMES):
        shown, hidden = "opacity:1;transform:translateY(0)", "opacity:0;transform:translateY(12px)"
        start, end = i * STEP, (i + 1) * STEP - FADE
        if i == 0:
            stops = [(0, shown), (end, shown), (end + 0.25, hidden), (LOOP - 0.3, hidden), (LOOP, shown)]
        else:
            stops = [(0, hidden), (start - 0.3, hidden), (start, shown), (end, shown), (end + 0.25, hidden), (LOOP, hidden)]
        body.append(
            f'<g class="m" id="name-{i}" opacity="{1 if i == 0 else 0}">{text(name, "display", 94, 236, first["limelight"], size=112)}'
            f'<g class="m dust">{text(line, "body", 98, 300, "currentColor", size=34)}</g></g>'
        )
        rules.append(f"#name-{i}{{animation-name:name-{i}}}")
        frames.append(keyframes(f"name-{i}", LOOP, stops))

    # A corner of the home screen: the parts a theme paints.
    x, y = 1130, 104
    body.append(f'<rect class="m curtain" x="{x}" y="{y}" width="694" height="300" rx="24" fill="currentColor"/>')
    body.append(f'<rect class="m curtainEdge" x="{x + 0.5}" y="{y + 0.5}" width="693" height="299" rx="23.5" fill="none" stroke="currentColor"/>')
    body.append(f'<g class="m dust">{text("Continue watching", "meta", x + 44, y + 62, "currentColor")}</g>')
    body.append(text("The Ninth Lamp", "displayL", x + 43, y + 122, first["limelight"]))
    body.append(f'<g class="m dust">{text("48 minutes left", "meta", x + 44, y + 166, "currentColor")}</g>')
    body.append(f'<rect x="{x + 44}" y="{y + 186}" width="420" height="5" rx="2.5" fill="{first["limelight"]}" opacity=".24"/>')
    body.append(f'<rect class="m houselight" x="{x + 44}" y="{y + 186}" width="232" height="5" rx="2.5" fill="currentColor"/>')
    label = text_width("Continue", "title")
    body.append(f'<rect class="m houselight" x="{x + 44}" y="{y + 214}" width="{num(label + 64)}" height="56" rx="28" fill="currentColor"/>')
    body.append(text("Continue", "title", x + 76, y + 252, ON_LIGHT))
    body.append(f'<circle class="m ember" cx="{x + 520}" cy="{y + 242}" r="6" fill="currentColor"/>')
    body.append(f'<g class="m ember">{text("Live", "meta", x + 536, y + 250, "currentColor")}</g>')
    body.append(f'<g class="m signal">{text("On", "meta", x + 612, y + 250, "currentColor")}</g>')

    # One swatch for each theme: its wall with its lamp on it. The rim stands on the one showing.
    for i, (key, name, _) in enumerate(THEMES):
        p = palettes[key]
        cx = 96 + 124 * i
        defs.append(f'<linearGradient id="chip-{i}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{p["velvet"]}"/><stop offset="1" stop-color="{p["horizon"]}"/></linearGradient>')
        body.append(f'<rect x="{cx}" y="480" width="108" height="72" rx="12" fill="url(#chip-{i})"/>')
        body.append(f'<rect x="{cx + 0.5}" y="480.5" width="107" height="71" rx="11.5" fill="none" stroke="{p["curtainEdge"]}"/>')
        body.append(f'<circle cx="{cx + 54}" cy="516" r="11" fill="{p["houselight"]}"/>')
    stops = []
    for i in range(len(THEMES)):
        stops += [(i * STEP, f"transform:translateX({124 * i}px)"), ((i + 1) * STEP - 0.24, f"transform:translateX({124 * i}px)")]
    stops.append((LOOP, "transform:translateX(0)"))
    body.append(f'<rect class="m" id="chip-rim" x="91.5" y="475.5" width="117" height="81" rx="15.5" fill="none" stroke="{first["limelight"]}" stroke-opacity=".8" stroke-width="3"/>')
    rules.append("#chip-rim{animation-name:chip-rim}")
    frames.append(keyframes("chip-rim", LOOP, stops))

    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" aria-labelledby="t">'
        f'<title id="t">The fourteen themes one after another: Dusk, House, Hearth, Opera, Marquee, Green room, Moonlight, Graphite, Cabaret, Aquarium, Absinthe, Ultraviolet, Blackout and High contrast. Each changes the colour of the wall and of the lamp, and the rest of the screen stays as it is.</title>'
        f'{sheet(LOOP, rules, frames, freeze)}<defs>{"".join(defs)}</defs><g clip-path="url(#room)">{"".join(body)}</g></svg>\n'
    )


PLUGINS = (
    "Jellyfin|Plex|Emby|Kodi|Stremio|IPTV playlist|Trakt|Twitch|YouTube|Home Assistant|"
    "Spotify|Podcasts|Internet radio|Tvheadend|HDHomeRun|Channels DVR|NextPVR|Simkl|Nuvio|Moonlight|"
    "Sonarr and Radarr|Seerr|Audiobookshelf|Immich photos|Internet Archive|Weather|Calendar|Crypto prices|News feeds|Art mode|AI model"
).split("|")
# Each poster's own colour, as the home screen would throw it on the wall.
POSTER_LIGHTS = {1: "#8B58B7", 2: "#B79361", 5: "#B74642"}


def glance(freeze=None):
    """
    The key features as one wall of tiles, lit by the Stage's picture: its light falls across the
    others and changes with the film. The phone's tile works the rest: a press there moves the
    Stage's focus, presses its button or lights the TV's sound buttons. Every tile is drawn from
    the app's own parts.
    """
    c = themes()["Dusk"]
    every = themes()
    # Twelve seconds, told from the phone: a press there, and a quarter of a second later the TV answers.
    LOOP, to_b, to_a = 12, 1.45, 7.45
    TAPS = [(1.2, "right"), (3.6, "ok"), (5.6, "louder"), (7.2, "left"), (10.2, "mute")]
    ANSWER = 0.25
    W, M, G = 1920, 56, 20
    films = FILMS

    def on(key, lead=0.0, fade=0.9, shown="opacity:1", hidden="opacity:0"):
        if key == "a":
            return [(0, shown), (to_b + lead, shown), (to_b + lead + fade, hidden), (to_a + lead, hidden), (to_a + lead + fade, shown), (LOOP, shown)]
        return [(0, hidden), (to_b + lead, hidden), (to_b + lead + fade, shown), (to_a + lead, shown), (to_a + lead + fade, hidden), (LOOP, hidden)]

    defs, body, rules, frames = [], [], [], []
    # Names set out as chips beside a tile's own words: in as few lines as hold them, and those lines even.
    chip_left, chip_room = M + 440, W - M - 36 - (M + 440)

    def chips_for(names):
        widths = [text_width(name, "meta", 22) + 34 for name in names]

        def wrapped(limit):
            rows, used = [[]], 0
            for name, cw in zip(names, widths):
                if rows[-1] and used + cw > limit:
                    rows.append([])
                    used = 0
                rows[-1].append((name, chip_left + used, cw))
                used += cw + 8
            return rows

        rows = wrapped(chip_room)
        # Narrow the lines while they stay as few, so the last is not left with a couple.
        for limit in range(int(chip_room), 0, -4):
            if len(wrapped(limit)) > len(rows):
                break
            rows = wrapped(limit)
        return rows, max(180, 36 + len(rows) * 40 + (len(rows) - 1) * 8 + 36)

    plugin_rows, plugins_h = chips_for(PLUGINS)
    # The languages as Settings lists them, each in its own words.
    languages = re.findall(r'Shipped\("[^"]+", "([^"]+)"\)', open(os.path.join(DESIGN, "kotlin/tv/lounge/design/Language.kt")).read())
    language_rows, languages_h = chips_for(languages)
    cards = dict(
        stage=(M, M, 1184, 560),
        resume=(M + 1184 + G, M, 604, 270),
        rows=(M + 1184 + G, M + 270 + G, 604, 270),
        phone=(M, M + 560 + G, 392, 700),
        light=(M + 392 + G, M + 560 + G, 792, 340),
        live=(M + 392 + G + 792 + G, M + 560 + G, 584, 340),
        tv=(M + 392 + G, M + 560 + G + 340 + G, 584, 340),
        saver=(M + 392 + G + 584 + G, M + 560 + G + 340 + G, 792, 340),
        plugins=(M, M + 560 + G + 700 + G, 1808, plugins_h),
        languages=(M, M + 560 + G + 700 + G + plugins_h + G, 1808, languages_h),
    )
    H = cards["languages"][1] + cards["languages"][3] + M

    defs.append(f'<clipPath id="room"><rect width="{W}" height="{H}" rx="30"/></clipPath>')
    defs.append(f'<linearGradient id="wall" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{c["velvet"]}"/><stop offset="1" stop-color="{c["horizon"]}"/></linearGradient>')
    for f in films:
        k = f["key"]
        defs.append(f'<radialGradient id="spill-{k}"><stop offset="0" stop-color="{f["light"]}" stop-opacity=".78"/><stop offset=".45" stop-color="{f["light"]}" stop-opacity=".3"/><stop offset="1" stop-color="{f["light"]}" stop-opacity="0"/></radialGradient>')
        defs.append(f'<image id="art-{k}" width="1120" height="630" href="{picture(os.path.join(ART, f["art"] + ".jpg"))}"/>')
    for name, (x, y, w, h) in cards.items():
        defs.append(f'<clipPath id="in-{name}"><rect x="{x}" y="{y}" width="{w}" height="{h}" rx="26"/></clipPath>')

    body.append(f'<rect width="{W}" height="{H}" fill="url(#wall)"/>')
    # The light on the wall comes from the Stage's picture and reaches the tiles around it.
    sx, sy = 900, 340
    for i, f in enumerate(films):
        k = f["key"]
        body.append(
            f'<g class="m" id="light-{k}" opacity="{1 - i}">'
            f'<ellipse cx="{sx}" cy="{sy}" rx="1180" ry="760" fill="url(#spill-{k})"/>'
            f'<ellipse cx="{sx + 380}" cy="{sy + 640}" rx="980" ry="640" fill="url(#spill-{k})" opacity=".55"/></g>'
        )
        rules.append(f"#light-{k}{{animation-name:light-{k}}}")
        frames.append(keyframes(f"light-{k}", LOOP, on(k)))

    def card(name, title, line, under=""):
        """A tile: its ground, anything that lies `under` its words, its rim, its name and its one line."""
        x, y, w, h = cards[name]
        return (
            f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="26" fill="{c["curtain"]}" fill-opacity=".62"/>{under}'
            f'<rect x="{x + 0.75}" y="{y + 0.75}" width="{w - 1.5}" height="{h - 1.5}" rx="25.25" fill="none" stroke="{c["limelight"]}" stroke-opacity=".09" stroke-width="1.5"/>'
            + text(title, "displayL", x + 36, y + 74, c["limelight"], size=44)
            + text(line, "body", x + 37, y + 117, c["dust"], size=30)
        )

    # The Stage: one thing to carry on with, its picture the lamp for the whole wall.
    x, y, w, h = cards["stage"]
    # Its picture fills the tile's far side from edge to edge, and fades into the words.
    ah = h
    aw = ah * 16 / 9
    ax, ay = x + w - aw, y
    defs.append(f'<linearGradient id="into-words" x1="0" x2="1"><stop offset="0" stop-color="{c["curtain"]}"/><stop offset=".4" stop-color="{c["curtain"]}" stop-opacity=".9"/><stop offset="1" stop-color="{c["curtain"]}" stop-opacity="0"/></linearGradient>')
    place = f'transform="translate({num(ax)} {ay}) scale({aw / 1120:.5f})"'
    stage_art = (
        f'<g clip-path="url(#in-stage)"><use href="#art-a" {place}/><use class="m" id="art-top" opacity="0" href="#art-b" {place}/>'
        f'<rect x="{num(ax - 2)}" y="{y}" width="660" height="{h}" fill="url(#into-words)"/></g>'
    )
    rules.append("#art-top{animation-name:art-top}")
    frames.append(keyframes("art-top", LOOP, on("b", fade=0.7)))
    body.append(card("stage", "The Stage", "What you were watching, up front.", under=stage_art))
    body.append(text("Continue watching", "meta", x + 37, y + 258, c["dust"]))
    body.append(f'<rect x="{x + 37}" y="{y + 386}" width="360" height="5" rx="2.5" fill="{c["limelight"]}" opacity=".24"/>')
    for i, f in enumerate(films):
        k = f["key"]
        size = min(60, 60 * 400 / text_width(f["title"], "display", 60))
        label_w = text_width("Continue", "title")
        parts = [
            text(f["title"], "display", x + 35, y + 322, c["limelight"], size=size),
            text(f["left"], "meta", x + 37, y + 366, c["limelight"]),
            f'<rect x="{x + 37}" y="{y + 386}" width="{num(360 * f["seen"])}" height="5" rx="2.5" fill="{c["houselight"]}"/>',
            f'<g transform="translate({num(x + 37 + (label_w + 64) / 2)} {y + 446})"><g class="m press">'
            f'<rect x="{num(-(label_w + 64) / 2)}" y="-28" width="{num(label_w + 64)}" height="56" rx="28" fill="{f["light"]}"/>'
            + text("Continue", "title", -(label_w + 64) / 2 + 32, 10, ON_LIGHT)
            + "</g></g>",
        ]
        body.append(f'<g class="m" id="copy-{k}" opacity="{1 - i}">{"".join(parts)}</g>')
        rules.append(f"#copy-{k}{{animation-name:copy-{k}}}")
        frames.append(keyframes(f"copy-{k}", LOOP, on(k, lead=0.1 if k == "b" else 0.0, fade=0.4)))

    # The phone's OK presses the Stage's button.
    ok_at = next(at for at, key in TAPS if key == "ok") + ANSWER
    rules.append(".press{animation-name:press}")
    frames.append(keyframes("press", LOOP, [(0, "transform:scale(1)"), (ok_at, "transform:scale(1)"), (ok_at + 0.12, "transform:scale(.92)"), (ok_at + 0.4, "transform:scale(1)"), (LOOP, "transform:scale(1)")]))

    # Continue watching: the strip, running on past the tile's edge.
    x, y, w, h = cards["resume"]
    body.append(card("resume", "Continue watching", "One list, not one per app."))
    strip = [("art-a", 0.37), ("art-b", 0.69), ("strip-3", 0.2), ("strip-5", 0.55)]
    tiles = []
    for i, (art, seen) in enumerate(strip):
        tx, ty, tw, th = x + 36 + i * 196, y + 146, 180, 101
        defs.append(f'<clipPath id="strip-{i}"><rect x="{tx}" y="{ty}" width="{tw}" height="{th}" rx="10"/></clipPath>')
        # The first two are the films the Stage shows in turn, and the one it shows is in focus.
        dim = f' class="m" id="strip-dim-{i}"' if i < 2 else ""
        if i < 2:
            rules.append(f"#strip-dim-{i}{{animation-name:strip-dim-{i}}}")
            frames.append(keyframes(f"strip-dim-{i}", LOOP, on("ab"[i], fade=0.3, shown="opacity:0", hidden="opacity:.2")))
        inner = (
            f'<use href="#{art}" transform="translate({tx} {ty}) scale({tw / 1120:.5f})"/>'
            if art.startswith("art-")
            else f'<image x="{tx}" y="{ty}" width="{tw}" height="{th}" preserveAspectRatio="xMidYMid slice" href="{picture(os.path.join(ART, art + ".jpg"))}"/>'
        )
        tiles.append(
            f'<g clip-path="url(#strip-{i})">{inner}<rect{dim} x="{tx}" y="{ty}" width="{tw}" height="{th}" fill="#000" opacity="{0 if i == 0 else 0.2}"/></g>'
            f'<rect x="{tx + 12}" y="{ty + th - 14}" width="{tw - 24}" height="4" rx="2" fill="{c["limelight"]}" opacity=".3"/>'
            f'<rect x="{tx + 12}" y="{ty + th - 14}" width="{num((tw - 24) * seen)}" height="4" rx="2" fill="{c["houselight"]}"/>'
        )
    tx, ty = x + 36, y + 146
    tiles.append(f'<rect class="m" id="strip-rim" x="{tx - 4.5}" y="{ty - 4.5}" width="189" height="110" rx="13" fill="none" stroke="{c["limelight"]}" stroke-opacity=".7" stroke-width="3"/>')
    rules.append("#strip-rim{animation-name:strip-rim}")
    frames.append(keyframes("strip-rim", LOOP, on("a", fade=0.3, shown="transform:translateX(0)", hidden="transform:translateX(196px)")))
    body.append(f'<g clip-path="url(#in-resume)">{"".join(tiles)}</g>')

    # Your rows: apps in an order of your own, one of them picked up to move.
    x, y, w, h = cards["rows"]
    body.append(card("rows", "Your rows", "Pin, move and hide."))
    apps = [("play", "#3A2A7A"), ("controller", "#7A2A52"), ("guide", "#2A5A7A"), ("frame", "#7A5A2A")]
    row = []
    # The app in hand is drawn last, so it passes over the one it changes places with.
    for i, (glyph, fill) in sorted(enumerate(apps), key=lambda app: app[0] == 1):
        tx, ty, tw, th = x + 36 + i * 150, y + 152, 136, 77
        held = i == 1
        # The app in hand is carried one place along and back, and the one beside it makes way.
        row.append(f'<g class="m" id="app-{i}">')
        if i in (1, 2):
            rules.append(f"#app-{i}{{animation-name:app-{i}}}")
            frames.append(keyframes(f"app-{i}", LOOP, during(LOOP, [(2.6, 8.8)], shown=f"transform:translateX({150 if held else -150}px)", hidden="transform:translateX(0)", fade=0.45)))
        if held:
            ty -= 16
            row.append(f'<rect x="{tx - 2}" y="{ty + 10}" width="{tw + 4}" height="{th + 4}" rx="12" fill="#000" opacity=".4"/>')
        row.append(f'<rect x="{tx}" y="{ty}" width="{tw}" height="{th}" rx="10" fill="{fill}" opacity="{1 if held else 0.82}"/>')
        row.append(icon(glyph, tx + tw / 2 - 17, ty + th / 2 - 17, 34, c["limelight"]))
        if held:
            row.append(f'<rect x="{tx - 4.5}" y="{ty - 4.5}" width="{tw + 9}" height="{th + 9}" rx="13" fill="none" stroke="{c["houselight"]}" stroke-width="3"/>')
            row.append(f'<circle cx="{tx + tw - 4}" cy="{ty + 4}" r="17" fill="{c["houselight"]}"/>' + icon("pin", tx + tw - 15, ty - 7, 22, ON_LIGHT))
        row.append("</g>")
    body.append(f'<g clip-path="url(#in-rows)">{"".join(row)}</g>')

    # The phone: the remote page as a phone shows it, running off the foot of its tile.
    x, y, w, h = cards["phone"]
    body.append(card("phone", "Phone remote", "A page the TV serves."))
    pw, ph = 268, 580
    px, py = x + (w - pw) / 2, y + 156
    defs.append(f'<clipPath id="screen"><rect x="{num(px)}" y="{py}" width="{pw}" height="{ph}" rx="30"/></clipPath>')
    body.append(
        f'<g clip-path="url(#in-phone)">'
        f'<rect x="{num(px - 9)}" y="{py - 9}" width="{pw + 18}" height="{ph + 18}" rx="39" fill="{c["velvet"]}" stroke="{c["curtainEdge"]}" stroke-width="2"/>'
        f'<image x="{num(px)}" y="{py}" width="{pw}" height="{ph}" clip-path="url(#screen)" href="{picture(os.path.join(ART, "phone-remote.jpg"))}"/>'
        "PHONE_TAPS</g>"
    )
    # Where each button sits in the phone's picture, which is 468 wide.
    buttons = dict(left=(110, 306), ok=(234, 306), right=(358, 306), mute=(343, 641), louder=(417, 641))
    taps = []
    for i, (at, key) in enumerate(TAPS):
        bx, by = (v * pw / 468 for v in buttons[key])
        # A finger's mark: the button brightens, and a ring opens out from it and is gone.
        taps.append(
            f'<g transform="translate({num(px + bx)} {num(py + by)})">'
            f'<circle class="m" id="touch-{i}" r="27" fill="{c["limelight"]}" opacity="0"/>'
            f'<circle class="m" id="ring-{i}" r="30" fill="none" stroke="{c["limelight"]}" stroke-width="3" opacity="0"/></g>'
        )
        rules.append(f"#touch-{i}{{animation-name:touch-{i}}}#ring-{i}{{animation-name:ring-{i}}}")
        frames.append(keyframes(f"touch-{i}", LOOP, [(0, "opacity:0"), (at, "opacity:0"), (at + 0.07, "opacity:.42"), (at + 0.34, "opacity:0"), (LOOP, "opacity:0")]))
        still, wide = "opacity:0;transform:scale(.55)", "opacity:0;transform:scale(1.75)"
        frames.append(keyframes(f"ring-{i}", LOOP, [(0, still), (at, still), (at + 0.06, "opacity:.95;transform:scale(.7)"), (at + 0.6, wide), (LOOP, wide)]))
    body[-1] = body[-1].replace("PHONE_TAPS", "".join(taps))

    # Lit by the artwork: three posters, each throwing its own colour, over the fourteen themes.
    x, y, w, h = cards["light"]
    body.append(card("light", "Lit by the artwork", "Fourteen themes."))
    lit = []
    for i, n in enumerate(POSTER_LIGHTS):
        tw, th = 116, 174
        tx, ty = x + w - 44 - (3 - i) * (tw + 20) + 20, y + 124
        defs.append(f'<radialGradient id="poster-{n}"><stop offset="0" stop-color="{POSTER_LIGHTS[n]}" stop-opacity=".75"/><stop offset="1" stop-color="{POSTER_LIGHTS[n]}" stop-opacity="0"/></radialGradient>')
        defs.append(f'<clipPath id="poster-clip-{n}"><rect x="{tx}" y="{ty}" width="{tw}" height="{th}" rx="10"/></clipPath>')
        # Focus goes along the three in turn, and each one's light comes up as it does.
        span = [(i * LOOP / 3, (i + 1) * LOOP / 3 - 0.35)]
        lit.append(f'<ellipse class="m" id="poster-light-{n}" opacity=".3" cx="{tx + tw / 2}" cy="{ty + th - 6}" rx="{tw * 0.95}" ry="{th * 0.62}" fill="url(#poster-{n})"/>')
        lit.append(f'<image x="{tx}" y="{ty}" width="{tw}" height="{th}" clip-path="url(#poster-clip-{n})" preserveAspectRatio="xMidYMid slice" href="{picture(os.path.join(ART, "posters", f"{n}.jpg"))}"/>')
        lit.append(f'<rect class="m" id="poster-rim-{n}" opacity="0" x="{tx - 4.5}" y="{ty - 4.5}" width="{tw + 9}" height="{th + 9}" rx="13" fill="none" stroke="{c["limelight"]}" stroke-opacity=".7" stroke-width="3"/>')
        rules.append(f"#poster-light-{n}{{animation-name:poster-light-{n}}}#poster-rim-{n}{{animation-name:poster-rim-{n}}}")
        frames.append(keyframes(f"poster-light-{n}", LOOP, during(LOOP, span, hidden="opacity:.3", fade=0.35)))
        frames.append(keyframes(f"poster-rim-{n}", LOOP, during(LOOP, span, fade=0.35)))
    names = list(every)
    for i, name in enumerate(names):
        t = every[name]
        cx, cy = x + 36 + 18 + (i % 7) * 45, y + 210 + (i // 7) * 48
        lit.append(f'<circle cx="{cx}" cy="{cy}" r="18" fill="{t["velvet"]}" stroke="{c["limelight"]}" stroke-opacity=".22" stroke-width="1.5"/><circle cx="{cx}" cy="{cy}" r="7.5" fill="{t["houselight"]}"/>')
    body.append(f'<g clip-path="url(#in-light)">{"".join(lit)}</g>')

    # Live TV: a corner of the guide, with the present as a line of house light.
    x, y, w, h = cards["live"]
    body.append(card("live", "Live TV and a guide", "Tuner and plugin channels."))
    gx, gy, gw = x + 36, y + 150, w - 72
    guide = []
    for i, label in enumerate(["9:00", "9:30", "10:00"]):
        guide.append(text(label, "caption", gx + 76 + i * (gw - 76) / 3, gy + 4, c["dust"], size=20))
    listings = [
        ("#7A2A52", [(0, 0.72, "Night Bus"), (0.72, 1.2, "The Late Round")]),
        ("#2A5A7A", [(0, 0.2, ""), (0.2, 1.2, "Small Hours")]),
        ("#7A5A2A", [(0, 0.32, "Harbour"), (0.32, 0.92, "Sign-off"), (0.92, 1.2, "")]),
    ]
    now = 0.6
    for r, (logo, shows) in enumerate(listings):
        ry = gy + 18 + r * 50
        guide.append(f'<rect x="{gx}" y="{ry}" width="60" height="42" rx="8" fill="{logo}"/>')
        for a, b, title in shows:
            cx0, cx1 = gx + 76 + a * (gw - 76), gx + 76 + b * (gw - 76)
            live = a <= now < b
            guide.append(f'<rect x="{num(cx0)}" y="{ry}" width="{num(cx1 - cx0 - 6)}" height="42" rx="8" fill="{c["velvet"]}" opacity="{0.85 if live else 0.5}"/>')
            if live:
                guide.append(f'<rect x="{num(cx0 + 8)}" y="{ry + 40}" width="{num(cx1 - cx0 - 22)}" height="2" fill="{c["houselight"]}"/>')
            if title:
                guide.append(text(title, "meta", cx0 + 14, ry + 29, c["limelight"] if live else c["dust"], size=21))
    nx = gx + 76 + now * (gw - 76)
    guide.append(f'<rect x="{num(nx - 1)}" y="{gy + 12}" width="2" height="162" fill="{c["houselight"]}"/>')
    # The mark of the present beats slowly, as something live does.
    guide.append(f'<g transform="translate({num(nx)} {gy + 12})"><circle class="m" id="now-halo" r="5" fill="{c["houselight"]}" opacity="0"/><circle r="5" fill="{c["houselight"]}"/></g>')
    rules.append("#now-halo{animation-name:now-halo}")
    beats = []
    for k in range(int(LOOP / 2)):
        beats += [(k * 2, "opacity:.7;transform:scale(1)"), (k * 2 + 1.3, "opacity:0;transform:scale(3.2)"), (k * 2 + 1.99, "opacity:0;transform:scale(1)")]
    frames.append(keyframes("now-halo", LOOP, beats + [(LOOP, "opacity:.7;transform:scale(1)")]))
    body.append(f'<g clip-path="url(#in-live)">{"".join(guide)}</g>')

    # The whole TV: inputs under the names of what is plugged in, and the set's own controls.
    x, y, w, h = cards["tv"]
    body.append(card("tv", "The whole TV", "Inputs, power and sound."))
    tv = []
    for i, (name, port, lit_up) in enumerate([("Console", "HDMI 1", True), ("Blu-ray", "HDMI 2", False)]):
        tx, ty = x + 36 + i * 262, y + 156
        tv.append(f'<rect x="{tx}" y="{ty}" width="246" height="76" rx="12" fill="{c["velvet"]}" opacity=".8"/>')
        tv.append(icon("hdmi", tx + 18, ty + 24, 28, c["houselight"] if lit_up else c["dust"]))
        tv.append(text(name, "title", tx + 62, ty + 36, c["limelight"], size=24) + text(port, "meta", tx + 62, ty + 62, c["dust"], size=20))
    for i, glyph in enumerate(["power", "volume", "mute", "sleep"]):
        bx, by = x + 36 + i * 72, y + 252
        tv.append(f'<circle cx="{bx + 28}" cy="{by + 28}" r="28" fill="{c["velvet"]}" opacity=".8"/>')
        # A press of the phone's sound buttons lights the TV's own.
        pressed = [at + ANSWER for at, key in TAPS if key == {"volume": "louder", "mute": "mute"}.get(glyph)]
        if pressed:
            tv.append(f'<circle class="m" id="lit-{glyph}" cx="{bx + 28}" cy="{by + 28}" r="28" fill="{c["houselight"]}" opacity="0"/>')
            rules.append(f"#lit-{glyph}{{animation-name:lit-{glyph}}}")
            frames.append(keyframes(f"lit-{glyph}", LOOP, during(LOOP, [(at, at + 0.45) for at in pressed], shown="opacity:.5", fade=0.12)))
        tv.append(icon(glyph, bx + 15, by + 15, 26, c["limelight"]))
    body.append(f'<g clip-path="url(#in-tv)">{"".join(tv)}</g>')

    # The screensaver: three of its scenes, one over another.
    x, y, w, h = cards["saver"]
    body.append(card("saver", "Screensaver", "Nineteen scenes, or your art."))
    saver = []
    for i, name in enumerate(["aurora", "lava", "eclipse"]):
        tw, th = 244, 137
        tx, ty = x + w - 40 - tw - i * 110, y + 62 + i * 60
        defs.append(f'<clipPath id="scene-{i}"><rect x="{tx}" y="{ty}" width="{tw}" height="{th}" rx="14"/></clipPath>')
        saver.append(f'<rect x="{tx - 3}" y="{ty + 6}" width="{tw + 6}" height="{th + 4}" rx="16" fill="#000" opacity=".45"/>')
        saver.append(f'<image x="{tx}" y="{ty}" width="{tw}" height="{th}" clip-path="url(#scene-{i})" preserveAspectRatio="xMidYMid slice" href="{picture(os.path.join(ART, "scenes", name + ".jpg"))}"/>')
        if i == 2:
            # The one in front gives way to another scene for a while, as the screensaver's Mix does.
            saver.append(f'<image class="m" id="scene-next" opacity="0" x="{tx}" y="{ty}" width="{tw}" height="{th}" clip-path="url(#scene-{i})" preserveAspectRatio="xMidYMid slice" href="{picture(os.path.join(ART, "scenes", "silk.jpg"))}"/>')
            rules.append("#scene-next{animation-name:scene-next}")
            frames.append(keyframes("scene-next", LOOP, during(LOOP, [(4.4, 10.4)], fade=1.0)))
    body.append(f'<g clip-path="url(#in-saver)">{"".join(saver)}</g>')

    # The plugins and the languages, every one by name.
    for name, title, line, rows in [
        ("plugins", "Plugins", "Sandboxed and signed.", plugin_rows),
        ("languages", "Languages", "The TV\u2019s own, or yours.", language_rows),
    ]:
        x, y, w, h = cards[name]
        body.append(card(name, title, line))
        chips = []
        for r, row in enumerate(rows):
            cy = y + (h - len(rows) * 40 - (len(rows) - 1) * 8) / 2 + r * 48
            for label, cx, cw in row:
                chips.append(f'<rect x="{num(cx)}" y="{num(cy)}" width="{num(cw)}" height="40" rx="20" fill="{c["velvet"]}" opacity=".75"/>' + text(label, "meta", cx + 17, cy + 27.5, c["limelight"], size=22))
        body.append("".join(chips))

    features = (
        "The Stage: what you were watching, up front. Continue watching: one list, not one per app. Your rows: pin, move and hide. "
        "Phone remote: a page the TV serves. Lit by the artwork, with fourteen themes. Live TV and a guide, from the tuner and from plugins. "
        "The whole TV: inputs, power and sound. A screensaver of twenty-nine scenes or your own art. "
        "Plugins, sandboxed and signed: " + ", ".join(PLUGINS[:-1]) + " and " + PLUGINS[-1] + ". "
        "Languages, the TV\u2019s own or yours: " + ", ".join(languages[:-1]) + " and " + languages[-1] + "."
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" aria-labelledby="t">'
        f'<title id="t">Lounge at a glance. {features}</title>'
        f'{sheet(LOOP, rules, frames, freeze)}<defs>{"".join(defs)}</defs><g clip-path="url(#room)">{"".join(body)}</g></svg>\n'
    )


PICTURES = {"hero": hero, "glance": glance, "themes": look, "remote": remote, "sandbox": sandbox, "scenes": scenes}


def main(argv):
    freeze = float(argv[argv.index("--freeze") + 1]) if "--freeze" in argv else None
    out = argv[argv.index("--out") + 1] if "--out" in argv else OUT
    skip = {argv[i + 1] for i, a in enumerate(argv) if a in ("--freeze", "--out")}
    names = [a for a in argv if not a.startswith("--") and a not in skip] or list(PICTURES)
    os.makedirs(out, exist_ok=True)
    for name in names:
        if name not in PICTURES:
            sys.exit(f"No picture named {name}; there are {', '.join(PICTURES)}")
        path = os.path.join(out, name + ("" if freeze is None else f"-{freeze:g}") + ".svg")
        with open(path, "w") as f:
            f.write(PICTURES[name](freeze))
        print(f"{path}: {os.path.getsize(path) // 1024} KB")


if __name__ == "__main__":
    main(sys.argv[1:])
