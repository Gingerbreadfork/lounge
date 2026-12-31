package tv.lounge.feature.home

import androidx.compose.runtime.staticCompositionLocalOf
import android.content.res.Resources
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.isUnspecified
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Icon
import kotlinx.coroutines.delay
import androidx.tv.material3.Text
import androidx.compose.ui.graphics.painter.ColorPainter
import coil3.compose.rememberAsyncImagePainter
import coil3.request.ImageRequest
import coil3.size.Size as CoilSize
import tv.lounge.core.Badge
import tv.lounge.core.RowSize
import tv.lounge.core.Tile
import tv.lounge.core.TileKind
import tv.lounge.design.Badge as BadgeView
import tv.lounge.design.Dimens
import tv.lounge.design.HouseLight
import tv.lounge.design.Lights
import tv.lounge.design.LoungeGlyphs
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.ProgressBar
import tv.lounge.design.R as DesignR
import tv.lounge.design.argb
import tv.lounge.design.focusRim
import tv.lounge.design.lightGlow
import tv.lounge.design.lightState
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.screensaver.words

/** Whether rows draw their tiles a size up, as Settings has it. */
val LocalLargeTiles = staticCompositionLocalOf { false }

/** The next size up, where there is one. */
internal fun RowSize.larger(): RowSize = when (this) {
    RowSize.S -> RowSize.M
    RowSize.M, RowSize.L -> RowSize.L
}

/** Tile sizes at 1080p (DESIGN.md §5.3). */
fun tileSize(kind: TileKind, size: RowSize): DpSize = when (kind) {
    TileKind.POSTER -> when (size) {
        RowSize.S -> DpSize(176.dp, 264.dp); RowSize.M -> DpSize(208.dp, 312.dp); RowSize.L -> DpSize(248.dp, 372.dp)
    }
    TileKind.LANDSCAPE -> when (size) {
        RowSize.S -> DpSize(320.dp, 180.dp); RowSize.M -> DpSize(384.dp, 216.dp); RowSize.L -> DpSize(448.dp, 252.dp)
    }
    TileKind.APP_BANNER -> when (size) {
        RowSize.S -> DpSize(256.dp, 144.dp); RowSize.M -> DpSize(288.dp, 162.dp); RowSize.L -> DpSize(320.dp, 180.dp)
    }
    TileKind.COMPACT -> when (size) {
        RowSize.S -> DpSize(288.dp, 72.dp); RowSize.M -> DpSize(320.dp, 80.dp); RowSize.L -> DpSize(352.dp, 88.dp)
    }
}

/** An app's artwork is its banner, which already carries its name. */
private fun Tile.artIsBanner(): Boolean = artworkPath != null && id.startsWith("app:")

/**
 * One tile. Focus is light: scale, glow and the backdrop spill, and everything else is a
 * brightness state (DESIGN.md §6.1).
 */
@Composable
fun TileView(
    tile: Tile,
    kind: TileKind,
    size: DpSize,
    lights: State<Lights>,
    rowName: String,
    onFocused: (Boolean, Rect) -> Unit,
    onClick: () -> Unit,
    onLongPress: (Rect) -> Unit,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester? = null,
    /** Adds the title block to a landscape tile. */
    chrome: Boolean = true,
    /** Keeps the tile lit while its menu is open. */
    held: Boolean = false,
    /** A horizontal offset in px, read while drawing. */
    nudge: (() -> Float)? = null,
    /** False in a row that wears the tile's badge itself, so it is said once. */
    badged: Boolean = true,
    /** False while the tile is kept off screen. */
    shown: () -> Boolean = { true },
    /** Replaces what is read out, for a tile whose words are drawn elsewhere. */
    description: String? = null,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val visuals = LoungeTheme.visuals
    val light = LoungeTheme.lightState
    var focused by remember { mutableStateOf(false) }
    // Where the tile is, read only when a menu or the light needs it: no state write per layout pass.
    val placed = remember { arrayOfNulls<LayoutCoordinates>(1) }
    fun bounds(): Rect = placed[0]?.takeIf { it.isAttached }?.boundsInRoot() ?: Rect.Zero
    val lightColor = LoungeTheme.colors.light(tile.lightArgb)
    val lit = focused || held

    // Scale, rim and glow follow one level and the house light eases as it draws, all read while
    // drawing: a focus change recomposes this tile once and a neighbour's change not at all.
    val litLevel = animateFloatAsState(if (lit) 1f else 0f, if (lit) motion.snap() else motion.settle(), label = "tileLit")
    val litScale = if (kind == TileKind.COMPACT) 0.04f else 0.06f
    // The idle level is read only by a lit tile, so the room going idle redraws no other glow.
    val glowAlpha = visuals.glowAlpha
    val glow: () -> Float = remember(litLevel, light, glowAlpha) {
        { litLevel.value.let { if (it <= 0.001f) 0f else it * glowAlpha * light.idleLevel } }
    }
    // Read unobserved: a change of light reaches the drawing below and never recomposes the tile.
    val house = remember { HouseLight(Snapshot.withoutReadObservation { if (lit) Lights.Focused else lights.value }) }
    val litNow = rememberUpdatedState(lit)
    // A row hands a new State when the tile moves; the light eases on from where it was.
    val lightsNow = rememberUpdatedState(lights)
    // Off screen the state is read unobserved, so a change in it does not draw the tile again.
    val state: (Boolean) -> Lights = remember(litNow, lightsNow) {
        { seen ->
            val read = { if (litNow.value) Lights.Focused else lightsNow.value.value }
            if (seen) read() else Snapshot.withoutReadObservation(read)
        }
    }
    // Whether it is on screen is watched only while it is not: coming back draws the tile, going away does not.
    val seen: () -> Boolean = remember(shown) { { Snapshot.withoutReadObservation(shown).also { if (!it) shown() } } }
    val filter: () -> androidx.compose.ui.graphics.ColorFilter? = remember(house, light, motion, seen) {
        { seen().let { house.filter(state(it), light, motion, it) } }
    }
    val brightnessNow: () -> Float = remember(house, light, motion, seen) {
        { seen().let { house.brightness(state(it), light, motion, it) } }
    }

    val resources = LocalResources.current
    // A compact tile grows with large text rather than cutting its two lines (DESIGN.md §4.1).
    val type = LoungeTheme.typography
    val compactHeight = with(LocalDensity.current) { type.title.lineHeight.toDp() + type.caption.lineHeight.toDp() } + 12.dp
    val drawn = if (kind == TileKind.COMPACT) DpSize(size.width * LoungeTheme.textScale, maxOf(size.height, compactHeight)) else size

    // The curtain only shows where no picture covers it; an opaque JPEG over it would be pure overdraw.
    val needsCurtain = kind == TileKind.COMPACT || tile.artworkPath == null
    val shape = remember { RoundedCornerShape(Dimens.tileRadius) }
    val menu = LocalTileMenus.current && hasMenu(tile)
    Box(
        modifier
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .onPlaced { coords ->
                placed[0] = coords
                if (focused) light.set(coords, lightColor)
            }
            .onFocusChanged {
                focused = it.isFocused
                if (it.isFocused) placed[0]?.let { c -> light.set(c, lightColor) }
                onFocused(it.isFocused, bounds())
            }
            // Held on a tile with no menu, OK is a press like any other.
            .tilePress(
                onClick,
                if (menu) ({ onLongPress(bounds()) }) else null,
                clickLabel = stringResource(if (tile.glyph != null) R.string.tiles_press else DesignR.string.common_open),
                longPressLabel = if (menu) stringResource(R.string.tiles_options) else null,
                opens = tile.action.isNotEmpty(),
            )
            .focusable()
            // Worded when it is asked for, not each time the tile is composed.
            .semantics { contentDescription = description ?: tileDescription(resources, tile, rowName) }
            // Two layers on purpose: the glow redraws every frame of a focus change, and inside the
            // tile's own layer it re-records only this tile. The clip is the inner layer.
            .graphicsLayer {
                val scale = 1f + litScale * litLevel.value
                scaleX = scale
                scaleY = scale
                translationX = nudge?.invoke() ?: 0f
            }
            .lightGlow(lightColor, glow, cornerRadius = Dimens.tileRadius)
            .graphicsLayer {
                this.shape = shape
                clip = true
                // An app hidden from every row sits back until it has focus. On this layer, so the glow outside it is not cut off.
                if (tile.hidden) alpha = 0.45f + 0.55f * litLevel.value
            }
            .focusRim(colors, { litLevel.value }, Dimens.tileRadius)
            .size(drawn)
            .then(if (needsCurtain) Modifier.background(colors.curtain) else Modifier),
    ) {
        when (kind) {
            TileKind.POSTER -> PosterContent(tile, filter, size)
            TileKind.LANDSCAPE -> LandscapeContent(tile, filter, brightnessNow, chrome, size, badged, focused)
            TileKind.APP_BANNER -> AppBannerContent(tile, filter, size, focused)
            TileKind.COMPACT -> CompactContent(tile, filter, brightnessNow, lightColor, drawn, focused)
        }
        // A pinned tile says so where it sits, so the word in the menu has something to point at.
        // The live badge owns the top-right corner, so the mark steps down beside the progress bar.
        if (kind != TileKind.COMPACT && (tile.pinned || tile.stagePinned)) {
            val live = tile.badge == Badge.LIVE && chrome && badged
            PinMark(Modifier.align(if (live) Alignment.BottomEnd else Alignment.TopEnd).padding(horizontal = 10.dp, vertical = if (live) 22.dp else 10.dp))
        }
    }
}

/** What is read out for a tile: "<title>, <row name>, <state>" (DESIGN.md §11). */
internal fun tileDescription(resources: Resources, tile: Tile, rowName: String): String {
    val state = buildList {
        tile.subtitle?.let { add(spokenEpisodes(resources, it)) }
        tile.timeLeft?.takeIf { it != tile.subtitle }?.let { add(it) }
        when (tile.badge) {
            Badge.LIVE -> add(resources.getString(R.string.tiles_spoken_live))
            Badge.NEW -> add(resources.getString(R.string.tiles_spoken_new))
            Badge.CONNECTED -> add(resources.getString(R.string.tiles_spoken_connected))
            else -> Unit
        }
        if (tile.stagePinned) add(resources.getString(R.string.tiles_spoken_pinned_stage))
        if (tile.pinned) add(resources.getString(R.string.tiles_spoken_pinned))
        if (tile.hidden) add(resources.getString(R.string.tiles_spoken_hidden))
    }
    if (state.isEmpty()) return resources.getString(R.string.tiles_description, tile.title, rowName)
    return resources.getString(R.string.tiles_description_state, tile.title, rowName, spokenList(resources, state))
}

/** [parts] said one after the other, set apart as the language sets apart the things in a list. */
internal fun spokenList(resources: Resources, parts: List<String>): String =
    parts.reduceOrNull { said, next -> resources.getString(R.string.tiles_spoken_join, said, next) }.orEmpty()

/** How lit a control's glyph is drawn: resting, half lit while a press is on its way, and lit. */
internal fun glyphLevel(on: Boolean?, pending: Boolean): Float = when {
    pending -> 0.5f
    on == true -> 1f
    else -> 0f
}

/** The filter a glyph was last drawn with, and the colour it is for. */
private class GlyphTint {
    var color = Color.Unspecified
    var filter: ColorFilter? = null
}

/**
 * A control's glyph. One that is on takes the thing's own light and one that is off rests in
 * `dust`; a control with no state to show is `houselight`. It dims with its tile, so a row of lit
 * lamps never outshines the focused one (DESIGN.md §3.2).
 */
@Composable
private fun ControlGlyph(tile: Tile, glyph: ImageVector, light: Color, brightness: () -> Float) {
    val colors = LoungeTheme.colors
    val pending = tile.on != null && LocalPendingPresses.current.waiting(tile)
    val level = animateFloatAsState(glyphLevel(tile.on, pending), LoungeTheme.motion.settle(), label = "glyphLit")
    val stateless = tile.on == null
    val painter = rememberVectorPainter(glyph)
    val tint = remember { GlyphTint() }
    Box(
        Modifier.size(32.dp).drawBehind {
            val base = if (stateless) colors.houselight else lerp(colors.dust, light, level.value)
            val b = brightness()
            val color = Color(base.red * b, base.green * b, base.blue * b, base.alpha)
            // The same filter until the colour changes, so a still tile allocates nothing.
            if (tint.filter == null || tint.color != color) {
                tint.color = color
                tint.filter = ColorFilter.tint(color)
            }
            with(painter) { draw(size, colorFilter = tint.filter) }
        },
    )
}

private val episodeCode = Regex("(?<![\\p{L}\\d])[ST](\\d+) [EFÉA](\\d+)\\b")

/** "S2 E4" as "Season 2, Episode 4", so a screen reader does not spell it out. */
internal fun spokenEpisodes(resources: Resources, text: String): String =
    text.replace(episodeCode) { resources.getString(R.string.tiles_spoken_episode, it.groupValues[1], it.groupValues[2]) }

/** A small pin on a `velvet` disc, the same on every tile style (DESIGN.md §7.3). */
@Composable
private fun PinMark(modifier: Modifier) {
    val colors = LoungeTheme.colors
    Box(modifier.size(26.dp).background(colors.velvet.copy(alpha = 0.72f), androidx.compose.foundation.shape.CircleShape), contentAlignment = Alignment.Center) {
        Icon(LoungeIcons.Pin, contentDescription = null, tint = colors.limelight, modifier = Modifier.size(15.dp))
    }
}

/**
 * The tile's picture over its tint. The painter is drawn by hand so the house-light filter is read
 * while drawing, never in composition. The tint is the painter's placeholder, so nothing is drawn
 * under the picture once it is up.
 */
@Composable
private fun Artwork(path: String?, filter: () -> androidx.compose.ui.graphics.ColorFilter?, tint: Color, size: DpSize, modifier: Modifier = Modifier) {
    val colors = LoungeTheme.colors
    // A picture kept as a PNG can be seen through, so it gets the same body as a tile with none.
    if (path == null || path.endsWith(".png")) {
        // A diagonal of the item's light into curtain, opaque, so the tile reads as made, not missing.
        Box(modifier.fillMaxSize().background(Brush.linearGradient(listOf(tint.copy(alpha = 1f).compositeOver(colors.curtain, 0.4f), colors.curtain))))
    }
    if (path == null) return
    FilteredPicture(path, filter, if (path.endsWith(".png")) null else remember(tint) { ColorPainter(tint) }, size, ContentScale.Crop, modifier.fillMaxSize())
}

/** A picture drawn with [filter] read at draw time, cover-cropped or fitted inside its box. */
@Composable
private fun FilteredPicture(
    path: String,
    filter: () -> androidx.compose.ui.graphics.ColorFilter?,
    placeholder: Painter?,
    size: DpSize,
    contentScale: ContentScale,
    modifier: Modifier,
) {
    val context = LocalContext.current
    val density = LocalDensity.current
    val request = remember(path, size, density) {
        val (w, h) = with(density) { size.width.roundToPx() to size.height.roundToPx() }
        ImageRequest.Builder(context).data(path).size(CoilSize(w.coerceAtLeast(1), h.coerceAtLeast(1))).build()
    }
    val painter = rememberAsyncImagePainter(model = request, placeholder = placeholder, error = placeholder, contentScale = contentScale)
    Box(
        modifier.drawBehind {
            val intrinsic = painter.intrinsicSize
            val cf = filter()
            if (intrinsic.isUnspecified || intrinsic.width <= 0f || intrinsic.height <= 0f) {
                with(painter) { draw(this@drawBehind.size, colorFilter = cf) }
                return@drawBehind
            }
            val sx = this.size.width / intrinsic.width
            val sy = this.size.height / intrinsic.height
            val scale = if (contentScale == ContentScale.Fit) minOf(sx, sy) else maxOf(sx, sy)
            val drawn = Size(intrinsic.width * scale, intrinsic.height * scale)
            val dx = (this.size.width - drawn.width) / 2f
            val dy = (this.size.height - drawn.height) / 2f
            clipRect {
                translate(dx, dy) { with(painter) { draw(drawn, colorFilter = cf) } }
            }
        },
    )
}

private fun Color.compositeOver(base: Color, amount: Float): Color = Color(
    red = base.red + (red - base.red) * amount,
    green = base.green + (green - base.green) * amount,
    blue = base.blue + (blue - base.blue) * amount,
    alpha = 1f,
)

/**
 * A one-line title cut at a word boundary with an ellipsis when it would overflow [width],
 * never mid-word (DESIGN.md §4.2). Measured once for each text and width, and remembered.
 */
@Composable
fun rememberFittedLine(text: String, style: TextStyle, width: Dp): String = rememberFittedLines(text, style, width, 1)

/**
 * Text that wraps to at most [maxLines] lines within [width] and, when it would need more, is cut
 * at a word boundary with an ellipsis, never mid-word (DESIGN.md §4.2).
 */
@Composable
fun rememberFittedLines(text: String, style: TextStyle, width: Dp, maxLines: Int): String {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    return remember(text, style, width, density, maxLines) {
        val maxWidth = with(density) { width.roundToPx() }.coerceAtLeast(1)
        fun overflows(s: String) = measurer.measure(AnnotatedString(s), style, maxLines = maxLines, softWrap = maxLines > 1, constraints = Constraints(maxWidth = maxWidth)).hasVisualOverflow
        if (!overflows(text)) return@remember text
        // The longest cut that fits. A longer one never needs less room, so half are ruled out each time.
        val cuts = cutPlaces(text)
        var fit = text
        var from = 0
        var to = cuts.size
        while (from < to) {
            val middle = (from + to) / 2
            val candidate = trimCut(text.substring(0, cuts[middle])) + "…"
            if (overflows(candidate)) {
                to = middle
            } else {
                fit = candidate
                from = middle + 1
            }
        }
        fit
    }
}

/**
 * [text], cut short, without the marks it should not end with before an ellipsis. German closes a
 * quote with “, so that one goes only from text with Chinese characters or kana.
 */
internal fun trimCut(text: String): String {
    val opens = text.hasSpaceless()
    return text.trimEnd { it in " ,:;-–—，、：；（《〈「『【〔" || opens && it in "“‘" }
}

/** Where [text] may be cut short: at each space, and beside each Chinese character or kana. */
internal fun cutPlaces(text: String): List<Int> {
    val places = ArrayList<Int>()
    var before = 0
    var at = 0
    while (at < text.length) {
        val letter = text.codePointAt(at)
        // A mark belongs to the letter it follows, as kana's voicing does.
        val mark = Character.getType(letter).toByte() == Character.NON_SPACING_MARK
        if (at > 0 && (letter == ' '.code || !mark && (isSpaceless(before) || isSpaceless(letter)))) places += at
        before = letter
        at += Character.charCount(letter)
    }
    return places
}

/** The runs of [text] that a line keeps whole: its words, and each Chinese character or kana. */
internal fun wholeRuns(text: String): List<String> =
    (listOf(0) + cutPlaces(text) + text.length).zipWithNext { from, to -> text.substring(from, to).trim(' ') }

/**
 * Whether every word of [text] fits [width] by itself, so wrapping never has to break one. A word
 * in a script written without spaces wraps between its letters, so it counts as fitting.
 */
@Composable
internal fun rememberWordsFit(text: String, style: TextStyle, width: Dp): Boolean {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    return remember(text, style, width, density) {
        val maxWidth = with(density) { width.roundToPx() }
        text.split(' ').all { it.wrapsBetweenLetters() || measurer.measure(AnnotatedString(it), style, maxLines = 1, softWrap = false).size.width <= maxWidth }
    }
}

/** Whether a line of this may break between its letters, as in Japanese, Thai or Korean. */
internal fun String.wrapsBetweenLetters(): Boolean =
    codePoints().anyMatch { letter ->
        when (Character.UnicodeScript.of(letter)) {
            Character.UnicodeScript.HANGUL, Character.UnicodeScript.THAI, Character.UnicodeScript.LAO, Character.UnicodeScript.KHMER, Character.UnicodeScript.MYANMAR -> true
            else -> isSpaceless(letter)
        }
    }

@Composable
private fun PosterContent(tile: Tile, filter: () -> androidx.compose.ui.graphics.ColorFilter?, size: DpSize) {
    val colors = LoungeTheme.colors
    Box(Modifier.fillMaxSize()) {
        Artwork(tile.artworkPath, filter, LoungeTheme.colors.light(tile.lightArgb).copy(alpha = 0.25f), size)
        TileBadge(tile.badge, Modifier.align(Alignment.TopStart).padding(16.dp))
        if (tile.artworkPath == null) {
            // A size down where a word would not fit the poster whole.
            val type = LoungeTheme.typography
            Text(
                tile.title,
                style = if (rememberWordsFit(tile.title, type.title, size.width - 32.dp)) type.title else type.meta,
                color = colors.limelight,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.align(Alignment.BottomStart).padding(16.dp),
            )
        }
    }
}

@Composable
private fun LandscapeContent(
    tile: Tile,
    filter: () -> androidx.compose.ui.graphics.ColorFilter?,
    brightness: () -> Float,
    chrome: Boolean,
    size: DpSize,
    badged: Boolean,
    focused: Boolean,
) {
    val colors = LoungeTheme.colors
    // A banner names itself and the filmstrip speaks through its pictures; text only with chrome or when the art is missing.
    // A borrowed banner always carries its title, or the strip would show the app twice over.
    val showText = (chrome || tile.artworkPath == null || tile.borrowedArt) && !tile.artIsBanner()
    val live = tile.badge == Badge.LIVE
    // Over a picture that says some of the title, only the rest of it, which may be nothing.
    val words = tile.artTitle ?: tile.title
    // A channel's card, lent to what is on: it names the channel, so it is kept readable.
    val card = live && tile.borrowedArt
    // Where the words sit, measured up from the tile's foot, so the scrim can be deep enough behind each line.
    val type = LoungeTheme.typography
    val density = LocalDensity.current
    // A title to be read whole wraps onto a second line, cut at a word when it needs a third.
    val wrapped = if (tile.wrapTitle && words.isNotEmpty()) rememberFittedLines(words, type.title, size.width - 40.dp, 2) else null
    val titleLines = if (wrapped != null && rememberFittedLine(words, type.title, size.width - 40.dp) != words) 2 else 1
    val titleLine = if (words.isNotEmpty()) with(density) { type.title.lineHeight.toDp() } * titleLines + 2.dp else 0.dp
    val metaLine = if (tile.subtitle != null) with(density) { type.meta.lineHeight.toDp() } else 0.dp
    val wordsHeight = (if (tile.progress != null) 32.dp else 20.dp) + titleLine + metaLine
    val plainScrim = (wordsHeight + ScrimFade).coerceAtMost(size.height)
    Box(Modifier.fillMaxSize()) {
        Artwork(tile.artworkPath, filter, LoungeTheme.colors.light(tile.lightArgb).copy(alpha = 0.25f), size)
        if (showText && tile.artworkPath != null) {
            val scrim = when {
                // With no title to carry, the card needs only a foot for the line of time left.
                card && words.isEmpty() -> Brush.verticalGradient(0f to Color.Transparent, 1f to colors.velvet.copy(alpha = 0.85f))
                // Its upper half stays clear, and the words over the lower half stand off it.
                card -> Brush.verticalGradient(0f to Color.Transparent, 0.40f to colors.velvet.copy(alpha = 0.25f), 0.62f to colors.velvet.copy(alpha = 0.78f), 1f to colors.velvet.copy(alpha = 0.92f))
                // A borrowed banner is a backdrop, not the picture, so its scrim starts higher and ends deeper.
                tile.borrowedArt ->
                    Brush.verticalGradient(0f to colors.velvet.copy(alpha = 0.10f), 0.35f to colors.velvet.copy(alpha = 0.70f), 1f to colors.velvet.copy(alpha = 0.94f))
                else -> {
                    val wordsTop = plainScrim - wordsHeight
                    wordsScrim(colors.velvet, plainScrim, titleTop = wordsTop.takeIf { titleLine > 0.dp }, metaTop = (wordsTop + titleLine).takeIf { metaLine > 0.dp })
                }
            }
            Box(
                Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .height(
                        when {
                            card && words.isEmpty() -> size.height * 0.35f
                            tile.borrowedArt -> size.height
                            else -> plainScrim
                        },
                    )
                    .background(scrim),
            )
        }
        // A live tile carries the channel's logo: large above the words when it is all the picture
        // there is, else top-left over the programme's own (DESIGN.md §7.1).
        if (live && tile.iconPath != null && chrome) {
            if (tile.artworkPath == null) {
                val logo = DpSize(176.dp, 92.dp)
                FilteredPicture(tile.iconPath!!, filter, null, logo, ContentScale.Fit, Modifier.align(Alignment.TopCenter).padding(top = 24.dp).size(logo))
            } else {
                FilteredPicture(
                    tile.iconPath!!,
                    filter,
                    null,
                    DpSize(56.dp, 56.dp),
                    ContentScale.Fit,
                    Modifier.align(Alignment.TopStart).padding(16.dp).size(56.dp).clip(RoundedCornerShape(8.dp)),
                )
            }
        }
        if (chrome && badged) TileBadge(tile.badge, Modifier.align(if (live) Alignment.TopEnd else Alignment.TopStart).padding(16.dp))
        if (showText) {
            Column(
                Modifier.align(Alignment.BottomStart).padding(start = 20.dp, end = 20.dp, bottom = if (tile.progress != null) 32.dp else 20.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                when {
                    words.isEmpty() -> Unit
                    wrapped != null -> Text(wrapped, style = type.title, color = colors.limelight, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    else -> RunningTitle(words, type.title, size.width - 40.dp, focused)
                }
                tile.subtitle?.let {
                    Text(rememberFittedLine(it, LoungeTheme.typography.meta, size.width - 40.dp), style = LoungeTheme.typography.meta, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        tile.progress?.let {
            ProgressBar(
                it,
                Modifier.align(Alignment.BottomCenter).padding(start = 16.dp, end = 16.dp, bottom = 12.dp).fillMaxWidth(),
                thickness = 4.dp,
                brightness = brightness,
            )
        }
    }
}

/** How far above the words a landscape tile's scrim starts to fall in. */
private val ScrimFade = 56.dp

/**
 * The scrim under a landscape tile's words: clear above them, and deep enough by [titleTop] for
 * `limelight` and by [metaTop] for `dust` to read over white artwork (DESIGN.md §7.1).
 */
private fun wordsScrim(velvet: Color, height: Dp, titleTop: Dp?, metaTop: Dp?): Brush {
    val stops = buildList {
        add(0f to Color.Transparent)
        titleTop?.let { add((it / height).coerceIn(0.01f, 0.98f) to velvet.copy(alpha = 0.66f)) }
        metaTop?.let { add((it / height).coerceIn(0.02f, 0.99f) to velvet.copy(alpha = 0.86f)) }
        add(1f to velvet.copy(alpha = 0.92f))
    }.distinctBy { it.first }.sortedBy { it.first }
    return Brush.verticalGradient(*stops.toTypedArray())
}

@Composable
private fun AppBannerContent(tile: Tile, filter: () -> androidx.compose.ui.graphics.ColorFilter?, size: DpSize, focused: Boolean) {
    val colors = LoungeTheme.colors
    if (tile.artworkPath != null) {
        Artwork(tile.artworkPath, filter, LoungeTheme.colors.light(tile.lightArgb).copy(alpha = 0.25f), size)
    } else {
        // The smallest tile gives the icon less room, so the name has more.
        val small = size.width < 288.dp
        val side = if (small) 16.dp else 20.dp
        val gap = if (small) 12.dp else 16.dp
        val picture = if (small) 48.dp else 72.dp
        Row(
            Modifier.fillMaxSize().padding(horizontal = side),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(gap),
        ) {
            if (tile.iconPath != null) {
                FilteredPicture(tile.iconPath!!, filter, null, DpSize(picture, picture), ContentScale.Fit, Modifier.size(picture).clip(RoundedCornerShape(if (small) 12.dp else 16.dp)))
            } else {
                Icon(LoungeIcons.Apps, contentDescription = null, tint = if (tile.id == "control:allapps") colors.houselight else colors.dust, modifier = Modifier.size(48.dp))
            }
            val nameWidth = size.width - side * 2 - gap - if (tile.iconPath != null) picture else 48.dp
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                // A name with a word too long for the line keeps to one line, which runs across under focus (DESIGN.md §4.2).
                if (rememberWordsFit(tile.title, LoungeTheme.typography.title, nameWidth)) {
                    Text(tile.title, style = LoungeTheme.typography.title, color = colors.limelight, maxLines = 2, overflow = TextOverflow.Ellipsis)
                } else {
                    RunningTitle(tile.title, LoungeTheme.typography.title, nameWidth, focused)
                }
                // Two tiles have a line under the name: All apps says how many it opens onto, a hidden app that it is hidden.
                (tile.subtitle ?: if (tile.hidden) stringResource(DesignR.string.common_hidden) else null)?.let { Text(it, style = LoungeTheme.typography.caption, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
        }
    }
}

/** An icon and two lines; both are cut at a word and run across once the tile has held focus a while. */
@Composable
private fun CompactContent(
    tile: Tile,
    filter: () -> androidx.compose.ui.graphics.ColorFilter?,
    brightness: () -> Float,
    light: Color,
    size: DpSize,
    focused: Boolean,
) {
    val colors = LoungeTheme.colors
    val pinned = tile.pinned || tile.stagePinned
    val connected = tile.badge == Badge.CONNECTED
    // A glyph Lounge does not draw gives way to the plugin's logo, and to a ring without one.
    val glyph = tile.glyph?.let { LoungeGlyphs.named(it) ?: LoungeGlyphs.Thing.takeIf { tile.iconPath == null } }
    // A tile to read that brings no picture is its words alone.
    val icon = when {
        glyph != null -> 32.dp
        tile.iconPath != null -> 48.dp
        tile.action.isEmpty() && !tile.id.startsWith("device:") && !tile.id.startsWith("notice:") -> 0.dp
        else -> 32.dp
    }
    // The row's padding, the icon and its gap, and whatever trails the words.
    val wordsWidth = size.width - 32.dp - (if (icon > 0.dp) icon + 14.dp else 0.dp) -
        (if (pinned) 15.dp + 14.dp else 0.dp) - (if (connected) 10.dp + 14.dp else 0.dp)
    Row(
        Modifier.fillMaxSize().padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        when {
            glyph != null -> ControlGlyph(tile, glyph, light, brightness)
            tile.iconPath != null -> FilteredPicture(tile.iconPath!!, filter, null, DpSize(48.dp, 48.dp), ContentScale.Fit, Modifier.size(48.dp).clip(RoundedCornerShape(12.dp)))
            tile.id.startsWith("device:") -> Icon(LoungeIcons.Tv, contentDescription = null, tint = colors.houselight, modifier = Modifier.size(32.dp))
            tile.id.startsWith("notice:") -> Icon(LoungeIcons.Info, contentDescription = null, tint = colors.houselight, modifier = Modifier.size(32.dp))
            icon == 0.dp -> Unit
            else -> Icon(LoungeIcons.Apps, contentDescription = null, tint = colors.dust, modifier = Modifier.size(32.dp))
        }
        Column(Modifier.weight(1f)) {
            RunningTitle(tile.title, LoungeTheme.typography.title, wordsWidth, focused)
            tile.subtitle?.let { RunningTitle(it, LoungeTheme.typography.caption, wordsWidth, focused, color = colors.dust) }
        }
        if (pinned) Icon(LoungeIcons.Pin, contentDescription = null, tint = colors.dust, modifier = Modifier.size(15.dp))
        if (connected) tv.lounge.design.Dot(colors.signal)
    }
}

/** A badge on a `velvet` plate, as the pin is, so its word reads over a pale picture (DESIGN.md §7.3). */
@Composable
private fun TileBadge(badge: Badge?, modifier: Modifier) {
    val colors = LoungeTheme.colors
    if (badge != Badge.LIVE && badge != Badge.NEW) return
    Box(modifier.background(colors.velvet.copy(alpha = 0.85f), RoundedCornerShape(14.dp)).padding(horizontal = 10.dp, vertical = 2.dp)) {
        when (badge) {
            // Reads idle here, so only the badge recomposes for it.
            Badge.LIVE -> BadgeView(stringResource(R.string.tiles_badge_live), dot = colors.ember, idle = LoungeTheme.lightState.idle)
            else -> BadgeView(stringResource(R.string.tiles_badge_new), textColor = colors.houselight)
        }
    }
}

/**
 * What stands under a focused poster: its title, or for a season or an episode which one it is,
 * since the poster names the show and the line has only the poster's width (DESIGN.md §7.1).
 */
internal fun posterLine(tile: Tile): String = tile.subtitle?.takeIf { tile.part && it.isNotBlank() } ?: tile.title

/** Title that appears under a focused poster tile (DESIGN.md §7.1). */
@Composable
fun FocusedTitle(visible: Boolean, title: String, width: Dp) {
    AnimatedVisibility(visible, enter = fadeIn(LoungeTheme.motion.snap()), exit = fadeOut(LoungeTheme.motion.settle())) {
        RunningTitle(title, LoungeTheme.typography.meta, width, visible, Modifier.padding(top = FocusedTitleGap))
    }
}

/** The air between a poster and the title under it. */
internal val FocusedTitleGap = 12.dp

/** How long a tile is sat on before a title cut short starts across. */
private const val TITLE_RUNS_AFTER_MS = 1_200L

/**
 * A one-line title [width] wide. One cut short runs across, over and over, once its tile has been
 * [focused] a while, so all of it can be read; with reduced motion it stays cut (DESIGN.md §4.2).
 */
@Composable
private fun RunningTitle(text: String, style: TextStyle, width: Dp, focused: Boolean, modifier: Modifier = Modifier, color: Color = LoungeTheme.colors.limelight) {
    val fitted = rememberFittedLine(text, style, width)
    // One long word cannot be cut at a word, so the drawn line says whether it was cut short.
    var clipped by remember(text, style, width) { mutableStateOf(false) }
    val cut = fitted != text || clipped
    val still = LoungeTheme.motion.reducedMotion
    var running by remember { mutableStateOf(false) }
    LaunchedEffect(focused, cut, still) {
        running = false
        if (focused && cut && !still) {
            delay(TITLE_RUNS_AFTER_MS)
            running = true
        }
    }
    if (running) {
        Text(
            text,
            style = style,
            color = color,
            maxLines = 1,
            softWrap = false,
            modifier = modifier.width(width).fadedEnds().basicMarquee(iterations = Int.MAX_VALUE, repeatDelayMillis = 1_500, initialDelayMillis = 0, velocity = 72.dp),
        )
    } else {
        Text(fitted, style = style, color = color, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = modifier, onTextLayout = { clipped = it.hasVisualOverflow })
    }
}

/** Fades what is drawn out towards both ends, so words running across arrive and leave softly. */
private fun Modifier.fadedEnds(): Modifier = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
    drawContent()
    val fade = (20.dp.toPx() / size.width).coerceAtMost(0.25f)
    drawRect(Brush.horizontalGradient(0f to Color.Transparent, fade to Color.Black, 1f - fade to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
}
