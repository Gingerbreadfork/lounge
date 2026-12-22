package tv.lounge.feature.home

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.type
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import tv.lounge.core.HomeSnapshot
import tv.lounge.design.ToastController

/**
 * Something just done from a tile's menu that Back takes back for as long as its toast shows
 * (DESIGN.md §7.4). No focus moves to the toast, so the person can carry on as if it were not there.
 */
internal class UndoOffer(private val toasts: ToastController) {
    /** [over] is what was open when the offer was made, and [version] the toast that makes it. */
    private class Offer(val version: Int, val over: Overlay, val undo: () -> Unit)

    private var offer: Offer? = null

    /** Whether the Back now held down is taking the offer up. */
    private var taking = false

    /** Says [text] and lets Back run [undo] while it shows and nothing opens over [over]. */
    fun make(text: String, over: Overlay, undo: () -> Unit) {
        toasts.show(text, atLeastMs = SHOWN_MS)
        offer = Offer(toasts.version, over, undo)
    }

    /** Ends the offer, its toast with it, once something else is [open] and Back is for that. */
    fun opened(open: Overlay) {
        val made = offer ?: return
        if (open == made.over || (open is Overlay.TileMenu && open.under == made.over)) return
        offer = null
        toasts.clear(made.version)
    }

    /** Whether [e] is a Back that takes up the offer, and so is for nothing else. [open] is what is open now. */
    fun onKey(e: KeyEvent, open: Overlay): Boolean {
        if (!e.isBack()) return false
        if (e.type == KeyEventType.KeyDown && e.nativeKeyEvent.repeatCount == 0) taking = standing(open) != null
        if (!taking) return false
        if (e.type == KeyEventType.KeyUp) {
            taking = false
            val made = offer
            offer = null
            if (made != null) {
                toasts.clear(made.version)
                made.undo()
            }
        }
        return true
    }

    private fun standing(open: Overlay): Offer? = offer?.takeIf { it.over == open && toasts.current != null && toasts.version == it.version }

    private companion object {
        /** Long enough to read the toast, see what went and reach for Back. */
        const val SHOWN_MS = 8_000L
    }
}

/** How long the home is given to show again what Back brought back. */
private const val BACK_WITHIN_MS = 2_000L

/** How many frames focus is asked for again before it is left where it is. */
private const val FRAMES_TO_SETTLE = 10

/**
 * Puts focus on the tile [tileId] of the row [rowId], or on that row, once [home] shows it again.
 * Focus the person has moved in the meantime stays where they put it. [rows] is the list the rows are in.
 */
internal suspend fun HomeState.focusShownAgain(tileId: String?, rowId: String, rows: LazyListState, home: () -> HomeSnapshot) {
    fun place() = listOf(region, playbillFocused, stageTileId, focusedRowId, focusedTileId)
    val left = place()
    val onStage = rowId == "stage"
    withTimeoutOrNull(BACK_WITHIN_MS) {
        snapshotFlow(home).first { now ->
            val tiles = if (onStage) now.stage.strip else now.rows.firstOrNull { it.id == rowId }?.tiles
            tiles != null && (tileId == null || tiles.any { it.id == tileId })
        }
    } ?: return
    if (overlay != Overlay.None || place() != left) return
    if (onStage) stageChosen = true
    // Until the row is drawn again the places in it still belong to the tiles from before.
    repeat(FRAMES_TO_SETTLE) {
        if (onStage) {
            stripRequester(home().stage.strip.indexOfFirst { it.id == tileId }.coerceAtLeast(0)).requestWhenReady(1)
            if (stageTileId == tileId) return
        } else {
            val at = home().rows.indexOfFirst { it.id == rowId }
            val row = home().rows.getOrNull(at) ?: return
            if (rows.layoutInfo.visibleItemsInfo.none { it.key == rowId }) rows.scrollToItem(at)
            if (tileId == null) focusRow(row) else focusRow(row, row.tiles.indexOfFirst { it.id == tileId }.coerceAtLeast(0))
            if (focusedRowId == rowId && (tileId == null || focusedTileId == tileId)) return
        }
        withFrameNanos { }
    }
}
