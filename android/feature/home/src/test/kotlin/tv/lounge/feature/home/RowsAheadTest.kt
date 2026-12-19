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
