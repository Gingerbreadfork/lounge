package tv.lounge.feature.home.search

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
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
import tv.lounge.feature.home.testRow
import tv.lounge.feature.home.testSnapshot
import tv.lounge.feature.home.testTile
import tv.lounge.feature.home.words

/** What the search plugins find, shown as each of them answers. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class SearchAsFoundTest {
    @get:Rule val rule = createComposeRule()

    private val answers = HashMap<String, Channel<List<Row>>>()
    private var query by mutableStateOf<String?>(null)

    private fun show(spoken: Boolean) {
        rule.setContent {
            LoungeTheme {
                SearchScreen(
                    snapshot = testSnapshot(),
                    visibleState = MutableTransitionState(true),
                    onTileFocused = { _, _ -> },
                    onTileClick = {},
                    onTileLongPress = { _, _, _, _ -> },
                    onClose = {},
                    pendingQuery = query,
                    onQueryTaken = { query = null },
                    pendingSpoken = spoken,
                    onVoice = {},
                    searchPlugins = { q -> Channel<List<Row>>(Channel.UNLIMITED).also { answers[q] = it }.consumeAsFlow() },
                )
            }
        }
        settle()
    }

    private fun settle() = repeat(3) {
        rule.mainClock.advanceTimeBy(500)
        rule.waitForIdle()
    }

    private fun ask(words: String) {
        query = words
        settle()
    }

    private fun answer(words: String, plugin: String, title: String) {
        answers.getValue(words).trySend(listOf(testRow("search:plugin:$plugin", testTile("search:$plugin:1", title), title = plugin)))
        settle()
    }

    private fun shows(text: String) = rule.onAllNodes(hasText(text, substring = true), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

    private fun focused() = rule.onAllNodes(isFocused(), useUnmergedTree = true).fetchSemanticsNodes().joinToString { it.words() }

    @Test
    fun aRowShowsWhileAnotherPluginIsStillLooking() {
        show(spoken = false)
        ask("alien")
        assertTrue("nothing is missing while they look", !shows("Nothing matches"))
        answer("alien", "Plex", "Alien")
        assertTrue(shows("Plex"))
        answer("alien", "Jellyfin", "Aliens")
        assertTrue(shows("Plex") && shows("Jellyfin"))
        answers.getValue("alien").close()
        settle()
        ask("zzzz")
        answers.getValue("zzzz").close()
        settle()
        assertTrue(shows("Nothing matches") && !shows("Plex"))
    }

    @Test
    fun aSecondSpokenSearchLandsOnItsOwnResult() {
        show(spoken = true)
        ask("alien")
        answer("alien", "Plex", "Alien")
        assertTrue(focused(), focused().contains("Alien"))
        ask("paddington")
        assertTrue(focused(), !focused().contains("Alien"))
        answer("paddington", "Plex", "Paddington")
        assertTrue(focused(), focused().contains("Paddington"))
        assertEquals(setOf("alien", "paddington"), answers.keys)
    }

    @Test
    fun theSearchKeyWaitsForAResultButNotOnceTypingGoesOn() {
        show(spoken = false)
        val field = rule.onNode(hasSetTextAction())
        field.performTextInput("alien")
        settle()
        field.performImeAction()
        settle()
        field.performTextInput("s")
        settle()
        answer("aliens", "Plex", "Aliens")
        field.assertIsFocused()
        field.performTextClearance()
        field.performTextInput("heat")
        settle()
        field.performImeAction()
        settle()
        answer("heat", "Plex", "Heat")
        assertTrue(focused(), focused().contains("Heat"))
    }
}
