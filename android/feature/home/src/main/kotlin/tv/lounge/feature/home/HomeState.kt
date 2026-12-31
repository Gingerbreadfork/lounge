package tv.lounge.feature.home

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.geometry.Rect
import tv.lounge.core.Row
import tv.lounge.core.Tile
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.search.search
import tv.lounge.feature.home.settings.SettingsSection
import tv.lounge.feature.home.sheets.SheetMemory

/** Which overlay, if any, is open. Overlays answer one question each (DESIGN.md §2). */
sealed interface Overlay {
    data object None : Overlay
    /** A tile's menu; [under] is the overlay it opened over, which stays open beneath it. */
    data class TileMenu(val tile: Tile, val rowId: String, val anchor: Rect, val returnFocus: FocusRequester, val under: Overlay = None) : Overlay
    /**
     * The listening panel; [under] is the screen it opened over, which stays open beneath it.
     * With [ask], what is heard goes to Ask AI and the panel carries on into its answer.
     * [heard] is a question already taken: by the TV's own listening screen, or [typed] in search.
     * [asking] tells one question from a phone from the same words sent again.
     */
    data class Voice(
        val under: Overlay = None,
        val returnFocus: FocusRequester,
        val ask: Boolean = false,
        val heard: String? = null,
        val typed: Boolean = false,
        val asking: Int = 0,
    ) : Overlay
    /** Ask AI in Settings: whether it is on, which model answers and what it may do. */
    data object AskAi : Overlay
    data object QuickSettings : Overlay
    /** One page of Settings, opened from its list. */
    data class SettingsPage(val section: SettingsSection) : Overlay
    /** The list that chooses what opens when the TV starts. */
    data object StartWith : Overlay
    /** The remote buttons given a new job, and the way to give one. */
    data object RemoteButtons : Overlay
    /** What one remote button opens. */
    data class RemoteButtonJob(val button: tv.lounge.platform.RemoteKey) : Overlay
    data object HomeRole : Overlay
    /** The languages Lounge is written in, to choose one over the TV's own. */
    data object Language : Overlay
    data object Search : Overlay
    /** Every app, A to Z, with an alphabet to jump by. */
    data object AllApps : Overlay
    data object NowPlaying : Overlay
    /** What apps on the TV have posted, newest first. */
    data object Notifications : Overlay
    /** One notification in full, with what can be done with it. */
    data class NotificationDetail(val key: String) : Overlay
    /** Whether notifications show, and the apps left out of them. */
    data object NotificationSettings : Overlay
    data object Channels : Overlay
    /** The row editor: which rows show and in what order, and what is hidden. */
    data object Rows : Overlay
    /** The groups of apps the person made. With [app], OK puts that app in a group or takes it out. */
    data class AppGroups(val app: Tile? = null) : Overlay
    /** The name an app goes by on Lounge, to change or give back. */
    data class AppName(val app: Tile) : Overlay
    /** One group of apps: its name, what is in it, and the way to delete it. */
    data class GroupEdit(val groupId: String) : Overlay
    data object Guide : Overlay
    data object Plugins : Overlay
    data class PluginDetail(val id: String) : Overlay
    /** A sheet a plugin describes: a room, a thermostat, a list to choose from. */
    data class PluginSheet(val plugin: String, val id: String) : Overlay
    /** A plugin's still picture, full screen and renewed about once a second. */
    data class Live(val plugin: String, val title: String, val url: String) : Overlay
    data object Companion : Overlay
    data object Updates : Overlay
    data object PowerSetup : Overlay
    data object TvControls : Overlay
    data object Ambient : Overlay
    /** Lite mode and the things it leaves out, each of which may be kept. */
    data object Lite : Overlay
    /** The themes the person has made. */
    data object OwnThemes : Overlay
    /** One of the person's themes, by its id: its colours, its name and the row that deletes it. */
    data class OwnTheme(val id: String) : Overlay
    /** Lounge's sounds: on or off, how loud, and which of them play. */
    data object Sounds : Overlay
    /** The screensaver drawn in-app, until any key. */
    data object AmbientPreview : Overlay
    data object Onboarding : Overlay
    /** What Lounge is, where its code lives and who made it. */
    data object About : Overlay
    /** Puts back what Lounge changed on the TV, then uninstalls it. */
    data object Remove : Overlay
    /** The ways to give to Lounge's maker. */
    data object Donate : Overlay
    /** What the version on this TV brought, or with [version] what that release did. */
    data class WhatsNew(val version: String? = null) : Overlay
    /** Kids mode in Settings: its apps, its code and the way to start it. */
    data object Kids : Overlay
    /** The apps children may open, each a row to allow or not. [fromStart] when the Start row opened it, for want of an app. */
    data class KidsApps(val fromStart: Boolean = false) : Overlay
    /**
     * The panel that takes four arrow presses: to leave Kids mode, or with [setting] to choose its
     * code. [fromStart] when the Start row opened it, for want of a code, and [saved] once one was chosen.
     */
    data class KidsCode(val setting: Boolean = false, val fromStart: Boolean = false, val saved: Boolean = false) : Overlay
}

/**
 * The controls pressed whose new state has not come back yet. Each sits half lit until its
 * tile says something different or [SETTLES_MS] passes.
 */
@Stable
class PendingPresses {
    private class Was(val on: Boolean?, val subtitle: String?, val at: Long)

    // One state for each tile, so a press redraws that tile's glyph and no other.
    private val pressed = HashMap<String, MutableState<Was?>>()

    private fun of(id: String): MutableState<Was?> = pressed.getOrPut(id) { mutableStateOf(null) }

    /** Whether [tile] still says what it said when it was pressed. */
    fun waiting(tile: Tile): Boolean = of(tile.id).value?.let { it.on == tile.on && it.subtitle == tile.subtitle } == true

    fun pressed(tile: Tile, now: Long = System.currentTimeMillis()) {
        if (tile.on != null) of(tile.id).value = Was(tile.on, tile.subtitle, now)
    }

    /** A press that failed changes nothing, so its tile stops waiting at once. */
    fun forget(id: String) {
        pressed[id]?.value = null
    }

    /** Drops every press that has waited long enough. */
    fun expire(now: Long = System.currentTimeMillis()) {
        for (state in pressed.values) {
            if (state.value?.let { now - it.at >= SETTLES_MS } == true) state.value = null
        }
    }

    companion object {
        const val SETTLES_MS = 4_000L
    }
}

val LocalPendingPresses = staticCompositionLocalOf { PendingPresses() }

/** Where focus lives on the home screen. The Stage is expanded only while focus is in it. */
enum class FocusRegion { TopBar, Stage, Rows }

/** One requester per top-bar button, so an overlay can hand focus back to the button that opened it. */
@Stable
class TopBarFocus(val covered: () -> Boolean = { false }) {
    val search = FocusRequester()
    val voice = FocusRequester()
    val guide = FocusRequester()
    val tvControls = FocusRequester()
    val nowPlaying = FocusRequester()
    val notifications = FocusRequester()
    val offline = FocusRequester()
    val sound = FocusRequester()
    val settings = FocusRequester()
    /** The button that last had focus; not read by composition. */
    var last: FocusRequester = search
        private set

    /** Notes that [button] has focus, unless the home is covered, as in [HomeState.covered]. */
    fun took(button: FocusRequester) {
        if (!covered()) last = button
    }

    /** How far the button at an end of the bar is nudged, in px, read while drawing. */
    val nudge = Animatable(0f)
}

/** A Home press this soon after Lounge came to the front is taken for what brought it there. */
internal const val HOME_BRINGS_BACK_MS = 1_500L

/** Home within this long of the last key pressed in Lounge keeps the place; later it starts over. */
internal const val HOME_KEEPS_PLACE_MS = 10 * 60_000L

/**
 * What the home is doing: where focus is, what is open over it, and the places of its rows. Each
 * row keeps a couple of tiles composed past each edge, so Left and Right never compose in the frame.
 */
@OptIn(ExperimentalFoundationApi::class)
@Stable
class HomeState(tierA: Boolean = true) : RowPlaces({ LazyListState(LazyLayoutCacheWindow(ahead = if (tierA) 820.dp else 420.dp, behind = 420.dp), 0, 0) }) {
    var region by mutableStateOf(FocusRegion.Stage)
    /** The Stage's selection: the strip tile's id, with its last known index for when the id is gone. */
    var stageTileId by mutableStateOf<String?>(null)
    var stageIndex by mutableIntStateOf(0)
    /**
     * Whether the viewer has moved along the strip since the Stage last opened on its first tile.
     * Until then the first tile leads, even one that arrives after the home appears.
     */
    var stageChosen by mutableStateOf(false)
    var focusedRowId by mutableStateOf<String?>(null)
    var focusedTileIndex by mutableIntStateOf(-1)
    /** The focused row tile's id; not read by composition. */
    var focusedTileId: String? = null

    /** Notes that the tile [tileId], at [index] in the row [rowId], has focus, unless the home is [covered]. */
    fun tileFocused(rowId: String, index: Int, tileId: String) {
        if (covered) return
        focusedRowId = rowId
        focusedTileIndex = index
        focusedTileId = tileId
        keepPlace(rowId, index, tileId)
    }

    /** Notes that the strip's tile [tileId], at [index], has focus, unless the home is [covered]. */
    fun stripFocused(index: Int, tileId: String) {
        if (covered) return
        stageTileId = tileId
        stageIndex = index
        focusedRowId = null
    }

    private var shown by mutableStateOf<Overlay>(Overlay.None)

    /** Whether Kids mode is on, as the home last showed it. Not read by composition. */
    var kids = false

    /** Whether Kids mode is resting, its time up, as the home last showed it. Not read by composition. */
    var kidsResting = false

    /** When a code reported forgotten ends Kids mode, while that wait is under way. */
    var kidsEndsAt by mutableStateOf<Long?>(null)

    /**
     * What is open over the home. In Kids mode only what a child may see opens: anything that
     * leads to Settings asks for the code instead, and the rest is not opened at all.
     */
    var overlay: Overlay
        get() = shown
        set(next) {
            val to = when {
                kidsResting -> next.inKidsRest()
                kids -> next.inKidsMode()
                else -> next
            }
            if (to == null) return
            if (shown == Overlay.None && to != Overlay.None) leftFrom = currentFocus()
            shown = to
        }

    /**
     * Whether something is open over the home. Focus that comes to the home then counts for nothing:
     * Android can hand it over for a moment as one sheet replaces another.
     */
    val covered: Boolean get() = overlay != Overlay.None

    /** Notes that focus has come to [part] of the home, unless it is [covered]. */
    fun focusCame(part: FocusRegion) {
        if (!covered) region = part
    }

    /** What had focus on the home as something last opened over it. */
    private var leftFrom: FocusRequester? = null

    /**
     * Where [opener] is now. The home can change under what is open over it, so the tile focus left
     * from is looked for by its id, and any other opener is where it was.
     */
    fun whereNow(opener: FocusRequester): FocusRequester =
        if (opener === leftFrom && opener !== playbillFocus) currentFocus() ?: opener else opener

    /** Where [opener] is now, with its row scrolled to it, so it can take focus. */
    suspend fun bringBack(opener: FocusRequester): FocusRequester =
        whereNow(opener).also { if (it === currentFocus()) showFocusedTile() }

    /** Follows the row tile focus left from as [rows] take the place of rows that stood in the order [before]. */
    fun followTile(before: List<String>, rows: List<Row>) {
        if (region != FocusRegion.Rows) return
        val rowId = focusedRowId ?: return
        val tileId = focusedTileId ?: return
        when (val next = rowFocusAfter(before, rows, rowId, tileId, focusedTileIndex)) {
            is RowFocus.Stays -> focusedTileIndex = next.index
            is RowFocus.Neighbour -> {
                focusedTileIndex = next.index
                focusedTileId = rows.first { it.id == rowId }.tiles[next.index].id
            }
            is RowFocus.NextRow -> {
                val row = rows.first { it.id == next.rowId }
                focusedRowId = row.id
                focusedTileIndex = rowPlace(row)
                focusedTileId = row.tiles.getOrNull(focusedTileIndex)?.id
            }
            RowFocus.Stage -> Unit
        }
    }

    /** Scrolls the focused row to its focused tile where that has moved out of view, so it can take focus. */
    private suspend fun showFocusedTile() {
        val list = rowListState(focusedRowId?.takeIf { region == FocusRegion.Rows } ?: return)
        val at = focusedTileIndex.coerceAtLeast(0)
        if (list.layoutInfo.visibleItemsInfo.none { it.index == at }) list.scrollToItem(at)
    }
    var idle by mutableStateOf(false)
    var lastInputAt by mutableStateOf(System.currentTimeMillis())
    /** When a key was last pressed in Lounge, Home among them; not read by composition. */
    var lastKeyAt: Long = System.currentTimeMillis()

    /** When a question or a search from the phone was opened with another app in front, or 0 once it has been seen. */
    var behindAt = 0L

    /** When Lounge last came to the front. */
    private var frontAt = 0L

    /** Notes a question or a search opened from the phone, [inFront] or behind another app. */
    fun openedFromPhone(inFront: Boolean, now: Long = System.currentTimeMillis()) {
        behindAt = if (inFront) 0L else now
    }

    /** Lounge is in front again, which counts as input. What the phone opened behind has been seen if Lounge was in front before. */
    fun backInFront(now: Long = System.currentTimeMillis()) {
        if (behindAt != 0L && frontAt >= behindAt && now - frontAt >= HOME_BRINGS_BACK_MS) behindAt = 0L
        frontAt = now
        touched()
    }

    /**
     * Whether a Home press comes to see what the phone opened behind another app, which it then
     * leaves open. It does while Lounge has not been in front since or has only just come there,
     * since one press can be heard twice. Notes the press.
     */
    fun homeComesToSee(now: Long = System.currentTimeMillis()): Boolean {
        val opened = behindAt
        val open = overlay is Overlay.Voice || overlay == Overlay.Search
        val waiting = opened != 0L && open && now - opened < HOME_KEEPS_PLACE_MS && (frontAt < opened || now - frontAt < HOME_BRINGS_BACK_MS)
        if (waiting) lastKeyAt = now else behindAt = 0L
        return waiting
    }

    /** Notes a Home press, and says whether Lounge was in use lately enough for its place to be kept. */
    fun homeKeepsPlace(now: Long = System.currentTimeMillis()): Boolean = (now - lastKeyAt <= HOME_KEEPS_PLACE_MS).also { lastKeyAt = now }

    val playbillFocus = FocusRequester()
    val topBar = TopBarFocus { covered }
    val topBarFocus: FocusRequester get() = topBar.search
    var playbillFocused by mutableStateOf(false)
    /** The controls pressed and not yet heard back from. */
    val pending = PendingPresses()
    /** A query the companion asked us to search for, until the search screen takes it. */
    var pendingSearch by mutableStateOf<String?>(null)
    /** Whether [pendingSearch] was spoken, so search opens on its results and not the keyboard. */
    var pendingSpoken by mutableStateOf(false)
    /** How many questions a phone has asked, so each opens a panel of its own. */
    var phoneAsks = 0
    /** Whether Ask AI is on and has a model to ask, so the top bar's Speak asks it. */
    var askReady by mutableStateOf(false)
    /** Whether the plugin that answers is a service of its own, asked with words alone. */
    var askAlone by mutableStateOf(false)
    /** Whether what the TV's own listening screen hears next goes to Ask AI; not read by composition. */
    var askHearsNext = false

    /** What had focus on the home when the open overlay was opened over it. */
    var opener: FocusRequester? = null
    /** The sheets under the open one, so Back returns to the sheet that opened it. */
    val sheetTrail = ArrayList<Overlay>()

    /** Whether the setup steps are up, with or without a sheet they opened over them. The trail changes only with [overlay]. */
    val inSetup: Boolean get() = overlay == Overlay.Onboarding || Overlay.Onboarding in sheetTrail

    /** The sheet Back last left, so the sheet under it can focus the row that opened it. */
    var sheetLeft: Overlay? = null

    /** The row focus was last on in each plugin sheet, for coming back to it; not read by composition. */
    val pluginSheetRows = HashMap<Overlay.PluginSheet, String>()

    /** What the sheets last read, for them to open on. */
    internal val sheetMemory = SheetMemory()

    /** The place in the list of the notification last opened, for when it is gone on the way back; not read by composition. */
    var notificationIndex = 0

    /** Whether the setup steps on show were opened from Settings, and so end back there; not read by composition. */
    var setupFromSettings = false

    /** The requester for whatever has focus on the home now. */
    fun currentFocus(): FocusRequester? = when (region) {
        FocusRegion.TopBar -> topBar.last
        FocusRegion.Stage -> if (playbillFocused) playbillFocus else stripFocus()
        FocusRegion.Rows -> focusedRowId?.let { rowRequester(it, focusedTileIndex.coerceAtLeast(0)) }
    }

    private val stripRequesters = ArrayList<FocusRequester>()

    /** Stable requester for strip tile [index]; instances never change, so they stay attached. */
    fun stripRequester(index: Int): FocusRequester {
        while (stripRequesters.size <= index) stripRequesters += FocusRequester()
        return stripRequesters[index]
    }

    /** Entering the Stage lands on the selected strip tile, not the first one. */
    fun stripFocus(): FocusRequester = stripRequester(stageIndex)

    val stageExpanded: Boolean get() = region != FocusRegion.Rows

    /**
     * The Stage's animated height, published by the Stage slot so the rows can follow it in draw.
     * Held as state, so the rows take up the new one when the Stage is shown again.
     */
    var stageHeight by mutableStateOf<State<Dp>?>(null)

    /** How far the lowered Stage has shut, 0 open and 1 gone, for the rows and the Stage to follow in draw. Held as state like [stageHeight]. */
    var bandRise by mutableStateOf<State<Float>?>(null)

    /**
     * How far the rows' layer sits below its place while the Stage is shown, in px: the Stage's
     * height less its band of [collapsedPx] and less what of the band has shut. Read while drawing.
     */
    fun rowsOffset(density: Density, collapsedPx: Float): Float =
        (stageHeight?.value?.let { with(density) { it.toPx() } } ?: 0f) - collapsedPx * (1f + (bandRise?.value ?: 0f))

    fun touched() {
        lastInputAt = System.currentTimeMillis()
        idle = false
    }
}

/** This overlay as Kids mode opens it: itself, the code panel in place of Settings, or null for not at all. */
internal fun Overlay.inKidsMode(): Overlay? = when (this) {
    Overlay.None, Overlay.Search, Overlay.NowPlaying, is Overlay.KidsCode -> this
    is Overlay.Voice -> takeIf { !ask }
    Overlay.QuickSettings, is Overlay.SettingsPage -> Overlay.KidsCode()
    else -> null
}

/** This overlay as Kids mode opens it while resting: only the code panel, which every way to Settings leads to. */
internal fun Overlay.inKidsRest(): Overlay? = when (this) {
    Overlay.None, is Overlay.KidsCode -> this
    Overlay.QuickSettings, is Overlay.SettingsPage -> Overlay.KidsCode()
    else -> null
}
