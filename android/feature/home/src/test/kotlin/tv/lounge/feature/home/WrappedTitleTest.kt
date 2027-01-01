package tv.lounge.feature.home

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import tv.lounge.core.RowSize
import tv.lounge.core.Tile
import tv.lounge.core.TileKind
import tv.lounge.design.Lights
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.about.shown

/** A landscape tile gives a title to be read whole two lines, and any other title one (DESIGN.md §7.1). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class WrappedTitleTest {
    @get:Rule val rule = createComposeRule()

    private val headline = "Council votes to close the old bridge"
    private val long = "Council votes to close the old bridge after hours of debate and a count that had to be taken twice"

    private fun show(tile: Tile) {
        rule.setContent {
            LoungeTheme {
                TileView(
                    tile = tile,
                    kind = TileKind.LANDSCAPE,
                    size = tileSize(TileKind.LANDSCAPE, RowSize.M),
                    lights = remember { mutableStateOf(Lights.Rested) },
                    rowName = "Headlines",
                    onFocused = { _, _ -> },
                    onClick = {},
                    onLongPress = {},
                    focusRequester = FocusRequester(),
                )
            }
        }
    }

    private fun shown(text: String) = rule.onAllNodesWithText(text, useUnmergedTree = true)

    @Test
    fun aTitleToBeReadWholeTakesASecondLine() {
        show(testTile("a", headline, "Example News, 2 hours ago", TileKind.LANDSCAPE).copy(wrapTitle = true))
        shown(headline).assertCountEquals(1)
    }

    @Test
    fun anyOtherTitleKeepsToOneLine() {
        show(testTile("a", headline, "Example News, 2 hours ago", TileKind.LANDSCAPE))
        shown(headline).assertCountEquals(0)
        rule.onAllNodesWithText("Council votes", substring = true, useUnmergedTree = true).assertCountEquals(1)
    }

    @Test
    fun aTitleTooLongForTwoLinesIsCutAtAWord() {
        show(testTile("a", long, "Example News, 2 hours ago", TileKind.LANDSCAPE).copy(wrapTitle = true))
        shown(long).assertCountEquals(0)
        shown("Council votes to close the old bridge after hours of…").assertCountEquals(1)
    }

    @Test
    fun aChineseTitleFillsItsLinesRatherThanStoppingAtAnEarlySpace() {
        val chinese = "BBC " + "地球脉动".repeat(20)
        show(testTile("a", chinese, "新闻", TileKind.LANDSCAPE).copy(wrapTitle = true))
        shown(chinese).assertCountEquals(0)
        shown("BBC…").assertCountEquals(0)
        rule.onAllNodesWithText("BBC 地球脉动地球脉动", substring = true, useUnmergedTree = true).assertCountEquals(1)
    }
}
