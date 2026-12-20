package tv.lounge.feature.home.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performSemanticsAction
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.sheets.SheetRow

@RunWith(RobolectricTestRunner::class)
class RestartTest {
    @get:Rule val rule = createComposeRule()

    private var went = 0
    private var connected by mutableStateOf(true)
    private var sending by mutableStateOf(false)
    private var failure by mutableStateOf<String?>(null)

    private fun show() = rule.setContent {
        LoungeTheme {
            Column { RestartTvRow(connected, sending, failure) { went++ } }
        }
    }

    private fun press() = rule.onNode(hasClickAction()).performSemanticsAction(SemanticsActions.OnClick)

    private fun shows(text: String) {
        rule.waitForIdle()
        rule.onNode(hasClickAction() and hasAnyDescendant(hasText(text))).assertExists()
    }

    @Test fun restartingAtOnceIsAskedForTwice() {
        show()
        shows("Restart this TV")
        shows("Shuts it down and starts it again")
        press()
        shows("Yes, restart this TV")
        assertEquals(0, went)
        press()
        shows("Restart this TV")
        assertEquals(1, went)
    }

    @Test fun movingAwayTakesTheQuestionBack() {
        val other = FocusRequester()
        rule.setContent {
            LoungeTheme {
                Column {
                    SheetRow(icon = null, title = "Another row", onClick = {}, focusRequester = other)
                    RestartTvRow(connected, sending, failure) { went++ }
                }
            }
        }
        val row = rule.onNode(hasClickAction() and hasAnyDescendant(hasText("Shuts it down and starts it again")))
        row.performSemanticsAction(SemanticsActions.RequestFocus)
        row.performSemanticsAction(SemanticsActions.OnClick)
        shows("Yes, restart this TV")
        rule.runOnIdle { other.requestFocus() }
        shows("Restart this TV")
        row.performSemanticsAction(SemanticsActions.OnClick)
        shows("Yes, restart this TV")
        assertEquals(0, went)
    }

    @Test fun aRestartUnderWayIsNotStartedAgain() {
        sending = true
        show()
        shows("Restarting…")
        press()
        press()
        assertEquals(0, went)
    }

    @Test fun aFailureIsSaidUnderTheTitle() {
        failure = "Power Setup couldn't run that. Try again."
        show()
        shows("Failed")
        shows("Power Setup couldn't run that. Try again.")
    }

    @Test fun withoutPowerSetupOkOpensItAtOnce() {
        connected = false
        show()
        shows("Restart this TV")
        shows("Needs Power Setup. Press OK to open it.")
        press()
        assertEquals(1, went)
        // Once it is connected the same row asks before it restarts.
        connected = true
        shows("Shuts it down and starts it again")
        press()
        shows("Yes, restart this TV")
        assertEquals(1, went)
    }
}
