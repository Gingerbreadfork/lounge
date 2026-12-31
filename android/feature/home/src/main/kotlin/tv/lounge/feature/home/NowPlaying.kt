package tv.lounge.feature.home

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import tv.lounge.core.NowPlaying
import tv.lounge.core.PlaybackStatus
import tv.lounge.design.ButtonKind
import tv.lounge.design.Dimens
import tv.lounge.design.LoungeButton
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.ProgressBar
import tv.lounge.design.R as DesignR
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import tv.lounge.design.argb
import tv.lounge.design.focusRim
import tv.lounge.design.lightGlow
import tv.lounge.feature.home.tv.SoundOutput
import tv.lounge.feature.home.tv.label

/**
 * The Now Playing card (DESIGN.md §5.4): bottom-right, 640 wide. Artwork left, title, artist
 * and transport buttons, then the place in what is playing, which Left and Right move where
 * the app allows, what plays next, and where the sound comes out. Back closes it; focus
 * returns to what opened it.
 */
@Composable
fun NowPlayingCard(
    np: NowPlaying,
    visibleState: MutableTransitionState<Boolean>,
    onCommand: (String) -> Unit,
    onOpenApp: () -> Unit,
    onDismiss: () -> Unit,
    /** Where the TV's sound comes out now, when that is known. */
    sound: SoundOutput? = null,
    /** Opens the TV's own choice of where sound comes out, on a TV that has one. */
    onSound: (() -> Unit)? = null,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val light = LoungeTheme.colors.light(np.lightArgb)
    val firstFocus = remember { FocusRequester() }
    val leaving = !visibleState.targetState
    val playing = np.status == PlaybackStatus.PLAYING
    val pane = stringResource(R.string.now_playing_pane_title)

    // Position advances locally while playing; the core only hears about state changes. Only the
    // row with the bar reads the clock, so the rest of the card does not recompose as it ticks.
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(playing, np.updatedMs) {
        while (playing) {
            now = System.currentTimeMillis()
            delay(1000)
        }
    }
    val position = np.positionMs
    val duration = np.durationMs?.takeIf { it > 0 }
    // The place the person is moving to, shown at once and sent on when they stop pressing.
    var sought by remember(np.`package`, np.title) { mutableStateOf<Long?>(null) }
    val place: (() -> Long)? = if (position != null && duration != null) {
        { sought ?: (if (playing) position + (now - np.updatedMs).coerceAtLeast(0) else position).coerceIn(0, duration) }
    } else {
        null
    }
    val send = rememberUpdatedState(onCommand)
    val track = rememberUpdatedState(np.`package` to np.title)
    val unsent = remember { Unsent() }
    var asked by remember { mutableIntStateOf(0) }
    var sent by remember { mutableIntStateOf(0) }
    var held by remember { mutableStateOf(false) }
    // The place is sent once, a moment after the last press or after a held key is let go.
    LaunchedEffect(asked, held) {
        if (held || unsent.place == null) return@LaunchedEffect
        delay(SEEK_SETTLE_MS)
        unsent.take(track.value)?.let { send.value(SEEK + it) }
        sent++
    }
    // The app reports its new place in its own time. Until then the bar stays where it was put.
    LaunchedEffect(sent) {
        if (sent == 0) return@LaunchedEffect
        delay(SEEK_SHOWN_MS)
        if (unsent.place == null) sought = null
    }
    // A report near the place asked for, once that has been sent, is the app's answer to it.
    LaunchedEffect(np.updatedMs, np.positionMs) {
        val to = sought ?: return@LaunchedEffect
        if (unsent.place == null && np.positionMs?.let { kotlin.math.abs(it - to) < SEEK_NEAR_MS } == true) sought = null
    }
    // A place asked of one thing is never sent to the next.
    LaunchedEffect(np.`package`, np.title) { unsent.place = null }
    // A card closed before the place was sent still sends it, unless something else plays by then.
    DisposableEffect(Unit) {
        onDispose { unsent.take(track.value)?.let { send.value(SEEK + it) } }
    }
    val seek: (Long) -> Unit = { to ->
        if (place != null && duration != null) {
            // Never past a little short of the end, where many apps would go on to the next thing.
            val at = place()
            val placed = to.coerceIn(0, maxOf(at, duration - SEEK_SHY_OF_END_MS, 0))
            if (placed != at) {
                sought = placed
                unsent.of = track.value
                unsent.place = placed
                asked++
            }
        }
    }

    // Focus on a part of the card that has gone, or can no longer take it, returns to the buttons.
    val seekable = place != null && np.canSeek
    val soundShown = onSound != null && sound != null
    var barFocused by remember { mutableStateOf(false) }
    var soundFocused by remember { mutableStateOf(false) }
    val stranded = !leaving && ((barFocused && !seekable) || (soundFocused && !soundShown))
    LaunchedEffect(stranded) {
        if (!stranded) return@LaunchedEffect
        // The flags this was started by change as focus moves, which must not stop the move.
        withContext(NonCancellable) { firstFocus.requestWhenReady() }
        barFocused = false
        soundFocused = false
        held = false
    }

    Box(Modifier.fillMaxSize()) {
        AnimatedVisibility(visibleState, enter = fadeIn(motion.timed(200)), exit = fadeOut(motion.timed(180))) {
            Box(Modifier.fillMaxSize().background(colors.scrim))
        }
        AnimatedVisibility(
            visibleState,
            enter = slideInVertically(motion.proscenium()) { it / 2 } + fadeIn(motion.proscenium()),
            exit = slideOutVertically(motion.settle()) { it / 2 } + fadeOut(motion.settle()),
            modifier = Modifier.align(Alignment.BottomEnd).padding(end = Dimens.safeX, bottom = Dimens.safeY),
        ) {
            Column(
                Modifier
                    .width(640.dp)
                    .lightGlow(light, 0.22f, radius = 60.dp, cornerRadius = 20.dp)
                    .clip(RoundedCornerShape(20.dp))
                    .background(colors.curtain)
                    .semantics { paneTitle = pane }
                    .onPreviewKeyEvent { e -> if (e.isBack() && e.type == KeyEventType.KeyUp) { onDismiss(); true } else false }
                    .focusProperties { canFocus = !leaving }
                    .trapFocus(leaving)
                    .focusGroup(),
            ) {
                Row(Modifier.fillMaxWidth().height(200.dp)) {
                    Box(Modifier.size(200.dp).background(light.copy(alpha = 0.25f))) {
                        if (np.artPath != null) {
                            AsyncImage(model = np.artPath, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
                        } else {
                            Icon(LoungeIcons.Equaliser, contentDescription = null, tint = light, modifier = Modifier.align(Alignment.Center).size(64.dp))
                        }
                    }
                    Column(Modifier.weight(1f).fillMaxSize().padding(start = 24.dp, end = 24.dp, top = 20.dp, bottom = 18.dp)) {
                        Text(np.appLabel, style = LoungeTheme.typography.caption, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Spacer(Modifier.height(4.dp))
                        Text(np.title, style = LoungeTheme.typography.title, color = colors.limelight, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
                        np.subtitle?.let {
                            Spacer(Modifier.height(2.dp))
                            Text(it, style = LoungeTheme.typography.meta, color = colors.dust, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        Spacer(Modifier.weight(1f))
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            TransportButton(LoungeIcons.SkipPrevious, stringResource(R.string.now_playing_previous), np.canSkipPrevious, light) { onCommand("previous") }
                            TransportButton(
                                if (playing) LoungeIcons.Pause else LoungeIcons.Play,
                                stringResource(if (playing) R.string.now_playing_pause else R.string.now_playing_play),
                                if (playing) np.canPause else np.canPlay,
                                light,
                                primary = true,
                                focusRequester = firstFocus,
                            ) { onCommand("play-pause") }
                            TransportButton(LoungeIcons.SkipNext, stringResource(R.string.now_playing_next), np.canSkipNext, light) { onCommand("next") }
                            Spacer(Modifier.weight(1f))
                            LoungeButton(stringResource(DesignR.string.common_open), onClick = onOpenApp, kind = ButtonKind.Secondary)
                        }
                    }
                }
                if (place != null && duration != null) {
                    SeekRow(
                        place = place,
                        duration = duration,
                        canSeek = np.canSeek,
                        focused = barFocused && seekable,
                        above = firstFocus,
                        onFocused = { barFocused = it; if (!it) held = false },
                        onHeld = { held = it },
                        onSeek = seek,
                    )
                } else if (np.upNext.isNotEmpty() || soundShown) {
                    Spacer(Modifier.height(18.dp))
                }
                if (np.upNext.isNotEmpty()) {
                    Column(Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, bottom = 16.dp)) {
                        Text(stringResource(R.string.now_playing_up_next), style = LoungeTheme.typography.caption, color = colors.dust, maxLines = 1, modifier = Modifier.semantics { heading() })
                        for (title in np.upNext) {
                            Spacer(Modifier.height(4.dp))
                            Text(title, style = LoungeTheme.typography.meta, color = colors.limelight, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
                if (onSound != null && sound != null) {
                    Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, bottom = 18.dp).onFocusChanged { soundFocused = it.hasFocus }) {
                        LoungeButton(stringResource(R.string.now_playing_sound, sound.label(LocalResources.current)), onClick = onSound, kind = ButtonKind.Secondary, icon = LoungeIcons.Volume)
                    }
                }
            }
        }
    }
    LaunchedEffect(Unit) { firstFocus.requestWhenReady() }
}

/** A place asked for and not yet sent to the app, with the app and title it was asked of. */
private class Unsent {
    var of: Pair<String, String>? = null
    var place: Long? = null

    /** The place to send now, if it was asked of what is [playing], and nothing is left unsent. */
    fun take(playing: Pair<String, String>): Long? = place.also { place = null }?.takeIf { of == playing }
}

/** What a seek command starts with, before its place in milliseconds. */
private const val SEEK = "seek="

/** How long after the last press, or after a held key is let go, a new place is sent to the app. */
private const val SEEK_SETTLE_MS = 350L

/** How long the bar stays where it was put while the app has yet to report its new place. */
private const val SEEK_SHOWN_MS = 2_500L

/** How near a reported place must be to the one asked for to count as the answer to it. */
private const val SEEK_NEAR_MS = 3_000L

/** How far one press moves. */
private const val SEEK_STEP_MS = 10_000L

/** How near the end the place may be moved. */
private const val SEEK_SHY_OF_END_MS = 5_000L

/**
 * The place in what is playing: the time so far, the bar and the whole length. Where the app
 * lets the place be moved the bar takes focus, and Left and Right move it, running on while held.
 */
@Composable
private fun SeekRow(
    place: () -> Long,
    duration: Long,
    canSeek: Boolean,
    focused: Boolean,
    above: FocusRequester,
    onFocused: (Boolean) -> Unit,
    onHeld: (Boolean) -> Unit,
    onSeek: (Long) -> Unit,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val lift = animateFloatAsState(if (focused) 1f else 0f, if (focused) motion.snap() else motion.settle(), label = "seekLift")
    val label = stringResource(R.string.now_playing_position)
    val whole = clockTime(duration)
    val soFar = clockTime(place())
    val times = stringResource(R.string.now_playing_times, soFar, whole)
    // When the held key last repeated, by the clock its events carry.
    val repeatedAt = remember { longArrayOf(0L) }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, top = 6.dp, bottom = 10.dp)
            .clip(RoundedCornerShape(12.dp))
            .drawBehind { drawRect(colors.curtainEdge.copy(alpha = 0.6f * lift.value)) }
            .then(
                if (canSeek) {
                    Modifier
                        .onFocusChanged { onFocused(it.isFocused) }
                        // The bar is as wide as the card, so Up is told where to go.
                        .focusProperties { up = above }
                        .onPreviewKeyEvent { e ->
                            val way = when (e.key) {
                                Key.DirectionLeft -> -1
                                Key.DirectionRight -> 1
                                else -> return@onPreviewKeyEvent false
                            }
                            if (e.type == KeyEventType.KeyDown) {
                                val native = e.nativeKeyEvent
                                val step = if (native.repeatCount == 0) SEEK_STEP_MS else seekHeldStep(duration, native.eventTime - repeatedAt[0])
                                repeatedAt[0] = native.eventTime
                                onHeld(true)
                                onSeek(place() + way * step)
                            } else {
                                onHeld(false)
                            }
                            true
                        }
                        .focusable()
                } else {
                    Modifier
                },
            )
            .semantics(mergeDescendants = true) {
                contentDescription = label
                stateDescription = times
                progressBarRangeInfo = ProgressBarRangeInfo(place().toFloat(), 0f..duration.toFloat())
                if (canSeek) setProgress { to -> onSeek(to.toLong()); true }
            }
            .padding(horizontal = 8.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        val type = LoungeTheme.typography.caption
        Text(soFar, style = type, color = if (focused) colors.limelight else colors.dust, maxLines = 1)
        // A knob on the bar while it has focus says it can be moved.
        ProgressBar(
            { place().toFloat() / duration },
            Modifier.weight(1f).drawWithContent {
                drawContent()
                if (lift.value > 0f) drawCircle(colors.limelight, 8.dp.toPx() * lift.value, Offset(size.width * (place().toFloat() / duration).coerceIn(0f, 1f), size.height / 2f))
            },
            thickness = if (focused) 6.dp else 4.dp,
        )
        Text(whole, style = type, color = colors.dust, maxLines = 1)
    }
}

/**
 * How far a held key moves the place in the [sinceMs] since it last repeated. A second of
 * holding crosses an eighth of [durationMs], within limits that suit a short song and a long film.
 */
internal fun seekHeldStep(durationMs: Long, sinceMs: Long): Long =
    (durationMs / 8).coerceIn(SEEK_HELD_SLOWEST_MS, SEEK_HELD_FASTEST_MS) * sinceMs.coerceIn(0, SEEK_HELD_GAP_MS) / 1000

/** The least and the most a second of holding moves the place, and the longest gap between repeats that counts. */
private const val SEEK_HELD_SLOWEST_MS = 20_000L
private const val SEEK_HELD_FASTEST_MS = 600_000L
private const val SEEK_HELD_GAP_MS = 100L

/** A length of time as a clock shows it, such as 3:07 or 1:02:45. */
internal fun clockTime(ms: Long): String {
    val s = ms.coerceAtLeast(0) / 1000
    val locale = java.util.Locale.getDefault()
    return if (s >= 3600) String.format(locale, "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) else String.format(locale, "%d:%02d", s / 60, s % 60)
}

/**
 * A 56 px round transport button; the primary one is filled with the artwork's light. Focus adds
 * the tiles' rim. One the app does not offer now is dimmed and still takes focus, so a button that
 * goes out of use under a press keeps the highlight.
 */
@Composable
private fun TransportButton(
    icon: ImageVector,
    label: String,
    enabled: Boolean,
    light: androidx.compose.ui.graphics.Color,
    primary: Boolean = false,
    focusRequester: FocusRequester? = null,
    onClick: () -> Unit,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val visuals = LoungeTheme.visuals
    var focused by remember { mutableStateOf(false) }
    val scale = animateFloatAsState(if (focused) 1.08f else 1f, if (focused) motion.snap() else motion.settle(), label = "transportScale")
    val glow = animateFloatAsState(if (focused) visuals.glowAlpha else 0f, if (focused) motion.snap() else motion.settle(), label = "transportGlow")
    val rim = animateFloatAsState(if (focused) 1f else 0f, if (focused) motion.snap() else motion.settle(), label = "transportRim")
    val fill = if (primary) light else if (focused) colors.curtainEdge else colors.velvet
    val tint = if (primary) tv.lounge.design.textOn(light, colors) else if (focused) colors.limelight else colors.dust
    Box(
        Modifier
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .graphicsLayer { scaleX = scale.value; scaleY = scale.value }
            .lightGlow(light, { glow.value }, radius = 32.dp, cornerRadius = 28.dp)
            .clip(CircleShape)
            .background(fill)
            // On the filled button the rim is the glyph's colour, which stands off the light.
            .focusRim(colors, { rim.value }, 28.dp, color = if (primary) tint else colors.limelight)
            .alpha(if (enabled) 1f else 0.4f)
            .onFocusChanged { focused = it.isFocused }
            .then(if (enabled) Modifier.tilePress(onClick, null) else Modifier)
            .focusable()
            .semantics { role = Role.Button; contentDescription = label; if (!enabled) disabled() }
            .size(56.dp),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(28.dp))
    }
}
