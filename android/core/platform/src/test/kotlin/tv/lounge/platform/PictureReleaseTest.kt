package tv.lounge.platform

import android.os.Looper
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import java.time.Duration

/** Pictures are let go only after the home and the screensaver have both been out of sight for the whole wait. */
@RunWith(RobolectricTestRunner::class)
class PictureReleaseTest {
    private var released = 0
    private val release = PictureRelease(30_000L) { released++ }

    private fun pass(ms: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(ms))

    @Test
    fun theHomeHiddenForTheWholeWaitLetsGo() {
        release.home(true)
        release.home(false)
        pass(29_000)
        assertEquals(0, released)
        pass(1_000)
        assertEquals(1, released)
        pass(60_000)
        assertEquals(1, released)
    }

    @Test
    fun aQuickTripAwayKeepsThePictures() {
        release.home(false)
        pass(20_000)
        release.home(true)
        pass(60_000)
        assertEquals(0, released)
    }

    @Test
    fun theScreensaverKeepsThemAndItsEndStartsTheWaitAgain() {
        release.home(false)
        pass(20_000)
        release.screensaver(true)
        pass(60_000)
        assertEquals(0, released)
        release.screensaver(false)
        pass(29_000)
        assertEquals(0, released)
        pass(1_000)
        assertEquals(1, released)
    }

    @Test
    fun theScreensaverEndingIntoTheHomeKeepsThem() {
        release.home(false)
        release.screensaver(true)
        release.screensaver(false)
        release.home(true)
        pass(60_000)
        assertEquals(0, released)
    }
}
