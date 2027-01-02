package tv.lounge.feature.home

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.v2.createComposeRule
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.core.ClockNote
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.notifications.NotificationsShown

/** A plugin's reading stands before the clock, to be read and never focused (DESIGN.md §7.1). */
@RunWith(RobolectricTestRunner::class)
class ClockReadingTest {
    @get:Rule val rule = createComposeRule()

    private val note = mutableStateOf<ClockNote?>(ClockNote("18°C", null, "sun", "18°C now, Partly cloudy"))
    private val clock = mutableStateOf(true)
    private val reading = hasContentDescription("18°C now, Partly cloudy")

    private fun showTopBar() {
        rule.setContent {
            LoungeTheme {
                TopBar(
                    showTvControls = false,
                    showGuide = false,
                    nowPlaying = null,
                    notifications = MutableStateFlow(NotificationsShown()),
                    offline = { false },
                    focus = TopBarFocus(),
                    downFocus = { FocusRequester.Default },
                    onFocused = {},
                    onSearch = {},
                    onTvControls = {},
                    onGuide = {},
                    onNowPlaying = {},
                    onNotifications = {},
                    onOffline = {},
                    onSettings = {},
                    showClock = clock.value,
                    besideClock = note.value,
                )
            }
        }
        rule.waitForIdle()
    }

    private fun shown() = rule.onAllNodes(reading).fetchSemanticsNodes().size

    @Test
    fun theReadingIsSaidWholeAndTakesNoFocus() {
        showTopBar()
        rule.onNode(reading).assert(SemanticsMatcher.keyNotDefined(SemanticsProperties.Focused))
        // Its characters are not read out a second time beside what is said of it.
        assertEquals(0, rule.onAllNodes(androidx.compose.ui.test.hasText("18°C")).fetchSemanticsNodes().size)
    }

    @Test
    fun itStaysWithTheClockTurnedOffAndGoesWithThePluginsSwitch() {
        showTopBar()
        assertEquals(1, shown())
        clock.value = false
        rule.waitForIdle()
        assertEquals(1, shown())
        note.value = null
        rule.waitForIdle()
        assertEquals(0, shown())
    }
}
