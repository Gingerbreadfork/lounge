package tv.lounge.feature.home

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.neverEqualPolicy
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.StateFlow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import kotlinx.coroutines.delay
import coil3.compose.AsyncImage
import tv.lounge.core.ClockNote
import tv.lounge.core.NowPlaying
import tv.lounge.core.PlaybackStatus
import tv.lounge.design.Dimens
import tv.lounge.design.LoungeGlyphs
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LoungeVisuals
import tv.lounge.design.R as DesignR
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalDensity
import kotlinx.coroutines.launch
import tv.lounge.design.Swap
import tv.lounge.design.Words
import tv.lounge.design.argb
import tv.lounge.design.focusRim
import tv.lounge.design.is24HourClock
import tv.lounge.design.lightGlow
import tv.lounge.design.lightState
import tv.lounge.design.sounds
import kotlin.math.sin
import java.time.LocalTime
import tv.lounge.feature.home.kids.resetShort
import tv.lounge.feature.home.notifications.NotificationWords
import tv.lounge.feature.home.notifications.NotificationsShown
import tv.lounge.feature.home.plugins.takesFocus
import tv.lounge.feature.home.tv.label
import tv.lounge.feature.home.tv.rememberConnection

/** The room above and below the words that say when Kids mode ends. */
private val KIDS_LINE_PADDING = 8.dp

/**
 * Top bar (DESIGN.md §5.1): the mark on the left; Search, Speak, TV controls, Settings and the clock on
 * the right, with what is playing, what apps have posted, a missing network and a Bluetooth device
 * the sound is going to between them while there is any, and before the clock a VPN mark while a
 * VPN is up and a plugin's reading while it keeps one there. Left off Search and Right off
 * Settings nudge the button instead of leaving the bar.
 */
@Composable
fun TopBar(
    showTvControls: Boolean,
    showGuide: Boolean,
    nowPlaying: NowPlaying?,
    notifications: StateFlow<NotificationsShown>,
    /** Whether the TV has been without a network for a while. Read here, so a change recomposes the bar alone. */
    offline: () -> Boolean,
    focus: TopBarFocus,
    downFocus: () -> FocusRequester,
    onFocused: () -> Unit,
    onSearch: () -> Unit,
    onTvControls: () -> Unit,
    onGuide: () -> Unit,
    onNowPlaying: () -> Unit,
    onNotifications: () -> Unit,
    onOffline: () -> Unit,
    onSettings: () -> Unit,
    modifier: Modifier = Modifier,
    /** Whether the time shows at the end of the bar. */
    showClock: Boolean = true,
    /** Kids mode: the bar keeps to search and the clock, and Settings gives way to the door for grown-ups. */
    kids: Boolean = false,
    /** When a code reported forgotten ends Kids mode, said beside the mark until then. */
    kidsEndsAt: Long? = null,
    /** Starts the TV listening for something to search for. Null on a TV that cannot listen. */
    onVoice: (() -> Unit)? = null,
    /** Whether what is heard goes to Ask AI, which the button then says. */
    askAi: Boolean = false,
    /** The Bluetooth device the sound is going to, by name, or null while it plays in the room. */
    soundThrough: () -> String? = { null },
    onSound: () -> Unit = {},
    /** A plugin's reading to keep before the clock, such as the temperature outside. */
    besideClock: ClockNote? = null,
) {
    val motion = LoungeTheme.motion
    // Read here, so a notification coming or going recomposes the bar and not the home.
    val notices by notifications.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    val nudgePx = with(LocalDensity.current) { 6.dp.toPx() }
    val resources = LocalResources.current
    // The bar grows with large text rather than cutting the clock or the Kids mode line.
    val type = LoungeTheme.typography
    val kidsLine = kids && kidsEndsAt != null
    val barHeight = with(LocalDensity.current) {
        maxOf(Dimens.topBarHeight, type.clock.lineHeight.toDp(), if (kidsLine) type.meta.lineHeight.toDp() + KIDS_LINE_PADDING * 2 else 0.dp)
    }
    Row(
        modifier
            .fillMaxWidth()
            .padding(start = Dimens.safeX, end = Dimens.safeX, top = Dimens.safeY)
            .height(barHeight)
            .onFocusChanged { if (it.hasFocus) onFocused() }
            .onPreviewKeyEvent { e ->
                if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                val edge = topBarEdge(e.key, focus.last, focus.search, focus.settings)
                if (edge != 0 && e.nativeKeyEvent.repeatCount == 0 && !motion.reducedMotion) {
                    scope.launch {
                        focus.nudge.animateTo(edge * nudgePx, motion.snap())
                        focus.nudge.animateTo(0f, motion.settle())
                    }
                }
                edge != 0
            }
            .focusRestorer()
            .focusGroup()
            .focusProperties { down = downFocus() },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Mark(rememberHoliday(LocalHolidayMarks.current), kids)
        if (kidsLine) {
            Text(
                resetShort(kidsEndsAt!!),
                style = LoungeTheme.typography.meta,
                color = LoungeTheme.colors.houselight,
                maxLines = 1,
                modifier = Modifier.padding(start = 28.dp).clip(RoundedCornerShape(12.dp)).background(LoungeTheme.colors.curtain).padding(horizontal = 14.dp, vertical = KIDS_LINE_PADDING),
            )
        }
        BarButtons(Modifier.weight(1f).padding(start = 28.dp)) {
            TopBarButton(LoungeIcons.Search, stringResource(DesignR.string.common_search), onSearch, focus, focus.search, gives = Gives.Search)
            if (onVoice != null) {
                TopBarButton(
                    LoungeIcons.Mic,
                    stringResource(if (askAi) R.string.ask_title else DesignR.string.common_speak),
                    onVoice,
                    focus,
                    focus.voice,
                    description = stringResource(if (askAi) R.string.ask_button_description else DesignR.string.common_search_by_voice),
                    gives = Gives.Voice,
                )
            }
            if (showGuide) TopBarButton(LoungeIcons.Guide, stringResource(DesignR.string.common_tv_guide), onGuide, focus, focus.guide, gives = Gives.Guide)
            if (showTvControls && !kids) TopBarButton(LoungeIcons.Tv, stringResource(DesignR.string.common_tv_controls), onTvControls, focus, focus.tvControls, gives = Gives.TvControls)
            if (nowPlaying != null) NowPlayingChip(nowPlaying, onNowPlaying, focus, Modifier.layoutId(Gives.Playing))
            if (notices.list.isNotEmpty() && !kids) {
                TopBarButton(
                    icon = LoungeIcons.Bell,
                    label = NotificationWords.count(resources, notices.list.size),
                    onClick = onNotifications,
                    focus = focus,
                    requester = focus.notifications,
                    marked = notices.fresh > 0,
                    counts = true,
                    short = notices.list.size.toString(),
                    gives = Gives.Notifications,
                    description = NotificationWords.spoken(resources, notices.list.size, notices.fresh),
                    // Read as focus moves, not as composed: once the last notification has gone the
                    // chip is still here for a frame, and the bar must not hand focus back to it.
                    takesFocus = { notifications.value.list.isNotEmpty() },
                )
            }
            if (offline() && !kids) {
                TopBarButton(LoungeIcons.NoNetwork, stringResource(R.string.top_bar_no_connection), onOffline, focus, focus.offline, takesFocus = offline, gives = Gives.Offline)
            }
            soundThrough()?.takeIf { !kids }?.let { name ->
                TopBarButton(
                    icon = LoungeIcons.Bluetooth,
                    label = name,
                    onClick = onSound,
                    focus = focus,
                    requester = focus.sound,
                    description = stringResource(R.string.top_bar_sound_through, name),
                    takesFocus = { soundThrough() != null },
                    narrow = true,
                    gives = Gives.Sound,
                )
            }
            // One button for both, so focus resting on it stays as the mode starts or ends.
            TopBarButton(
                if (kids) LoungeIcons.Lock else LoungeIcons.Settings,
                stringResource(if (kids) R.string.kids_grownups else DesignR.string.common_settings),
                onSettings,
                focus,
                focus.settings,
                description = if (kids) stringResource(R.string.kids_grownups_description) else null,
                // The way out of Kids mode keeps its words.
                gives = if (kids) null else Gives.Settings,
            )
            if (!kids) VpnMark()
            if (showClock || besideClock != null) {
                Spacer(Modifier.width(12.dp))
                // One place in the bar, so the reading keeps to the clock and not to the buttons.
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (besideClock != null) ClockReading(besideClock)
                    if (showClock && besideClock != null) Spacer(Modifier.width(20.dp))
                    if (showClock) Clock()
                }
            }
        }
    }
}

/**
 * A shield and "VPN" before the clock while the TV's traffic goes through one. It only says so:
 * it takes no focus, so Left and Right never stop on it. Its state is read here, so a VPN coming
 * or going recomposes the mark alone.
 */
@Composable
private fun VpnMark() {
    val connection by rememberConnection()
    if (!connection.vpn) return
    val colors = LoungeTheme.colors
    val spoken = stringResource(R.string.top_bar_vpn_description)
    Row(
        Modifier.layoutId(Gives.Vpn).semantics(mergeDescendants = true) { contentDescription = spoken }.height(48.dp).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(LoungeIcons.Vpn, contentDescription = null, tint = colors.dust, modifier = Modifier.size(28.dp))
        WholeOrShort(
            whole = { Text(stringResource(R.string.top_bar_vpn), style = LoungeTheme.typography.meta, color = colors.dust, maxLines = 1, softWrap = false, modifier = Modifier.padding(start = 10.dp)) },
            short = {},
        )
    }
}

/**
 * A plugin's reading before the clock: its glyph or picture, as on a tile, then a few characters
 * in the clock's own type, set back a step so the time stays the brighter of the two. It only
 * says so and takes no focus. [picture] draws the picture at [ClockNote.iconPath].
 */
@Composable
internal fun ClockReading(
    note: ClockNote,
    picture: @Composable (path: String, Modifier) -> Unit = { path, modifier ->
        AsyncImage(model = path, contentDescription = null, contentScale = ContentScale.Fit, modifier = modifier)
    },
) {
    val colors = LoungeTheme.colors
    val path = note.iconPath
    val glyph = note.glyph?.let { LoungeGlyphs.named(it) }
    // No height of its own: the clock's type grows with large text, and the bar with it.
    Row(Modifier.semantics(mergeDescendants = true) { contentDescription = note.spoken }, verticalAlignment = Alignment.CenterVertically) {
        when {
            glyph != null -> Icon(glyph, contentDescription = null, tint = colors.dust, modifier = Modifier.size(28.dp))
            path != null -> picture(path, Modifier.size(36.dp))
        }
        Text(
            note.text,
            style = LoungeTheme.typography.clock,
            color = colors.dust,
            maxLines = 1,
            softWrap = false,
            modifier = Modifier.padding(start = if (path != null || glyph != null) 10.dp else 0.dp).clearAndSetSemantics {},
        )
    }
}

/**
 * The mark (DESIGN.md §5.x): the sofa 56 dp wide with "Lounge" beside it, set as on the banner,
 * the word's baseline on the sofa's seat so the legs hang below the line as the g's tail does.
 */
@Composable
private fun Mark(holiday: Holiday?, kids: Boolean) {
    Row {
        SofaMark(56.dp, large = false, holiday = holiday, kids = kids, modifier = Modifier.alignBy { (it.measuredHeight * SEAT).roundToInt() })
        Spacer(Modifier.width(14.dp))
        Text(
            "Lounge",
            style = LoungeTheme.typography.displayXl.copy(fontSize = 30.sp, lineHeight = 30.sp, letterSpacing = (-0.01).em),
            color = LoungeTheme.colors.limelight,
            modifier = Modifier.alignByBaseline(),
        )
    }
}

/** The buttons that give way on a full bar, in the order they do. */
private enum class Gives { Playing, Vpn, Notifications, Sound, Search, Voice, Settings, Guide, TvControls, Offline }

/**
 * The bar's buttons in a row kept to the right. When they cannot all fit they give way in turn
 * until they do: the playing title is cut, down to a short one, then the VPN mark keeps to its
 * shield and the notifications label to its number, then one label after another goes and leaves
 * its glyph. The clock never gives way, nor does a reading beside it (DESIGN.md §7.1).
 */
@Composable
private fun BarButtons(modifier: Modifier, content: @Composable () -> Unit) {
    Layout(content, modifier) { measurables, constraints ->
        val gap = 28.dp.roundToPx()
        val height = constraints.maxHeight
        val widths = IntArray(measurables.size) { measurables[it].maxIntrinsicWidth(height) }
        var over = widths.sum() + gap * (measurables.size - 1).coerceAtLeast(0) - constraints.maxWidth
        for (which in Gives.entries) {
            if (over <= 0) break
            val i = measurables.indexOfFirst { it.layoutId == which }
            if (i < 0) continue
            // A title is cut by as much as is needed. A label goes whole.
            val given = if (which == Gives.Playing) {
                minOf(over, widths[i] - minOf(widths[i], PlayingFloor.roundToPx()))
            } else {
                widths[i] - measurables[i].minIntrinsicWidth(height)
            }
            widths[i] -= given
            over -= given
        }
        val placeables = measurables.mapIndexed { i, m -> m.measure(Constraints(maxWidth = widths[i], maxHeight = height)) }
        val tallest = placeables.maxOfOrNull { it.height } ?: 0
        layout(constraints.maxWidth, tallest) {
            var x = constraints.maxWidth
            for (placeable in placeables.asReversed()) {
                x -= placeable.width
                placeable.place(x, (tallest - placeable.height) / 2)
                x -= gap
            }
        }
    }
}

/** The least the playing title is cut to before anything else gives way. */
private val PlayingFloor = 160.dp

/** Where the sofa's seat meets its legs, as a fraction of the picture's height. */
internal const val SEAT = 0.85f

/**
 * A top-bar button: glyph and label. Focus is a `curtainEdge` pill behind it with the tiles' rim,
 * the glyph in houselight, the full glow and a 1.04 scale, all read while drawing; the label does
 * not move. [marked] puts a `houselight` dot on the glyph's shoulder for something not yet seen,
 * and a label that [counts] swaps with a short rise when its number changes. A label never wraps.
 */
@Composable
private fun TopBarButton(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    focus: TopBarFocus,
    requester: FocusRequester,
    marked: Boolean = false,
    counts: Boolean = false,
    description: String? = null,
    takesFocus: () -> Boolean = { true },
    /** Where the button stands among those that give way on a full bar, or null for one that never does. */
    gives: Gives? = null,
    /** What stays of the label once the button has given way: nothing, unless this says otherwise. */
    short: String? = null,
    /** Keeps a label that is someone's own words, such as a device's name, to one short line. */
    narrow: Boolean = false,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val visuals = LoungeTheme.visuals
    val sounds = LoungeTheme.sounds
    var focused by remember { mutableStateOf(false) }
    val scale = animateFloatAsState(if (focused) 1.04f else 1f, if (focused) motion.snap() else motion.settle(), label = "topBtnScale")
    val lift = animateFloatAsState(if (focused) 1f else 0f, if (focused) motion.snap() else motion.settle(), label = "topBtnLift")
    val glow = animateFloatAsState(if (focused) visuals.glowAlpha else 0f, if (focused) motion.snap() else motion.settle(), label = "topBtnGlow")
    Row(
        (if (gives != null) Modifier.layoutId(gives) else Modifier)
            .focusRequester(requester)
            .graphicsLayer {
                scaleX = scale.value
                scaleY = scale.value
                translationX = if (focus.last === requester) focus.nudge.value else 0f
            }
            .lightGlow(colors.houselight, { glow.value }, cornerRadius = 24.dp)
            .drawBehind {
                val a = lift.value
                if (a > 0.001f) drawRoundRect(colors.curtainEdge.copy(alpha = a), cornerRadius = CornerRadius(size.height / 2f))
            }
            .clip(RoundedCornerShape(24.dp))
            .focusRim(colors, { lift.value }, 24.dp)
            .onFocusChanged {
                if (it.isFocused && !focused && !focus.covered()) sounds?.tick()
                focused = it.isFocused
                if (it.isFocused) focus.took(requester)
            }
            .tilePress(onClick, null)
            .focusProperties { canFocus = takesFocus() }
            .focusable()
            // Named here and not by its label, which is not drawn once the button has given way.
            .semantics(mergeDescendants = true) {
                role = Role.Button
                contentDescription = description ?: label
            }
            .height(48.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            icon,
            contentDescription = null,
            tint = if (focused) colors.houselight else colors.dust,
            modifier = Modifier.size(28.dp).then(if (marked) Modifier.unseenDot(colors.houselight) else Modifier),
        )
        val labelColor = if (focused) colors.limelight else colors.dust
        val style = LoungeTheme.typography.meta
        val afterGlyph = Modifier.padding(start = 10.dp)
        WholeOrShort(
            whole = {
                if (counts) {
                    Swap(label, rise = 6.dp, durationMs = 180, modifier = afterGlyph) { text -> Text(text, style = style, color = labelColor, maxLines = 1, softWrap = false) }
                } else if (narrow) {
                    Text(label, style = style, color = labelColor, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = afterGlyph.widthIn(max = 200.dp))
                } else {
                    Text(label, style = style, color = labelColor, maxLines = 1, softWrap = false, modifier = afterGlyph)
                }
            },
            short = { if (short != null) Text(short, style = style, color = labelColor, maxLines = 1, softWrap = false, modifier = afterGlyph) },
        )
    }
}

/** Draws [whole] where it fits the width it is given, and [short] where it does not. */
@Composable
private fun WholeOrShort(whole: @Composable () -> Unit, short: @Composable () -> Unit) {
    Layout({ Box { whole() }; Box { short() } }, measurePolicy = WholeOrShortPolicy)
}

/** Reports the whole form as the most it wants and the short form as the least it takes. */
private object WholeOrShortPolicy : MeasurePolicy {
    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        val (whole, short) = measurables
        val fits = whole.maxIntrinsicWidth(constraints.maxHeight) <= constraints.maxWidth
        val placeable = (if (fits) whole else short).measure(constraints.copy(minWidth = 0))
        return layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }

    override fun IntrinsicMeasureScope.maxIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int): Int = measurables[0].maxIntrinsicWidth(height)

    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int): Int = measurables[1].maxIntrinsicWidth(height)
}

/**
 * A 10 dp dot on a glyph's upper right, with the glyph cut away around it so the dot reads on
 * any ground.
 */
private fun Modifier.unseenDot(color: Color): Modifier = this
    .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        val centre = Offset(size.width - 5.5.dp.toPx(), 5.5.dp.toPx())
        drawCircle(Color.Black, radius = 7.dp.toPx(), center = centre, blendMode = BlendMode.Clear)
        drawCircle(color, radius = 5.dp.toPx(), center = centre)
    }

/** Whether the Now Playing bars move: only while something plays, the room is awake and nothing asks for stillness. */
internal fun barsMove(playing: Boolean, idle: Boolean, reducedMotion: Boolean, visuals: LoungeVisuals): Boolean =
    playing && !idle && !reducedMotion && visuals.movingBars

/**
 * What is playing, as a top-bar entry: three bars that move while sound is on, the title in `meta`,
 * the artwork's light as its colour. The bars step eight times a second and hold still when the
 * room is idle, under reduced motion and in Lite mode.
 */
@Composable
private fun NowPlayingChip(np: NowPlaying, onClick: () -> Unit, focus: TopBarFocus, modifier: Modifier = Modifier) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val visuals = LoungeTheme.visuals
    val sounds = LoungeTheme.sounds
    var focused by remember { mutableStateOf(false) }
    val light = LoungeTheme.colors.light(np.lightArgb)
    val playing = np.status == PlaybackStatus.PLAYING
    val spoken = stringResource(R.string.top_bar_now_playing, np.title)
    val scale = animateFloatAsState(if (focused) 1.04f else 1f, if (focused) motion.snap() else motion.settle(), label = "chipScale")
    val lift = animateFloatAsState(if (focused) 1f else 0f, if (focused) motion.snap() else motion.settle(), label = "chipLift")
    val glow = animateFloatAsState(if (focused) visuals.glowAlpha else 0f, if (focused) motion.snap() else motion.settle(), label = "chipGlow")
    val phase = remember { mutableFloatStateOf(0f) }
    // Idle is read here, so the room going quiet recomposes this chip and nothing around it.
    val animate = barsMove(playing, LoungeTheme.lightState.idle, motion.reducedMotion, visuals)
    // Only while the home is on screen: behind a film nothing here is drawn.
    WhileStarted(animate) {
        while (animate) {
            delay(125)
            phase.floatValue = (phase.floatValue + 0.14f) % 1f
        }
    }
    Row(
        modifier
            .focusRequester(focus.nowPlaying)
            .graphicsLayer { scaleX = scale.value; scaleY = scale.value }
            .lightGlow(light, { glow.value }, cornerRadius = 24.dp)
            .drawBehind {
                val a = lift.value
                if (a > 0.001f) drawRoundRect(colors.curtainEdge.copy(alpha = a), cornerRadius = CornerRadius(size.height / 2f))
            }
            .clip(RoundedCornerShape(24.dp))
            .focusRim(colors, { lift.value }, 24.dp)
            .onFocusChanged {
                if (it.isFocused && !focused && !focus.covered()) sounds?.tick()
                focused = it.isFocused
                if (it.isFocused) focus.took(focus.nowPlaying)
            }
            .tilePress(onClick, null)
            .focusable()
            .semantics { role = Role.Button; contentDescription = spoken }
            .height(48.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Canvas(Modifier.size(28.dp)) {
            val w = size.width / 7f
            val heights = if (animate) {
                val t = phase.floatValue * 2f * Math.PI.toFloat()
                floatArrayOf(0.45f + 0.35f * sin(t), 0.55f + 0.4f * sin(t + 2.1f), 0.5f + 0.35f * sin(t + 4.2f))
            } else {
                floatArrayOf(0.45f, 0.75f, 0.55f)
            }
            heights.forEachIndexed { i, h ->
                val x = w * (1 + i * 2.5f)
                val barH = size.height * h.coerceIn(0.15f, 1f)
                drawRoundRect(light, topLeft = Offset(x, size.height - barH), size = Size(w * 1.4f, barH), cornerRadius = CornerRadius(w * 0.5f))
            }
        }
        Text(
            np.title,
            style = LoungeTheme.typography.meta,
            color = if (focused) colors.limelight else colors.dust,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false).widthIn(max = 280.dp),
        )
    }
}

/** What Android says as each minute begins, and as the TV's time, 24-hour setting or time zone changes. */
private fun clockTurns() = IntentFilter(Intent.ACTION_TIME_TICK).apply {
    addAction(Intent.ACTION_TIME_CHANGED)
    addAction(Intent.ACTION_TIMEZONE_CHANGED)
}

/**
 * The clock, as the TV's 24-hour setting has it and without am or pm. Only the digits that change
 * swap, with a 6 px rise, once a minute. It is [read] when Android says the time has turned, and
 * as Lounge comes back on screen, never while it is hidden.
 */
@Composable
internal fun Clock(read: () -> LocalTime = LocalTime::now) {
    val context = LocalContext.current
    val is24Hour = is24HourClock()
    // Every reading is drawn, even of the same minute, since the 24-hour setting is read with it.
    var now by remember { mutableStateOf(read(), neverEqualPolicy()) }
    WhileStarted {
        val turned = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                now = read()
            }
        }
        ContextCompat.registerReceiver(context, turned, clockTurns(), ContextCompat.RECEIVER_NOT_EXPORTED)
        now = read()
        try {
            awaitCancellation()
        } finally {
            context.unregisterReceiver(turned)
        }
    }
    val text = Words.clock(LocalResources.current, now, is24Hour, period = false)
    Row {
        // Places are keyed from the right, so an hour gaining a digit shifts nothing else.
        text.forEachIndexed { i, ch ->
            key(text.length - i) {
                Swap(ch, rise = 6.dp, durationMs = 180) { c ->
                    Text(c.toString(), style = LoungeTheme.typography.clock, color = LoungeTheme.colors.limelight)
                }
            }
        }
    }
}
