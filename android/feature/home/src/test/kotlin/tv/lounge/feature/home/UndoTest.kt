package tv.lounge.feature.home

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.LayoutCommand
import tv.lounge.core.Tile

/** Back takes back what a tile's menu has just hidden, and is itself again once that is no longer said. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class UndoTest {
    @get:Rule val rule = createComposeRule()

    private val stage = listOf(testTile("m1"), testTile("m2"))
    private val one = testRow("one", testTile("a1"), testTile("a2"), testTile("a3"))
    private val two = testRow("two", testTile("b1"), testTile("b2"))
    private val all = homeOf(stage, one, two)

    private fun without(tile: String): Array<Tile> = one.tiles.filter { it.id != tile }.toTypedArray()

    private fun HomeRig.tile() = focused()?.substringAfterLast(" | ")

    /** Opens the focused tile's menu and presses the row named [name]. */
    private fun HomeRig.choose(name: String) {
        press(Key.Menu)
        repeat(8) { if (focused()?.startsWith(name) != true) press(Key.DirectionDown) }
        assertTrue("${focused()}", focused()!!.startsWith(name))
        press(Key.DirectionCenter)
    }

    private fun says(text: String) = rule.onAllNodesWithText(text, substring = true, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

    /** The home at the second tile of its first row, with that tile hidden. */
    private fun hidden(): HomeRig {
        val home = HomeRig(rule, all)
        home.press(Key.DirectionDown)
        home.press(Key.DirectionRight)
        assertEquals("a2", home.tile())
        home.choose("Hide")
        home.show(homeOf(stage, testRow("one", *without("a2")), two))
        assertEquals("a3", home.tile())
        return home
    }

    @Test
    fun backShowsTheTileAgainAndFocusReturnsToIt() {
        val home = hidden()
        assertTrue(says("Press Back to undo"))
        home.press(Key.Back)
        assertEquals(listOf(LayoutCommand.HideItem("a2"), LayoutCommand.UnhideItem("a2")), home.shown.commands.toList())
        assertTrue(says("Shown again"))
        home.show(all)
        assertEquals("a2", home.tile())
        // Taken once, Back goes to the Stage as ever.
        home.press(Key.Back)
        assertEquals("m1", home.tile())
        assertEquals(2, home.shown.commands.size)
    }

    @Test
    fun onceItsWordsHaveGoneBackIsBack() {
        val home = hidden()
        rule.mainClock.advanceTimeBy(9_000)
        rule.waitForIdle()
        assertTrue(!says("Press Back to undo"))
        home.press(Key.Back)
        assertEquals("m1", home.tile())
        assertEquals(1, home.shown.commands.size)
    }

    @Test
    fun somethingElseOpenedEndsTheOffer() {
        val home = hidden()
        home.press(Key.ButtonSelect)
        assertTrue(!says("Press Back to undo"))
        home.press(Key.Back)
        assertEquals("a3", home.tile())
        home.press(Key.Back)
        assertEquals("m1", home.tile())
        assertEquals(1, home.shown.commands.size)
    }

    @Test
    fun focusMovedOnIsLeftWhereItIs() {
        val home = hidden()
        home.press(Key.Back)
        home.press(Key.DirectionDown)
        val at = home.tile()
        home.show(all)
        assertEquals(at, home.tile())
    }

    @Test
    fun aRowComesBackWithFocusOnTheTileItWasHiddenFrom() {
        val home = HomeRig(rule, all)
        home.press(Key.DirectionDown)
        home.press(Key.DirectionRight)
        home.choose("Hide this row")
        home.show(homeOf(stage, two))
        assertEquals("b1", home.tile())
        home.press(Key.Back)
        assertEquals(listOf(LayoutCommand.HideRow("one"), LayoutCommand.ShowRow("one")), home.shown.commands.toList())
        home.show(all)
        assertEquals("a2", home.tile())
    }

    @Test
    fun aTileHiddenFromTheStageComesBackToIt() {
        val home = HomeRig(rule, all)
        home.press(Key.DirectionRight)
        assertEquals("m2", home.tile())
        home.choose("Hide")
        home.show(homeOf(stage.take(1), one, two))
        assertEquals("m1", home.tile())
        home.press(Key.Back)
        assertEquals(LayoutCommand.UnhideItem("m2"), home.shown.commands.last())
        home.show(all)
        assertEquals("m2", home.tile())
    }
}
