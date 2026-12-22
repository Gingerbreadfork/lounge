# Lounge — Design system

This document is the authority for how Lounge looks, moves, sounds and speaks. Code follows it; when code and this document disagree, fix the code or change this document deliberately, never silently. Working title throughout: Lounge.

## 1. The idea

**The room is dark. The content is the light.**

A living room at night is a dim space with one bright thing in it. Lounge treats the home screen the same way. The backdrop is a deep, warm dark (velvet, not black). Artwork is the only light source: the focused tile is brightest, it spills coloured light onto the backdrop and its neighbours, and everything else sits a step back as if the house lights were down. Move the focus and the light moves with it.

That is the one bold idea. Everything else is quiet and disciplined so that this reads clearly: typography with character but no tricks, structure that encodes meaning (a border or a rule only when it tells you something), and motion that answers the remote.

Why it fits: it makes the user's own content, not our chrome, the hero. It is dynamic without video or ads. It is cheap: one radial light and a per-tile brightness curve, not a decoder. It gives the launcher an identity nobody else has.

## 2. Principles

1. **Light follows focus.** Focus is never a border. The focused element is the brightest thing on screen and the only one casting light.
2. **Content first, chrome last.** Full-bleed artwork, left-aligned text, controls that appear where they're needed. Nothing is decorated; every rule, badge or line carries information.
3. **One screen, one job.** The Stage answers "what should I watch now?". Rows answer "what else have I got?". Overlays answer one question each and then leave.
4. **The remote is the hand.** Every state is reachable with five keys (D-pad, OK) and a controller. Back always goes up one level; Home always returns to the Stage with focus restored.
5. **Earn every motion.** Motion shows what changed. Ambient motion is allowed only below the threshold of attention (the light field's clouds, the lowered Stage's light, a stepped push-in in the screensaver, the Now Playing bars at eight frames a second) and it stops after a minute without input. The orchestrated moments are the lamp warming up at launch, the Stage changing, the proscenium lowering, and the idle dim.
6. **Readable from the sofa.** Minimum 22 px type at 1080p, contrast at or above 4.5:1 for text, 3:1 for large display text, no thin weights.

## 3. Colour

### 3.1 Palette (static tokens)

The default theme is **Dusk**: the room after sunset, indigo walls going plum toward one corner, one coral lamp. It is the room the mark's sofa sits in, and its gradient is the sofa's own, slowed down to a whisper.

| Token | Dusk | Role |
|---|---|---|
| `velvet` | `#120E27` | Backdrop. Deep indigo, the walls with the lights down. |
| `horizon` | `#1C1130` | The backdrop's far corner: the light field runs `velvet` into this toward the bottom right, so the room is never one flat wall. Only the field draws it; every opaque fill is `velvet`. |
| `curtain` | `#211A3E` | Raised surfaces: side panels, overlay sheets, the playbill column, pills. |
| `curtain-edge` | `#342A58` | 1 px hairline where a surface must be separated from the backdrop (overlays only). |
| `limelight` | `#F6EFE7` | Primary text and icons. Warm white; never pure `#FFFFFF`. |
| `dust` | `#A8A0C2` | Secondary text, metadata, inactive icons. Lavender grey. |
| `houselight` | `#FFA86B` | The house accent: the coral lamp. Used when no artwork light is available (empty states, settings, onboarding, tiles without a palette) and for progress fills. |
| `ember` | `#FF5468` | The single semantic red: live indicator, recording, destructive confirmation. |
| `signal` | `#7CDFB3` | The single semantic green: connected, online, success. |

Contrast on Dusk `velvet` (WCAG relative luminance): `limelight` 16.5:1, `dust` 7.6:1, `houselight` 9.9:1, `ember` 6.0:1, `signal` 11.7:1. On `curtain`: `limelight` 14.4:1, `dust` 6.6:1. `velvet` on `houselight` 9.9:1, so buttons on the lamp take `velvet` text.

**House**, the warm alternative: `velvet` `#1A1016`, `curtain` `#2A1B24`, `curtain-edge` `#3B2A34`, `dust` `#A89AA3`, `houselight` `#F2B263` (tungsten), `ember` `#E35D5B`, `signal` `#7FD3A8`; `horizon` equals `velvet`. Contrast on its `velvet`: `limelight` 16.3:1, `dust` 6.9:1, `houselight` 10.0:1, `ember` 5.3:1, `signal` 10.4:1. The core's unit tests check these House constants, which are also the core's fallback light; the UI maps that fallback to the current theme's `houselight`.

OLED theme ("Blackout"): House with `velvet` and `horizon` → `#000000`, `curtain` → `#161016`, everything else unchanged. Light spill alpha is halved so the black stays black away from the focus.

**The fourteen rooms.** Every theme is a dim room with one lamp; they differ in the colour of the walls and the colour of the light, never in layout, motion or the light model. `limelight` is the same warm white in all of them, `horizon` sits within 5 % of `velvet`, and every one clears the same bar: `limelight` ≥ 15.8:1 and `dust` ≥ 6.9:1 on `velvet`, `houselight` ≥ 7.4:1 both ways, `ember` ≥ 5.2:1, `signal` ≥ 10.4:1.

| Theme | The room | `velvet` | `horizon` | `curtain` / edge | `dust` | `houselight` | `ember` | `signal` |
|---|---|---|---|---|---|---|---|---|
| Dusk (default) | Indigo night, coral lamp | `#120E27` | `#1C1130` | `#211A3E` / `#342A58` | `#A8A0C2` | `#FFA86B` | `#FF5468` | `#7CDFB3` |
| House | Warm plum, tungsten light | `#1A1016` | = velvet | `#2A1B24` / `#3B2A34` | `#A89AA3` | `#F2B263` | `#E35D5B` | `#7FD3A8` |
| Hearth | Umber walls, firelight | `#17100D` | `#22130D` | `#291C17` / `#3D2B23` | `#B3A196` | `#FF7E4D` | `#FF4A52` | `#8ED9A0` |
| Opera | Red velvet and gilt | `#1E0B12` | `#26101A` | `#311520` / `#48222F` | `#B89DA6` | `#F3D08C` | `#FF5C63` | `#86DBAE` |
| Marquee | Navy, marquee bulbs | `#0C1226` | `#141A30` | `#172040` / `#26305A` | `#A1A9C4` | `#FFC85C` | `#FF5A6A` | `#7FE0B6` |
| Green room | Deep green, brass lamp | `#0E1814` | `#131F1C` | `#192822` / `#283B33` | `#A0B2A8` | `#E9C47F` | `#FF6260` | `#8FE8BC` |
| Moonlight | Cool slate, moonlight | `#10161F` | `#151C27` | `#1B2430` / `#2B3747` | `#A3ADBB` | `#C4D9F2` | `#FF6773` | `#86DEB1` |
| Graphite | No colour, warm white | `#141414` | `#191919` | `#222222` / `#343434` | `#A6A3A0` | `#E8DFD4` | `#F25C5C` | `#86D9AC` |
| Cabaret | Black violet, pink neon | `#170B1E` | `#1F0C24` | `#291634` / `#40244F` | `#B9A3C6` | `#FF8DC7` | `#FF5A4A` | `#7FE6C2` |
| Aquarium | Deep teal, a fish tank's glow | `#071517` | `#0A1B20` | `#10262A` / `#1D3B40` | `#9DB8BA` | `#74DCE8` | `#FF6B5E` | `#B5E88A` |
| Absinthe | Dark olive, green-gold glow | `#12140A` | `#181A0C` | `#22251A` / `#363A28` | `#B0B39A` | `#D2E27C` | `#FF5E57` | `#6FD9C0` |
| Ultraviolet | Near black, a blacklight | `#0D0C12` | `#120F1C` | `#1B1A26` / `#2C2A3D` | `#A9A6C4` | `#B9A2FF` | `#FF5577` | `#7CF0C8` |
| Blackout | True black for OLED panels | `#000000` | = velvet | `#161016` / `#3B2A34` | `#A89AA3` | `#F2B263` | `#E35D5B` | `#7FD3A8` |
| High contrast | Bolder text and edges | `#000000` | = velvet | `#2A1B24` / `#3B2A34` | `#D5CBD1` | `#F2B263` | `#E35D5B` | `#7FD3A8` |

Where a room's lamp sits near red or green, its `ember` or `signal` leans away from it (Cabaret's red toward orange, Aquarium's green toward leaf, Absinthe's toward teal) so a state never reads as the lamp. Settings cycles them in this order; onboarding shows them as a two-column grid with the live preview beside it.

### 3.2 Artwork light (dynamic tokens)

Every artwork gets a palette at index time (Rust, `lounge-artwork`): `dominant`, `vibrant`, `muted`. From these we derive, per tile:

- `light`: the colour the tile emits. Take `vibrant` if its chroma is above 0.12, else `dominant`; clamp lightness to 0.55–0.72 so dark posters still glow and white posters don't blind. Fallback: `houselight`.
- `light-text`: `limelight` or `velvet`, whichever contrasts more with `light` (used on primary buttons sitting on the light).

A plugin may give an item a light of its own, such as a lamp's colour. It takes the place of the artwork's: clamped to the same lightness, lifted until it reads at 4.5:1 on `velvet`, and `houselight` when it is near white. A thing that is off gives off none.

The light is applied in three places when a tile is focused:

| Effect | Spec |
|---|---|
| Glow | Outer shadow, `light` at 34 % alpha, blur 32 px, spread 0, offset 0 0. |
| Shader wallpaper | Beneath the spill: a slow field of `light`-tinted clouds over the ground (`velvet` running into `horizon` toward the bottom right) at ±4 % luminance with a soft leak around the focus and fine grain; drifts imperceptibly (one cycle ≈ a minute), quieter by day, half in Blackout, still under reduced motion, absent in Lite mode unless the moving light is kept (12). It is texture for the dark, never a picture. |
| Backdrop spill | Radial gradient centred on the tile's centre, radius 1100 px, `light` at 16 % alpha fading to 0, drawn over `velvet` behind all rows. Moves with focus over 220 ms. Where the shader wallpaper runs, the ground is drawn at the screen's own size from a baked noise tile and redrawn only when its clock steps, the spill and the playbill's light are a half-size layer over it since they move every frame of a focus change, and the dither goes over both at full size (`LightField`); the look is identical. |
| Neighbour lift | Tiles immediately left and right rise from 0.78 to 0.86 brightness (see 6.1), as if lit from the side. |

The Stage's playbill column takes a stronger version: `light` at 22 % alpha spilling leftward from the artwork edge, so the title appears lit by the picture.

Dynamic colour never recolours text, icons or the house palette. It is light, not paint. The one exception is a control's glyph (7.1): it stands for the thing itself, so while a lamp is on its glyph is the lamp's light.

## 4. Typography

Two families, clearly distinct, both SIL Open Font License, shipped as variable fonts in the APK.

- **Bricolage Grotesque** (display). Wide, confident, a touch theatrical, with optical sizes. Used for the Stage title, row headers, the clock, screen titles and large numbers. Weight 600–700 (500 for the clock), optical size axis set to the rendered size, width axis 100 (the family's range is 75–100).
- **Figtree** (text). Friendly, legible, quiet. Everything else: metadata, buttons, descriptions, settings, the guide. Weights 400–600. Tabular numerals (`tnum`) on in the guide, Now Playing times and the clock seconds.

### 4.1 Scale at 1080p

| Style | Family | Size / line | Weight | Tracking | Use |
|---|---|---|---|---|---|
| `display-xl` | Bricolage | 72 / 76 | 700 | −0.02 em | Stage title (max 2 lines) |
| `display-l` | Bricolage | 48 / 54 | 650 | −0.015 em | Screen titles, the lowered Stage's title, pairing and sign-in codes |
| `headline` | Bricolage | 34 / 40 | 600 | −0.01 em | Row headers, overlay headings |
| `clock` | Bricolage | 40 / 40 | 500 | 0 | Top-bar clock |
| `title` | Figtree | 28 / 34 | 600 | 0 | Tile titles in landscape tiles, button labels, sheet row titles, Now Playing title |
| `body` | Figtree | 26 / 34 | 400 | 0 | Descriptions, settings values |
| `meta` | Figtree | 24 / 30 | 500 | 0 | Metadata lines, subtitles, "why this" line, guide channel and programme names |
| `caption` | Figtree | 22 / 26 | 500 | +0.01 em | Badges, timestamps, channel numbers, in tabular figures (the floor: nothing smaller) |

Text scaling: the Text size setting (1, 1.15 or 1.3×) multiplies the TV's own font scale, and the product is honoured up to 1.3×, or the TV's own scale where that is more. Every style above grows by that whole factor, size and line height together; the type scale carries the growth itself, since Compose's font scaling leaves type this large almost untouched. Past 1.3× row heights grow and the Stage title drops to one line with an ellipsis. Where larger words meet a fixed width they get room before they are cut: a compact tile widens by the same factor, a sheet row's lines get one more line, and the lowered Stage keeps its title to one line at 1.3×. At 4K-rendered UIs all values are doubled (density handles this).

### 4.2 Rules

- Sentence case everywhere. No all-caps labels, ever, including badges ("Live", not "LIVE").
- No eyebrow labels above headings. A row header is the heading. The Stage's category line is the one exception, since it says what kind of pick is on the Stage.
- Metadata is written as a sentence fragment with commas or as two lines, never joined with dots or slashes: "Season 2, Episode 4" on one line, "23 minutes left" on the next.
- Numbers that change (clock, time left, channel numbers) use tabular figures so they don't jitter.
- Titles are never truncated mid-word at display sizes; wrap to two lines first, then ellipsis.
- A tile's one-line title that is cut short runs across once the tile has held focus for 1.2 seconds, at 72 px a second with its ends faded, and starts over after a pause. With reduced motion it stays cut.

## 5. Layout

Canvas: 1920 × 1080 logical pixels (both reference devices render the UI at 1080p; 4K-rendered devices scale by density). Safe area: 96 px left and right, 54 px top and bottom. Everything left-aligns to x = 96. Right edges bleed off-screen intentionally (a partially visible tile is the scroll affordance).

### 5.1 Home, Stage expanded (focus in the Stage strip)

```
y 0    ┌──────────────────────────────────────────────────────────────────────────────┐
       │ (54)                                                                          │
y 54   │ ◖ Lounge                                 Search   TV controls   ⚙    21:42   │  top bar, 48 high
y 102  │                                                                               │
y 136  │ ┌─ playbill (560 w) ─────────┐  ┌─ artwork 1120 × 630 ───────────────────────┐│
       │ │ Continue watching          │  │                                            ││
       │ │                            │  │                                            ││
       │ │ The Bear                   │  │            (artwork, 16:9)                 ││
       │ │ (display-xl, 2 lines max)  │  │                                            ││
       │ │                            │  │                                            ││
       │ │ Season 2, Episode 4        │  │                                            ││
       │ │ 23 minutes left            │  │                                            ││
       │ │ ▮▮▮▮▮▮▮▯▯▯  (progress)     │  │                                            ││
       │ │ [ Continue ]  [ Details ]  │  │                                            ││
       │ │ Because you watch at 9 pm  │  └────────────────────────────────────────────┘│
y 766  │ └────────────────────────────┘                                                │
y 798  │ ┌────┐ ┌────┐ ┌────┐ ┌────┐ ┌────┐ ┌────┐ ┌──     stage strip: 6 × (232×130)  │
y 928  │ └────┘ └────┘ └────┘ └────┘ └────┘ └────┘ └──     gap 24, focused = shown above│
y 960  │ Your apps                                              (row header, peeking)  │
y 1004 │ ┌──────┐ ┌──────┐ ┌──────┐ ┌──────┐ ┌──────┐ ┌─      (tiles cut by the fold) │
y 1080 └──────────────────────────────────────────────────────────────────────────────┘
```

- The playbill is the Stage's text column. Level with the artwork's top edge sits the source chip: the provider's icon at 40 px (radius 10) and its name in `meta`/`dust`, saying where OK will take you. Bottom-aligned: category line (`meta`, `dust`), title (`display-xl`, wraps to two lines; one too long for that is set in `display-l` on the same two lines, and only then cut at a word with an ellipsis), metadata lines (`meta`: "Season 1, Episode 6: The Fly", then "23 minutes left"; each is cut at a word, one with no second line under it may run on into that slot, and a line that only repeats the title is left out), a 6 px progress bar (only when there is progress), primary and secondary buttons, and the explanation line ("Because you watch at 9 pm", `caption`, `dust`) which is present only when the ranking has a reason. Every slot keeps its full height whatever the item (two title lines, two metadata lines, the bar, the explanation), so moving along the strip changes the words and nothing else moves. The source never appears among the lines.
- The artwork is 1120 × 630 with a 20 px radius, its vignette baked in at index time; it is the brightest object on screen and the spill source for the playbill.
- The stage strip is the Stage's own row: 6 landscape tiles, 232 × 130, radius 12, artwork only (no title, no scrim: the title is the 72 px heading above). A strip tile with no artwork keeps its icon and one `meta` line. A strip whose last tile is whole on screen does not scroll, so its first tile keeps to x 96; a longer one scrolls as a row does. The focused tile is what the Stage shows. Moving along the strip crossfades the Stage (6.3). Pins come first, then what there is to continue, most recent first; no app or plugin takes more than half the places the pins leave while another has something to continue, and what it is passed over for follows the others. A film or show that several of them bring is one tile, and two of one name are told apart by their years, where years one apart are taken for the same. The Continue watching row below starts after what the strip shows, and is left out when the strip holds all of it.
- The first content row's header and the top 76 px of its tiles are visible under the Stage: the fold is honest about there being more.

### 5.2 Home, Stage collapsed (focus in any row)

The Stage lowers to a 200 px band at y 136, full width between the safe margins: the artwork's frame travels from 1120 × 630 at x 704 to 1728 × 200 at x 96 over `proscenium`, and as it lowers the picture goes out of focus into its own light. The playbill and strip fade out over the first 60 % of the lowering and back in over the last 60 % of the raising; rows slide up beneath. UP from the first row focuses the band and raises the Stage again, the light focusing back into the picture.

- **The light.** At index time the key art is read in six columns across a strip around its focal line (the horizontal band of the 16:9 frame with the most edge energy, weighted toward the upper third). Each column's colour leans toward its most saturated pixels, so a yellow coat survives a grey park, and is toned as light: OKLab lightness 0.2–0.5, chroma lifted by half up to 0.17. The six pools ease into one another across the band in OKLab. Over them the picture's `light` blooms right of middle, wider than tall; the top, bottom and right edges fall away as if seen through glass, and blue-noise dither keeps the gradients from banding. A picture without colour blooms silver, never the house lamp; one without key art is a single pool of its `light`.
- **The text.** The left 20 % is the picture's own colour at 70 % of its light, so a red picture lowers into deep red and never into the room's velvet, and the light rises over the next half. The title is `display-l` in `limelight` at x 48, up to two lines within 960 px; 18 px below it the 6 px progress bar, 300 wide, with how long is left beside it in `meta` at 84 %. With no progress the line is the first metadata line. Text sits at 9:1 or better on the band.
- **The lowering.** The light takes over from the picture between 85 % and 20 % of the way down; because the pools come from the picture's own columns, its colours land where they were and the change reads as a defocus. The title and bar fade in over the last half, riding in with the frame's left edge so the frame never cuts them.
- **The drift.** The pools sway sideways and the bloom wanders and breathes, each on its own long period (29–71 s), on the light field's clock: stepped, below the threshold of attention, still after a minute without input, under reduced motion, and in Lite mode unless the moving light is kept (12). Each part is drawn once into a layer and the drift only moves layers, so it costs no redraw.
- **The band closes.** The band is where the Stage lands and the way back to it, so it stays while focus is in the first row. DOWN to the second row shuts it, over `proscenium` like the lowering it continues: its lower edge rises to its upper edge, the corners staying round, so the light narrows to a line under the top bar and dims over the last half of the way. The title and bar lift 40 px and are gone in the first third, before the edge reaches them. The rows rise 232 px with that edge and from there down have the whole screen below the top bar. UP to the first row opens it the same way, light first and then the words, and Back raises the Stage from any row. A second DOWN during the lowering runs the two together: the frame shuts as it lowers and there is no stop between them.

### 5.3 Rows

- Header: `headline`, left at x 96, 58 px tall: a 40 px line and 18 px of clear air, so a focused tile lifts into space, not type. The focused row's header is `limelight`; every other header is `limelight` at 62 %, animated over `settle`, so moving between rows reads. A row header may carry one trailing badge: a live dot (`ember`, 10 px, pulsing per 7.3) for Live now; a controller glyph for Games while a game controller is connected, never for the remote. A row a plugin fills may carry a `meta` note in `dust` beside its title: "Offline, showing what we have" while the plugin's last refresh has failed.
- Tiles start at x 96, gutter 24, and run off the right edge. Row vertical gap 32 px.
- Live now starts with the channels opened from Lounge in the last two months, the last one first, on at most a third of its 60 tiles. The others follow by number. Where they do not all fit, each app or plugin that brings channels gets an even share of the tiles left, so a long list does not push a short one out. The order changes on the way back from a channel, not under the press.
- Every focusable container reserves 56 px of glow room on all sides; light is never clipped. A d-pad press off either end of a row nudges the focused tile 6 px that way over `snap` and back over `settle`, without a sound. OK on a tile that opens nothing nudges it the same way.
- Tile styles and sizes (width × height, radius 12 everywhere except the Stage):

| Style | S | M (default) | L |
|---|---|---|---|
| Poster 2:3 | 176 × 264 | 208 × 312 | 248 × 372 |
| Landscape 16:9 | 320 × 180 | 384 × 216 | 448 × 252 |
| App banner 16:9 | 256 × 144 | 288 × 162 | 320 × 180 |
| Compact (icon + text) | 288 × 72 | 320 × 80 | 352 × 88 |

- A row with nothing to show is not rendered. There are no empty rows and no placeholder tiles.
- Focused tile scale 1.06 (poster/landscape/app), 1.04 (compact). Rows do not scroll vertically until the focused row would leave the viewport; the focused row sits at a fixed y when scrolling so the eye never hunts: this "focus line" puts the row's top at y 368 while the band shows, under the first row, and at y 136 from the second row down (5.2).

### 5.4 Overlays

Overlays are `curtain` sheets with a 1 px `curtain-edge` top or left hairline, slid in from the edge they belong to, over a 40 % `velvet` scrim. They never cover the whole screen. Every overlay has an enter and an exit; focus moves at the start of the exit, so the key press is answered at once and the motion follows.

- **Right sheets** (TV controls, Notifications, Quick settings, and everything Settings opens): 640 wide. Enter: slide from +640 px with a fade over `proscenium`; scrim 0 → 1 over 200 ms. Exit: slide and fade over `settle`; scrim out over 180 ms. One panel serves them all: moving between sheets (Settings → Plugins → a plugin) crossfades the content over 180 ms with an 8 px shift in the direction of travel while the panel stays put.
- **TV controls over another app**: the TV controls sheet for whatever is playing, opened and closed by a remote button given that job (5.5). The same panel from the same edge, in the theme, language and text size chosen in Lounge, with no scrim, since the film stays the thing being watched. It is drawn in a window of the Remote buttons service, so the app underneath stays in front and plays on, and it has the keys only while it is up. Its rows, in order: Volume, which has focus; Sleep timer; "At home", at most eight tiles the home already shows that one press switches; "Switch the TV to" with the TV's inputs; and Everything off in `ember`. At home takes lights, plugs, switches, fans, humidifiers, blinds, scenes and scripts, in the home's own order, and never a lock, an alarm, a door, a garage, a tile that opens a sheet, or one it does not know. A press shows the tile's own words for its new state as soon as the plugin has them. Volume is one row that steps with Left and Right and mutes with OK where Android sets the level itself, and the three rows of 7.1 where the TV or soundbar does. Where Power Setup isn't connected, one line under the heading says so, and the rows that need it are left out. It closes on Back, the same button, Home, the screen going off, Kids mode starting, or 30 s without a key. If it cannot be drawn, the button does what it was made for.
- **Notifications**: a right sheet that the top bar's chip opens (7.1), answering "what do my apps want to tell me?". Under the heading, one row for each notification, newest first: the app's icon level with the title, the title in `title`, up to two lines of the text in `meta`/`dust` cut at a word, then who says it and when in `caption` ("Play Store, 5 minutes ago"; the app is left out where the title is already its name). Nothing in a row is tinted and none carries a value, so the list reads as one column. OK opens a notification's page in the same panel: its title as the heading with the byline under it, the whole text in `body`/`limelight` (up to fourteen lines), then a row for each thing to do, in this order: Open, where it leads somewhere; its own buttons as their app wrote them, lowered to sentence case where the app wrote capitals alone (initials such as OK and TV keep theirs), each saying Sent for 2.5 s once pressed; Dismiss; and under a hairline "Hide everything from" its app, with what that means in `caption`. A button that asks for typed text is not offered. Focus lands on the first of them, so OK twice from the list opens a notification. One its app will not let go has no Dismiss and says so in a footnote. From two that can be dismissed, the list ends with Dismiss all under a hairline, with a `caption` line counting any that will stay. Back from a page returns to its row; a notification that leaves while it has focus hands focus to its neighbour; and when the last one goes the panel closes itself, with a toast when a press of the person's did it ("Dismissed", "Notifications dismissed"). Opening the panel counts everything in it as seen.
- **TV guide**: bottom sheet, 680 tall, grid of channels × time. Slides up over `proscenium`, down over `settle`. Its heading comes up at once with "Reading the guide" and holds focus until the grid is there. Focus then goes to what the channel opened last has on now, or the first channel when there is none, and not to the end of the hour before that the window still shows. The channel keys move a screenful of channels, up and down the list as the arrows do, and focus stays at the time it was on; held, they turn a page whenever the one before is there. While a programme has focus, the line beside the heading names it in full, channel, title and times, since a narrow cell cannot; a cell under 96 px wide shows no words at all.
- **Now Playing**: bottom-right card, 640 × 200, artwork left, title and artist, transport buttons. Rises half its height over `proscenium`, leaves over `settle`.
- **Hold-OK hint**: the first three times Lounge is started, once focus has rested for a moment on a row tile that has a menu, "Hold OK for more" shows beside that row's header in `meta` and `houselight` for eight seconds or until focus leaves the row. Opening a menu by holding OK ends the hints for good. Hold OK hint, in Settings under Remote and sounds, turns it off; turned back on, the three showings are owed again.
- **Long-press tile menu**: anchored popover beside the tile, 480 wide, closed by Back or by the Menu key that opens it, `curtain`, radius 16, header with the item's icon at 40 px and its title in `title`, items with 56 px rows. A menu up to 32 px shorter than its tile is drawn as tall as the tile, so the tiles behind it do not show as a sliver under it. An item whose effect is not plain from its name carries a `caption` line under it ("Pin to the Stage" over "Stays in the big pictures up top"); the same words appear on the phone. Something to continue also offers "Mark as watched", which takes it out of Continue watching and off the Stage until it is watched some more, and "Hide everything from" its app or plugin, which leaves that one out of Continue watching and off the Stage. A control with more to set than one press reaches leads with "Adjust", which opens its sheet, and is not offered the Stage. The row item reads "Hide this row". A hidden app, met in All apps or Search, offers Show instead of Hide. An app's rows end with App info, Open in Play Store and Uninstall. Where Power Setup is connected, "Force stop" follows them, over "Closes it completely", and is not offered for Lounge, the TV's Settings, the keyboard, another home screen or Shizuku, the apps Kids mode never holds closed; it closes the menu and a toast says the app stopped, or why it did not. While Lounge is the home screen, up to four of the shortcuts the app offers come last, those it declares first and each kind in the app's own order, each under its own name and its 28 px picture; OK opens it. Force stop is in the menu from its first frame where Power Setup is already connected, and otherwise joins once Power Setup has been checked; the shortcuts are found after the menu opens and join it at the end. The menu keeps the place it opened at and scrolls within the bottom margin rather than climbing, so no row moves under focus, and once it scrolls it keeps a 28 px foot under its rows, where a `‹ ›` chevron turned to point down shows in `dust` while more lies below. Lounge's own controls (the TV controls card, the All apps tile) have no menu. It grows out of the edge facing the tile (scale 0.96 → 1, 8 px slide, fade) over `snap`; exit is a 90 ms fade. There is no scrim: the room dims with house lights (every tile drops to brightness 0.60, the band and top bar to 50 %), and the tile that opened it stays lit.
- **Plugin sheets**: a right sheet a plugin describes, for what one press on a tile cannot reach: a room and everything in it, a thermostat, a list to choose from. It opens from a tile, from "Adjust" in a control's menu, from a search result, or from a row of another plugin sheet. Back returns the way it came, except from a search result, where it returns to the home. A heading and one optional `meta` line, then sheet rows under `caption` group labels, then an optional footnote. A row to press shows the thing's glyph, its name and its state as the value, in `houselight` while it is on; OK presses it. A row to step shows `‹ value ›` and changes with Left and Right, one step at a time however long the key is held, and OK presses it where it has a press of its own. A row that would be hard to take back (unlocking a door, opening a garage) asks first: OK turns its title into "Yes, …" in `ember`, as a sheet row that cannot be undone does, a second OK acts, and Back, moving away or eight seconds takes it back. A row to read takes no focus. Where a sheet has glyphs, a row without one keeps the glyph's place, so the titles read as one column. Nothing spins: a press shows when the plugin's answer does, a press that failed says "Didn't work" in `ember` with the reason under the title until it is pressed again, and a sheet that cannot be read keeps what it last showed and says so in its footnote. While it is open it is read again every 3 s for a minute after the last key, then every 15 s, and focus stays on its row by the row's id, moving to the row's neighbour if the row goes.
- **Live picture**: a plugin's still picture, such as a camera's, full screen on black and fetched again about once a second. The title sits bottom-left in `headline` over a scrim, with one `meta` line under it only when there is something to say ("The picture has stopped arriving. Still trying."). It rests after five minutes without a key and says so, any key but Back carries on, and Back returns to the tile or sheet it was opened from, or to the home when a search result opened it. It is the one overlay that covers the whole screen, because the picture is the content.
- **Rows sheet** (Settings, Rows): every row the home could show, top to bottom, each a sheet row with the row's glyph, its title, one `caption` line on what it holds ("14 apps", "Jellyfin, 30 titles", "Same apps as Your apps") and a value of Shown (with the `signal` dot), Empty or Hidden. OK toggles shown and hidden; holding OK picks the row up (value "Moving" in `houselight`), Up and Down move it, OK or Back sets it down. A reset row follows, which asks again before it puts the rows back, then "Hidden from every row" with a Show row per hidden tile, then "Continue watching comes from" with a row per app or plugin that brings something to continue: its icon, its name, a `caption` line with how many titles ("14 titles"), and a value of Shown or Hidden that OK toggles. Every source is shown until it is hidden there or from a tile's menu, and a hidden one stays listed so it can be shown again. Two footnotes close the sheet: a row with nothing in it stays off the screen, and rows that apps publish are turned on under Channels from apps. The phone's Layout tab is the same list with a grip to drag.
- **App groups**: a group is a row of apps the person put together and named, such as Kids or Sport. It is built like Your apps, with the group's name as its header and its apps in the order they were added, and it has no row while it holds no app to show. A new group's row goes under Your apps and any groups already there; after that it is moved, hidden and shown like any other row. Holding OK on any app offers "Add to a group", which opens the App groups sheet for that app: one row for each group with how many apps it holds and Added in `signal` or Not added, where OK puts the app in or takes it out, then a field that names a new group, which starts with the app in it. On an app in a group's own row the menu leads with Move left, Move right and "Remove from" the group, and after "Hide this row" offers "Edit this group". That opens the group's sheet: its name in a field, every app on the TV with those in the group first, each reading Added or Not added, and "Delete this group" last, which asks again and leaves the apps on the TV. Settings, Home screen has an App groups row with how many there are, which opens the same list without an app, where OK opens a group. A layout keeps up to 24 groups and a name up to 40 characters.
- **Kids mode**: one mode for the TV, not one per child. Its sheet is three rows that read as three steps: Apps, Code, Start Kids mode. Start says under its title what is still missing and OK on it opens that step, so nothing is ever refused with a message alone. Back from what a row opened returns to that row, and a code just chosen leads on to Start Kids mode once an app is allowed. Under them the sheet says in one sentence how far this TV is locked: every other app held closed by Android, only out of sight, or open through the Home button because Lounge is not the home screen, with one row to Power Setup when that would close the gap. The apps are chosen in a sheet of their own, each row the app's icon and name, with "Allowed" in `signal` on the ones chosen. While the mode is on the home shows only the allowed apps and what opens in them, the Stage is filled from what the allowed apps bring and has no second button, tiles have no hold-OK menu so a press held long is still a press, and the top bar is Search, Speak, the clock and one button, a padlock and "Grown-ups", where Settings was. Nothing that leads to Settings opens: every such way asks for the code, and the rest stays shut.
- **Kids mode's time**: under the three steps a Time group holds "Time each day" and "Bedtime", each a row whose value Left, Right and OK step through, Off first, with the value in `houselight` once set: half an hour to four hours, and a start every half hour from 18:00 to 22:30. With a bedtime a third row, "Bedtime ends", steps from 5:00 to 10:00 and starts at 7:00. Times are written in the TV's own 12 or 24 hour style, and the first row says the day turns at 4:00. Once either is set, a second sentence under "How locked it is" says what happens when the time is up at that lock, and while the limits have waited on the TV's clock for longer than a right reading takes to be believed a `meta` line in `houselight` under the rows says so; the same line sits under the code panel's dots and in a `curtain` card at the foot of the kids home and the rest screen. Five minutes before the day's time runs out, or before bedtime starts, an alert card says how many minutes are left. At the end the whole screen is `velvet` with the teddy bear sofa 168 wide, one line in `display-l` ("That's all the TV for today.", or bedtime and the time the TV is back) and one secondary button with the padlock, "Grown-ups", which keeps focus: the arrows lead nowhere and nothing behind it opens but the code panel. A forgotten code running out is said under the button in `meta`/`houselight`, since the rest covers the top bar's pill. There the right code turns the card into "A little more time?" with two buttons, 15 and 30 more minutes, the shorter focused, over a secondary "Leave Kids mode"; the first press is the only one taken. While allowed apps are still held after a rest and Power Setup is not there to let them go, a `curtain` card at the foot of the kids home says so in `meta`/`houselight`, stacked with the clock's card when both show, and Lounge coming forward asks Power Setup to connect again.
- **The code panel**: a centred card 760 wide. A padlock in a `houselight` disc, the title in `headline`, one `body` line, then four 64 px circles that fill with `houselight` as the arrows are pressed. The arrows are the code, so focus never leaves the circles while the panel is up, and Back closes it. An arrow held down counts once. Leaving, a filled circle shows nothing; choosing a code, each shows its arrow for a moment and then nothing, so the parent sees the press and the room does not, and the code is asked for twice. A wrong code says how many tries are left, and after three the panel counts down a wait in minutes and seconds, read out once a minute. From the first wrong try, and whenever a wait is running, a `caption` line reads "Forgotten it? Press OK.", which opens the same card as a question with two buttons: "Go back", which has focus, then "Start the 24 hours". Once started, the top bar carries a `curtain` pill beside the mark, in `meta` and `houselight`, naming the day and time Kids mode ends, until the code is entered or a phone stops it. Left alone for a minute while it asks for the code, the panel closes by itself.
- **Sheet rows** are 72 px: glyph, `title`, optional value in `meta`; a second line takes up to three lines and the row grows for it, and up to six on a row that is only to be read; the value sits beside the words, and goes under them where it would take more than about two fifths of the row, squeeze the words into a taller row than the two stacked, or leave a word of the title too little room to stay whole; one that says a failure or a state is never cut. A row that says more than a subtitle can, such as a notification, sets its own lines under the title. A rested row paints nothing; focus is a `curtainEdge` surface (in over `snap`, out over `settle`) with the glow at half strength, the tiles' 2 px rim and the glyph in `houselight`. The value takes its state's colour: `signal` for on, with a 10 px `signal` dot before it, `houselight` for a step to take, `ember` for a problem or the second step of something destructive, `dust` otherwise; glyphs are never tinted `signal`, and each glyph stands for one meaning. A row that switches something is titled with the thing ("Phone companion"), its value is the state, and OK toggles it. Rows with a cyclable value show `‹ value ›` when focused and change it with Left and Right as well as OK, the value swapping with an 8 px slide and a 180 ms crossfade. Groups of rows carry a `caption`/`dust` label above them ("Home screen", "Look and sound", "Access", "This TV"). Anything that cannot be undone, such as forgetting every phone, takes two presses: the row turns into "Yes, …" in `ember`, and says what it did afterwards, on the row where it stays ("Forgotten. Each phone needs a new code to pair again.") or in a toast where it does not ("Kodi removed", "Connection forgotten").

### 5.5 Other screens

- **All apps**: the way to every app, opened from the tile that ends Your apps. "All apps" in `display-l` with a `meta` line (the count and the order, or how many match what was typed) and a `caption` line on what the keys do; at the right of the heading, a sort pill (Rows glyph, `title` label, a `↻` cue; OK cycles A to Z, Recently opened, Recently installed, and the choice is kept) and a 440 px search field (Search glyph, "Find an app" in `dust`, a 2 px hairline that turns `houselight` with focus) that narrows the grid as you type, from the remote or the phone; Down from the field lands on the app last focused, and Back clears the search before it closes the screen. Then a grid of app banners at S size, six across, A to Z, at x 168 with the row gutter; rows that scroll up pass under a 40 px fade below the heading rather than through it. Down the left margin (x 96, 72 wide) runs the alphabet, # then A to Z, in `caption`: letters with apps are `dust`, the rest at 30 %, the letter the grid is at in `houselight`, the focused one in `limelight` on a `curtain-edge` disc; the alphabet fades out for the other orders and while narrowed. Left from the first column lands on the alphabet at the focused app's letter; Up and Down there scroll the grid a letter at a time; Right or OK drops into that letter's first app. The focused row pins to the top of the grid. The hold-OK menu is the home's, and an app that leaves the grid, as when it is uninstalled, hands focus to its neighbour. Apps hidden from the home stay in the grid, dimmed until focused, with Show in their menu; one with no banner says "Hidden" in `caption` under its name, and a screen reader hears "hidden from every row". While the Your apps row is hidden, the All apps tile ends the Stage strip instead, so the way to every app is never lost.
- **Search**: top 1/3 is the query field (`display-l` as the typed text, `dust` placeholder "Search your TV"), bottom 2/3 is one row per result type (Apps, Continue watching, Live now, Jellyfin…), each a normal row. Results update per keystroke. What is on the TV shows at once and each plugin's row joins as that plugin answers; until all have, the screen keeps its hint and does not say that nothing matches. The focused row rests with its heading whole at the top of the list. Each row remembers the tile it was left on, as the home's rows do (6.4), until it is found again for other words, and then it starts over at its first. A plugin's results lead with the ones closest to what was typed and keep the service's order otherwise. On a TV that can listen, a Speak button with the microphone glyph sits after Search in the top bar and beside the field. It opens the listening panel: a `curtain` card in the middle of the screen, 720 wide with a 24 px radius, over the scrim. A lamp of `houselight` behind the microphone glyph swells with the voice, the heading reads "Listening…", the words show under it in `title` as they come, and one secondary button cancels. Nothing made out reads "Didn't catch that" with Try again and Cancel. The panel listens through the TV's speech service, which may send what is said to its maker, and Lounge keeps only the words. Lounge needs the microphone for it: until that is allowed, the panel says so and offers "Allow the microphone", which brings up Android's dialog, and, on a TV with a listening screen of its own, "Use the TV's own screen", which hands over to it. That screen is also what a refusal, or a TV with no speech service, falls back to where there is one, and what the panel offers when the speech service fails; where several could answer, the TV's assistant's is used, so Android does not ask which. Anything else coming in front ends the listening. What was heard goes into the field as if typed. While the field holds anything, a Clear button sits between it and Speak: OK empties the field and returns to it. A spoken query puts focus on the first result and leaves the keyboard away; with no result, focus rests on Speak, so OK listens again. Within a row, a title that starts with what was typed comes first, then one with a word that does, then one that holds it anywhere; a second line counts only where a word starts, and episode codes never match. Your apps and every other app make one row, Apps, which leads when an app's name starts with what was typed. Tiles that open nothing and Lounge's own controls are left out. The keyboard's search key puts the keyboard away and lands on the first result, waiting for it while plugins are still looking. Rows left from other words are never landed on.
- **Ask AI**: off until the person turns it on in Settings, and then the top bar's Speak button reads "Ask AI"; Search's own Speak stays voice search. It opens the listening panel above, whose hint reads "Say a title, or ask in your own words", and what is heard goes to the AI model the person chose instead of into the field.
  - **Waiting and the answer.** Nothing spins while it waits: the lamp breathes, held still by reduced motion, the heading says what is happening ("Thinking…", or "Looking through this TV…" while Lounge searches on the model's behalf), the words that were said stay under it in `title`, and Cancel has focus. The answer comes up in the same card, left-aligned. Its first line is what was asked, in `meta`/`dust` beside the microphone glyph, with the mark "AI answer" at its end in `caption`/`houselight` on a `velvet` plate at 85 %. Under that, one of two things. Words alone are set in `display-l` up to 90 characters and in `headline` beyond, over a primary "Ask again" and a secondary "Close". Things from this TV, four at most, are a sentence in `headline` over a row of ordinary tiles at M size, or at S when the row would not fit: the card widens to hold them over `proscenium`, the first tile has focus, the card's glow takes the focused tile's light over `curtain`, and OK opens a tile as it would on the home. A poster carries its title under it, and each tile says where it comes from in `caption` only when they do not all come from one place. Down from any tile lands on "Ask again", and beside it sit up to two things the person might ask next, as secondary buttons that ask them without speaking.
  - **What is asked about first.** Switching something at home, the sleep timer and the TV's controls are asked about first: the card reads "Turn on Sofa lamp?", with a line for each when some go on and others off, "Set the sleep timer for 30 minutes?" or "TV controls: Everything off?" in `headline` under the mark, over a primary "Yes, go ahead", which has focus, and Cancel. Nothing is done without the yes, a scene is asked about as "Run Movie time?", and once yes is pressed the heading reads "One moment…" and no further press counts until it is done. Leaving Lounge closes the panel and drops an answer still to come, so nothing opens over a film; what a yes was given to is still seen through. Something done, such as a sleep timer set, shows no answer: the panel closes and a toast says what Ask AI did, as its name, a colon and the deed ("Ask AI: sleep timer set for 30 minutes"). An app or a title asked for by name opens at once.
  - **What the model knows and finds.** The model is told more of a title than its tile draws, where the apps and plugins on the TV say it: the year, the genres and the length go with it in the list, and what it is about is looked up when asked for. What it looks for on the TV is found by name, by genre or by year, a decade counting as its ten years, so a question about a kind of thing, such as horror films or films from 2020, is answered from everything the home holds and not only from what the model was first told of. Where that brings little, the model looks for well-known titles of that kind by name. On the last turn a question is given, the model may only answer, so looking never ends in no answer at all. An answer about one title is the sentence over that title's tile. On a TV with channels the model may read the guide, and a channel it found there is a Live tile like any on the home; shown alone, its sentence has to name a programme or a time. Pausing, skipping and the volume are the remote's own keys pressed for the person: they need no leave and no yes, and end like any deed, with the panel closed and a toast ("Ask AI: volume down").
  - **Typed questions.** A question may be typed too: while Ask AI is on, Search lists a row under its results, "Ask AI about “…”", which asks what is in the field in the panel over Search, and Back returns to that row. With nothing found, the keyboard's search key lands on it. A question typed on the phone's Remote page opens the same panel on the home with its answer.
  - **Under the answer.** Under every answer a `caption` line reads "Written by AI (model). It can get things wrong.", with the model's name as its server gives it. With no answer the card reads "No answer from the AI" over the reason as a sentence, without the mark, and offers "Try again" and "Search for it instead", which opens Search on the words. For the first five questions the listening panel lists three to try under "Things you can ask", each a row that asks it when pressed, and they stay up after "Didn't catch that". An answer is read out only when it was asked by voice, nothing is playing and the person turned reading on; a line in `meta`/`houselight` says so while it lasts, and any key stops it. Back closes the panel from any state, and the conversation lasts as long as the panel is up.
  - **In Settings.** Ask AI opens a sheet of its own: a switch for Ask AI itself, which reads Off until it is turned on; "AI model", which leads to the page of the plugin that reaches the model and reads Not set in `houselight`, Problem in `ember` over the reason, or Set; "Model", where the plugin can list its server's models, which opens that list as a plugin sheet with the one in use marked and a row that asks a test question and says how long the answer took; then, under "What else it may do", a switch each for switching things at home, the TV's controls and reading answers aloud, all off to begin with, and until the first is on the model is told nothing of the things at home; and a footnote saying that nothing new leaves the TV while Ask AI is off, where the questions go once it is on, and that an AI model can get things wrong. Ask AI's sheet in Settings names who answers. With more than one plugin able to, a row "Answered by" carries the name of the one that does, and OK steps to the next. A plugin that is a whole assistant of its own, as Home Assistant's is, answers alone: it is sent the person's words and nothing of the TV, so the sheet shows no switches for what Ask AI may do, says in their place that this assistant acts by its own rules without asking on the TV first, and the panel offers no questions to try.
- **Settings (on the phone)**: the TV lists its own settings for a paired phone, in the groups and the words they have on the TV, each with what it can be set to, and the phone draws a switch or a choice for each. A setting the TV gains is one it adds to that list. Rows, groups and what is hidden stay under the phone's Layout.
- **Settings (on TV)**: a 640 px right sheet (5.4) that opens on a short list: six pages, Home screen, Look, Remote and sounds, Access, This TV and About and updates, with Kids mode, Plugins, Notifications, Phone companion and Ask AI between them as rows of their own, and What's new as the last row. Only essentials, and the Phone companion row leads to the pairing QR for anything easier done on the phone.
  - **What's new.** What's new carries the version on this TV as its value, or "New" in `houselight` until that version's notes have been opened. Its sheet is headed "What's new" over the version and the day it was released, and holds the notes the app carries for that version: each paragraph is a block that takes focus, so Up and Down step through a long page, with the words it opens on in bold as its heading in `title` and its text in `meta`, in `limelight` while it has focus and `dust` otherwise. A heading in the notes is a group label. Under the notes, "Earlier versions" lists every release before, newest first, as rows that carry the release's name, its opening sentence and its date, and each opens that release's notes a step deeper. A release found or downloaded but not installed is listed above them under "Waiting to be installed", with the notes it was published with, and Updates has a row that opens the same notes. The notes are written in English, and in any other language a `caption` line over them says so. After an update the toast that names the new version says that what's new is in Settings.
  - **Updates.** An update that needs no answer from the person installs by itself. Lounge is gone for a while as it does, its remote buttons, pop-ups and TV controls too, so the install waits for the screen to go off, or for a screensaver other than Lounge's own, with nothing playing and no sleep timer running. After a day of waiting it goes in whenever the home is out of sight and nothing plays, and after three days whatever plays, so it reaches every TV. While the core is not open it waits only for the home to be out of sight. A TV that was showing Lounge when it was turned off, or when its screensaver came up, shows Lounge again after it. An install the person starts goes in at once and Lounge comes back after it, unless they have gone to another app before it is under way. Beside another home screen Android may keep Lounge closed, so there the row that installs says to open it again if it is not back within a minute. An install that nothing comes of within ten minutes says that it didn't finish and can be tried again.
  - **Pages.** Each page's row says in a line what the page holds, and About and updates carries the word for a new version that is waiting. A page is a sheet of its own rows, a step deeper; Back returns to the list with focus on the page's row. Every row says under its title what it does. Home screen holds what makes its rows first, Rows, App groups, Channels from apps and Your apps, then The Stage, TV controls on a TV that has them, Apps only, Phone apps in All apps and When the TV starts. Look holds Theme, Background, Text size, Tile size, Clock, Holiday logos, Screensaver, Lite mode and Reduce motion; Screensaver and Lite mode each open a sheet of their own. Remote and sounds holds the remote's rows, Hold time for OK, Hold OK hint, Remote buttons and Remotes and accessories, then Sounds, which opens a sheet of its own. Access holds what Lounge may read, Default home screen, Button presses and Power Setup. Each of the last three says under its title, in plain words with its value in `ember`, when something Lounge was set up to hold has been lost, and OK on it is the one press that puts it right, through Power Setup where it is connected, or says what to do on this TV and opens the screen for it. This TV holds Language, Network, Sound, TV settings and Restart this TV. About and updates holds Updates, About Lounge, Support Lounge, the setup steps, Diagnostics, Restart Lounge and Remove Lounge.
  - **The Stage, TV controls and what opens first.** The Stage is a switch: off, the Stage is not drawn, the rows start under the top bar where they sit once the lowered band has shut, home is the first tile of the first row, Down from the top bar lands there, and a tile's menu no longer offers to pin to the Stage. TV controls is a switch too: off, the top bar has no TV controls button, the Stage's strip no TV controls card, and the row of inputs is called Inputs and holds the inputs alone. The phone companion keeps its TV controls either way. When the TV starts opens a list of Lounge's home, the TV's inputs and its apps; the one chosen opens by itself when the TV is switched on or its screen comes back on with Lounge in front and nothing open over it, and never on a return to Lounge by the Home button or from the screensaver. An app since removed, or an input unplugged, is passed over without a word and stays in the list under its name until another is chosen.
  - **Sizes, the clock and the hold time.** Text size draws Lounge's words at 1, 1.15 or 1.3 times the TV's own font scale, which grows small text the most and leaves large headings nearly as they are; together they stop at 1.3, or at the TV's own scale where that is more. Tile size draws each row's tiles one size up (5.3). Clock takes the time out of the top bar. Hold time for OK is Short at 300 ms, Normal at the TV's own long-press time, or Long at 900 ms.
  - **Lite mode.** The row on Look reads Automatic, On or Off, with a line saying what Automatic chose for this TV, and OK opens a sheet of its own. Its first row is Lite mode itself, which OK, Left and Right step through Automatic, On and Off. Under a hairline and the label "Left out in Lite mode" come six switches, each with a line on what it is and what it costs the TV: Moving light and live backgrounds, Light behind the focused tile, Fades (pictures fading in and the Stage's crossfade), Screensaver movement, Now playing bars and Rows ready ahead. Each reads Off while Lite mode leaves it out and On once kept. While Lite mode is off a line says the switches apply only while it is on. On a TV older than Android 13 the moving light's row says it needs Android 13 and stays Off, and while the moving light is kept the tile's light row says it is part of it. The picture cache is not a switch.
  - **Sounds.** The row on Remote and sounds reads On, Off or Same as the TV, in `signal` while the sounds play, and OK opens a sheet of its own. Its first row is Sounds itself, which OK, Left and Right step through On, Off and Same as the TV, as Reduce motion steps through Follow system; Same as the TV follows the switch for system sounds in the TV's own settings as it changes. Next comes Volume, which OK, Left and Right step through Quiet, Medium and Full, with a line saying the TV's own volume still applies. Under a hairline and the label "Which sounds play" comes a switch for each of the three sounds (9), each with a line saying when it plays: Moving, Opening and Going back. Under another hairline and the label "Pop-ups from your home" comes Chime, whose line says it plays with a pop-up that asks for it, over whatever is playing and even with Sounds off, which is why it sits apart from the three. Everything starts On and at Full, which is how Lounge has always sounded. A new volume is played at once, as the opening sound or, with that switched off, the first of the other two still on, and a sound switched on plays; one switched off, or any while the sounds are silent, plays nothing. While Sounds is off a line under it says that moving, opening and going back make no sound; while it is Same as the TV and the TV's system sounds are off, the line says that instead and how to turn them on. The rows below can still be changed either way. A paired phone lists the sheet's rows, Sounds first, as a group of their own titled Sounds after Remote and sounds.
  - **Remote buttons.** Remote buttons gives a button on the remote a new job: an app, one of the TV's inputs, Lounge's home screen, the TV controls, the screensaver or Ask AI in place of what the button was made for. No button is picked from a list. The sheet's first row reads "Press the button to change" beside a lamp in `houselight` that breathes behind a remote glyph, as the listening panel's does and held still by reduced motion, and pressing any button but the arrows, OK, Back, Home, volume and power opens that button's choices as it is let go. The choices are "What it was made for", Lounge's home screen, Ask AI while it is on, which brings Lounge to the front and listens, TV controls unless they are turned off in Settings, Screensaver, then Inputs and Apps as When the TV starts lists them, each app under its own icon and the one in use carrying the word for it. Choosing goes back with focus on the button's row, and pressing another button while the choices are open brings up that button's in their place. Under "Changed buttons" each is a row: its name where Android knows the button (Red, Guide, Play/Pause) and otherwise a number, with what it opens in `signal`, or in `ember` over "Not on this TV at the moment" once the app or input is gone, when the button does its own job again. While the sheet or the choices are on screen a changed button is told to Lounge and opens nothing. Lounge is told of presses by a service of its own that the person turns on under Android's Accessibility. It names no events, reads nothing on the screen, and asks for keys only while a button is changed, Home is taken, this sheet is open or the sleep timer's last minute is on screen. A button for TV controls opens the home's own sheet while Lounge is in front and the panel of 5.4 over any other app, and pressing it again closes either. In Kids mode, or with TV controls turned off, it does what it was made for. A button for Screensaver starts the one the TV is set to, through Power Setup, over any app. Without Power Setup, or where the TV has its screensaver off, Lounge's own comes up over the app in front instead. Any button but volume ends it and leads back to that app, the same one included.
  - **Remote buttons, Home opens Lounge.** On a TV where Lounge is not the home screen, a switch above it, Home opens Lounge, offers the second way after Power Setup: the service takes Home, a press opens Lounge, a press held for a second opens the TV's own home screen, and Lounge opens once when the TV starts from fully off, not from standby, only when the service started within a minute of the TV and no key has reached it yet. With Button presses off, the row says the switch needs it and claims nothing more. Turned on, it asks for a press of Home at once. Until one has reached Lounge the row says so, Lounge claims nowhere that Home opens it, and the service asks for keys only while another home is known to answer Home; coming back to Lounge after the TV's own home came up says what that means. A Lounge held back after crashing at every start leaves Home to the TV.
  - **Remote buttons, Button presses.** The sheet's last row, Button presses, under a hairline, reads On or Not allowed: OK says where to look and opens Android's Accessibility page, or turns it on at once where Power Setup is connected, and once on, OK turns it off and keeps the changes. While it is off, two `caption` lines under the rows say what Android's own prompt will warn of and what Lounge does with a press. If another app comes up while the sheet waits, the first row says the TV keeps that button to itself. Android turns the service off when Lounge is force stopped: the notice at the top of the home says so (7.1), and the row in Settings reads Not allowed until it is back on.
  - **Groups, channels and Apps only.** App groups, in Home screen, opens the groups of apps (5.4). Channels from apps, on the same page, lists the rows that apps on the TV publish, in the order of their names, and OK turns one on or off. Each has its app's name in front, as in "SmartTube: Recommended", where Lounge knows the app and the row's own name does not already say it; the row's heading on the home and its entry in Rows read the same. Apps only, on the same page, is a switch that leaves Your apps, the groups, Games and the inputs on the home and a Stage of apps alone; the other rows are kept as hidden rows are, so Search still finds what they hold. A row with more behind it opens its own sheet in the same panel, and Back returns to the list.
  - **The TV's own screens.** Language, on This TV, opens the list of languages Lounge is written in, each under its own name, with "Same as the TV" first; the choice takes effect at once on the TV, on the phone and in what plugins bring. Network, Sound and TV settings, on This TV, and Remotes and accessories, on Remote and sounds, leave Lounge for the TV's own screens. Sound reads where the sound comes out now: TV speakers, HDMI, HDMI ARC, Optical, Line out, Headphones, USB audio, or a Bluetooth device by its own name. Remotes and accessories opens the TV's list of what is paired, or its screen that pairs a remote, a controller or headphones; where the TV keeps that screen to apps allowed Nearby devices, the row says so under its title and OK asks through Android's own dialog, then opens it. Refused, or on a TV that lets an app open neither, it opens the TV's settings and a toast says what to look for there. Once Nearby devices is allowed, each paired remote, controller or pair of headphones that reports its battery has a `caption` line under the row with its name and charge, in `ember` at 15 % or under, and one that low is said once in a toast when Lounge next comes to the front. A device reports only while it is connected. Network reads Wi-Fi or Ethernet in `signal`, Connected for any other kind of network, or No connection in `ember`, with ", VPN" after the link while it goes through one, and its glyph is a network socket on Ethernet and the Wi-Fi arcs otherwise, and each is left out on a TV with no such screen.
  - **Restarting.** Restart this TV restarts it through Power Setup: the first OK turns the title to "Yes, restart this TV" in `ember`, moving away takes the question back, and the second OK restarts, with Restarting… as the value in `houselight`; a failure stays under the title as a sentence, with Didn't work in `ember`, and a TV still up half a minute later is said the same way. Without Power Setup the row says it needs Power Setup, and OK opens that. Restart Lounge, on About and updates, closes Lounge and opens it again at once, for when something on screen looks wrong.
- **Onboarding**: five full-screen steps, each one question, `display-l` heading, one primary button (Next / Start, with Skip beside it on the optional steps). Progress is five 8 px dots, not numbers, the current one 24 px wide in `houselight`. The left column (820 px) holds the question and its rows; the right holds a lamp in `houselight` with the step's glyph, except on two steps: the first shows a 560 × 315 miniature of the Stage in the focused theme, its playbill's lines on the left, the picture on the right and the strip of six below, and the phone step shows the live pairing QR, asking to turn the phone companion on while it is off. The last step names the top bar's buttons as this TV has them, says "Hold OK" as every other screen does, and points to Plugins. The step for the home screen has Power Setup first. Until that is connected, the row under it opens Settings' Default home screen sheet over the step, with every way there is: Power Setup, Home opens Lounge, the TV's own screen for it where it has one, Android's chooser, and a computer last. Back returns to that row. The step is done once Lounge is the home screen or a press of Home has reached it, and only then does the last step say to press Home; otherwise it says that Lounge is among the TV's apps. Focus lands on the step's first undecided row, and on Next once nothing is left to decide. On the first step OK on a theme chooses it and moves focus to Next. Back goes to the previous step. Setup that is not finished survives Home, which closes a sheet open over it, and comes back at the step reached whenever nothing else is open; run again from Settings, it ends back in Settings, and started from the empty home it ends on the Stage. A new TV that Android gives Lounge's settings from another TV's backup takes over the look, the language and which hints have been learned, and nothing else: setup runs on it, the phone page is off, and it has none of the other TV's remote buttons, choice of what opens first or Ask AI switches.
- **About**: a row at the end of Settings opens one full screen on `velvet`. On the left, the top bar's lockup at three times its size, the sofa 168 dp wide under a lamp of `houselight` that comes up over `lamp`; then what Lounge is in `headline`, what it costs and keeps in `body`/`dust`, the version in `meta`/`dust`, and a row of counts worked out as the page opens (plugins, scenes, themes), each a `display-l` numeral over its name in `caption`. At the foot, who made it: the maker's mark at its own 64 px, tinted `limelight` and drawn a pixel for a pixel, beside "Made by" in `caption` over the name in `headline`, with the typefaces named in `caption` at the right. On the right, a code 400 px square on the pairing code's own light with the glow at 60 %, drawn from its modules in whole pixels, the corners of its three eyes eased by half a module and no more, since a rounder eye is missed by plainer readers, under one `meta` line saying to scan it. Below it sits the page's one row, "It leads to", 480 px wide so its longest value stays on one line, whose value Left, Right and OK change between the source code, reporting a problem, what's new and the maker's account on X; the code swaps over 180 ms and the address is written under it in `meta`/`limelight`. Under the address a second row, "Support Lounge" with a heart, opens the page for giving. The lamp leads and the rest arrives 90 ms apart, rising 10 px. Back returns to Settings with focus on the row that opened it.
- **Support Lounge**: the page for giving, opened from the row after About in Settings or from the About page, and laid out as that page is. On the left, the lockup under its lamp, then the page's case in the order it is made: what Lounge never took ("No adverts. No tracking. No price.") in `display-l`; that this is the one thing it asks for, in `headline`/`houselight`; the ask itself in `body`/`limelight`, opening with how long Lounge has been on this TV once that is a week or more, and saying that the price of a coffee is enough; and in `meta`/`dust` that it takes a minute, all of it reaches the maker, and Lounge stays the same either way. Every line of it is true of the TV it is read on, and nothing on the page counts down, shames or pretends. At the foot, the maker's lockup under "Thank you, from". On the right, the same code and row, here "Give with", opening on PayPal, which most people can use, and changing to Bitcoin, DigiByte and Bitcoin Cash. A coin's code carries its address under the coin's own scheme, the address is written under it in groups of four over two even lines so it can be checked by eye, and a `caption` line in `houselight` says to scan with a wallet and to send only that coin there. A test holds each address to its own checksum. Back returns to whichever of the two opened it, with focus on that row.
- **Ambient (screensaver)**: artwork full-bleed, dimmed to 60 %, clock `clock` style bottom-left, following the TV's 24-hour setting as the top bar does, with two lines naming the picture and, while something plays, a third in `caption` with the Equaliser glyph giving its title and artist. The pictures carry on from the one after the last shown, so every start is different and each picture gets its turn. OLED care: the pictures drift 2 px every 60 s; the clock and its lines move in from their corner each minute, up to 48 px across and 24 px up and back, and every ten minutes fade out, cross to the other bottom corner and fade in; and after 30 minutes the whole frame, the clock included, dims a further 20 %. From eleven at night until six the house lights sit at 80 % of all this, easing down from ten and back up to seven. Each picture pushes in slowly and crossfades to the next; in Lite mode, unless its movement is kept, it holds still and gives way in a short fade (12).
- **Ambient, abstract scenes**: instead of artwork, a slow scene drawn on the GPU in the theme's own colours (Ink, Current, Rain, Smoke, Embers, Shallows, Lava, Aurora, Silk, Curtain, Moonpath, City, Record, Eclipse, Gravity, Orbit, Tide, Lanterns, Snow, or one a plugin publishes), with the same clock and two lines naming the scene and where it came from. A scene is dark with one lit thing in it, the room after the lights go down: `velvet` and `horizon` for the body, `houselight` and `ember` for the light. Every scene passes through one finishing step: a vignette, the house lights (100 %, then 80 % after 30 minutes, and lower at night as for pictures), a ceiling on highlights at about 88 % so nothing glares, and blue-noise dither against banding, all drawn at the screen's own size over the scaled-up scene. A scene comes up out of black once its first frame is drawn. It is drawn on a surface of its own behind the window, as a live background is, at 30 fps at half the screen's resolution. When a frame costs more than about 24 ms, two measures in a row, it slows to 20 fps before it shrinks, and so on down to a sixth of the screen, so a big panel keeps its pixels for as long as the TV can afford them; a rate that could not help is passed over. The step is remembered, and so that one bad evening is not kept for good, a later start tries the step above again: it is kept if it holds with room to spare, under 85 % of what a frame may cost, and given up at the first measure over that, and each failure doubles the starts before the next try, up to 64. A scene with fine detail (Rain, Embers and those with stars, sparks or flakes: Eclipse, Gravity, Orbit, Tide, Snow) climbs the same way past half size to the screen's own, and to the panel's where that is larger, on a TV that can afford it. A scene too heavy even at a sixth gives way to Pictures, the Style row says so, and it is tried again on the same schedule. Mix shows every scene in shuffled order, four minutes each, going down into black and coming up on the next, and every scene has its turn before any comes round again; it passes over any this TV could not draw. City and Moonpath follow the hour: half the city's windows are dark by half past three, and the moon stands highest at half past midnight.
- **Live backgrounds**: Settings → Background puts one of the same scenes behind the home instead of the still light field. The scene is dimmed to about 72 % with a ceiling at 50 %, so the tiles stay the light in the room, and the scene is drawn at a fraction of the screen while the dimming, the focused tile's spill, the playbill's light and the dither go over it at the screen's own size, so a big panel sees smooth light and fine grain rather than the scene's pixels. It freezes with the field's clock, after a minute without input or under an opaque overlay, and a scene chosen meanwhile, as from the phone, shows a still frame; when a frame costs the GPU more than about 24 ms it slows to 20 fps, then draws at a third, and gives way to the still field beyond that, with a toast saying so the first time; later starts try the step above again, as the screensaver does. That cost is measured when the scene starts, after each step, after every two minutes of drawing, and when its frames fall behind, which in the 20 s after a measure that found it holding takes a frame of half a second or more; in between the scene is drawn without being timed, which spares the TV most of the measuring, so a scene that grows too heavy but still keeps up with its frame rate is stepped down only at the next measure. A scene that gave way is not left off until Lounge is next restarted, which on a TV can be weeks: it is tried again when Lounge next comes to the front six hours or more later. Still with reduced motion, and in Lite mode unless the moving light and live backgrounds are kept (12).

### 5.x The mark

The mark is the plush coral sofa: a soft two-seater lit from above, apricot fading to coral,
on tapered wooden legs. It is the one bright thing in the dim room, which is the home screen's
own idea. Sources: `design/logo/sofa.png` (on transparency) and `design/logo/sofa-gradient.png`
(on its indigo-to-orange gradient); `design/logo/make.py` renders every size from them, and
nothing is traced or redrawn by hand. The maker's mark on the About page comes the same way from
`design/logo/gingerbreadfork.png`, and is only ever drawn at that picture's own size. The sofa appears on exactly two grounds: on `velvet`
inside the TV UI, and on its own
gradient wherever it stands for the app outside the UI: the adaptive launcher icon
(background: the gradient; foreground: the sofa at 58 dp inside the safe zone; monochrome: its
silhouette), the launcher banner (the sofa on the left, "Lounge" in Bricolage Grotesque Bold,
`limelight`, to its right) and the phone app's icon. The top bar carries the banner's lockup at
TV size, nothing behind it: the sofa 56 dp wide, then "Lounge" 14 dp after it in the same
Bricolage cut (weight 700, optical size 96) at 30, `limelight`, tracked −0.01 em, its baseline on
the line where the sofa's seat meets its legs, so the legs hang below the line as the g's tail
does. Scaled down from the banner the word would fall under the 22 px floor, so at TV size the
word is set larger against the sofa than on the banner. The gradient belongs to the mark and never
appears elsewhere in the UI. Never outline it, never flip it, never recolour it, never put text
on it, and never show it smaller than 36 dp wide.

On a few days of the year the sofa dresses for the day, in the top bar and on the About page
and nowhere else: fireworks over it on New Year's Eve and New Year's Day, two red lanterns hung
over it on the first day of the lunar year, a heart cushion on Valentine's Day, three painted
eggs on Easter Sunday, a carved pumpkin on Halloween, three clay lamps burning along the top of
its back on Diwali, and a Santa hat on the corner of its back for the week that ends on
Christmas Day, from the 19th to the 25th of December. Easter and Diwali are worked out for each year, Diwali as the evening of its new moon in
India, and the lunar year's first day is taken from the published dates. The day is the TV's own date, and the mark changes at
midnight. The sofa itself is never touched: `design/logo/holidays.py` draws each thing in the
sofa's manner, soft and lit from the upper left, and lays it on or behind the sofa's picture.
A dressed mark is taller than the plain one by the sky over the sofa, but takes the plain
one's room, so the word beside it and everything under it stay where they are. The launcher
icon, the banner and the phone's icon stay plain. Look has a switch, Holiday logos, which is
on until it is turned off, and off its line reads "Grinch mode. The sofa stays plain all year".

In Kids mode a teddy bear sits on the sofa in the top bar, whatever the day, so the mode shows
from across the room. It is drawn by the same file in the same manner and takes the same room.

## 6. Focus and motion

### 6.1 Brightness states (house lights)

| State | Brightness | Saturation | Notes |
|---|---|---|---|
| Focused | 1.00 | 1.00 | Glow + spill + scale, and a 2 px `limelight` rim at 62 % just inside the tile's edge |
| Neighbour (±1 in the same row) | 0.86 | 1.00 | Lit from the side |
| Rested (same row) | 0.78 | 0.92 | |
| Other rows | 0.70 | 0.88 | |
| Idle dim (no input for 20 s) | all states −0.12 | −0.05 | Glow and spill halve. Going down takes `dim` (1.2 s); any key restores over `settle` |

Brightness is a colour-matrix on the tile image, not an overlay, so blacks stay black.

### 6.2 Curves and durations

| Name | Duration | Easing | Use |
|---|---|---|---|
| `snap` | 120 ms | cubic-bezier(0.2, 0, 0, 1) | Focus scale and glow in |
| `settle` | 180 ms | cubic-bezier(0.2, 0, 0, 1) | Focus out, brightness changes |
| `travel` | 220 ms | cubic-bezier(0.3, 0, 0.1, 1) | Row horizontal scroll, backdrop spill moving |
| `proscenium` (Stage) | — | — | The Stage's height eases between 864 and 200 px while one picture's frame travels from the artwork's place to the band (5.2), going out of focus into its light, and the playbill and strip fade beneath it; the rows slide up. Nothing is squeezed. Text swaps in the playbill are one in-place fade per spotlight change, lines staggered by 40 ms. |
| `proscenium` | 260 ms | cubic-bezier(0.35, 0, 0.15, 1) | Stage collapse/expand, the band closing and opening, overlay enter |
| `curtain` | 320 ms | cubic-bezier(0.3, 0, 0.1, 1) | Stage artwork crossfade, playbill swap, theme change |
| `dim` | 1200 ms | cubic-bezier(0.4, 0, 0.2, 1) | The house lights going down when idle; the screensaver's late dim over 60 s is the same idea stepped |
| `lamp` | 600 ms | cubic-bezier(0.2, 0, 0, 1) | The lamp warming up after a cold start: content is there from the first frame, only the light ramps in |

No overshoot, no bounce, no spring physics. Reduced motion: all durations become 1 ms except `travel` (kept at 120 ms so scrolling stays trackable), the backdrop spill snaps. The first light is placed, never swept into: the spill snaps to the first focused tile and animates from then on.

### 6.3 The Stage change

When the strip focus moves: the outgoing artwork fades to 0 while sliding 12 px in the direction of travel; the incoming artwork fades in from 0.92 scale to 1.0 and from 12 px behind; the playbill's old text fades out as one in the first 40 % of 320 ms and the new text fades in exactly where it will sit, title from 112 ms, metadata 40 ms later, buttons and the explanation 80 ms later; nothing in the column moves, and old and new never overlap. A change that arrives while a swap is still running carries on from whatever is on screen: each of up to three copies fades from where it is, the newest drawn on top, so fast presses never cut a picture or a line off mid-fade. The spill colour tweens to the new light over the same 320 ms. Nothing else on screen moves. In Lite mode, unless fades are kept, the artwork cuts to the new picture (12).

### 6.4 Focus behaviour

- Each row remembers the tile it was left on; coming back to the row, from the row above or below or from the Stage or the top bar, lands on that tile wherever it is in the row now, or on the one in its place once it has gone. A row left on its first tile is entered at whatever is first by then. After more than 10 minutes since Home was last pressed, Home starts every row over at its first tile; with the Stage off, Home and Back always start the first row over.
- Holding Up runs up the rows and stops at the strip, or at the first row with the Stage off: the way on to the playbill and the top bar takes a press of its own.
- Home from anywhere: Stage expanded, focus on the strip's first tile, or on the last Stage tile if Home was pressed within the last 10 minutes.
- Back from a row returns focus to the strip, not to the top bar. Back from the strip does nothing (we are home). Back from an overlay closes it and restores focus to the element that opened it, wherever that has moved to since.
- Long-press OK opens the tile menu, and on a tile with no menu it is a press; long-press Back is a no-op; long-press Home is reserved for the system unless the accessibility module owns it.
- When a focused tile leaves, focus goes to its neighbour in the row, or to the row now in its place; never to the top bar.
- Focus never lands on a non-interactive element. The focus tests in `feature/home`, which CI runs with the unit tests, check the top bar's ends, overlays handing focus back and a focused tile leaving.

## 7. Components

### 7.1 Tiles

- **Poster**: artwork fills the tile; no text on the tile. Title appears only in the playbill or, in rows, as a `meta` line below the focused tile (fades in with focus, 120 ms); the line keeps its height under every poster in a row, so the rows below do not move as focus comes and goes. Under a season or an episode the line says which it is instead ("Season 2", "S2 E4, Honeydew"): the poster names the show, a row of them wears one poster, and the line has only the poster's width. A `caption` badge top-left for "Live" (`ember` dot + text) or "New" (`houselight` text), never both.
- **Landscape**: artwork plus a bottom scrim carrying one `title` line and one `meta` line; under the words the scrim starts 56 px above them and reaches `velvet` 66 % at the title's top, 86 % at the `meta` line and 92 % at the foot, so both read at 4.5:1 or better over a white picture. Titles are cut at a word boundary with an ellipsis, never mid-word. A title a plugin marks to be read whole, such as a headline, takes a second `title` line when it needs one, the scrim rising with it, and is cut the same way past that; it does not run across under focus. A tile whose artwork is an app banner carries no scrim and no text: the banner names itself. Your apps ends with the All apps tile: a `curtain` tile with the Apps glyph in `houselight`, "All apps" in `title` and the count in `caption`. A session whose app published no picture borrows that app's banner instead, under a scrim that starts near the top (`velvet` 10 → 70 → 94 %) with the title on it, so it reads as something from the app rather than the app; on the Stage it sits framed like the app's own banner. Progress bar 4 px, inset 16 px from the sides and 12 px from the bottom, track `limelight` at 22 %, fill `houselight` multiplied by the tile's brightness so a rested tile's bar is not its brightest thing.
- **App banner**: the app's banner as supplied, inside the brightness model like any artwork; apps with no banner get a `curtain` tile with the icon at 72 px, or 48 px on the smallest tile, and the name in `title` on up to two lines; a name with a word too long for the line keeps to one line and runs across under focus (4.2). A tile with no picture at all shows a diagonal of its light into `curtain`, opaque, so it reads as made rather than missing.
- **Live tile** (landscape variant): programme title, "42 minutes left" as meta, progress bar is elapsed time. Over the programme's own picture the channel logo sits top-left at 56 px; with no picture it is the picture, fitted inside 176 × 92 px above the words. The `ember` live badge sits top-right so it never covers the logo, and is left off in a row that wears the badge by its title, such as Live now. A channel with no picture whose logo is itself a 16:9 card wears the card as the tile's artwork, with no logo in the corner, its upper half clear of the scrim. The card says the channel's name, so the tile leaves out whatever of the title repeats it: on a channel named for its one show only the episode is written, or nothing but the time left.
- **Input / device tile** (compact or landscape): device glyph (HDMI, console, soundbar), CEC name if known else port name, a `signal` dot when connected. Disconnected ports are not shown.
- **Game tile**: landscape with the game's artwork or the app's banner; a controller glyph badge when a controller is connected.
- **TV controls card** (streamer, unless TV controls is turned off in Settings): the last tile of the Stage strip, a compact "TV controls" with the TV glyph. On the Stage it is titled "TV controls" over "Turn the TV on, switch inputs and change the sound", with the TV glyph in the frame, and its button opens the TV controls sheet. It has no hold-OK menu.

- **Control tile** (compact): something to switch or set, such as a lamp, a scene or a room. A
  32 px glyph from Lounge's own set, named by the plugin, then a `title` line with the thing's
  name and a `caption` line with its state in words ("On, 60%", "Locked"). The glyph is the
  lamp's own light while it is on (3.2) and `dust` while it is off, and the tile's light follows;
  one with no state to show, such as a scene, is `houselight`. The glyph dims with its tile's
  brightness state (6.1), so a row of lit lamps never outshines the focused tile. OK does the
  one obvious thing with a `tick`, not `open` (9). From the press until the new state arrives
  the glyph sits halfway between the two, for four seconds at most; there is no spinner. A
  press with nothing to show says its words in a toast ("Movie time set"). Its menu leads with
  "Adjust" where there is more to set and never offers the Stage, where it has nothing to show.
  A glyph name this Lounge does not draw falls back to the plugin's logo, then to a plain ring.
- **Tile to read** (compact): something a plugin shows that opens nothing, such as a day's
  weather. A `title` line and a `caption` line beside the plugin's picture, or the words alone
  when it brings none. OK nudges it without a sound (5.3), its menu offers Hide but not the
  Stage, and search leaves it out. The phone shows it the same and passes no tap on.
- **Notice tile** (compact, size L): a `houselight` info glyph, a `title` line that names the
  thing to turn on ("Turn on TV listings") and a `caption` line that says why ("See what you
  were watching"). It sits where the row it stands in for would be, one per row, and its only
  menu item is "Don't show this again". Four notices about Lounge itself are the exceptions to
  the placement and sit in a row of their own at the top. "Lounge 0.1.2 is ready" shows only when
  the install needs the person (a confirmation, or permission to install). Before OK hands over to
  Android's list of apps allowed to install, a toast says what to do there. Above it, "Not the
  home screen now", "Another home screen is back" or "Button presses has stopped" shows when
  something Lounge was set up to hold on the TV has been lost, as a firmware update can do. It
  says nothing of what was never set up, of what was undone in Lounge, or of Button presses that
  the person turned off in Android's settings while Lounge could see it go. OK opens Settings,
  Access, where the row for it says what changed and OK is the one press that puts it right. Where
  only the person can make Lounge the home screen again, OK opens the Default home screen sheet.
  Dismissed, the TV as it is becomes the person's choice and nothing more is said of it until
  everything holds again and something is lost anew. Over them all, "Some settings were lost" shows
  after the TV's storage was damaged and part of what the person set up could not be read back. OK
  restores the newest backup Lounge kept, and says plugins may ask for a sign-in again; with none
  kept it opens Plugins. It waits until the plugins that come with Lounge are in place, and until
  it is answered no new backup is kept. Below "Lounge 0.1.2 is ready", "Lounge feels
  slow?" over "Press to try Lite mode" offers Lite mode once to a TV that struggles to draw the
  home. While Lounge is in front it reads the platform's timing of each frame drawn in the second
  after a key press, leaving out the first ten seconds after it starts, the first three after each
  return and the first five minutes after the TV itself starts. Code not yet compiled draws far
  slower, so it reads none at all until Android reports Lounge compiled with its profile, which
  Android 11 cannot report, and none until three days after Lounge was installed or updated or the
  TV's system changed, since Android may compile it only while the TV is idle. The days counted
  are let go at each of those changes. A frame is slow past twice the screen's refresh interval,
  and a day of at least 200 such frames with a quarter of them slow is a slow day. Slow days on
  three different days within two weeks bring the notice, and only while Lite mode is left on
  Automatic and is off. OK, or a tap on the phone, turns Lite mode on and a toast says Settings,
  Look turns it off. Dismissing it, or setting Lite mode to On or Off, answers it for good, noted
  the moment it is given; a dismissal is kept apart from the layout, so resetting the layout does
  not bring the notice back. The days and the answer are kept on this TV alone, out of backups,
  and Lounge stops reading frames once the offer can no longer come.
- **Now Playing chip** (top bar, between Search and Settings): three bars in the artwork's `light`
  that move while sound is playing (static under reduced motion, and in Lite mode unless kept, 12), then the title in
  `meta`, at most 280 px. Selecting it opens the Now Playing card (5.4): artwork 200 × 200 on the
  left, app name in `caption`, title in `title`, artist in `meta`, round 56 px transport buttons (previous,
  play/pause filled with the `light`, next), an "Open" secondary button and a 4 px elapsed bar
  that advances locally while playing.
- **Notifications chip** (top bar, after Now Playing and before Settings): the bell and how many
  there are in `meta`, "1 notification" or "3 notifications", never what they say, since the
  screen is shared. It is there while any notification is listed and leaves with the last one,
  when focus on it moves to Settings. While something has arrived since the panel was last
  opened, the bell carries the unseen dot (7.3). A change in the count swaps the label with a
  6 px rise over 180 ms; nothing else announces a notification, and there is no sound. Listed
  are the messages other apps post that Android itself would show: not a state still going on,
  such as a download or a running service, not what is playing, which has its own chip, not a
  group's summary, and not Lounge's own. On a full bar the buttons give way in turn until they
  fit: the playing title is cut first, down to a short one; then the VPN mark keeps to its
  shield; then this chip keeps to the bell and its number; then one label after another goes and
  leaves its glyph, in the order the sound's name, Search, Speak, Settings, TV guide, TV
  controls, No connection. No label wraps, and the clock is never pushed off.
- **No connection chip** (top bar, after the Notifications chip and before Settings): the
  struck-through network glyph and "No connection" in `meta`, in `dust` like its neighbours, since
  a TV kept off the network on purpose should not look broken. It appears once the TV has had no
  network for ten seconds with Lounge on screen, so Wi-Fi coming back after boot or sleep never
  shows it, and it leaves the moment a network is back, when focus on it moves to Settings. OK
  opens the TV's network screen, or all of its settings where it has none; a TV with neither
  never shows the chip.
- **Sound chip** (top bar, after the No connection chip and before Settings): the Bluetooth glyph
  and the name of the Bluetooth device the sound is going to, in `meta`, cut to one line at
  200 px. It is there only while the sound goes to one and not into the room, and leaves when
  it comes back, when focus on it moves to Settings. OK opens the TV's list of paired
  accessories, or its sound screen, or its settings, whichever it has.
- **VPN mark** (top bar, after Settings and before the clock): a shield with a tick and "VPN" in
  `meta`, in `dust`, while the TV's traffic goes through a VPN. Android reports any VPN app the
  same way, so the mark names none; a VPN set to leave Lounge out is not seen. It is there to be
  read, as the clock is: it takes no focus, so Left and Right never stop on it. Kids mode leaves
  it out.
- **Guide cell** (TV guide, 5.4): rows 72 px tall, growing with large text, channel column 240 px (40 px logo, number in
  `caption`, name in `meta`), programme cells laid out to the minute across two and a half hours, `meta`
  title over a `caption` time span. The present moment is a 2 px `houselight` line down the grid;
  the programme on air is underlined in `houselight`, keeps the underline under focus, and is read out as "On now, until 21:30". OK tunes the channel.

- **Plugin sheet rows**: a plugin is a row with its own icon, else its app's icon, else a glyph for
  what it brings, its name and one status word: On in `signal`; Off in `dust`; Sign in or "Turned
  off by its update" in `houselight`; Needs setup in `houselight` while the plugin is on and asking
  for a setting, and in `dust` while it is off; Problem in `ember`. The list is sorted by name. Its
  detail sheet reads top to bottom: name, "Version 1.2, by Lounge", description, one status sentence
  ("76 items, refreshed 3 minutes ago"), the switch row titled with the plugin's name, settings as
  fields (label in `caption`, value in `title`, 56 px, saved on Done or when focus leaves; passwords
  show "•••••••• (saved)", and one opened and left blank keeps what is saved), a setting with a list
  to choose from as a row showing `‹ value ›`, which OK and Right move to the next option and Left
  to the one before, each saved as it is shown,
  Refresh now ("Refreshing…" while it runs), "Get a new code" while a sign-in code the plugin can
  replace is showing, Log, Remove (never for built-in, and it asks again). A sign-in the TV checks
  on by itself says so under the code. A plugin still to set up opens on its first empty required
  field, and "Turn on" follows the last field. A field is a row: OK opens the keyboard on it, and
  Done or Back returns to the row. A help of up to about three lines shows whole; a longer one shows
  its first sentence and "Your phone shows the full steps." A plugin its update turned off names the
  hosts the update asks to reach and offers "Allow and turn on"; a later update that no longer asks
  for them turns it back on. On the phone, a saved password has "Remove what is saved" under its
  field, which asks again.
- **Phone companion sheet**: the switch row titled Phone companion, then the QR code at 300 px on
  `limelight`, "Or type this code" and the six digits in `display-l` grouped in threes, the address
  in `caption`, New code, and Paired phones, whose "forget every phone" asks again. A code or QR is
  replaced by a fresh one as soon as a phone uses it. The phone app mirrors these tokens (`companion/src/app.css`) so TV and
  phone read as one product; on the phone the focused tile's light becomes the accent, with velvet
  or limelight on it, whichever reads better, and the core's fallback light shows as `houselight`.
  What opens over a page on the phone is a sheet rising from the bottom edge, `curtain` with a
  20 px top radius, closed by its own button, a tap outside or Back. A plugin's sheet (5.4) is
  one of these with the TV's rows: a step row ends in minus, its value and plus, a confirm row
  takes `ember` while it asks, and a row that opens another sheet puts a back arrow in the
  header. TV controls is another, opened from the power button on the Remote tab or the TV controls tile, each row
  saying "Sending…", "Sent" or "Didn't work" with the reason under its title. A live picture
  is full screen on black with its title at the bottom left and "On the TV" beside it. None of
  these changes what the TV shows.

- **Power Setup sheet**: heading, one status sentence, then a single row that is the only thing
  to do right now: Connect (houselight), Waiting for you to allow it…, Connected (signal), or
  Open Developer options, under numbered steps for turning on USB debugging and one sentence on
  what stays on afterwards and what turning it off would stop. A prompt allowed without "Always
  allow" lets in only that one connection, so the status then says to choose Connect again and
  tick it. Under "What it can do", each action is a row (its title, with Run, Done,
  Failed or Didn't take as the value) followed by its reason in `caption` and the exact shell command in a monospace `velvet` box, so
  nothing runs that the person has not read. What the command printed follows it in the same box in
  `dust`; a failure is a sentence under the box in `ember`, and its raw reason goes to the log. Didn't take
  is for an action that ran without an error while the TV said otherwise right after, with what to
  do next under it; one that took and was undone later reads Run again. An action already in effect reads Done; one still
  running when the sheet closes carries on, and each keeps its last result; Faster system animations has Normal system animations as
  its undo. Forget this connection sits last and asks again; the footnote shows the key fingerprint
  the device's prompt displays.
- **TV controls sheet**: the privileged rows first (Wake the TV and switch to me, TV power,
  Everything off in ember, Sleep timer, soundbar or TV sound on televisions, then "Switch the TV
  to" with the CEC devices on the bus). Sleep timer reads Off or the minutes left in `houselight`, and "Didn't work" in `ember`
  when the TV stayed on after it ended, with what to check under its title, on the phone too, until
  the timer is next set or cancelled;
  Left and Right step it through 15, 30, 45, 60, 90 and 120 minutes and OK steps it on and then
  off. When it ends it does what Everything off does, whatever app is in front. Turning the screen off by hand ends the timer, and one whose time passed while the TV was off is dropped. Each row's value flips to Sending…, then Sent for 2.5 s; a failure stays on
  the row as a sentence with its fix until the row is pressed again. Under "Sound and playback",
  Sound output reads where the sound comes out now, as Settings does, and OK opens the TV's sound
  screen; a TV with no such screen has no such row. Volume, mute and play/pause follow and work without Power Setup. Without it the first row is the one
  step to set it up.

- **Notifications sheet** (Settings, Home screen): the switch row titled Notifications, then
  "Hidden apps" with a row for each app left out (its icon, its name, Show), which leaves the
  list as it is shown again while focus moves to its neighbour. Without notification access the
  switch row reads Not allowed and OK asks for it. Two footnotes say what is kept and what is
  left out: Lounge reads notifications only to show them, not at all while the switch is off,
  keeps none and sends none anywhere. In Settings the row's value is On, Off or Not allowed.
  Notifications are on for a TV that finishes setup, whose access step says what the access
  covers. A TV set up before Lounge showed them, with the access already given for Now playing,
  starts with them off and is told once, in a toast, that Settings, Notifications turns them on.
- **Screensaver sheet**: one row naming the current screensaver (Lounge in `signal`, Off, or the
  other app's name), whose OK makes Lounge the screensaver or goes back to the previous one; a
  Starts after row that reads how long the TV waits before any screensaver and steps it through
  1, 2, 5, 10, 15, 30 and 60 minutes with Left and Right, through Power Setup, or says that it
  needs Power Setup and opens it; a
  Style row that cycles Pictures, Mix and the abstract scenes with Left and Right and names the
  current one underneath, or says why this TV shows Pictures in its place; and See it full
  screen, which puts the sheet away until any key and comes back to its own row. The chosen
  style runs behind the sheet as it will look, so this sheet has no scrim. Where the TV's own
  settings cannot choose a screensaver, or did not make Lounge the one, the first row says so
  and its OK opens Power Setup.

### 7.2 Buttons

- Primary: `light-text` on the artwork `light` (or `velvet` on `houselight` when no artwork), 56 px tall, 24 px radius pill, `title` label, 32 px horizontal padding. Only one primary per screen region.
- Secondary: `limelight` on `curtain` with a 1 px `curtain-edge` hairline, same size.
- Icon buttons in the top bar: 48 px, glyph 28 px, label in `meta` to the right; the label is always visible (no icon-only buttons on TV).
- Focus on a button: scale 1.04, glow and the tiles' 2 px rim, same model as tiles. On a primary button the rim is `light-text`, since `limelight` is lost on the lamp; on a secondary one it goes over the hairline. Top bar buttons, guide cells, the sort pill, fields and the focused alphabet letter take the same rim. Left and Right at the ends of the top bar nudge (5.3) instead of letting focus leave it.

### 7.3 Badges and indicators

- On a tile, the Live and New badges sit on a `velvet` plate at 85 %, so they read over a pale picture.
- Live: 10 px `ember` dot + "Live" in `caption`. The dot pulses once every 4 s (opacity 1 → 0.6 → 1 over 600 ms); off in reduced motion.
- Connected: 10 px `signal` dot, no pulse.
- Unseen: a 10 px `houselight` dot on the upper right of the bell, the glyph cut away 2 px around it so it reads on the bar and on the focused pill alike. No pulse.
- Pinned: a 15 px pin glyph in `limelight` on a 26 px `velvet` disc at 72 %, top-right of any tile pinned to the Stage or to the front of Your apps; bottom-right on a live tile, whose badge owns the top-right corner. Compact tiles carry the glyph alone, in `dust`, after the text. The mark is what the menu's "Pin" points at.
- Progress: 4 px (tiles) or 6 px (Stage) bar, `houselight` on `limelight` at 22 %, radius 3, no animation except when the value changes (tween 320 ms).

### 7.4 Toasts

Bottom-left (x 96, 54 from the bottom), `curtain` card, 1 px hairline, radius 16, `title` text, never cut short; it stays 4 s, longer for a longer sentence (50 ms a character past 60, up to 10 s) and as long as the TV's accessibility setting asks; at most one at a time. Enter: rise 16 px with a fade over `proscenium`; exit: fade over `settle`. Used for confirmations ("Pinned to the Stage"), for what a press did where nothing on screen shows it ("Movie time set", in the plugin's words) and for errors written as sentences ("Nothing on this TV can open Alien: Earth. Is its app still installed?"), never an exception's text. The system toast is never used.

A tile, a row or a source hidden from a tile's menu can be brought back by pressing Back while its toast shows: "Hidden from every row. Press Back to undo". That toast stays 8 s at least. It takes no focus, so the person can go on along the row or hide the next tile; Back is taken only while the toast shows and nothing has opened since, which ends the offer and the toast together. The toast then says "Shown again", and focus returns to what came back unless it has been moved. Marking something as watched has no such offer, since a service that was told has already let its place in the film go.

### 7.5 Pop-ups from the home

A ring at the door, or anything else the home wants said now. Bottom-right, 5% in from each edge, a quarter of the screen wide: a `curtain` card with a 1 px `curtainEdge` line and radius 20, a 16:9 picture on top where one was sent, then the title in `limelight` on at most two lines and the message in `dust` on at most three. It takes no focus and no keys, makes no sound unless its sender asks for the chime (9), goes at a click from a pointer, and goes after the time it was sent with, 20 s unless said and never past 120 s. A new one replaces the one that is up. The picture is fetched again every 1.5 s, so a camera is seen as it is now. The toast keeps the bottom-left corner, so the two never meet.

It is drawn in a window over whatever app is on screen where Lounge may draw over other apps, which on a TV only Power Setup can allow, and in the home's own window otherwise. With neither, the caller is told in a sentence what to run on the TV. Android keeps every app's overlays off the TV's own settings screens, so a pop-up sent while those are in front is not seen, and with the screen off none is shown. A picture is scaled down to the card as it is read.

A pop-up is asked for at `POST /api/alert` on the phone companion's port, with a title and optionally a message, a picture's web address, a time in seconds and `sound`, which asks for the chime with `true` and is quiet for anything else. Its key is one made on the phone under More and opens nothing else; a phone's own token does not open it. Only the key's hash is kept, a new key retires the old, and forgetting every phone removes it. A paired phone shows the same pop-up with a few words of its own, from its Remote page.

**The sleep timer's last minute** uses the same card in the same corner: "The TV turns off in a minute" over "Press any button for 15 more minutes". Any button on the remote does that, takes the card down and goes no further, so the film is not paused by it. The volume keys and Home give the time and do their own job as well; power only does its own. Android keeps the volume keys to itself on a TV, so they are known by the volume they move, and where the TV or a soundbar sets its own volume the card waits for another button. The card has no sound, a pop-up that arrives takes its place until it goes, and none is shown in the screensaver, in Kids mode or for a timer set for under two minutes. The Remote buttons service draws it where that is on, and the app underneath keeps its focus. Otherwise it is drawn over other apps where Lounge may do that, in a window that holds the keys while it is up, or in the home's own window. With none of these, no card is shown.

## 8. States

- **Loading**: never a spinner on the home screen. The persisted snapshot renders first; tiles whose artwork isn't on disk yet show their dominant colour as a flat tile and fade the image in over 180 ms when it arrives, or show it at once in Lite mode unless fades are kept (12). Before the first index the Stage says "Setting up your home screen"; "Let's set up your home screen", with its Start button, is only for a TV that has been indexed and really has nothing.
- **Search, nothing typed**: the row of recently watched things and the apps row, so the screen is never blank. Results reflow as they change (120 ms in, `travel` placement, 90 ms out) instead of jumping.
- **Empty row**: not rendered (5.3).
- **Empty home** (first run, nothing configured): the Stage shows the house light, the title "Let's set up your home screen", one primary button "Start" that opens the setup steps. A streamer shows it only with TV controls turned off, since otherwise the TV controls card fills the Stage. In Kids mode it reads "Kids mode" over "Choose what children may open" with no button, and focus rests on the padlock.
- **Offline**: a plugin's rows keep what they last showed, with a `dust` "Offline, showing what we have" note beside the header while its refresh fails (5.3). The top bar carries the No connection chip (7.1). Nothing else changes; apps, inputs and live TV work.
- **Permission missing**: Continue watching, without TV listings, shows one compact tile in the row's place: "Turn on TV listings to see what you were watching", primary action opens the system prompt. Dismissible; stays dismissed. Live now, Now playing and the notifications chip stay away until their access is given; the last two share Android's notification access. While that access is missing, one compact tile under the apps and their groups says "Turn on notifications" over "See what your apps tell you": OK goes to where Android allows it, and "Don't show this again" in its hold-OK menu takes it away for good. In Settings, Access, each reads On or Not allowed; OK asks for it, and once Android stops showing its dialog, OK opens Lounge's page in Android's settings, or points to Power Setup when the TV has no such page. From Android 17 a fourth, Home network, joins them, since Android then keeps the phone page and servers at home from an app until it is allowed. The Phone companion sheet, the setup step for it and the page of a plugin that may reach home show the same row and bring Android's dialog up by themselves; once allowed the row reads On.
- **A plugin for an app on the TV**: while an app a plugin is for is installed and the plugin is off, a "Plugins for your apps" row under Continue watching carries one compact tile per plugin with the app's icon: "Set up Plex", "See what you were watching". When the app already fills Continue watching, the second line says what the plugin's rows add ("Adds recently added and favourites"), and a plugin with no rows is not offered. OK opens the plugin's page. Dismissible; stays dismissed, and a plugin the person turns off is not offered again.
- **A plugin waiting on the person**: a sign-in is a step to take, not a failure. The plugin's page shows, in place of its status line, a QR code of the link at 200 px (radius 12) beside "Sign in on your phone" in `title`/`houselight`, where to open it in `meta`/`dust`, the code in `display-l`/`limelight`, and any further instruction in `caption`. The Plugins list says "Sign in" in `houselight` rather than "Problem" in `ember`. A step with nothing to open or enter, such as an address still to fill in, is one `meta` line in `houselight`. A sign-in that needs no code ends on a page of the TV's own on the phone, "Signed in" over "Look at the TV.", and the TV carries on by itself.
- **A plugin with something to say**: when a refresh worked and the person can still get more out of the plugin, such as a playlist too long for its guide to fit, one `meta` line in `houselight` under the status line says what and what to do. It goes with the refresh that no longer has it to say, and is not shown beside an error or a step to take.
- **Error**: toasts explain and offer the fix in the same sentence. Never "Something went wrong".

## 9. Sound

Four sounds, 48 kHz, under 100 KB total, each at −18 LUFS. The three for moving, opening and going back play through the system UI sound stream so the TV's volume applies, and are off by default while any media session is playing. The fourth, `chime`, plays only with a pop-up whose sender asks for it (7.5). The Sounds sheet in Settings (5.5) turns the first three off or has them follow the TV's own system sounds, sets the volume of all four and switches each one off on its own. Volume is Quiet, Medium or Full: Full plays them at the levels below, Medium about 8 dB under that and Quiet about 16 dB, one gain on every sound so the tick, the repeating tick and the mallets keep their balance. On that sheet a change plays the sound it concerns at the new setting, where elsewhere a changed value ticks, and a key held down plays it only once. One family, rendered by `design/sounds/make.py` rather than sampled: felt and wood in a quiet room, with a touch of that room on every sound, nothing glassy, clicky or electronic. `open` and `close` are the same instrument a fourth apart, so the pair reads as a question and its answer.

- `tick`: focus moved. A felt-covered key: a wooden tap at 640 Hz over a 215 Hz body, the pitch dipping as it lands, 40 ms with 18 ms of room. Pitch jitters ±3 % so held keys never machine-gun; at most one per 90 ms, at 30 % volume while a key auto-repeats; a row change plays it at 0.94× pitch, a quiet spatial cue. Changing a settings value ticks too, and so does pressing a control tile, which answers where it sits and opens nothing.
- `open`: a selection opened something (tile, overlay). A felt mallet on a warm wooden bar tuned to G3 (196 Hz, partials at 2×, 4× and 10×) with a breath of air rising behind it, the lamp coming on: 170 ms.
- `close`: Back / dismiss. The same mallet a fourth lower, D3, darker and without the air, settling 1.5 % down in pitch as it fades: 190 ms.
- `chime`: someone wants you. The same mallet an octave up, two strokes rising a fourth, D4 then G4 200 ms later, the second a little firmer and with a breath of air behind it, ringing out in a slightly longer room: 600 ms. It reads as a question from the door, never as an alarm. It plays with the usage of the other three, so it leaves by the film's own output, a soundbar or receiver included, and is mixed over the film without taking audio focus, so the film neither pauses nor dips. Music playing does not quiet it, since being heard over a film is its purpose, and neither does Sounds being off, nor the TV's system sounds under Same as the TV: those are for the clicks of moving about, and the home asked for this one on purpose. Volume scales it and its own switch on the sheet turns it off. Once one has rung, pop-ups in the next 10 s come quietly, so a burst from the home rings once.

No sound on Home, on scroll end, or on errors (the toast is enough).

## 10. Voice (copy)

- Sentence case, plain verbs, present tense. "Continue", "Open", "Turn on TV listings", "Hide".
- Buttons say what will happen. The action keeps its name through the flow: "Hide" → toast "Hidden from every row".
- Metadata helps decide, not describe: time left beats duration; "Live now" beats a start time.
- Times and lengths are words: "1 hour 20 minutes left", "3 minutes ago". Clock times follow the TV's 24-hour setting, in the explanation line as on the clock.
- Explanations are honest and short: "Because you watch at 9 pm", "Added to Jellyfin today", "Connected on HDMI 2".
- Empty states invite: "Pair a controller to see your games here".
- Errors state the cause and the fix: "Jellyfin didn't answer at 192.168.0.20. Check the server, then try again."
- Never "Oops", never exclamation marks, never emoji.
- An answer from Ask AI is written by a model, not by Lounge, so it always wears its mark and names the model. The model is asked to keep this voice: one short sentence, or two, with no lists and no exclamation marks. What Lounge says about what Ask AI did is Lounge's own text, translated like the rest.
- Lounge speaks the TV's language where it has it: Czech, Dutch, Filipino, French, German, Hungarian, Indonesian, Italian, Polish, Portuguese (Brazil's and Portugal's), Romanian, Spanish and Turkish, beside English. A translation keeps this voice in its own idiom, written as someone at home in the language would say it on a TV, and keeps one name for each of Lounge's own things on the TV, the phone and in every plugin. docs/TRANSLATING.md has each language's form of address, its typography and the glossary. Text with no translation falls back to English, never to a blank.
- Text is written to be translated: whole sentences with named places for what varies, counts through the language's plural forms, and no sentence assembled from parts.

## 11. Accessibility

- Every tile's content description: "<title>, <row name>, <state>" (e.g. "The Bear, Continue watching, 23 minutes left").
- Overlays announce their heading on open; toasts are live regions.
- Tiles, sheet rows and buttons can be pressed by accessibility services; a tile with a menu offers it as "Options", and a tile that opens nothing offers no press. Episode codes are read as words ("Season 2, Episode 4"), and a strip tile is read as the playbill says it, with "pinned to the Stage" when it is.
- High-contrast theme: `velvet` → `#000000`, `dust` → `#D5CBD1`, glow alpha doubled, focus adds a 3 px `limelight` ring (the one case where a ring is allowed, because the user asked for it).
- Reduced motion: section 6.2.
- A translation that runs longer than its English still fits: button labels wrap or shorten in the translation, never clip, and each language is looked at on a TV before it ships.
- Text scale to 1.3× without clipping; at 1.3× the playbill drops the explanation line, and above it the title keeps to one line and the secondary button goes.
- Controller: D-pad/left stick move, A select, B back, Y long-press menu, Start search, Select/View quick settings. Shown once in onboarding when a controller is detected.

## 12. Tier adaptations

Lite mode is on by itself on Tier C, a TV with under 1.8 GB of memory, and Settings, Look turns it on or off on any TV; a change takes effect at once, except that how far each row keeps tiles ready past its edge follows when Lounge next starts. A Tier C TV with Lite mode off follows Tier B, with Tier C's picture cache. The Lite column is what Lite mode leaves out unless the person keeps it on the Lite mode sheet (5.5): a kept thing takes its tier's own value, the Stage's prefetch, the light field clock and the screensaver's step stay at Tier B's, and the picture cache stays at 14 MB whatever is kept.

| | Tier A (Streamer) | Tier B (TCL) | Tier C / Lite |
|---|---|---|---|
| Backdrop spill | Shader, moves over `travel`; the plain spill before Android 13 | Same | Off: plain `velvet` behind the rows |
| Artwork light | Glow at 34 % alpha | Same | Same |
| Shader wallpaper | On | On | Off |
| Idle dim | On | On | On (free) |
| Light field clock | 333 ms steps; sleeps after 60 s idle | 500 ms steps; sleeps after 60 s idle | Off |
| Live background | Optional; 30 fps at half resolution, slowing to 20 fps and then a third by GPU time | Same | Off |
| Rows built ahead | Every row, in idle time after the home opens, each kept once built | Same | The two rows below and the one above those on screen, following them; each kept once built |
| Pictures arriving | Fade in over 180 ms | Same | Shown at once |
| Stage change | The crossfade of 6.3 | Same | The artwork cuts; the playbill still swaps as in 6.3 |
| Stage pictures decoded ahead | All of them | The one each side of the selection | Same as Tier B |
| Tiles ready past a row's edge | 820 px ahead, 420 px behind | 420 px each way | Same as Tier B |
| Picture cache | 40 MB | 28 MB | 14 MB |
| Screensaver push-in | Stepped at 4 Hz | Stepped at 2 Hz | Off |
| Screensaver change | Crossfade over 2.4 s | Same | Fade over 400 ms |
| Now Playing bars | Stepped at 8 Hz | Same | Still |
| Abstract scenes | 30 fps, half the resolution, slowing to 20 fps before each step down to a sixth by frame time; fine scenes climb to full size where it holds | Same | Same; Android 13 or later |

On every tier the picture cache lets go of its pictures once the home and the screensaver have both been out of sight for 30 seconds, keeping its size; pictures the home still draws stay held, and so do the first spotlight's and those the Stage decodes ahead, which it keeps for Home to open on. When the home comes back, the Stage's pictures decoded ahead are asked for again.

## 13. Streamer-specific (primary device)

- Remote keys: Home → Stage; Back → up one level; Assistant → system (we never intercept); YouTube/Netflix → launch, unless the person gave the button a new job in Remote buttons (5.5); star button → whatever the user set in Google's own settings (we suggest our Search). Lounge takes a key from the app in front only for a button the person changed themselves, and never the arrows, OK, Back, volume or power; Home only where the person turned on Home opens Lounge. The one exception is the sleep timer's last minute (7.5), when the first press of any button but volume, Home and power asks for more time and does not reach the app.
- TV controls card replaces the Inputs row; it is the last Stage-strip tile and also lives in the top bar, until TV controls is turned off in Settings.
- Default home layout: Stage, Continue watching, Your apps, Games. Your apps is the pins in their order, then the five apps opened last (Settings: pins only, 5, 10 or 15), then the All apps tile; games keep to their row. The TV controls row appears only on a TV with inputs; on the Streamer the card is the last strip tile and lives in the top bar, nowhere else.
- Google Photos ambient remains the user's screensaver unless they pick ours.

## 14. Design QA checklist (per release)

- [ ] No pure white, no fake black, no colour used as paint for text/icons.
- [ ] No all-caps, no eyebrows, no dot-joined metadata.
- [ ] Only the focused element glows; the spill is centred on it.
- [ ] Stage change performs exactly the 6.3 choreography and nothing else moves.
- [ ] Every row that renders has content; every overlay closes with Back and restores focus.
- [ ] Reduced motion and high contrast verified on the Streamer with TalkBack on.
- [ ] 1080p screenshots of Home (expanded and collapsed), Search, TV guide, TV controls, Now Playing, Notifications and Ambient attached to the release, taken from the HDMI capture rig.
