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
    private val tv = "the TV's"
    private val button = "the button's"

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
        release.screensaver(tv, true)
        pass(60_000)
        assertEquals(0, released)
        release.screensaver(tv, false)
        pass(29_000)
        assertEquals(0, released)
        pass(1_000)
        assertEquals(1, released)
    }

    @Test
    fun theScreensaverEndingIntoTheHomeKeepsThem() {
        release.home(false)
        release.screensaver(tv, true)
        release.screensaver(tv, false)
        release.home(true)
        pass(60_000)
        assertEquals(0, released)
    }

    @Test
    fun oneScreensaverTakingOverFromAnotherKeepsThem() {
        release.home(false)
        release.screensaver(button, true)
        release.screensaver(tv, true)
        release.screensaver(button, false)
        pass(60_000)
        assertEquals(0, released)
        release.screensaver(tv, false)
        pass(30_000)
        assertEquals(1, released)
    }
}
