package tv.lounge.feature.home.search

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.pressKey
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.consumeAsFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.Row
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.RowPlaces
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testSnapshot
import tv.lounge.feature.home.testTile
import tv.lounge.feature.home.words

/**
 * The places Search keeps for its rows, asserted as it keeps them: where focus itself lands says
 * little here, since Compose remembers a row's tile by itself in these tests and not on a TV.
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class SearchPlacesTest {
    @get:Rule val rule = createComposeRule()

    private val places = RowPlaces()
    private val answers = HashMap<String, Channel<List<Row>>>()
    private var covered by mutableStateOf(false)
    private val apps = (1..20).map { testTile("app:$it", "Alien $it") }

    private fun show() {
        rule.setContent {
            LoungeTheme {
                SearchScreen(
                    snapshot = testSnapshot(allApps = apps),
                    visibleState = MutableTransitionState(true),
                    onTileFocused = { _, _ -> },
                    onTileClick = {},
                    onTileLongPress = { _, _, _, _ -> },
                    onClose = {},
                    covered = covered,
                    searchPlugins = { q -> Channel<List<Row>>(Channel.UNLIMITED).also { answers[q] = it }.consumeAsFlow() },
                    places = places,
                )
            }
        }
        settle()
    }

    private fun settle() = repeat(3) {
        rule.mainClock.advanceTimeBy(500)
        rule.waitForIdle()
    }

    private fun type(text: String) {
        rule.onNode(hasSetTextAction()).performTextInput(text)
        settle()
    }

    /** Goes from the field to the first result, as the keyboard's search key does. */
    private fun land() {
        rule.onNode(hasSetTextAction()).performImeAction()
        settle()
    }

    private fun press(key: Key, times: Int = 1) = repeat(times) {
        rule.onRoot().performKeyInput { pressKey(key) }
        settle()
    }

    private fun found(plugin: String, start: String) = testRow("search:plugin:$plugin", *(1..20).map { testTile("search:$plugin:$start$it", "$start $it") }.toTypedArray(), title = plugin)

    private fun answer(words: String, row: Row) {
        answers.getValue(words).trySend(listOf(row))
        settle()
    }

    private fun focused() = rule.onAllNodes(isFocused(), useUnmergedTree = true).fetchSemanticsNodes().joinToString { it.words() }

    /** Where the row [id] would be entered while it holds [tiles]. */
    private fun place(id: String, tiles: Row): Int = places.rowPlace(tiles.copy(id = id))

    private val appRow = testRow("allapps", *apps.toTypedArray())

    @Test
    fun eachRowKeepsItsPlaceWhileMoreIsFoundForTheSameWords() {
        show()
        type("alien")
        val plex = found("Plex", "Film")
        answer("alien", plex)
        land()
        press(Key.DirectionRight, times = 12)
        assertTrue(focused(), focused().contains("Alien 13"))
        press(Key.DirectionDown)
        assertTrue(focused(), focused().contains("Film 1"))
        press(Key.DirectionRight, times = 3)
        assertEquals(12 to 3, place("allapps", appRow) to place(plex.id, plex))
        // Another plugin answers, and what is in a row already moves along it.
        answer("alien", found("Jellyfin", "Show"))
        assertEquals(12 to 3, place("allapps", appRow) to place(plex.id, plex))
        press(Key.DirectionUp)
        assertTrue(focused(), focused().contains("Alien 13"))
        press(Key.DirectionDown)
        assertTrue(focused(), focused().contains("Film 4"))
    }

    @Test
    fun leftAndRightStayInTheRowAtItsEnds() {
        show()
        type("alien 20")
        land()
        for (key in listOf(Key.DirectionRight, Key.DirectionLeft)) {
            press(key)
            assertTrue("$key: ${focused()}", focused().contains("Alien 20"))
        }
    }

    @Test
    fun rowsFoundForOtherWordsStartOver() {
        show()
        type("alien")
        val plex = found("Plex", "Film")
        answer("alien", plex)
        land()
        press(Key.DirectionRight, times = 12)
        press(Key.DirectionDown)
        press(Key.DirectionRight, times = 12)
        press(Key.DirectionUp, times = 2)
        assertTrue(places.rowListState("allapps").firstVisibleItemIndex > 0)
        type(" 1")
        // The apps answer at once. The plugin's row stays as it was until something is found for the new words.
        assertEquals(0 to 0, place("allapps", appRow) to places.rowListState("allapps").firstVisibleItemIndex)
        assertEquals(12, place(plex.id, plex))
        answer("alien 1", plex)
        assertEquals(0 to 0, place(plex.id, plex) to places.rowListState(plex.id).firstVisibleItemIndex)
    }

    @Test
    fun aRowThatWentForOtherWordsComesBackAtItsStart() {
        show()
        type("alien")
        land()
        press(Key.DirectionRight, times = 12)
        press(Key.DirectionUp)
        rule.onNode(hasSetTextAction()).performTextReplacement("nothing")
        settle()
        rule.onNode(hasSetTextAction()).performTextReplacement("alien")
        settle()
        assertEquals(0 to 0, place("allapps", appRow) to places.rowListState("allapps").firstVisibleItemIndex)
    }

    @Test
    fun aTileThatPassesFocusOnUnderAMenuIsNoPlace() {
        show()
        type("alien")
        land()
        press(Key.DirectionRight, times = 2)
        covered = true
        settle()
        press(Key.DirectionRight)
        assertEquals(2, place("allapps", appRow))
    }
}
