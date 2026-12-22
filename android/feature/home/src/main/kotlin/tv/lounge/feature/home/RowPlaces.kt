package tv.lounge.feature.home

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Stable
import androidx.compose.ui.focus.FocusRequester
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import tv.lounge.core.Row

/**
 * Where each row of a screen was left: the tile that had focus, how far the row was scrolled, and
 * the requesters that put focus back. [newList] makes the scroll state of a row met for the first time.
 */
@Stable
open class RowPlaces(private val newList: () -> LazyListState = { LazyListState() }) {
    private class RowPlace(val tileId: String, val index: Int)

    /** The tile each row was left on, for the rows not left on their first; not read by composition. */
    private val rowPlaces = HashMap<String, RowPlace>()
    private val rowRequesters = HashMap<String, ArrayList<FocusRequester>>()
    private val rowListStates = HashMap<String, LazyListState>()

    /** Keeps the tile [tileId], at [index], as the place of the row [rowId]. */
    fun keepPlace(rowId: String, index: Int, tileId: String) {
        // A row left at its start is entered at its start, whatever has come to the front since.
        if (index > 0) rowPlaces[rowId] = RowPlace(tileId, index) else rowPlaces.remove(rowId)
    }

    /** Where focus enters [row]: the tile it was left on, wherever that is now, or the one in its place. */
    fun rowPlace(row: Row): Int {
        val place = rowPlaces[row.id] ?: return 0
        val at = row.tiles.indexOfFirst { it.id == place.tileId }
        return if (at >= 0) at else place.index.coerceAtMost(row.tiles.lastIndex).coerceAtLeast(0)
    }

    /** Has the row [rowId] start over at its first tile, or every row. */
    fun startRowsOver(rowId: String? = null) {
        if (rowId == null) rowPlaces.clear() else rowPlaces.remove(rowId)
        val lists = if (rowId == null) rowListStates.values else listOfNotNull(rowListStates[rowId])
        for (list in lists) list.requestScrollToItem(0)
    }

    fun rowRequester(rowId: String, index: Int): FocusRequester {
        val list = rowRequesters.getOrPut(rowId) { ArrayList() }
        while (list.size <= index) list += FocusRequester()
        return list[index]
    }

    /** Each row keeps its own scroll position, so a row re-entered is where it was left. */
    fun rowListState(rowId: String): LazyListState = rowListStates.getOrPut(rowId, newList)

    /** The tile focus enters [row] at, or its leftmost whole tile while that one is out of view. */
    fun rowEntryRequester(row: Row): FocusRequester {
        val list = rowListState(row.id)
        val place = rowPlace(row)
        if (list.layoutInfo.visibleItemsInfo.any { it.index == place }) return rowRequester(row.id, place)
        return rowRequester(row.id, list.firstVisibleItemIndex + if (list.firstVisibleItemScrollOffset > 8) 1 else 0)
    }

    /**
     * Enters [row] for an arrow key, and says whether a tile took focus at once. One scrolled out
     * of view has to be brought back first, which goes on in [scope].
     */
    fun enterRow(row: Row, scope: CoroutineScope): Boolean {
        val entered = runCatching { rowEntryRequester(row).requestFocus() }.getOrDefault(false)
        if (!entered) scope.launch { focusRow(row) }
        return entered
    }

    /** Focus [row] at the tile it was left on or the one at [place], scrolled into view; if that takes no focus, at a tile that does. */
    suspend fun focusRow(row: Row, place: Int = rowPlace(row)): Boolean {
        val list = rowListState(row.id)
        if (list.layoutInfo.visibleItemsInfo.none { it.index == place }) list.requestScrollToItem(place)
        return rowRequester(row.id, place).requestWhenReady(8) || rowEntryRequester(row).requestWhenReady(8) || rowRequester(row.id, 0).requestWhenReady(8)
    }
}
