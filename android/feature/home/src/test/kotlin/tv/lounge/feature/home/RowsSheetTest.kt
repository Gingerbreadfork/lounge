package tv.lounge.feature.home

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.core.RowInfo
import tv.lounge.design.LoungeTheme

/** A row picked up in the row editor stays in sight as it is moved past the end of what shows. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
class RowsSheetTest {
    @get:Rule val rule = createComposeRule()

    private val rows = mutableStateOf(List(12) { RowInfo("row$it", "Row $it", shown = true, chosen = false, count = 3u, detail = "3 apps") })

    /** The editor in a sheet too short for its rows, moving a row at once as the home does. */
    private fun show() {
        val first = FocusRequester()
        rule.setContent {
            LoungeTheme {
                Column(Modifier.width(480.dp).height(420.dp).verticalScroll(rememberScrollState())) {
                    RowsSheet(
                        rows = rows.value,
                        hidden = emptyList(),
                        sources = emptyList(),
                        onToggle = {},
                        onMove = { row, to -> rows.value = (rows.value.filter { it.id != row.id }.toMutableList()).apply { add(to, row) } },
                        onResetOrder = {},
                        onShowItem = {},
                        onToggleSource = {},
                        firstFocus = first,
                    )
                }
            }
        }
        rule.runOnIdle { first.requestFocus() }
        rule.waitForIdle()
    }

    private fun press(key: Key, times: Int = 1) = repeat(times) {
        rule.onNode(isFocused()).performKeyInput { pressKey(key) }
        rule.waitForIdle()
    }

    private fun moved() = rule.onNode(hasText("Row 0"), useUnmergedTree = true)

    @Test
    fun aRowMovedDownPastTheFootOfTheSheetIsFollowed() {
        show()
        // The Menu key picks a row up as holding OK does.
        press(Key.Menu)
        press(Key.DirectionDown, 9)
        assertEquals("row0", rows.value[9].id)
        moved().assertIsDisplayed()
    }

    @Test
    fun aRowMovedBackUpPastTheHeadOfTheSheetIsFollowed() {
        show()
        press(Key.DirectionDown, 10)
        press(Key.Menu)
        press(Key.DirectionUp, 10)
        assertEquals("row10", rows.value[0].id)
        rule.onNode(hasText("Row 10"), useUnmergedTree = true).assertIsDisplayed()
        rule.onNode(isFocused()).assertIsFocused()
    }
}
