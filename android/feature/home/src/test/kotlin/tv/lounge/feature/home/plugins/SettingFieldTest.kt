package tv.lounge.feature.home.plugins

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import kotlinx.coroutines.flow.MutableSharedFlow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.core.PluginSettingInfo
import tv.lounge.core.PluginSettingOption
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.LocalPhoneText
import tv.lounge.feature.home.PhoneText
import tv.lounge.feature.home.sheets.RightSheet
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.tv.label

/** A plugin's setting with a list to choose from, as a row of the plugin's sheet. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
class SettingFieldTest {
    @get:Rule val rule = createComposeRule()

    private val units = PluginSettingInfo(
        key = "units", label = "Units", kind = "choice", required = false, help = "For temperatures and wind.", defaultValue = "c", value = null, hasValue = false,
        options = listOf(PluginSettingOption("c", "Celsius"), PluginSettingOption("f", "Fahrenheit"), PluginSettingOption("k", "Kelvin")),
    )

    @Test
    fun aChoiceStepsWithOkLeftAndRightAndSavesEachAsItIsShown() {
        val saved = mutableListOf<String?>()
        // What the TV holds, which follows a save only when the test says so, as the sheet's own reading of it does.
        var held by mutableStateOf(units)
        rule.setContent {
            LoungeTheme {
                RightSheet(visibleState = MutableTransitionState(true), key = "sheet", depth = 0, onDismiss = {}) { first, _ ->
                    SettingField(setting = held, focusRequester = first, alsoFocus = null, onCommit = { saved += it }, onToggle = {})
                    SettingField(setting = units.copy(key = "other", label = "Other", help = null), focusRequester = remember { FocusRequester() }, alsoFocus = null, onCommit = {}, onToggle = {})
                }
            }
        }
        rule.waitForIdle()
        fun press(key: Key) {
            rule.onNode(isFocused()).performKeyInput { pressKey(key) }
            rule.waitForIdle()
        }
        fun shows(label: String) = rule.onNode(isFocused()).assert(hasText(label))
        // Until one is chosen it shows its default, with what the setting is for under its name.
        shows("Celsius")
        rule.onNodeWithText("For temperatures and wind.").assertExists()
        // Presses that come faster than the TV answers each step on from the one before.
        press(Key.DirectionRight)
        shows("Fahrenheit")
        press(Key.DirectionCenter)
        press(Key.DirectionCenter)
        shows("Celsius")
        press(Key.DirectionLeft)
        shows("Kelvin")
        assertEquals(listOf<String?>("f", "k", "c", "k"), saved)
        // An older save arriving from the TV does not pull the row back, and the last one settles it.
        held = units.copy(value = "f", hasValue = true)
        rule.waitForIdle()
        shows("Kelvin")
        held = units.copy(value = "k", hasValue = true)
        rule.waitForIdle()
        shows("Kelvin")
        press(Key.DirectionRight)
        shows("Celsius")
    }

    @Test
    fun aSwitchShowsAPressBeforeTheTvHoldsIt() {
        val pressed = mutableListOf<Boolean>()
        val fahrenheit = PluginSettingInfo(key = "fahrenheit", label = "Fahrenheit", kind = "toggle", required = false, help = null, defaultValue = "false", value = null, hasValue = false, options = emptyList())
        var held by mutableStateOf(fahrenheit)
        rule.setContent {
            LoungeTheme {
                RightSheet(visibleState = MutableTransitionState(true), key = "sheet", depth = 0, onDismiss = {}) { first, _ ->
                    SettingField(setting = held, focusRequester = first, alsoFocus = null, onCommit = {}, onToggle = { pressed += it })
                }
            }
        }
        rule.waitForIdle()
        fun press() {
            rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionCenter) }
            rule.waitForIdle()
        }
        fun shows(value: String) = rule.onNode(isFocused()).assert(hasText(value))
        shows("Off")
        // The row turns at once, and a second press before the TV has answered turns it back.
        press()
        shows("On")
        press()
        shows("Off")
        press()
        assertEquals(listOf(true, false, true), pressed)
        // The TV's own reading, when it comes, agrees and the row stays as it is.
        held = fahrenheit.copy(value = "true", hasValue = true)
        rule.waitForIdle()
        shows("On")
    }

    @Test
    fun aPasswordFieldLeftBlankKeepsWhatIsSaved() {
        val saved = mutableListOf<String?>()
        var unkept by mutableStateOf(0)
        val phone = MutableSharedFlow<String>(extraBufferCapacity = 4)
        var password by mutableStateOf(PluginSettingInfo(key = "password", label = "Password", kind = "password", required = true, help = null, defaultValue = null, value = null, hasValue = true, options = emptyList()))
        rule.setContent {
            LoungeTheme {
                CompositionLocalProvider(LocalPhoneText provides PhoneText(phone)) {
                    RightSheet(visibleState = MutableTransitionState(true), key = "sheet", depth = 0, onDismiss = {}) { first, _ ->
                        SettingField(setting = password, focusRequester = first, alsoFocus = null, onCommit = { saved += it }, onToggle = {}, unkept = unkept)
                        SettingField(setting = units, focusRequester = remember { FocusRequester() }, alsoFocus = null, onCommit = {}, onToggle = {})
                    }
                }
            }
        }
        rule.waitForIdle()
        fun leaveAndReturn() {
            rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionDown) }
            rule.waitForIdle()
            rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionUp) }
            rule.waitForIdle()
        }
        leaveAndReturn()
        // A stray space is no password, and the field says again that one is saved.
        phone.tryEmit(" ")
        rule.waitForIdle()
        leaveAndReturn()
        assertEquals(emptyList<String?>(), saved)
        rule.onNodeWithText("(saved)", substring = true).assertExists()
        // One that is typed is saved.
        phone.tryEmit("hunter2")
        rule.waitForIdle()
        leaveAndReturn()
        assertEquals(listOf<String?>("hunter2"), saved)
        // Once kept it is not saved again, and one the TV could not keep is.
        leaveAndReturn()
        assertEquals(listOf<String?>("hunter2"), saved)
        unkept = 1
        rule.waitForIdle()
        leaveAndReturn()
        assertEquals(listOf<String?>("hunter2", "hunter2"), saved)
        // Taken away, nothing typed is left in the field, and the same password is saved when typed again.
        password = password.copy(hasValue = false)
        rule.waitForIdle()
        rule.onNodeWithText("Not set").assertExists()
        phone.tryEmit("hunter2")
        rule.waitForIdle()
        leaveAndReturn()
        assertEquals(listOf<String?>("hunter2", "hunter2", "hunter2"), saved)
    }

    @Test
    fun aSavedPasswordIsRemovedOnlyAfterASecondPress() {
        var removed = 0
        val first = FocusRequester()
        rule.setContent {
            LoungeTheme {
                Column {
                    SheetRow(icon = null, title = "Above", onClick = {}, focusRequester = first)
                    RemoveSaved { removed++ }
                }
            }
        }
        rule.runOnIdle { first.requestFocus() }
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionDown) }
        rule.onNode(isFocused()).assert(hasText("Remove what is saved"))
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionCenter) }
        rule.onNode(isFocused()).assert(hasText("Yes, remove it"))
        assertEquals(0, removed)
        // Moving away takes the question back.
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionUp) }
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionDown) }
        rule.onNode(isFocused()).assert(hasText("Remove what is saved"))
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionCenter) }
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionCenter) }
        rule.runOnIdle { assertEquals(1, removed) }
    }
}
