package tv.lounge.feature.home.notifications

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performSemanticsAction
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.tv.RunState

/** The row that lets warnings show over other apps says how its press went and stays where it is. */
@RunWith(RobolectricTestRunner::class)
class OverAppsRowTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun itSaysHowThePressWentAndTakesAnotherOnlyAfterAFailure() {
        var run by mutableStateOf<RunState?>(null)
        var presses = 0
        rule.setContent {
            LoungeTheme { Column { OverAppsRow("Show pop-ups over other apps", "The warning can't show yet.", run) { presses++ } } }
        }
        fun press() = rule.onNode(hasClickAction()).performSemanticsAction(SemanticsActions.OnClick)
        rule.onNode(hasText("The warning can't show yet.")).assertExists()
        press()
        assertEquals(1, presses)
        run = RunState.Running
        rule.onNode(hasText("Running…")).assertExists()
        press()
        assertEquals(1, presses)
        // A failure is said in place of what the row is for, and may be tried again.
        run = RunState.Failed("Power Setup lost its connection.")
        rule.onNode(hasText("Power Setup lost its connection.")).assertExists()
        press()
        assertEquals(2, presses)
        run = RunState.Done("")
        rule.onNode(hasText("Done")).assertExists()
        rule.onNode(hasText("The warning can't show yet.")).assertExists()
        press()
        assertEquals(2, presses)
    }
}
