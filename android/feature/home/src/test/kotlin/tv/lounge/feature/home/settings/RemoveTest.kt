package tv.lounge.feature.home.settings

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.design.LoungeTheme
import tv.lounge.power.PowerSetup
import tv.lounge.feature.home.sheets.RightSheet
import tv.lounge.feature.home.tv.label

@RunWith(RobolectricTestRunner::class)
class RemoveTest {
    @get:Rule val rule = createComposeRule()

    private fun step(id: String) = PutBack(id, id, "") {}

    @Test fun aHomeLeftOffBlocksUninstallingOnlyWithoutPowerSetup() {
        val steps = listOf(step("animations_reset"), step("home_on_com.google.android.apps.tv.launcherx"))
        assertTrue(mustPutBackFirst(steps, connected = false))
        assertFalse(mustPutBackFirst(steps, connected = true))
    }

    @Test fun heldAppsBlockUninstallingWithoutPowerSetup() {
        assertTrue(mustPutBackFirst(listOf(step(PowerSetup.KIDS_RELEASE)), connected = false))
    }

    @Test fun animationsAndTheScreensaverNeverBlockUninstalling() {
        assertFalse(mustPutBackFirst(listOf(step("animations_reset"), step("ambient_restore")), connected = false))
        assertFalse(mustPutBackFirst(emptyList(), connected = false))
    }

    @Test fun focusStaysOnTheTopRowAsItsWordsChange() {
        var found by mutableStateOf<Found>(Found.Reading)
        var connected by mutableStateOf(true)
        rule.setContent {
            LoungeTheme {
                RightSheet(MutableTransitionState(true), "sheet", 0, {}) { first, _ ->
                    RemoveContent(found, (found as? Found.Left)?.steps.orEmpty(), emptyMap(), connected, false, {}, {}, {}, {}, {}, first)
                }
            }
        }
        fun focusedShows(label: String) {
            rule.waitForIdle()
            rule.onNode(isFocused().and(hasText(label).or(hasAnyDescendant(hasText(label))))).assertExists()
        }
        focusedShows("Checking what Lounge changed")
        found = Found.Left(listOf(step("home_on_x")))
        focusedShows("Undo changes and uninstall")
        connected = false
        focusedShows("Connect Power Setup first")
        found = Found.Left(emptyList())
        focusedShows("Uninstall Lounge")
        found = Found.Unreadable
        focusedShows("Couldn't read this TV's settings")
    }
}
