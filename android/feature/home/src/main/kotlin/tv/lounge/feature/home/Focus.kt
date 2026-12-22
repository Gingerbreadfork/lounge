package tv.lounge.feature.home

import android.os.SystemClock
import java.util.concurrent.atomic.AtomicInteger
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.lazy.LazyListLayoutInfo
import androidx.compose.foundation.lazy.LazyListPrefetchScope
import androidx.compose.foundation.lazy.LazyListPrefetchStrategy
import androidx.compose.foundation.lazy.layout.NestedPrefetchScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.runtime.staticCompositionLocalOf
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusEventModifierNode
import androidx.compose.ui.focus.FocusState
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.KeyInputModifierNode
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.type
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.SemanticsModifierNode
import androidx.compose.ui.node.invalidateSemantics
import androidx.compose.ui.semantics.SemanticsPropertyReceiver
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import tv.lounge.core.Row
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.tv.label

/**
 * Pivot scrolling: the focused item moves to a fixed position (the focus line) and the list
 * scrolls under it, so the eye never hunts (DESIGN.md §5.3).
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun pivotSpec(pivotPx: Float): BringIntoViewSpec {
    val spec: AnimationSpec<Float> = LoungeTheme.motion.travel()
    return remember(pivotPx, spec) {
        object : BringIntoViewSpec {
            override val scrollAnimationSpec: AnimationSpec<Float> = spec
            override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float {
                val distance = offset - pivotPx
                return if (kotlin.math.abs(distance) < 0.5f) 0f else distance
            }
        }
    }
}

/**
 * Builds rows that are off screen in idle time, nearest the viewport first and one at a time,
 * since requests made together are not run in the order they were made. Together with
 * [keptOnceMeasured] a built row stays built, so a move between rows builds nothing. Where
 * [everyRow] is true the whole home is built soon after it opens and a change in [rows] starts
 * over, which costs nothing for a row already built. Otherwise only the rows beside those on
 * screen are built, following the screen as it moves.
 */
@OptIn(ExperimentalFoundationApi::class)
class RowsAhead(rows: () -> List<String>, everyRow: () -> Boolean) : LazyListPrefetchStrategy {
    private val plan = RowsAheadPlan(rows, everyRow)
    private var list: LazyListPrefetchScope? = null
    private var builder: RowBuilder? = null

    /** Asks again for a row the scheduler let lie while the window was hidden. For when it is back in front. */
    fun resume() {
        plan.resume(builder ?: return)
    }

    override fun LazyListPrefetchScope.onScroll(delta: Float, layoutInfo: LazyListLayoutInfo) {
        plan.keepBuilding(builderFor(this))
    }

    override fun LazyListPrefetchScope.onVisibleItemsUpdated(layoutInfo: LazyListLayoutInfo) {
        val visible = layoutInfo.visibleItemsInfo
        if (visible.isEmpty()) {
            builderFor(this)
            return
        }
        plan.shown(visible.first().index, visible.last().index, layoutInfo.totalItemsCount, builderFor(this))
    }

    private fun builderFor(scope: LazyListPrefetchScope): RowBuilder {
        val known = builder
        if (known != null && list === scope) return known
        list = scope
        return RowBuilder { index, done ->
            val handle = scope.schedulePrefetch(index) { done(this.index) }
            val cancel: () -> Unit = { handle.cancel() }
            cancel
        }.also { builder = it }
    }

    override fun NestedPrefetchScope.onNestedPrefetch(firstVisibleItemIndex: Int) = Unit

    internal companion object {
        /** How long a request may lie before it is asked for again. */
        const val STALLED_MS = 2_000L
        /** Where not every row is built: how many rows below and above those on screen are. */
        const val NEAR_BELOW = 2
        const val NEAR_ABOVE = 1
    }
}

/** Builds the row at an index, calls back with the index once it is built, and returns how to cancel it. */
internal fun interface RowBuilder {
    fun build(index: Int, done: (Int) -> Unit): () -> Unit
}

/** What [RowsAhead] asks for and when, apart from the list it asks. */
internal class RowsAheadPlan(private val rows: () -> List<String>, private val everyRow: () -> Boolean, private val now: () -> Long = SystemClock::uptimeMillis) {
    private var asked: List<String> = emptyList()
    private var askedEveryRow = true
    private var askedFirst = -1
    private var askedLast = -1
    /** The rows still to ask for, nearest first. */
    private val waiting = ArrayDeque<Int>()
    /** Rows built since [rows] last changed, so following the screen asks for none twice. */
    private val built = HashSet<Int>()
    private var building: (() -> Unit)? = null
    private var buildingIndex = -1
    private var buildingSince = 0L

    fun resume(builder: RowBuilder) {
        buildingSince = 0L
        keepBuilding(builder)
    }

    /** The rows [first] to [last] of [total] are on screen. */
    fun shown(first: Int, last: Int, total: Int, builder: RowBuilder) {
        // Read unobserved: the list is measured again whenever its rows change anyway.
        val ids = Snapshot.withoutReadObservation { rows() }
        val all = Snapshot.withoutReadObservation { everyRow() }
        val changed = ids != asked || all != askedEveryRow
        if (changed || (!all && (first != askedFirst || last != askedLast))) {
            if (changed) built.clear()
            asked = ids
            askedEveryRow = all
            askedFirst = first
            askedLast = last
            val wanted = if (all) rowsToBuild(first, last, total) else rowsToBuild(first, last, total, RowsAhead.NEAR_BELOW, RowsAhead.NEAR_ABOVE)
            if (changed || buildingIndex !in wanted) {
                building?.invoke()
                building = null
                buildingIndex = -1
            }
            waiting.clear()
            wanted.filterTo(waiting) { it !in built && it != buildingIndex }
        }
        keepBuilding(builder)
    }

    /**
     * Asks for the next row once the one before it is built. A request the scheduler has let lie
     * is asked for again, which also starts the scheduler.
     */
    fun keepBuilding(builder: RowBuilder) {
        val at = now()
        if (building != null && at - buildingSince < RowsAhead.STALLED_MS) return
        val index = if (building != null) buildingIndex else waiting.removeFirstOrNull() ?: return
        buildingIndex = index
        buildingSince = at
        building = builder.build(index) { done ->
            if (done == buildingIndex) {
                built += buildingIndex
                building = null
                keepBuilding(builder)
            }
        }
    }
}

/**
 * The rows to build ahead around those on screen, [firstVisible] to [lastVisible] of [total], at
 * most [below] under and [above] over them, alternating from the nearest out.
 */
internal fun rowsToBuild(firstVisible: Int, lastVisible: Int, total: Int, below: Int = Int.MAX_VALUE, above: Int = Int.MAX_VALUE): List<Int> {
    val out = ArrayList<Int>()
    val lowest = if (below >= total) total else minOf(total, lastVisible + 1 + below)
    val highest = if (above >= total) 0 else maxOf(0, firstVisible - above)
    var down = lastVisible + 1
    var up = firstVisible - 1
    while (down < lowest || up >= highest) {
        if (down < lowest) out += down++
        if (up >= highest) out += up--
    }
    return out
}

/** The home's row builder, building every row or only the near ones as the visuals say. */
@Composable
fun rememberRowsAhead(rows: () -> List<String>): RowsAhead {
    val everyRow = rememberUpdatedState(LoungeTheme.visuals.everyRowAhead)
    return remember { RowsAhead(rows) { everyRow.value } }
}

private val selectKeys = setOf(Key.DirectionCenter, Key.Enter, Key.NumPadEnter, Key.ButtonA)
private val menuKeys = setOf(Key.Menu, Key.ButtonY)
private val backKeys = setOf(Key.Back, Key.Escape, Key.ButtonB)

/**
 * D-pad centre for tiles: a short press selects, and holding it, or the Menu or controller Y key,
 * is the hold. It reads the repeated KeyDowns in a node, so a recomposition mid-press keeps the
 * press, and one the system cancels does nothing. Accessibility services are offered the press as
 * [clickLabel] unless the tile [opens] nothing, and the hold only when [longPressLabel] names it.
 */
fun Modifier.tilePress(onClick: () -> Unit, onLongPress: () -> Unit, clickLabel: String? = null, longPressLabel: String? = null, opens: Boolean = true): Modifier =
    this then TilePressElement(onClick, onLongPress, clickLabel, longPressLabel, opens)

private class TilePressElement(
    val onClick: () -> Unit,
    val onLongPress: () -> Unit,
    val clickLabel: String?,
    val longPressLabel: String?,
    val opens: Boolean,
) : ModifierNodeElement<TilePressNode>() {
    override fun create() = TilePressNode(onClick, onLongPress, clickLabel, longPressLabel, opens)

    override fun update(node: TilePressNode) {
        node.press = onClick
        node.hold = onLongPress
        if (node.clickLabel != clickLabel || node.longPressLabel != longPressLabel || node.opens != opens) {
            node.clickLabel = clickLabel
            node.longPressLabel = longPressLabel
            node.opens = opens
            node.invalidateSemantics()
        }
    }

    override fun equals(other: Any?): Boolean =
        other is TilePressElement && other.onClick === onClick && other.onLongPress === onLongPress &&
            other.clickLabel == clickLabel && other.longPressLabel == longPressLabel && other.opens == opens

    override fun hashCode(): Int = (((31 * onClick.hashCode() + onLongPress.hashCode()) * 31 + clickLabel.hashCode()) * 31 + longPressLabel.hashCode()) * 31 + opens.hashCode()
}

/** How long OK is held before it counts as a hold, as Settings has it. Null follows the TV's own time. */
@Volatile internal var holdTimeMs: Long? = null

private class TilePressNode(
    var press: () -> Unit,
    var hold: () -> Unit,
    var clickLabel: String?,
    var longPressLabel: String?,
    var opens: Boolean,
) : Modifier.Node(), KeyInputModifierNode, FocusEventModifierNode, SemanticsModifierNode {
    override fun SemanticsPropertyReceiver.applySemantics() {
        if (opens) onClick(label = clickLabel) { press(); true }
        longPressLabel?.let { label -> onLongClick(label = label) { hold(); true } }
    }

    private var downAt = 0L
    private var longFired = false
    // Counts a chosen hold time by itself, since key repeats only begin at the TV's own.
    private var holdTimer: Job? = null

    override fun onFocusEvent(focusState: FocusState) {
        if (!focusState.isFocused) {
            downAt = 0L
            longFired = false
            holdTimer?.cancel()
        }
    }

    override fun onDetach() {
        holdTimer?.cancel()
    }

    override fun onPreKeyEvent(event: KeyEvent): Boolean {
        val isSelect = event.key in selectKeys
        val isMenu = event.key in menuKeys
        return when {
            isMenu && event.type == KeyEventType.KeyUp -> {
                if (!event.isCancelled()) hold()
                true
            }
            isMenu && event.type == KeyEventType.KeyDown -> true
            isSelect && event.type == KeyEventType.KeyDown -> {
                val now = System.currentTimeMillis()
                when {
                    event.nativeKeyEvent.repeatCount == 0 -> {
                        downAt = now
                        longFired = false
                        holdTimer?.cancel()
                        holdTimer = holdTimeMs?.let { wait ->
                            coroutineScope.launch {
                                delay(wait)
                                if (downAt != 0L && !longFired) {
                                    longFired = true
                                    hold()
                                }
                            }
                        }
                    }
                    // A repeat whose first press landed elsewhere (the tile whose menu just opened) is not ours.
                    downAt == 0L -> Unit
                    // The system flags the repeat at the person's own long-press time; failing that, 450 ms.
                    // A time chosen in Settings stands in for both.
                    !longFired && (holdTimeMs?.let { now - downAt >= it } ?: (event.nativeKeyEvent.isLongPress || now - downAt >= LONG_PRESS_MS)) -> {
                        longFired = true
                        hold()
                    }
                }
                true
            }
            isSelect && event.type == KeyEventType.KeyUp -> {
                val armed = downAt != 0L
                holdTimer?.cancel()
                if (!longFired && armed && !event.isCancelled()) press()
                downAt = 0L
                longFired = false
                armed
            }
            else -> false
        }
    }

    override fun onKeyEvent(event: KeyEvent): Boolean = false
}

private const val LONG_PRESS_MS = 450L

private val Directional = setOf(FocusDirection.Up, FocusDirection.Down, FocusDirection.Left, FocusDirection.Right, FocusDirection.Next, FocusDirection.Previous)

/**
 * Keeps the d-pad inside an overlay, so focus never walks onto the home behind it. Goes before the
 * overlay's focus group; requests from code still leave, and so does everything once [leaving].
 */
fun Modifier.trapFocus(leaving: Boolean): Modifier = focusProperties {
    onExit = { if (!leaving && requestedFocusDirection in Directional) cancelFocusChange() }
}

/** Has an arrow key that would enter this focus group go through [enter], and stay where it was when that places no focus. */
internal fun Modifier.enteredBy(enter: () -> Boolean): Modifier = focusProperties {
    onEnter = { if (requestedFocusDirection in Directional && !enter()) cancelFocusChange() }
}

/** The Menu key, or a controller's Y. */
internal fun KeyEvent.isMenu(): Boolean = key in menuKeys

/** Whether the system cancelled this press, as when another window took over or after a long press it took. */
private fun KeyEvent.isCancelled(): Boolean =
    nativeKeyEvent.isCanceled || (nativeKeyEvent.flags and android.view.KeyEvent.FLAG_CANCELED_LONG_PRESS) != 0

/** Back, Escape or a controller's B; never a press the system cancelled. */
fun KeyEvent.isBack(): Boolean = key in backKeys && !isCancelled()

/** Up still held down from the press before. */
internal fun KeyEvent.isHeldUp(): Boolean = key == Key.DirectionUp && type == KeyEventType.KeyDown && nativeKeyEvent.repeatCount > 0

/** Text [typed] on the phone, for the Lounge text field in use, and whether any field is taking it. */
class PhoneText(val typed: Flow<String> = emptyFlow()) {
    private val taking = AtomicInteger(0)

    /** Whether a field is open to take text, so the phone is not told that text landed nowhere. */
    val fieldOpen: Boolean get() = taking.get() > 0

    internal suspend fun into(onText: (String) -> Unit) {
        taking.incrementAndGet()
        try {
            typed.collect { onText(it) }
        } finally {
            taking.decrementAndGet()
        }
    }
}

val LocalPhoneText = staticCompositionLocalOf { PhoneText() }

/** While [active], hands each piece of text typed on the phone to [onText]. */
@Composable
fun PhoneTextInput(active: Boolean, onText: (String) -> Unit) {
    val phone = LocalPhoneText.current
    val latest = rememberUpdatedState(onText)
    LaunchedEffect(active, phone) {
        if (active) phone.into { latest.value(it) }
    }
}

/**
 * Request focus once the target is attached. Lazy lists compose their children a frame or two
 * after the request would otherwise fire, so retry across frames instead of failing silently.
 */
suspend fun androidx.compose.ui.focus.FocusRequester.requestWhenReady(maxFrames: Int = 30): Boolean {
    repeat(maxFrames) {
        val granted = try {
            requestFocus()
        } catch (_: IllegalStateException) {
            false
        }
        if (granted) return true
        androidx.compose.runtime.withFrameNanos { }
    }
    android.util.Log.w("Lounge", "focus request not granted after $maxFrames frames")
    return false
}

/** Focus the selected strip tile; if it is not composed, the first tile; with no strip, what an empty Stage offers. */
suspend fun HomeState.focusStrip(): Boolean =
    stripFocus().requestWhenReady(15) || stripRequester(0).requestWhenReady(15) || focusEmptyStage()

/** Focus the button of a Stage with nothing on it. In Kids mode it has none, so the way out in the top bar takes focus. */
suspend fun HomeState.focusEmptyStage(): Boolean =
    if (kids) topBar.settings.requestWhenReady() else playbillFocus.requestWhenReady(4)

/** Focus [row] at the tile it was left on or the one at [place], scrolled into view; if that takes no focus, at a tile that does. */
suspend fun HomeState.focusRow(row: Row, place: Int = rowPlace(row)): Boolean {
    val list = rowListState(row.id)
    if (list.layoutInfo.visibleItemsInfo.none { it.index == place }) list.requestScrollToItem(place)
    return rowRequester(row.id, place).requestWhenReady(8) || rowEntryRequester(row).requestWhenReady(8) || rowRequester(row.id, 0).requestWhenReady(8)
}

/**
 * Which way a d-pad press at an end of the top bar would leave it: -1 for Left off the first
 * button, 1 for Right off the last, 0 for a press that stays inside. The bar nudges instead of
 * letting focus leave sideways (DESIGN.md §5.3).
 */
internal fun topBarEdge(key: Key, focused: Any?, first: Any, last: Any): Int = when {
    key == Key.DirectionLeft && focused === first -> -1
    key == Key.DirectionRight && focused === last -> 1
    else -> 0
}

/** What Back does on the home with nothing open over it (DESIGN.md §6.4). */
enum class HomeBack {
    /** From a row or the top bar: up to the Stage, focus on the strip. */
    ToStage,
    /** From the playbill's buttons: down to the strip they belong to. */
    ToStrip,
    /** From the strip: nothing, the home is already home. */
    Stay,
}

internal fun homeBack(region: FocusRegion, playbillFocused: Boolean): HomeBack = when (region) {
    FocusRegion.Rows, FocusRegion.TopBar -> HomeBack.ToStage
    FocusRegion.Stage -> if (playbillFocused) HomeBack.ToStrip else HomeBack.Stay
}

/** What the notifications panel does when the list changes under it. */
enum class PanelChange {
    Stay,
    /** Nothing is left to show: the panel closes. */
    Close,
    /** The notification on show has gone and others remain: back to the list. */
    ToList,
}

internal fun panelAfter(open: Overlay, keys: Collection<String>): PanelChange = when {
    open != Overlay.Notifications && open !is Overlay.NotificationDetail -> PanelChange.Stay
    keys.isEmpty() -> PanelChange.Close
    open is Overlay.NotificationDetail && open.key !in keys -> PanelChange.ToList
    else -> PanelChange.Stay
}

/** Where focus goes when the rows change under a focused tile, as when it is hidden from its menu. */
sealed interface RowFocus {
    /** Still in its row, now at [index]. */
    data class Stays(val index: Int) : RowFocus

    /** Gone from a row that still has tiles: the one now at its place, or the last. */
    data class Neighbour(val index: Int) : RowFocus

    /** Its row went too: the row now in that row's place. */
    data class NextRow(val rowId: String) : RowFocus

    /** No rows are left: the Stage. */
    data object Stage : RowFocus
}

internal fun rowFocusAfter(before: List<String>, rows: List<Row>, rowId: String, tileId: String, index: Int): RowFocus {
    val row = rows.firstOrNull { it.id == rowId }
    val at = row?.tiles?.indexOfFirst { it.id == tileId } ?: -1
    return when {
        at >= 0 -> RowFocus.Stays(at)
        row != null && row.tiles.isNotEmpty() -> RowFocus.Neighbour(index.coerceIn(0, row.tiles.lastIndex))
        rows.isNotEmpty() -> RowFocus.NextRow(rows[before.indexOf(rowId).coerceIn(0, rows.lastIndex)].id)
        else -> RowFocus.Stage
    }
}
