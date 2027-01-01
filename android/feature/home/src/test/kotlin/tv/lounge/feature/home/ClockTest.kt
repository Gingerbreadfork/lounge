package tv.lounge.feature.home

import android.content.Intent
import android.provider.Settings
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import tv.lounge.design.LoungeTheme
import java.time.LocalTime
import java.util.TimeZone

/** The top bar's clock as the TV's time, zone and setting change, on screen and away from it. */
@RunWith(RobolectricTestRunner::class)
class ClockTest {
    @get:Rule val rule = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val zone = TimeZone.getDefault()
    private var time = LocalTime.of(20, 41)
    private val owner = object : LifecycleOwner {
        override val lifecycle = LifecycleRegistry.createUnsafe(this)
    }

    @Before
    fun aDayOf24Hours() {
        Settings.System.putString(app.contentResolver, Settings.System.TIME_12_24, "24")
    }

    @After
    fun theZoneAsItWas() = TimeZone.setDefault(zone)

    private fun show(read: () -> LocalTime = { time }) {
        owner.lifecycle.currentState = Lifecycle.State.RESUMED
        rule.setContent { LoungeTheme { CompositionLocalProvider(LocalLifecycleOwner provides owner) { Clock(read) } } }
        rule.waitForIdle()
    }

    private fun tell(action: String) {
        app.sendBroadcast(Intent(action))
        settle()
    }

    private fun settle() {
        rule.mainClock.advanceTimeBy(500)
        rule.waitForIdle()
    }

    private fun text(): String = rule.onRoot(useUnmergedTree = true).fetchSemanticsNode().words().replace(" | ", "")

    private fun receivers(): Int = shadowOf(app).registeredReceivers.count { it.intentFilter.hasAction(Intent.ACTION_TIME_TICK) }

    @Test
    fun itFollowsTheMinuteAndAClockSetMeanwhile() {
        show()
        assertEquals("20:41", text())
        time = LocalTime.of(20, 42)
        tell(Intent.ACTION_TIME_TICK)
        assertEquals("20:42", text())
        time = LocalTime.of(7, 5)
        tell(Intent.ACTION_TIME_CHANGED)
        assertEquals("07:05", text())
    }

    @Test
    fun itFollowsTheZone() {
        TimeZone.setDefault(TimeZone.getTimeZone("UTC"))
        show { LocalTime.of(12, 0).plusSeconds(TimeZone.getDefault().rawOffset / 1_000L) }
        assertEquals("12:00", text())
        TimeZone.setDefault(TimeZone.getTimeZone("Asia/Kolkata"))
        tell(Intent.ACTION_TIMEZONE_CHANGED)
        assertEquals("17:30", text())
    }

    @Test
    fun itFollowsThe24HourSetting() {
        show()
        Settings.System.putString(app.contentResolver, Settings.System.TIME_12_24, "12")
        // Android says a change of this setting as a change of the time.
        tell(Intent.ACTION_TIME_CHANGED)
        assertEquals("8:41", text())
    }

    @Test
    fun itRestsWhileLoungeIsHiddenAndIsRightOnReturn() {
        show()
        assertEquals(1, receivers())
        rule.runOnUiThread { owner.lifecycle.currentState = Lifecycle.State.CREATED }
        settle()
        assertEquals(0, receivers())
        time = LocalTime.of(23, 10)
        rule.runOnUiThread { owner.lifecycle.currentState = Lifecycle.State.RESUMED }
        settle()
        assertEquals("23:10", text())
        assertEquals(1, receivers())
    }
}
