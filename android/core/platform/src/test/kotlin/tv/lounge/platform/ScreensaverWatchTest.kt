package tv.lounge.platform

import android.os.Looper
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import java.time.Duration

/** The TV's screensaver and Lounge's own count as one, and leaving Lounge's own for an app ends it. */
@RunWith(RobolectricTestRunner::class)
class ScreensaverWatchTest {
    private val heard = ArrayList<Boolean>()
    private val watch = ScreensaverWatch { heard += it }

    private fun pass(ms: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(ms))

    @Test
    fun loungesOwnCountsUntilAKeyEndsIt() {
        watch.own(true)
        assertTrue(watch.showing.value)
        watch.own(false)
        assertFalse(watch.showing.value)
        assertEquals(listOf(true, false), heard)
    }

    @Test
    fun leavingLoungesOwnForAnAppEndsIt() {
        watch.own(true)
        watch.ownCovered()
        pass(2_000)
        assertFalse(watch.showing.value)
        assertEquals(listOf(true, false), heard)
    }

    @Test
    fun theTvsTakingOverLeavesOneUpThroughout() {
        // The TV may say so before Lounge's own has left the screen or after.
        for (first in listOf(true, false)) {
            heard.clear()
            watch.own(true)
            if (first) watch.tvs(true)
            watch.ownCovered()
            if (!first) watch.tvs(true)
            pass(2_000)
            assertTrue(watch.showing.value && watch.tvsUp)
            assertFalse("$first", false in heard)
            watch.tvs(false)
            assertFalse(watch.showing.value)
        }
    }

    @Test
    fun comingBackWithinTheWaitKeepsIt() {
        watch.own(true)
        watch.ownCovered()
        watch.own(true)
        pass(2_000)
        assertEquals(listOf(true), heard)
    }

    @Test
    fun theScreenGoingOffEndsBothAndIsHeardOfElsewhere() {
        watch.own(true)
        watch.tvs(true)
        watch.ownCovered()
        watch.screenOff()
        pass(2_000)
        assertFalse(watch.showing.value)
        assertFalse(false in heard)
    }

    @Test
    fun theTvsEndingIsHeardOfThoughItsStartWasNot() {
        watch.tvs(false)
        assertEquals(listOf(false), heard)
    }
}
