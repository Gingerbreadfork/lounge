package tv.lounge.feature.home.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assert
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.requestFocus
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performSemanticsAction
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import tv.lounge.design.LoungeTheme
import tv.lounge.design.OwnRoom
import tv.lounge.feature.home.ownRoom
import tv.lounge.platform.Prefs

/** The themes a person makes: the list of them, and the sheet that changes one. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
class OwnThemesTest {
    @get:Rule val rule = createComposeRule()

    private val sea = Prefs.OwnTheme("1", "Sea", "Cyan.Rich.Dark.Amber.Bright")
    private val cave = Prefs.OwnTheme("2", "Cave", "Grey.Soft.Black.White.Soft")

    private fun press(title: String) = rule.onNode(hasClickAction() and hasText(title)).performSemanticsAction(SemanticsActions.OnClick)

    private fun showList(themes: List<Prefs.OwnTheme>, inUse: String? = null, returnTo: String? = null, opened: MutableList<String> = mutableListOf(), made: MutableList<Unit> = mutableListOf()) {
        val first = FocusRequester()
        rule.setContent {
            LoungeTheme {
                Column { OwnThemesSheet(themes = themes, inUse = inUse, onOpen = { opened += it.id }, onMake = { made += Unit }, firstFocus = first, returnTo = returnTo) }
            }
        }
        rule.runOnIdle { runCatching { first.requestFocus() } }
        rule.waitForIdle()
    }

    @Test
    fun withNoThemesTheSheetOffersToMakeOne() {
        val made = mutableListOf<Unit>()
        showList(emptyList(), made = made)
        rule.onNode(isFocused()).assert(hasText("Make a theme"))
        press("Make a theme")
        assertEquals(1, made.size)
    }

    @Test
    fun eachThemeSaysItsColoursAndTheOneInUseSaysSo() {
        val opened = mutableListOf<String>()
        showList(listOf(sea, cave), inUse = "2", opened = opened)
        rule.onNode(hasText("Sea")).assert(hasText("Walls: Cyan. Lamp: Amber."))
        rule.onNode(hasText("Cave")).assert(hasText("Walls: Grey. Lamp: White.")).assert(hasText("In use"))
        rule.onNode(isFocused()).assert(hasText("Cave"))
        press("Sea")
        assertEquals(listOf("1"), opened)
    }

    @Test
    fun backFromAThemeLandsOnItsRow() {
        showList(listOf(sea, cave), inUse = "2", returnTo = "1")
        rule.onNode(isFocused()).assert(hasText("Sea"))
    }

    @Test
    fun aFullListSaysSoInPlaceOfTheRowThatMakesAnother() {
        showList((1..Prefs.OwnTheme.MOST).map { sea.copy(id = it.toString(), name = "Theme $it") })
        rule.onNode(hasText("Make a theme")).assertDoesNotExist()
        rule.onNode(hasText("Lounge keeps up to 8 themes of your own. Delete one to make another.")).assertExists()
    }

    private class Changed {
        var theme by mutableStateOf<Prefs.OwnTheme?>(null)
        val names = mutableListOf<String>()
        var deleted = 0
    }

    private fun showTheme(theme: Prefs.OwnTheme, changed: Changed = Changed()): Changed {
        changed.theme = theme
        val first = FocusRequester()
        rule.setContent {
            LoungeTheme {
                Column {
                    changed.theme?.let { shown ->
                        OwnThemeSheet(
                            theme = shown,
                            onRoom = { how -> changed.theme = changed.theme?.let { it.copy(room = how(it.ownRoom()).spec) } },
                            onRename = { changed.names += it },
                            onDelete = { changed.deleted++ },
                            firstFocus = first,
                        )
                    }
                }
            }
        }
        rule.waitForIdle()
        return changed
    }

    @Test
    fun eachRowStepsOnePartOfTheRoom() {
        val changed = showTheme(sea)
        rule.onNode(isFocused()).assert(hasText("Walls")).assert(hasText("Cyan"))
        press("Walls")
        assertEquals("Azure.Rich.Dark.Amber.Bright", changed.theme?.room)
        rule.onNode(hasText("Walls")).assert(hasText("Sky blue"))
        press("Colour")
        press("Darkness")
        press("Lamp")
        press("Light")
        assertEquals("Azure.Faint.Black.Yellow.Soft", changed.theme?.room)
    }

    @Test
    fun greyWallsHaveNoColourRowAndAnyColourComesAfterThem() {
        val changed = showTheme(sea.copy(room = OwnRoom(walls = OwnRoom.Walls.Grey).spec))
        rule.onNode(hasText("Colour")).assertDoesNotExist()
        rule.onNode(hasText("Hue")).assertDoesNotExist()
        press("Walls")
        rule.onNode(hasText("Walls")).assert(hasText("Any colour"))
        assertEquals(OwnRoom.Walls.Picked, changed.theme?.ownRoom()?.walls)
        // Grey has no hue to show, so any colour starts with some, and its two rows take the named row's place.
        assertEquals(80, changed.theme?.ownRoom()?.wallColour)
        rule.onNode(hasText("Hue")).assert(hasText("Left and Right go round the colours"))
        rule.onNode(hasText("Colour")).assert(hasText("How much colour the walls have"))
        // After any colour the named ones start again.
        press("Walls")
        assertEquals(OwnRoom.Walls.Red, changed.theme?.ownRoom()?.walls)
        rule.onNode(hasText("Hue")).assertDoesNotExist()
    }

    @Test
    fun aPickedColourGoesRoundItsHueAndStopsAtEitherEndOfItsColour() {
        val start = OwnRoom(walls = OwnRoom.Walls.Picked, wallHue = 355, wallColour = 95)
        val changed = showTheme(sea.copy(room = start.spec))
        rule.onNode(hasText("Hue")).assert(hasText("355°"))
        press("Hue")
        assertEquals(0, changed.theme?.ownRoom()?.wallHue)
        // Keys go to the row in focus.
        rule.onNode(hasClickAction() and hasText("Hue")).requestFocus()
        rule.onNode(isFocused()).assert(hasText("Hue")).performKeyInput { pressKey(Key.DirectionLeft); pressKey(Key.DirectionLeft) }
        assertEquals(350, changed.theme?.ownRoom()?.wallHue)
        press("Colour")
        press("Colour")
        assertEquals(100, changed.theme?.ownRoom()?.wallColour)
    }

    @Test
    fun aLampOfAnyColourHasItsOwnTwoRows() {
        val changed = showTheme(sea.copy(room = OwnRoom(walls = OwnRoom.Walls.Grey, lamp = OwnRoom.Lamp.White).spec))
        press("Lamp")
        rule.onNode(hasText("Lamp")).assert(hasText("Any colour"))
        assertEquals(listOf(33, 70), changed.theme?.ownRoom()?.let { listOf(it.lampHue, it.lampColour) })
        rule.onNode(hasText("Colour")).assert(hasText("How much colour the light has"))
        press("Hue")
        assertEquals(38, changed.theme?.ownRoom()?.lampHue)
        press("Lamp")
        assertEquals(OwnRoom.Lamp.Orange, changed.theme?.ownRoom()?.lamp)
        // A press too many is put right by going back: the colour that was picked is still there.
        rule.onNode(hasClickAction() and hasText("Lamp")).requestFocus()
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionLeft) }
        assertEquals(listOf(OwnRoom.Lamp.Picked, 38, 70), changed.theme?.ownRoom()?.let { listOf(it.lamp, it.lampHue, it.lampColour) })
    }

    @Test
    fun leftStepsBackAndRightStepsOn() {
        val changed = showTheme(sea)
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionLeft) }
        assertEquals("Mint.Rich.Dark.Amber.Bright", changed.theme?.room)
        rule.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionRight); pressKey(Key.DirectionRight) }
        assertEquals("Azure.Rich.Dark.Amber.Bright", changed.theme?.room)
    }

    @Test
    fun aNameTypedIsTakenAndAnEmptyOneIsNot() {
        val changed = showTheme(sea)
        rule.onNode(hasSetTextAction()).performTextReplacement("Night sea")
        rule.onNode(hasSetTextAction()).performImeAction()
        assertEquals(listOf("Night sea"), changed.names)
        rule.onNode(hasSetTextAction()).performTextReplacement("   ")
        rule.onNode(hasSetTextAction()).performImeAction()
        assertEquals(listOf("Night sea"), changed.names)
    }

    @Test
    fun deletingAsksOnceMore() {
        val changed = showTheme(sea)
        press("Delete this theme")
        assertEquals(0, changed.deleted)
        press("Yes, delete this theme")
        assertEquals(1, changed.deleted)
    }
}
