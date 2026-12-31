package tv.lounge.feature.home.sheets

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Icon
import androidx.tv.material3.Text
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import tv.lounge.design.Dimens
import tv.lounge.design.Dot
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LocalSwapSlotActive
import tv.lounge.design.Swap
import tv.lounge.design.focusRim
import tv.lounge.design.lightGlow
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.isBack
import tv.lounge.feature.home.isHan
import tv.lounge.feature.home.requestWhenReady
import tv.lounge.feature.home.screensaver.words
import tv.lounge.feature.home.search.plain
import tv.lounge.feature.home.tilePress
import tv.lounge.feature.home.title
import tv.lounge.feature.home.trapFocus
import tv.lounge.feature.home.tv.label
import tv.lounge.feature.home.wholeRuns

/**
 * Right-hand `curtain` sheet over a scrim (DESIGN.md §5.4). One panel serves every sheet: it slides
 * in once, and moving between sheets crossfades the content with an 8 px shift in the direction of
 * travel. [visibleState] comes from `Presence` so Back plays the exit; [depth] gives the shift's
 * direction. A sheet that shows its subject behind it goes without the [scrim].
 */
@Composable
fun <K : Any> RightSheet(
    visibleState: MutableTransitionState<Boolean>,
    key: K,
    depth: Int,
    onDismiss: () -> Unit,
    scrim: Boolean = true,
    content: @Composable (firstFocus: FocusRequester, key: K) -> Unit,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val scrimLevel = animateFloatAsState(if (scrim) 1f else 0f, tween(if (motion.reducedMotion) 1 else 200), label = "sheetScrim")
    var lastDepth by remember { mutableStateOf(depth) }
    val forward = depth >= lastDepth
    LaunchedEffect(depth) { lastDepth = depth }
    val leaving = !visibleState.targetState
    val back = remember { SheetBack() }
    Box(Modifier.fillMaxSize()) {
        AnimatedVisibility(
            visibleState,
            enter = fadeIn(tween(if (motion.reducedMotion) 1 else 200)),
            exit = fadeOut(tween(if (motion.reducedMotion) 1 else 180)),
        ) {
            Box(Modifier.fillMaxSize().drawBehind { drawRect(colors.scrim, alpha = scrimLevel.value) })
        }
        AnimatedVisibility(
            visibleState,
            enter = slideInHorizontally(motion.proscenium()) { it } + fadeIn(motion.proscenium()),
            exit = slideOutHorizontally(motion.settle()) { it } + fadeOut(motion.settle()),
            modifier = Modifier.align(Alignment.CenterEnd),
        ) {
            Row(Modifier.fillMaxHeight().width(Dimens.sheetWidth)) {
                Box(Modifier.width(1.dp).fillMaxHeight().background(colors.curtainEdge))
                Column(
                    Modifier
                        .fillMaxSize()
                        .background(colors.curtain)
                        .onPreviewKeyEvent { e ->
                            if (e.isBack() && e.type == KeyEventType.KeyUp) {
                                if (back.handler?.invoke() != true) onDismiss()
                                true
                            } else {
                                false
                            }
                        }
                        // Back's key down, left alone, moves focus off the row before the key comes up.
                        .onKeyEvent { e -> e.isBack() && e.type == KeyEventType.KeyDown }
                        .focusProperties {
                            canFocus = !leaving
                            // A row may ask for focus as its sheet closes, which would go with the sheet.
                            onEnter = { if (leaving) cancelFocusChange() }
                        }
                        .trapFocus(leaving)
                        .focusGroup()
                        // Half the side padding sits outside the scroll, so a focused row's glow has room.
                        .padding(horizontal = 24.dp, vertical = Dimens.safeY)
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 24.dp),
                ) {
                    // The trap only holds focus that is already inside, so a sheet still loading or
                    // with nothing to focus keeps it on this anchor instead of the home behind.
                    val anchor = remember { FocusRequester() }
                    var contentHasFocus by remember { mutableStateOf(false) }
                    var anchorHasFocus by remember { mutableStateOf(false) }
                    Box(
                        Modifier.size(1.dp).focusRequester(anchor).onFocusChanged { anchorHasFocus = it.isFocused }
                            .focusProperties { canFocus = !contentHasFocus }.focusable(),
                    )
                    Swap(key, rise = 0.dp, shiftX = if (forward) 8.dp else (-8).dp, durationMs = 180) { shown ->
                        val firstFocus = remember { FocusRequester() }
                        val live = LocalSwapSlotActive.current.value
                        val stillLive by rememberUpdatedState(live)
                        val scope = rememberCoroutineScope()
                        // Rows still being read come later, so the first one is looked for again for
                        // as long as nothing in the sheet but the anchor has focus.
                        suspend fun lightFirst() {
                            if (firstFocus.requestWhenReady()) return
                            var looks = 0
                            while (true) {
                                delay(if (looks++ < QUICK_LOOKS) LATE_ROWS_MS else LATE_ROWS_SLOW_MS)
                                if (!anchorHasFocus || !stillLive || !visibleState.targetState) return
                                if (runCatching { firstFocus.requestFocus() }.getOrDefault(false)) return
                            }
                        }
                        Column(
                            Modifier.onFocusChanged {
                                contentHasFocus = it.hasFocus
                                // Focus leaves the rows for an instant as it moves between them; the anchor takes it only if it stays gone.
                                if (!it.hasFocus && live && !leaving) {
                                    scope.launch {
                                        // A sheet that is closing knows it only once the first of these is drawn,
                                        // and focus has then gone where it belongs.
                                        repeat(2) { withFrameNanos { } }
                                        if (contentHasFocus || !visibleState.targetState) return@launch
                                        anchor.requestWhenReady()
                                        // The focused row is gone for good unless the sheet has given another one focus by now.
                                        repeat(FOCUS_SETTLES_FRAMES) { withFrameNanos { } }
                                        if (anchorHasFocus) lightFirst()
                                    }
                                }
                            },
                        ) { CompositionLocalProvider(LocalSheetBack provides back) { content(firstFocus, shown) } }
                        // A sheet coming back mid-swap is still composed, so focus follows the live copy.
                        LaunchedEffect(live) {
                            if (live) {
                                anchor.requestWhenReady()
                                lightFirst()
                            }
                        }
                    }
                }
            }
        }
    }
}

/** How long a sheet that replaces the focused row has to focus the next one itself. */
private const val FOCUS_SETTLES_FRAMES = 4

/** How often a sheet with no row to light yet looks for its first one, and how many times at that pace. */
private const val LATE_ROWS_MS = 100L
private const val QUICK_LOOKS = 30

/** The pace after that, for a sheet that may never have a row. */
private const val LATE_ROWS_SLOW_MS = 1_000L

/** Lets what a sheet shows take Back for itself, such as a row being moved; the sheet closes otherwise. */
class SheetBack {
    /** Returns true when it used the press. */
    var handler: (() -> Boolean)? = null
}

val LocalSheetBack = staticCompositionLocalOf { SheetBack() }

/** No limit on a sheet row's second line. */
internal const val WHOLE = Int.MAX_VALUE

/** The width a sheet gives what it shows: the sheet less its edge and its padding. */
internal val SheetContentWidth: Dp = Dimens.sheetWidth - 1.dp - 96.dp

/** The width a sheet row leaves its words beside a glyph and with no value: what the sheet gives less the row's own padding and glyph. */
internal val SheetRowWordsWidth: Dp = SheetContentWidth - 40.dp - 28.dp - 16.dp

/** The width of the widest run of [text] that a line keeps whole, before it has to break a word. */
@Composable
private fun rememberLongestWord(text: String, style: TextStyle): Int {
    val measurer = rememberTextMeasurer()
    // Chinese characters are all one width, so the first stands for the rest.
    return remember(text, style) { wholeRuns(text).distinctBy { run -> run.takeUnless { it.codePointCount(0, it.length) == 1 && isHan(it.codePointAt(0)) } }.maxOf { measurer.measure(AnnotatedString(it), style, maxLines = 1, softWrap = false).size.width } }
}

/** A little longer than a sheet takes to change pages. */
private const val SHEET_SETTLES_MS = 240L

/** The value goes under the words once it would take more of the row than this. */
private const val VALUE_SHARE = 0.42f

/**
 * A row's words with its value beside them, at the row's end. The value goes under the words
 * where beside them it would take too much of the row, squeeze the words into a taller row than
 * the two stacked, or leave less than [longestWord], the width the words need to keep each one whole. [chevrons] is the width focus adds to the value,
 * and [chevronsShown] whether it has, so the row keeps one shape with and without focus.
 */
@Composable
private fun RowScope.WordsAndValue(longestWord: Int, chevrons: Int, chevronsShown: Boolean, words: @Composable () -> Unit, value: (@Composable () -> Unit)?) {
    Layout(
        content = {
            Box { words() }
            if (value != null) Box { value() }
        },
        modifier = Modifier.weight(1f),
    ) { measurables, constraints ->
        val width = constraints.maxWidth
        val loose = Constraints(maxWidth = width)
        val valueBox = measurables.getOrNull(1)?.measure(loose)
        val gap = 16.dp.roundToPx()
        val plain = (valueBox?.width ?: 0) - if (chevronsShown) chevrons else 0
        val beside = if (valueBox == null) width else width - plain - chevrons - gap
        val under = 4.dp.roundToPx()
        val words = measurables[0]
        val stacked = valueBox != null && (
            longestWord > beside || plain + gap > width * VALUE_SHARE ||
                // Squeezed beside the value, the words would make a taller row than the two stacked.
                words.minIntrinsicHeight(beside.coerceAtLeast(1)) > words.minIntrinsicHeight(width) + valueBox.height + 2 * under
            )
        val wordsBox = words.measure(Constraints(maxWidth = if (stacked) width else beside.coerceAtLeast(0)))
        val height = if (stacked) wordsBox.height + under + valueBox!!.height + under else maxOf(wordsBox.height, valueBox?.height ?: 0)
        layout(width, height) {
            if (stacked) {
                wordsBox.place(0, 0)
                valueBox!!.place(0, wordsBox.height + under)
            } else {
                wordsBox.place(0, (height - wordsBox.height) / 2)
                valueBox?.place(width - valueBox.width, (height - valueBox.height) / 2)
            }
        }
    }
}

/**
 * A 72 dp sheet row: glyph, title, optional trailing value. Focus is a lifted `curtainEdge` surface
 * with a glow and the tiles' rim, and a rested row paints nothing. An [accent] of `signal`,
 * `houselight` or `ember` colours the value, and `signal` adds a status dot.
 */
@Composable
fun SheetRow(
    icon: ImageVector?,
    title: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    value: String? = null,
    accent: Color = LoungeTheme.colors.dust,
    focusRequester: FocusRequester? = null,
    height: Dp = 72.dp,
    /** Left and Right change the value through this, and the focused row shows chevrons. */
    onCycle: ((Int) -> Unit)? = null,
    leading: (@Composable RowScope.() -> Unit)? = null,
    /** A second line under the title, for rows that must stay narrow; the row grows past [height] when large text needs it. */
    subtitle: String? = null,
    /** Holding OK, where a row has a second action; a plain press otherwise. */
    onLongClick: (() -> Unit)? = null,
    /** How many lines [subtitle] may take; [WHOLE] for a failure or a state, which is never cut. */
    subtitleLines: Int = 3,
    /** `ember` for the second step of something that cannot be undone. */
    titleColor: Color = LoungeTheme.colors.limelight,
    /** Lines of the row's own under the title, where a subtitle is not enough; the row grows for them. */
    lines: (@Composable ColumnScope.() -> Unit)? = null,
) {
    val colors = LoungeTheme.colors
    val motion = LoungeTheme.motion
    val visuals = LoungeTheme.visuals
    var focused by remember { mutableStateOf(false) }
    val lift = animateFloatAsState(if (focused) 1f else 0f, if (focused) motion.snap() else motion.settle(), label = "rowLift")
    val glow = animateFloatAsState(if (focused) visuals.glowAlpha * 0.5f else 0f, if (focused) motion.snap() else motion.settle(), label = "rowGlow")
    val status = accent == colors.signal
    val iconTint = when {
        focused -> colors.houselight
        status -> colors.dust
        else -> accent
    }
    val valueColor = if (accent == colors.signal || accent == colors.houselight || accent == colors.ember) accent else colors.dust
    var direction by remember { mutableStateOf(1) }
    // Focus can arrive while the sheet is still changing pages, before the row is where it will rest.
    // A focused row that grows for a second line is brought into view again.
    val inView = remember { BringIntoViewRequester() }
    LaunchedEffect(focused, subtitle) {
        if (focused) {
            delay(SHEET_SETTLES_MS)
            inView.bringIntoView()
        }
    }
    Row(
        modifier
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .bringIntoViewRequester(inView)
            .fillMaxWidth()
            .heightIn(min = height)
            .lightGlow(colors.houselight, { glow.value }, cornerRadius = 16.dp)
            .drawBehind {
                val a = lift.value
                if (a > 0.001f) drawRoundRect(colors.curtainEdge.copy(alpha = colors.curtainEdge.alpha * a), cornerRadius = CornerRadius(16.dp.toPx()))
            }
            .clip(RoundedCornerShape(16.dp))
            .focusRim(colors, { lift.value }, 16.dp)
            .onFocusChanged { focused = it.isFocused }
            .then(
                if (onCycle != null) {
                    Modifier.onPreviewKeyEvent { e ->
                        if (e.type == KeyEventType.KeyDown && (e.key == Key.DirectionLeft || e.key == Key.DirectionRight)) {
                            direction = if (e.key == Key.DirectionRight) 1 else -1
                            onCycle(direction)
                            true
                        } else {
                            false
                        }
                    }
                } else {
                    Modifier
                },
            )
            .tilePress({ direction = 1; onClick() }, onLongClick)
            .focusable()
            // One item with the row's words as its name, so TalkBack reads it.
            .semantics(mergeDescendants = true) { role = Role.Button }
            .padding(horizontal = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (leading != null) leading()
        if (icon != null) Icon(icon, contentDescription = null, tint = iconTint, modifier = Modifier.size(28.dp))
        // Larger words get a line more before they are cut.
        val more = if (LoungeTheme.textScale >= 1.1f) 1 else 0
        val chevrons = onCycle != null
        WordsAndValue(
            longestWord = rememberLongestWord(title, LoungeTheme.typography.title),
            chevrons = if (chevrons) rememberLongestWord("‹›", LoungeTheme.typography.meta) + with(LocalDensity.current) { 20.dp.roundToPx() } else 0,
            chevronsShown = chevrons && focused,
            words = {
                if (subtitle != null || lines != null) {
                    Column(Modifier.padding(vertical = if (lines != null) 12.dp else 4.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(title, style = LoungeTheme.typography.title, color = titleColor, maxLines = 2 + more, overflow = TextOverflow.Ellipsis)
                        if (subtitle != null) {
                            Text(subtitle, style = LoungeTheme.typography.caption, color = colors.dust, maxLines = if (subtitleLines == WHOLE) WHOLE else subtitleLines + more, overflow = TextOverflow.Ellipsis)
                        }
                        if (lines != null) lines()
                    }
                } else {
                    // A long title wraps to a second line and the row grows, rather than losing its end.
                    Text(title, style = LoungeTheme.typography.title, color = titleColor, maxLines = 2 + more, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(vertical = 8.dp))
                }
            },
            value = if (value == null) null else {
                {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        if (status) Dot(colors.signal)
                        if (chevrons && focused) Text("‹", style = LoungeTheme.typography.meta, color = colors.dust)
                        Swap(value, rise = 0.dp, shiftX = if (chevrons) (8 * direction).dp else 0.dp, durationMs = 180) { v ->
                            Text(v, style = LoungeTheme.typography.meta, color = valueColor, maxLines = 1)
                        }
                        if (chevrons && focused) Text("›", style = LoungeTheme.typography.meta, color = colors.dust)
                    }
                }
            },
        )
    }
}

@Composable
fun SheetHeading(title: String, subtitle: String? = null) {
    val colors = LoungeTheme.colors
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // A heading and a live region: TalkBack says it when the sheet opens.
        Text(
            title,
            style = LoungeTheme.typography.headline,
            color = colors.limelight,
            modifier = Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite },
        )
        if (subtitle != null) Text(subtitle, style = LoungeTheme.typography.meta, color = colors.dust)
    }
    Spacer(Modifier.height(32.dp))
}

/** A quiet label over a group of rows; not focusable. */
@Composable
fun SheetGroup(label: String) {
    Text(label, style = LoungeTheme.typography.caption, color = LoungeTheme.colors.dust, modifier = Modifier.padding(start = 20.dp, top = 8.dp, bottom = 6.dp))
}

@Composable
fun SheetFootnote(vararg lines: String) {
    val colors = LoungeTheme.colors
    Spacer(Modifier.height(32.dp))
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        lines.forEach { Text(it, style = LoungeTheme.typography.caption, color = colors.dust) }
    }
}
