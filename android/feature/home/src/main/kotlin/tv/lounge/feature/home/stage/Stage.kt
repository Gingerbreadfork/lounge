package tv.lounge.feature.home.stage

import android.content.res.Resources
import androidx.compose.foundation.layout.requiredHeight
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.ui.layout.layout
import androidx.compose.runtime.derivedStateOf
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.semantics.semantics
import androidx.tv.material3.Icon
import tv.lounge.design.LoungeIcons
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.Density
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import androidx.compose.ui.graphics.painter.BrushPainter
import androidx.lifecycle.compose.LifecycleStartEffect
import coil3.SingletonImageLoader
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import tv.lounge.core.SpotlightKind
import tv.lounge.core.Stage
import tv.lounge.core.StageSpotlight
import tv.lounge.core.Tile
import tv.lounge.design.ButtonKind
import tv.lounge.design.Dimens
import tv.lounge.design.Lights
import tv.lounge.design.LocalLightState
import tv.lounge.design.LocalSwapSlotActive
import tv.lounge.design.LoungeButton
import tv.lounge.design.LoungeTheme
import tv.lounge.design.ProgressBar
import tv.lounge.design.BillLight
import tv.lounge.design.LocalLightState
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInRoot
import tv.lounge.design.SpillMask
import tv.lounge.design.Swap
import tv.lounge.design.argb
import tv.lounge.design.drawSpill
import tv.lounge.design.glowRoom
import tv.lounge.design.lightGlow
import tv.lounge.feature.home.KeepStart
import tv.lounge.feature.home.LocalTileMenus
import tv.lounge.feature.home.R
import tv.lounge.feature.home.TileView
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.ask.line
import tv.lounge.feature.home.kids.clock
import tv.lounge.feature.home.larger
import tv.lounge.feature.home.pivotSpec
import tv.lounge.feature.home.rememberFittedLines
import tv.lounge.feature.home.rememberWordsFit
import tv.lounge.feature.home.spokenEpisodes
import tv.lounge.feature.home.spokenList
import tv.lounge.feature.home.tv.label

/** The playbill's text clears in the first 40 % of a swap and the new text starts at 35 %, so the two never overlap. */
private const val TEXT_OUT = 0.4f
private const val TEXT_IN_DELAY = 0.35f

/** Expanded Stage height: artwork 630 + gap 32 + strip 130 + gap 32 (DESIGN.md §5.1). */
val StageExpandedHeight = 630.dp + 32.dp + Dimens.stripTileHeight + 32.dp
val StageCollapsedHeight = Dimens.collapsedStageHeight + 32.dp

/**
 * The Stage: playbill, artwork and strip when expanded; a 200 dp band when focus is in the rows.
 * The proscenium lowers over 260 ms as one picture: the frame travels from beside the playbill to
 * the full-width band, cropping to the focal line, while the playbill and strip fade (DESIGN.md
 * §5.2, §6.3). [closing] shuts the band from below, 0 open and 1 gone, read while drawing.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun StageView(
    stage: Stage,
    selectedIndex: Int,
    selected: androidx.compose.runtime.IntState,
    expanded: Boolean,
    height: State<Dp>,
    indexed: Boolean,
    kids: Boolean,
    stripRequester: (Int) -> FocusRequester,
    stripFocus: () -> FocusRequester,
    playbillFocus: FocusRequester,
    upFocus: FocusRequester,
    onStripFocused: (Int, Tile) -> Unit,
    onStripClick: (Tile) -> Unit,
    onStripLongPress: (Tile, Rect, FocusRequester) -> Unit,
    onStripMoved: () -> Unit,
    onPrimary: (StageSpotlight) -> Unit,
    onSecondary: (StageSpotlight) -> Unit,
    onBandFocused: () -> Unit,
    onPlaybillFocusChanged: (Boolean) -> Unit,
    onStart: () -> Unit,
    modifier: Modifier = Modifier,
    closing: () -> Float = { 0f },
) {
    val motion = LoungeTheme.motion
    // The height is read in the layout phase and the progress in layout and draw, so the
    // proscenium animation never recomposes the Stage.
    val spotlight = stage.spotlights.getOrNull(selectedIndex) ?: stage.spotlights.firstOrNull()
    val progress = animateFloatAsState(if (expanded) 1f else 0f, motion.proscenium(), label = "stageProgress")
    val read: () -> Float = remember(progress) { { progress.value } }
    // The playbill and strip go in the first 60 % of the lowering and come back in the last 60 % of the raising.
    val shown: () -> Float = remember(progress) { { ((progress.value - 0.4f) / 0.6f).coerceIn(0f, 1f) } }
    // Read when focus searches, so the strip can refuse focus without recomposing its tiles.
    val expandedNow = rememberUpdatedState(expanded)
    val canTakeFocus: () -> Boolean = remember(expandedNow) { { expandedNow.value } }

    PrefetchStageArt(stage, selectedIndex)

    // The box never changes size and everything that moves here moves as a layer property, so a
    // frame of the lowering lays out nothing.
    val density = LocalDensity.current
    val geometry = remember(density, spotlight?.focalY) { FrameGeometry(density, spotlight?.focalY ?: 0.5f) }
    val glow = remember(spotlight?.glowArgb) { spotlight?.glowArgb.orEmpty().map { Color(it.toInt()) } }
    // The light drifts on the field's clock only while it shows, so a raised Stage leaves it alone.
    val lightState = LocalLightState.current
    val clock: () -> Float = remember(lightState, read, closing) { { if (read() < 0.85f && closing() < 1f) lightState.clock else 0f } }
    Box(modifier.fillMaxWidth().requiredHeight(StageExpandedHeight)) {
        if (spotlight != null) {
            StageFrame(
                spotlight = spotlight,
                index = stage.spotlights.indexOfFirst { it.id == spotlight.id },
                progress = read,
                closing = closing,
                geometry = geometry,
                glow = glow,
                light = LoungeTheme.colors.light(spotlight.lightArgb),
                clock = clock,
            )
            // The band's chrome is its own node at the band's place, so UP from the first row finds
            // something strictly above it. It stays composed while the Stage is up, transparent and
            // unfocusable.
            run {
                Box(
                    Modifier
                        .padding(start = Dimens.safeX)
                        .graphicsLayer {
                            clip = true
                            shape = geometry.frameShape(read(), originX = Dimens.safeX.toPx(), closing = closing())
                        },
                ) {
                    BandChrome(spotlight, read, closing, { geometry.left(read()) - geometry.safe }, !expanded, onBandFocused, LoungeTheme.colors)
                }
            }
        }
        // The playbill and strip stay composed while lowered, transparent and unfocusable, so
        // raising the Stage composes nothing.
        ExpandedStage(
            stage = stage,
            spotlight = spotlight,
            selected = selected,
            indexed = indexed,
            kids = kids,
            stripRequester = stripRequester,
            stripFocus = stripFocus,
            playbillFocus = playbillFocus,
            upFocus = upFocus,
            onStripFocused = onStripFocused,
            onStripClick = onStripClick,
            onStripLongPress = onStripLongPress,
            onStripMoved = onStripMoved,
            onPrimary = onPrimary,
            onSecondary = onSecondary,
            onPlaybillFocusChanged = onPlaybillFocusChanged,
            onStart = onStart,
            // Alpha modulates each draw, no offscreen layer.
            modifier = Modifier
                .fillMaxWidth()
                .requiredHeight(StageExpandedHeight)
                .graphicsLayer {
                    alpha = shown() * (1f - closing())
                    compositingStrategy = CompositingStrategy.ModulateAlpha
                },
            interactive = expanded,
            shown = shown,
            canTakeFocus = canTakeFocus,
        )
    }
}

/**
 * Decoded Stage pictures ahead of the selection, so a change never shows a placeholder first.
 * They and the first spotlight's are held while they are wanted, so Home finds them after the
 * cache has let go, whichever of them has moved to the front meanwhile.
 */
@Composable
private fun PrefetchStageArt(stage: Stage, selectedIndex: Int) {
    val context = LocalContext.current
    val all = LoungeTheme.visuals.tierA
    val ahead = remember(stage.spotlights, selectedIndex, all) {
        stageArtAhead(stage.spotlights.size, selectedIndex, all).flatMap { stageArtPaths(stage.spotlights[it]) }
    }
    val first = remember(stage.spotlights) { stage.spotlights.firstOrNull()?.let(::stageArtPaths).orEmpty() }
    val held = remember { HeldPictures<coil3.Image>() }
    // Counts returns to view; each asks again for the pictures ahead, which the cache may have let go.
    val returns = remember { mutableIntStateOf(0) }
    val seen = remember { booleanArrayOf(false) }
    LifecycleStartEffect(Unit) {
        // The start at composition is already covered by the first run below.
        if (seen[0]) returns.intValue++ else seen[0] = true
        onStopOrDispose {}
    }
    LaunchedEffect(ahead, first, returns.intValue) {
        val loader = SingletonImageLoader.get(context)
        val wanted = (ahead + first).distinct()
        held.keepOnly(wanted)
        // Asked for every time: a hit hands back the held picture, and after the cache was
        // cleared outright a fresh decode replaces it.
        for (path in wanted) {
            val request = ImageRequest.Builder(context).data(path)
                .listener(onSuccess = { _, result -> held.took(path, result.image) })
            loader.enqueue(request.build())
        }
    }
}

/** Which spotlights' pictures to decode ahead: all of them on a strong TV, else the selection and its neighbours. */
internal fun stageArtAhead(count: Int, selected: Int, all: Boolean): List<Int> =
    if (all) (0 until count).toList() else (selected - 1..selected + 1).filter { it in 0 until count }

/** The pictures the frame draws for [spotlight]: a framed one's backdrop and its banner, else its artwork. */
internal fun stageArtPaths(spotlight: StageSpotlight): List<String> {
    val path = spotlight.artworkPath ?: return emptyList()
    return if (spotlight.framed) listOf(spotlight.backdropPath ?: path, path).distinct() else listOf(path)
}

/** Holds decoded pictures for one set of paths and lets go of any other. Call on the main thread. */
internal class HeldPictures<T : Any> {
    private val held = HashMap<String, T>()
    private var paths: List<String> = emptyList()

    /** Holds only [paths] from now on. */
    fun keepOnly(paths: List<String>) {
        this.paths = paths
        held.keys.retainAll(paths.toSet())
    }

    /** Holds [picture] for [path] in place of any earlier one, if that path is still wanted. */
    fun took(path: String, picture: T) {
        if (path in paths) held[path] = picture
    }

    /** What is held for [path]. */
    operator fun get(path: String): T? = held[path]
}

/**
 * The one picture. Its frame interpolates between the artwork's place beside the playbill and the
 * band, and as it lowers the picture gives way to its own light. Both are laid out once and only
 * scaled and shifted, and the frame is a clip outline on a layer, so a frame of the lowering lays
 * out nothing. As the band closes its light narrows with the frame and dims at the last.
 */
@Composable
private fun StageFrame(
    spotlight: StageSpotlight,
    index: Int,
    progress: () -> Float,
    closing: () -> Float,
    geometry: FrameGeometry,
    glow: List<Color>,
    light: Color,
    clock: () -> Float,
) {
    Box(
        Modifier
            .fillMaxWidth()
            .requiredHeight(Dimens.stageArtworkHeight)
            .graphicsLayer {
                clip = true
                shape = geometry.frameShape(progress(), closing = closing())
            },
    ) {
        Box(
            Modifier
                // Taller than the frame, so it must be pinned to the top: an oversized child is
                // otherwise centred and the frame loses the picture's top.
                .wrapContentSize(Alignment.TopStart, unbounded = true)
                .requiredSize(BandWidth, BandWidth * 9 / 16)
                .graphicsLayer {
                    val p = progress()
                    val s = geometry.scale(p)
                    scaleX = s
                    scaleY = s
                    transformOrigin = TransformOrigin(0f, 0f)
                    translationX = geometry.left(p)
                    translationY = geometry.pictureTop(p)
                    // Hidden once the light covers it, so the lowered band never draws it underneath.
                    alpha = if (lightIn(p) >= 1f) 0f else 1f
                },
        ) {
            StageArtworkCrossfade(spotlight, index, Modifier.fillMaxSize())
        }
        // Laid out at the band's size and stretched to the frame, which a soft light allows.
        BandLight(
            glow = glow,
            light = light,
            velvet = LoungeTheme.colors.velvet,
            clock = clock,
            width = BandWidth,
            height = Dimens.collapsedStageHeight,
            modifier = Modifier
                .wrapContentSize(Alignment.TopStart, unbounded = true)
                .graphicsLayer {
                    // Composited whole, so the dither's Plus never lands on the frame's anti-aliased edge.
                    compositingStrategy = CompositingStrategy.Offscreen
                    val p = progress()
                    val c = closing()
                    alpha = lightIn(p) * lastLight(c)
                    scaleX = geometry.width(p) / geometry.bandW
                    scaleY = geometry.height(p, c) / geometry.bandH
                    transformOrigin = TransformOrigin(0f, 0f)
                    translationX = geometry.left(p)
                },
        )
    }
}

/** How far the light has taken over from the picture: none above 85 % expanded, all below 20 %. */
private fun lightIn(p: Float): Float {
    val t = ((0.85f - p) / 0.65f).coerceIn(0f, 1f)
    return t * t * (3f - 2f * t)
}

/** How much of the light is left as the band closes: all of it until the band is a line, none once it has shut. */
private fun lastLight(closing: Float): Float {
    val t = ((closing - 0.55f) / 0.45f).coerceIn(0f, 1f)
    return 1f - t * t * (3f - 2f * t)
}

/** The frame's rectangle and the picture's placement at a given progress (1 expanded, 0 lowered), in px. */
internal class FrameGeometry(density: Density, private val focalY: Float) {
    val safe = with(density) { Dimens.safeX.toPx() }
    val bandW = with(density) { BandWidth.toPx() }
    val bandH = with(density) { Dimens.collapsedStageHeight.toPx() }
    private val artW = with(density) { Dimens.stageArtworkWidth.toPx() }
    private val artH = with(density) { Dimens.stageArtworkHeight.toPx() }
    private val artX = with(density) { (Dimens.safeX + Dimens.playbillWidth + 48.dp).toPx() }
    private val radius = with(density) { Dimens.stageRadius.toPx() }
    private val pictureH = bandW * 9f / 16f

    fun left(p: Float) = safe + (artX - safe) * p
    fun width(p: Float) = bandW + (artW - bandW) * p
    fun height(p: Float) = bandH + (artH - bandH) * p

    /** The frame's height with [closing] of it shut from below, down to nothing. */
    fun height(p: Float, closing: Float) = height(p) * (1f - closing.coerceIn(0f, 1f))
    fun scale(p: Float) = width(p) / bandW

    /**
     * The picture's top edge: its focal line at the frame's middle, never showing the frame's background.
     * A picture no taller than the frame sits at its top.
     */
    fun pictureTop(p: Float): Float {
        val fh = height(p)
        val ph = pictureH * scale(p)
        return (fh / 2f - focalY * ph).coerceAtMost(0f).coerceAtLeast(minOf(fh - ph, 0f))
    }

    /** The frame's outline, in the coordinates of a node whose left edge sits at [originX]. A frame nearly shut keeps round ends. */
    fun frameShape(p: Float, originX: Float = 0f, closing: Float = 0f): Shape {
        val h = height(p, closing)
        return FrameShape(left(p) - originX, width(p), h, minOf(radius, h / 2f))
    }
}

private data class FrameShape(val left: Float, val width: Float, val height: Float, val radius: Float) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline =
        Outline.Rounded(RoundRect(left, 0f, left + width, height, CornerRadius(radius)))
}


/** The band spans the safe width of a 1920-wide canvas. */
private val BandWidth = 1920.dp - Dimens.safeX * 2

/**
 * What the band adds to its light when lowered: the title, the progress bar with the time left
 * beside it, and the focusable surface that raises the Stage. The text rides in [textShift] from
 * its place, with the frame's left edge, so it is never cut by the frame. It stays focusable until
 * it leaves composition so focus hands over to the strip. As the band closes the words lift and
 * are gone before its edge reaches them.
 */
@Composable
private fun BandChrome(
    spotlight: StageSpotlight,
    progress: () -> Float,
    closing: () -> Float,
    textShift: () -> Float,
    interactive: Boolean,
    onFocused: () -> Unit,
    colors: tv.lounge.design.LoungeColors,
) {
    // Laid out once at the band's final size; the frame clips it while it is still growing.
    Box(
        Modifier
            .size(BandWidth, Dimens.collapsedStageHeight)
            .graphicsLayer {
                alpha = (1f - progress() * 2f).coerceIn(0f, 1f) * (1f - closing() / 0.35f).coerceIn(0f, 1f)
                compositingStrategy = CompositingStrategy.ModulateAlpha
            }
            .onFocusChanged { if (it.isFocused) onFocused() }
            .then(if (interactive) Modifier.focusable() else Modifier)
            // Read out as one: the title and how long is left.
            .semantics(mergeDescendants = true) {},
    ) {
        // With progress the line beside the bar is how long is left, which the core puts last.
        val line = if (spotlight.progress != null) spotlight.lines.lastOrNull() else spotlight.lines.firstOrNull()
        Column(
            Modifier.align(Alignment.CenterStart).padding(start = 48.dp).graphicsLayer {
                translationX = textShift()
                translationY = -closing() * 40.dp.toPx()
            },
        ) {
            // A long title takes a second line before it is cut at a word, where the band has the height for it.
            val titleLines = if (LoungeTheme.textScale >= 1.29f) 1 else 2
            Text(
                rememberFittedLines(spotlight.title, LoungeTheme.typography.displayL, 960.dp, titleLines),
                style = LoungeTheme.typography.displayL,
                color = colors.limelight,
                maxLines = titleLines,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.widthIn(max = 960.dp),
            )
            Spacer(Modifier.height(18.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                spotlight.progress?.let {
                    ProgressBar(it, Modifier.width(300.dp), thickness = 6.dp)
                    Spacer(Modifier.width(20.dp))
                }
                line?.let { Text(it, style = LoungeTheme.typography.meta, color = colors.limelight.copy(alpha = 0.84f), maxLines = 1) }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ExpandedStage(
    stage: Stage,
    spotlight: StageSpotlight?,
    selected: androidx.compose.runtime.IntState,
    indexed: Boolean,
    kids: Boolean,
    stripRequester: (Int) -> FocusRequester,
    stripFocus: () -> FocusRequester,
    playbillFocus: FocusRequester,
    upFocus: FocusRequester,
    onStripFocused: (Int, Tile) -> Unit,
    onStripClick: (Tile) -> Unit,
    onStripLongPress: (Tile, Rect, FocusRequester) -> Unit,
    onStripMoved: () -> Unit,
    onPrimary: (StageSpotlight) -> Unit,
    onSecondary: (StageSpotlight) -> Unit,
    onPlaybillFocusChanged: (Boolean) -> Unit,
    onStart: () -> Unit,
    modifier: Modifier,
    interactive: Boolean,
    shown: () -> Float,
    canTakeFocus: () -> Boolean,
) {
    // An empty home has no strip to go down to.
    val hasStrip = stage.strip.isNotEmpty()
    Column(modifier) {
        Row(Modifier.padding(horizontal = Dimens.safeX).height(630.dp)) {
            Box(
                Modifier
                    .width(Dimens.playbillWidth)
                    .fillMaxSize()
                    .onFocusChanged { onPlaybillFocusChanged(it.hasFocus) }
                    // Once for the group itself, once for the buttons inside it: either way Down
                    // reaches the strip's selected tile, which overlaps this box's light room. The
                    // second also keeps the lowered playbill's buttons out of focus.
                    .focusProperties { if (hasStrip) down = stripFocus(); up = upFocus }
                    .focusGroup()
                    .focusProperties { if (hasStrip) down = stripFocus(); up = upFocus; if (!canTakeFocus()) canFocus = false },
            ) {
                if (spotlight != null) {
                    Playbill(spotlight, onPrimary, onSecondary, interactive, playbillFocus, shown)
                } else {
                    EmptyPlaybill(indexed, kids, onStart, playbillFocus, interactive)
                }
            }
            Spacer(Modifier.width(48.dp))
            when {
                spotlight == null -> Box(Modifier.size(Dimens.stageArtworkWidth, Dimens.stageArtworkHeight).clip(RoundedCornerShape(Dimens.stageRadius))) {
                    EmptyStageArt(LoungeTheme.colors.houselight)
                }
                spotlight.framed && spotlight.artworkPath != null -> FramedBanner(spotlight, Modifier)
                spotlight.framed -> FramedGlyph(spotlight)
                else -> Unit
            }
        }
        Spacer(Modifier.height(32.dp))
        StageStrip(
            strip = stage.strip,
            kids = kids,
            spotlights = stage.spotlights,
            selected = selected,
            upFocus = if (spotlight != null) playbillFocus else upFocus,
            canTakeFocus = canTakeFocus,
            stripRequester = stripRequester,
            onStripFocused = onStripFocused,
            onStripClick = onStripClick,
            onStripLongPress = onStripLongPress,
            onStripMoved = onStripMoved,
        )
    }
}

/**
 * The strip under the playbill. Each tile's light is a State on the selection and [canTakeFocus]
 * is read when focus searches, so neither a move nor the lowering recomposes a tile. Each tile is
 * read out with what the playbill shows for it.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun StageStrip(
    strip: List<Tile>,
    kids: Boolean,
    spotlights: List<StageSpotlight>,
    selected: androidx.compose.runtime.IntState,
    upFocus: FocusRequester,
    canTakeFocus: () -> Boolean,
    stripRequester: (Int) -> FocusRequester,
    onStripFocused: (Int, Tile) -> Unit,
    onStripClick: (Tile) -> Unit,
    onStripLongPress: (Tile, Rect, FocusRequester) -> Unit,
    onStripMoved: () -> Unit,
) {
    val safeXPx = with(LocalDensity.current) { Dimens.safeX.toPx() }
    val stripState = remember { LazyListState(LazyLayoutCacheWindow(ahead = 540.dp, behind = 270.dp), 0, 0) }
    KeepStart(stripState, strip.firstOrNull()?.id)
    val resources = LocalResources.current
    val stageName = stringResource(R.string.stage_row_name)
    // A strip whose last tile is whole on screen does not scroll, so its first tile keeps to the left margin.
    val screenWidth = LocalWindowInfo.current.containerSize.width
    val stripEnd = with(LocalDensity.current) { (Dimens.safeX + Dimens.stripTileWidth * strip.size + Dimens.gutter * (strip.size - 1).coerceAtLeast(0)).toPx() }
    val whole = stripEnd <= screenWidth
    LaunchedEffect(whole) { if (whole) stripState.scrollToItem(0) }
    val pivot = pivotSpec(safeXPx)
    CompositionLocalProvider(LocalBringIntoViewSpec provides if (whole) Unmoved else pivot, LocalTileMenus provides !kids) {
        LazyRow(
            state = stripState,
            contentPadding = PaddingValues(start = Dimens.safeX, end = Dimens.safeX, top = Dimens.glowRoom, bottom = Dimens.glowRoom),
            horizontalArrangement = Arrangement.spacedBy(Dimens.gutter),
            modifier = Modifier
                .fillMaxWidth()
                .glowRoom()
                .onPreviewKeyEvent { e ->
                    if (e.type == KeyEventType.KeyDown && (e.key == Key.DirectionLeft || e.key == Key.DirectionRight)) onStripMoved()
                    false
                }
                .focusRestorer()
                .focusGroup()
                // After the group, so it reaches every tile.
                .focusProperties { up = upFocus; if (!canTakeFocus()) canFocus = false },
        ) {
            itemsIndexed(strip, key = { _, t -> t.id }) { index, tile ->
                val lights = remember(index) {
                    derivedStateOf { if (kotlin.math.abs(index - selected.intValue) == 1) Lights.Neighbour else Lights.Rested }
                }
                val spotlight = spotlights.getOrNull(index)?.takeIf { it.id == tile.id }
                TileView(
                    tile = tile,
                    kind = tile.kind,
                    size = DpSize(Dimens.stripTileWidth, Dimens.stripTileHeight),
                    lights = lights,
                    rowName = stageName,
                    description = spotlight?.let { spotlightDescription(resources, it, pinned = tile.stagePinned) },
                    focusRequester = stripRequester(index),
                    onFocused = { focused, _ -> if (focused) onStripFocused(index, tile) },
                    onClick = { onStripClick(tile) },
                    onLongPress = { bounds -> onStripLongPress(tile, bounds, stripRequester(index)) },
                    // On the tile itself: a lowered strip's tiles lie below the rows in layout
                    // and a search downward from the last row would otherwise land on one.
                    modifier = Modifier.focusProperties { if (!canTakeFocus()) canFocus = false },
                    chrome = false,
                )
            }
        }
    }
}

/** Scrolls nothing to bring a tile into view. */
@OptIn(ExperimentalFoundationApi::class)
private val Unmoved = object : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float = 0f
}

/** What is read out for a strip tile: the playbill's words, "The Bear, Continue watching, Season 2, Episode 4, 23 minutes left". */
internal fun spotlightDescription(resources: Resources, sp: StageSpotlight, pinned: Boolean = false): String {
    val source = sp.source?.let { resources.getString(R.string.stage_spoken_source, it) }
    val pin = if (pinned) resources.getString(R.string.tiles_spoken_pinned_stage) else null
    val parts = (listOf(sp.title, sp.category) + sp.lines + listOfNotNull(source, sp.explanation, pin)).filter { it.isNotBlank() }
    return spokenList(resources, parts.map { spokenEpisodes(resources, it) })
}

/**
 * The Stage change (DESIGN.md §6.3): the outgoing artwork slides 12 px and fades while the incoming
 * one rises from 92 % and fades in, or cuts where the visuals say so. Alpha is applied per draw,
 * with no offscreen layer.
 */
@Composable
private fun StageArtworkCrossfade(spotlight: StageSpotlight?, index: Int, modifier: Modifier) {
    val travel = remember { Travel(index, spotlight?.id) }
    if (spotlight?.id != travel.id) {
        travel.direction = if (index < travel.index) -1 else 1
        travel.index = index
        travel.id = spotlight?.id
    }
    Swap(
        spotlight,
        modifier = modifier,
        rise = 0.dp,
        shiftX = (12 * travel.direction).dp,
        fromScale = 0.92f,
        outFraction = 1f,
        modulateAlpha = true,
        cut = !LoungeTheme.visuals.stageCrossfade,
        keyOf = { it?.id },
    ) { sp ->
        if (sp != null) StageArtwork(sp, Modifier.fillMaxSize())
    }
}

/** Where the selection was and which way it last moved, for the artwork's slide. */
private class Travel(var index: Int, var id: String?) {
    var direction = 1
}

/**
 * The picture inside the frame. Key art fills it, vignette baked in at index time. A framed
 * spotlight shows its blurred backdrop here, lit by its own colour; its crisp banner is drawn over
 * the frame by the expanded Stage so it is never scaled with the proscenium.
 */
@Composable
private fun StageArtwork(spotlight: StageSpotlight, modifier: Modifier) {
    val colors = LoungeTheme.colors
    val light = LoungeTheme.colors.light(spotlight.lightArgb)
    val path = spotlight.artworkPath
    val framed = spotlight.framed
    val lit = remember(light, colors.velvet) { Brush.linearGradient(listOf(light.copy(alpha = 0.45f), colors.velvet)) }
    Box(modifier.then(if (path == null || framed) Modifier.background(lit) else Modifier)) {
        when {
            path == null -> EmptyStageArt(light)
            framed -> Backdrop(spotlight.backdropPath ?: path, alpha = 0.7f, Modifier.fillMaxSize())
            else -> {
                val litPainter = remember(lit) { BrushPainter(lit) }
                AsyncImage(
                    model = path,
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    placeholder = litPainter,
                    error = litPainter,
                    modifier = Modifier.fillMaxSize(),
                )
            }
        }
    }
}

/** A framed spotlight's banner at its native 640×360, lit by a shadow, over the frame's backdrop. */
@Composable
private fun FramedBanner(spotlight: StageSpotlight, modifier: Modifier) {
    val frame = when {
        spotlight.kind == SpotlightKind.APP || spotlight.kind == SpotlightKind.GAME || spotlight.kind == SpotlightKind.DEVICE -> DpSize(640.dp, 360.dp)
        spotlight.artAspect > 0f -> DpSize((630f * spotlight.artAspect).coerceAtMost(1120f).dp, 630.dp)
        else -> DpSize(640.dp, 360.dp)
    }
    Box(modifier.size(Dimens.stageArtworkWidth, Dimens.stageArtworkHeight), contentAlignment = Alignment.Center) {
        AsyncImage(
            model = spotlight.artworkPath,
            contentDescription = null,
            contentScale = ContentScale.Fit,
            modifier = Modifier
                .size(frame)
                .lightGlow(Color.Black, 0.45f, radius = 60.dp, cornerRadius = 20.dp)
                .clip(RoundedCornerShape(20.dp)),
        )
    }
}

/** A framed spotlight with no picture of its own, the TV controls or All apps, shows its glyph in the light. */
@Composable
private fun FramedGlyph(spotlight: StageSpotlight) {
    val icon = when {
        spotlight.kind == SpotlightKind.DEVICE -> LoungeIcons.Tv
        spotlight.id == "control:allapps" -> LoungeIcons.Apps
        else -> return
    }
    Box(Modifier.size(Dimens.stageArtworkWidth, Dimens.stageArtworkHeight), contentAlignment = Alignment.Center) {
        Icon(icon, contentDescription = null, tint = LoungeTheme.colors.limelight.copy(alpha = 0.86f), modifier = Modifier.size(160.dp))
    }
}

/**
 * A pre-blurred 160×90 thumbnail scaled across a large area: a soft backdrop for the price of one
 * tiny texture, with no render-time blur.
 */
@Composable
private fun Backdrop(path: String, alpha: Float, modifier: Modifier) {
    AsyncImage(
        model = path,
        contentDescription = null,
        contentScale = ContentScale.Crop,
        filterQuality = FilterQuality.Medium,
        alpha = alpha,
        modifier = modifier,
    )
}

@Composable
private fun EmptyStageArt(light: Color) {
    Box(
        Modifier.fillMaxSize().drawBehind {
            drawSpill(SpillMask.soft, Offset(size.width * 0.5f, size.height * 0.62f), size.width * 0.55f, size.height * 0.62f, light, 0.35f)
        },
    )
}

@Composable
private fun Playbill(
    spotlight: StageSpotlight,
    onPrimary: (StageSpotlight) -> Unit,
    onSecondary: (StageSpotlight) -> Unit,
    interactive: Boolean,
    primaryFocus: FocusRequester,
    shown: () -> Float,
) {
    val colors = LoungeTheme.colors
    val light = LoungeTheme.colors.light(spotlight.lightArgb)

    val lightState = LocalLightState.current
    DisposableEffect(lightState) { onDispose { lightState.bill = null } }
    Box(Modifier.fillMaxSize()) {
        Box(
            Modifier
                .fillMaxSize()
                .onPlaced { coords ->
                    // The light field draws this light with everything else; hand it the geometry,
                    // and the playbill's own fade so the light goes down with the Stage.
                    if (lightState.fieldDrawsLights) {
                        val origin = coords.positionInRoot()
                        val w = coords.size.width.toFloat()
                        val h = coords.size.height.toFloat()
                        lightState.bill = BillLight(Offset(origin.x + w + 48f, origin.y + h * 0.45f), w * 1.15f, h * 0.45f, light, shown)
                    }
                }
                .drawBehind {
                    // Light from the artwork's edge, as a flat ellipse that reaches zero before the
                    // box's top and bottom so it never shows a clipped edge.
                    if (!lightState.fieldDrawsLights) {
                        drawSpill(
                            SpillMask.soft,
                            center = Offset(size.width + 48f, size.height * 0.45f),
                            rx = size.width * 1.15f,
                            ry = size.height * 0.45f,
                            color = light,
                            alpha = 0.22f * colors.spillScale,
                        )
                    }
                },
        )
        // The source chip sits level with the artwork's top edge: it says where OK will take you.
        PlaybillPart(spotlight) { s ->
            s.source?.let { source ->
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    s.sourceIconPath?.let { icon ->
                        AsyncImage(model = icon, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.size(40.dp).clip(RoundedCornerShape(10.dp)))
                    }
                    Text(source, style = LoungeTheme.typography.meta, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        // Every slot has a fixed height, so a one-line title or a missing line moves nothing else.
        val type = LoungeTheme.typography
        val density = LocalDensity.current
        val metaLine = with(density) { type.meta.lineHeight.toDp() }
        // Large text keeps the playbill whole: from 1.3 times the explanation goes, and past it the
        // title keeps to one line and the secondary button goes too (DESIGN.md §4.1, §11).
        val large = LoungeTheme.textScale >= 1.29f
        val larger = LoungeTheme.textScale > 1.31f
        val titleLines = if (larger) 1 else 2
        val titleBlock = with(density) { type.displayXl.lineHeight.toDp() } * titleLines
        val captionLine = with(density) { type.caption.lineHeight.toDp() }
        Column(Modifier.fillMaxSize().padding(bottom = 6.dp), verticalArrangement = Arrangement.Bottom) {
            PlaybillPart(spotlight) { s ->
                Column {
                    Box(Modifier.height(metaLine)) {
                        Text(s.category, style = type.meta, color = colors.dust, maxLines = 1)
                    }
                    Spacer(Modifier.height(16.dp))
                    Box(Modifier.height(titleBlock), contentAlignment = Alignment.BottomStart) {
                        // Measured without the slot's height, which the display font's first line
                        // can overrun, so a title that needs two lines gets them, cut at a word.
                        val fitted = rememberFittedLines(s.title, type.displayXl, Dimens.playbillWidth, titleLines)
                        // A title the largest style would cut, or would break inside a word, is set a size
                        // down, where more of it fits the same slot.
                        val smaller = rememberFittedLines(s.title, type.displayL, Dimens.playbillWidth, titleLines)
                        val whole = fitted == s.title && rememberWordsFit(s.title, type.displayXl, Dimens.playbillWidth)
                        Text(
                            if (whole) fitted else smaller,
                            style = if (whole) type.displayXl else type.displayL,
                            color = colors.limelight,
                            maxLines = titleLines,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.wrapContentHeight(Alignment.Bottom, unbounded = true),
                        )
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
            PlaybillPart(spotlight, delayMs = 40) { s ->
                Column {
                    Column(Modifier.height(metaLine * 2 + 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        // A line with no second one under it may run on into that slot. Either way it is cut at a word.
                        val each = if (s.lines.size == 1) 2 else 1
                        s.lines.take(2).forEachIndexed { i, line ->
                            Text(
                                rememberFittedLines(line, type.meta, Dimens.playbillWidth, each),
                                style = type.meta,
                                color = if (i == 0) colors.limelight else colors.dust,
                                maxLines = each,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    Spacer(Modifier.height(12.dp))
                    Box(Modifier.height(6.dp)) {
                        s.progress?.let { ProgressBar(it, Modifier.width(420.dp), thickness = 6.dp) }
                    }
                }
            }
            Spacer(Modifier.height(24.dp))
            PlaybillPart(spotlight, delayMs = 80) { s ->
                Column {
                    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        // Only the live copy answers the playbill's focus requester; a hidden one cannot take focus.
                        val live = LocalSwapSlotActive.current.value
                        LoungeButton(s.primary.label, onClick = { onPrimary(s) }, light = colors.light(s.lightArgb), enabled = interactive && live, focusRequester = if (live) primaryFocus else null)
                        s.secondary?.takeUnless { larger }?.let { LoungeButton(it.label, onClick = { onSecondary(s) }, kind = ButtonKind.Secondary, enabled = interactive && live) }
                    }
                    if (!large) {
                        Spacer(Modifier.height(16.dp))
                        Box(Modifier.height(captionLine)) {
                            s.explanation?.let { why ->
                                Text(why, style = type.caption, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            }
        }
    }
}

/** One part of the playbill: the old text fades out first, then the new fades in where it sits. */
@Composable
private fun PlaybillPart(spotlight: StageSpotlight, delayMs: Int = 0, content: @Composable (StageSpotlight) -> Unit) =
    Swap(spotlight, delayMs = delayMs, rise = 0.dp, outFraction = TEXT_OUT, inDelayFraction = TEXT_IN_DELAY, keepSlots = true, keyOf = { it.id }, content = content)

/**
 * Nothing on the Stage yet (DESIGN.md §8): still indexing, or an empty home that invites the
 * person to set it up, its one button opening the setup steps.
 */
@Composable
private fun EmptyPlaybill(indexed: Boolean, kids: Boolean, onStart: () -> Unit, startFocus: FocusRequester, interactive: Boolean) {
    val colors = LoungeTheme.colors
    Column(Modifier.fillMaxSize().padding(bottom = 6.dp), verticalArrangement = Arrangement.Bottom) {
        Text(stringResource(if (kids) R.string.kids_title else R.string.stage_empty_category), style = LoungeTheme.typography.meta, color = colors.dust)
        Spacer(Modifier.height(16.dp))
        if (kids) {
            // Setting up is for grown-ups, so there is a plain line and nothing to press.
            Text(stringResource(R.string.kids_apps_none), style = LoungeTheme.typography.displayXl, color = colors.limelight, maxLines = 3)
        } else if (indexed) {
            Text(stringResource(R.string.stage_empty_title), style = LoungeTheme.typography.displayXl, color = colors.limelight, maxLines = 3)
            Spacer(Modifier.height(16.dp))
            Text(stringResource(R.string.stage_empty_body), style = LoungeTheme.typography.meta, color = colors.dust)
            Spacer(Modifier.height(24.dp))
            LoungeButton(stringResource(R.string.stage_empty_start), onClick = onStart, enabled = interactive, focusRequester = startFocus)
        } else {
            Text(stringResource(R.string.stage_indexing_title), style = LoungeTheme.typography.displayXl, color = colors.limelight, maxLines = 2)
            Spacer(Modifier.height(16.dp))
            Text(stringResource(R.string.stage_indexing_body), style = LoungeTheme.typography.meta, color = colors.dust)
        }
    }
}
