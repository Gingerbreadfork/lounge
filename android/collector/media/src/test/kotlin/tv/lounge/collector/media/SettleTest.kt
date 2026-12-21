package tv.lounge.collector.media

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.flow.transform
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

/** What reaches the core from a run of session changes. */
class SettleTest {
    /** Each value with the virtual time it was passed on. */
    private fun <T> TestScope.timed(values: Flow<T>): Flow<Pair<T, Long>> =
        values.transform { emit(it to currentTime) }

    @Test
    fun aBurstBecomesItsLastValue() = runTest {
        val out = timed(flow { (1..5).forEach { emit(it); delay(50) } }.settle(500)).toList()
        assertEquals(listOf(5 to 500L), out)
    }

    @Test
    fun aSteadyStreamStillComesThrough() = runTest {
        val out = timed(flow { (1..30).forEach { emit(it); delay(100) } }.settle(500)).toList()
        assertEquals(listOf(5 to 500L, 10 to 1000L, 15 to 1500L, 20 to 2000L, 25 to 2500L, 30 to 3000L), out)
    }

    @Test
    fun aLoneChangeIsPassedOn() = runTest {
        val out = timed(flow { emit(1); delay(2000); emit(2) }.settle(500)).toList()
        assertEquals(listOf(1 to 500L, 2 to 2500L), out)
    }
}
