package tv.lounge.feature.home

import org.junit.Assert.assertEquals
import org.junit.Test

class RowsAheadTest {
    private fun near(first: Int, last: Int, total: Int) = rowsToBuild(first, last, total, RowsAhead.NEAR_BELOW, RowsAhead.NEAR_ABOVE)

    @Test fun everyRowIsAskedForNearestFirstTurnAndTurnAbout() {
        assertEquals(listOf(5, 2, 6, 1, 7, 0, 8, 9), rowsToBuild(3, 4, 10))
    }

    @Test fun atTheTopEveryRowBelowIsAskedFor() {
        assertEquals(listOf(3, 4, 5, 6, 7, 8, 9), rowsToBuild(0, 2, 10))
    }

    @Test fun nearOnlyTwoBelowAndOneAbove() {
        assertEquals(listOf(5, 2, 6), near(3, 4, 10))
    }

    @Test fun nearAtTheTopAsksForTheTwoBelow() {
        assertEquals(listOf(3, 4), near(0, 2, 10))
    }

    @Test fun nearAtTheFootAsksForTheOneAbove() {
        assertEquals(listOf(6), near(7, 9, 10))
    }

    @Test fun nearStopsAtTheEndOfAShortHome() {
        assertEquals(listOf(2), near(0, 1, 3))
        assertEquals(emptyList<Int>(), near(0, 2, 3))
    }

    @Test fun nothingIsAskedForWhenEveryRowShows() {
        assertEquals(emptyList<Int>(), rowsToBuild(0, 4, 5))
    }
}

/** What the row builder asks for, driven by a list that keeps each request until it is finished. */
class RowsAheadPlanTest {
    private val asked = mutableListOf<Int>()
    private val cancelled = mutableListOf<Int>()
    private val pending = ArrayDeque<Pair<Int, (Int) -> Unit>>()
    private val builder = RowBuilder { index, done ->
        asked += index
        val request = index to done
        pending += request
        val cancel: () -> Unit = {
            cancelled += index
            pending.remove(request)
        }
        cancel
    }

    private var rows = (0 until 10).map { "row$it" }
    private var everyRow = true
    private var clock = 0L
    private val plan = RowsAheadPlan({ rows }, { everyRow }, { clock })

    private fun show(first: Int, last: Int) = plan.shown(first, last, rows.size, builder)

    /** Finishes every request, each one then asking for the next. */
    private fun finish() {
        while (true) {
            val (index, done) = pending.removeFirstOrNull() ?: return
            done(index)
        }
    }

    @Test fun everyRowIsAskedForOneAtATimeNearestFirstAsBefore() {
        show(3, 4)
        assertEquals(listOf(5), asked)
        finish()
        assertEquals(listOf(5, 2, 6, 1, 7, 0, 8, 9), asked)
        // Moving on asks for nothing more while the rows stay the same.
        show(5, 6)
        show(0, 1)
        assertEquals(listOf(5, 2, 6, 1, 7, 0, 8, 9), asked)
    }

    @Test fun aRequestLeftLyingIsAskedForAgain() {
        show(3, 4)
        plan.keepBuilding(builder)
        assertEquals(listOf(5), asked)
        clock += RowsAhead.STALLED_MS
        plan.keepBuilding(builder)
        assertEquals(listOf(5, 5), asked)
    }

    @Test fun nearOnlyFollowsTheVisibleRowsAndAsksForNoRowTwice() {
        everyRow = false
        show(0, 2)
        finish()
        assertEquals(listOf(3, 4), asked)
        show(2, 4)
        finish()
        assertEquals(listOf(3, 4, 5, 1, 6), asked)
        show(0, 2)
        finish()
        assertEquals(listOf(3, 4, 5, 1, 6), asked)
    }

    @Test fun nearOnlyLetsGoOfARowNoLongerNear() {
        everyRow = false
        show(0, 2)
        assertEquals(listOf(3), asked)
        show(6, 8)
        assertEquals(listOf(3), cancelled)
        finish()
        assertEquals(listOf(3, 9, 5), asked)
    }

    @Test fun aRowStillNearKeepsBuilding() {
        everyRow = false
        show(0, 2)
        show(0, 1)
        assertEquals(emptyList<Int>(), cancelled)
        finish()
        assertEquals(listOf(3, 2), asked)
    }

    @Test fun aChangeInTheRowsStartsOver() {
        everyRow = false
        show(0, 2)
        finish()
        rows = rows + "row10"
        show(0, 2)
        finish()
        assertEquals(listOf(3, 4, 3, 4), asked)
    }

    @Test fun turningLiteModeOnOrOffStartsOver() {
        show(3, 4)
        finish()
        everyRow = false
        show(3, 4)
        finish()
        assertEquals(listOf(5, 2, 6, 1, 7, 0, 8, 9, 5, 2, 6), asked)
    }
}
