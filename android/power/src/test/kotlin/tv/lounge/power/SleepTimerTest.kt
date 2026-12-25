package tv.lounge.power

import android.app.AlarmManager
import android.content.Context
import android.content.Intent
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

/** The sleep timer keeps its time, turns everything off once when it runs out, and can be taken back. */
@RunWith(RobolectricTestRunner::class)
class SleepTimerTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private var now = 1_000_000L
    /** Time since the TV started, which setting the clock does not move. */
    private var up = 50_000L
    private var turnedOff = 0
    private var screenOn = true
    private var goesOff = true
    private fun timer() = SleepTimer(context, clock = { now }, elapsed = { up }, screenOn = { screenOn }) {
        turnedOff++
        if (goesOff) screenOn = false
        goesOff
    }

    private fun pass(ms: Long) {
        now += ms
        up += ms
    }

    private fun clockSet(by: Long) {
        now += by
        context.sendBroadcast(Intent(Intent.ACTION_TIME_CHANGED))
        shadowOf(android.os.Looper.getMainLooper()).idle()
    }
    private fun alarms() = shadowOf(context.getSystemService(AlarmManager::class.java)).scheduledAlarms.size

    @Test
    fun aTimerOutlivesTheProcessAndTurnsEverythingOffOnce() = runBlocking {
        timer().set(30)
        assertEquals(1, alarms())
        // A new process picks the time up again.
        val later = timer()
        later.restore()
        assertEquals(now + 30 * 60_000L, later.endsAt.value)
        later.fireIfDue()
        assertEquals(0, turnedOff)
        pass(30 * 60_000L)
        later.fireIfDue()
        later.fireIfDue()
        assertEquals(1, turnedOff)
        assertNull(later.endsAt.value)
        assertEquals(0, alarms())
    }

    @Test
    fun aCancelledTimerDoesNothing() = runBlocking {
        val timer = timer()
        timer.set(15)
        timer.cancel()
        assertNull(timer.endsAt.value)
        assertEquals(0, alarms())
        pass(60 * 60_000L)
        timer.fireIfDue()
        assertEquals(0, turnedOff)
    }

    @Test
    fun aTimerThatRanOutWhileTheTvWasOffTurnsNothingOff() = runBlocking {
        timer().set(30)
        pass(3 * 60 * 60_000L)
        val later = timer()
        later.restore()
        assertNull(later.endsAt.value)
        assertEquals(0, alarms())
        later.fireIfDue()
        assertEquals(0, turnedOff)
        // A late alarm for a time long past is dropped the same way.
        val alarmed = timer()
        alarmed.set(15)
        pass(60 * 60_000L)
        alarmed.fireIfDue()
        assertEquals(0, turnedOff)
        assertNull(alarmed.endsAt.value)
    }

    @Test
    fun turningTheScreenOffEndsTheTimer() = runBlocking {
        val timer = timer()
        timer.set(30)
        context.sendBroadcast(Intent(Intent.ACTION_SCREEN_OFF))
        shadowOf(android.os.Looper.getMainLooper()).idle()
        assertNull(timer.endsAt.value)
        assertEquals(0, alarms())
        // One that runs out with the screen already off has nothing to turn off.
        timer.set(15)
        screenOn = false
        pass(15 * 60_000L)
        timer.fireIfDue()
        assertEquals(0, turnedOff)
    }

    private fun until(what: () -> Boolean) = runBlocking { withTimeout(5_000) { while (!what()) delay(10) } }

    @Test
    fun theLastMinuteIsToldOfOnceItComes() {
        assertEquals(now + 14 * 60_000L, lastMinuteFrom(now, now + 15 * 60_000L))
        assertEquals(now + 60_000L, lastMinuteFrom(now, now + 2 * 60_000L))
        assertNull(lastMinuteFrom(now, now + 60_000L))
        val timer = timer()
        timer.set(15)
        assertFalse(timer.lastMinute.value)
        // A process that starts within the last minute says so at once.
        pass(14 * 60_000L + 20_000L)
        val later = timer()
        later.restore()
        until { later.lastMinute.value }
        // Fifteen minutes more, and there is nothing to say again.
        later.set(15)
        assertFalse(later.lastMinute.value)
        assertEquals(now + 15 * 60_000L, later.endsAt.value)
        // One set for a minute is not told of the moment it is set.
        later.set(1)
        Thread.sleep(100)
        assertFalse(later.lastMinute.value)
        later.cancel()
    }

    @Test
    fun aTvThatStaysOnIsRememberedUntilTheTimerIsUsedAgain() = runBlocking {
        goesOff = false
        val timer = timer()
        timer.set(15)
        pass(15 * 60_000L)
        timer.fireIfDue()
        assertTrue(timer.failed.value)
        val later = timer()
        later.restore()
        assertTrue(later.failed.value)
        later.set(15)
        assertFalse(later.failed.value)
        assertFalse(timer().also { it.restore() }.failed.value)
        // One that does turn the TV off leaves nothing behind.
        goesOff = true
        pass(15 * 60_000L)
        later.fireIfDue()
        assertFalse(later.failed.value)
        // A command that throws, as when Power Setup has lost its connection, counts as well.
        screenOn = true
        val lost = SleepTimer(context, clock = { now }, elapsed = { up }, screenOn = { screenOn }) { error("not connected") }
        lost.set(15)
        pass(15 * 60_000L)
        lost.fireIfDue()
        assertTrue(lost.failed.value)
        lost.cancel()
        assertFalse(lost.failed.value)
    }

    @Test
    fun aClockSetForwardLeavesTheTimerItsTime() = runBlocking {
        val timer = timer()
        timer.set(30)
        pass(10 * 60_000L)
        // The TV learns the real time, hours on from what it had.
        clockSet(3 * 60 * 60_000L)
        assertEquals(now + 20 * 60_000L, timer.endsAt.value)
        assertEquals(1, alarms())
        // The alarm set by the old clock comes at once and ends nothing.
        timer.fireIfDue()
        assertEquals(0, turnedOff)
        assertEquals(now + 20 * 60_000L, timer.endsAt.value)
        // A process that starts after it finds the time as the clock now tells it.
        assertEquals(now + 20 * 60_000L, timer().also { it.restore() }.endsAt.value)
        pass(20 * 60_000L)
        timer.fireIfDue()
        assertEquals(1, turnedOff)
        assertFalse(timer.failed.value)
    }

    @Test
    fun aClockSetBackDoesNotKeepTheTvOnLonger() = runBlocking {
        val timer = timer()
        timer.set(30)
        clockSet(-3 * 60 * 60_000L)
        assertEquals(now + 30 * 60_000L, timer.endsAt.value)
        pass(30 * 60_000L)
        timer.fireIfDue()
        assertEquals(1, turnedOff)
    }

    @Test
    fun anAlarmThatComesEarlyAfterTheClockMovedSetsItselfAgain() = runBlocking {
        val timer = timer()
        timer.set(30)
        // The clock moves on and the alarm comes before anything says so.
        now += 3 * 60 * 60_000L
        timer.fireIfDue()
        assertEquals(0, turnedOff)
        assertEquals(now + 30 * 60_000L, timer.endsAt.value)
        assertEquals(1, alarms())
        timer.cancel()
    }

    @Test
    fun theWaitInTheProcessEndsOnTimeThoughTheClockWasSetBack() {
        val timer = timer()
        timer.setIn(300L)
        now -= 3 * 60 * 60_000L
        until { turnedOff == 1 }
    }

    /** A timer as an earlier process left it on disk, ending at [at]. */
    private fun leftOnDisk(at: Long) {
        context.getSharedPreferences("sleep_timer", Context.MODE_PRIVATE).edit().putLong("ends_at", at).commit()
    }

    @Test
    fun aTimerPickedUpBeforeTheTvKnowsTheTimeStillEndsWhenItWasSetTo() = runBlocking {
        for (behind in listOf(100L * 24 * 60 * 60_000L, 2 * 60 * 60_000L, -20 * 60_000L)) {
            turnedOff = 0
            screenOn = true
            // Two hours were set and eleven minutes had gone when the power failed.
            val ends = now + 109 * 60_000L
            leftOnDisk(ends)
            // The TV starts with its clock wrong and learns the time half a minute later.
            up = 20_000L
            now -= behind
            val timer = timer()
            timer.restore()
            pass(30_000L)
            clockSet(behind)
            assertEquals("$behind behind", ends, timer.endsAt.value)
            assertEquals(ends, timer().also { it.restore() }.endsAt.value)
            assertEquals(1, alarms())
            timer.fireIfDue()
            assertEquals(0, turnedOff)
            pass(108 * 60_000L + 30_000L)
            timer.fireIfDue()
            assertEquals("$behind behind", 1, turnedOff)
        }
    }

    @Test
    fun aTimerPickedUpGoesByTheClockWhenItHasGoneBackUnannounced() = runBlocking {
        val ends = now + 30 * 60_000L
        leftOnDisk(ends)
        val timer = timer()
        timer.restore()
        // The clock goes back an hour with no word of it, and the half hour passes.
        now -= 60 * 60_000L
        pass(30 * 60_000L)
        timer.fireIfDue()
        assertEquals(0, turnedOff)
        assertEquals(ends, timer.endsAt.value)
    }

    @Test
    fun aTimerPickedUpIsReadAgainWhenItsAlarmComesBeforeWordOfTheClock() = runBlocking {
        val ends = now + 109 * 60_000L
        leftOnDisk(ends)
        up = 20_000L
        now -= 2 * 60 * 60_000L
        val timer = timer()
        timer.restore()
        // The clock is set, and the wait or the alarm comes before anything says so.
        now += 2 * 60 * 60_000L
        timer.fireIfDue()
        assertEquals(0, turnedOff)
        assertEquals(ends, timer.endsAt.value)
        pass(109 * 60_000L)
        timer.fireIfDue()
        assertEquals(1, turnedOff)
    }

    @Test
    fun pressesStepThroughTheTimesAndOff() {
        assertEquals(15, sleepStep(null, forward = true))
        assertEquals(30, sleepStep(15, forward = true))
        assertEquals(30, sleepStep(28, forward = true))
        assertEquals(0, sleepStep(120, forward = true))
        assertEquals(120, sleepStep(null, forward = false))
        assertEquals(15, sleepStep(28, forward = false))
        assertEquals(0, sleepStep(12, forward = false))
    }
}
