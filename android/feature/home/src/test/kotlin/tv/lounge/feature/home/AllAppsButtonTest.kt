package tv.lounge.feature.home

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.v2.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.UiCommand

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class AllAppsButtonTest {
    @get:Rule val rule = createComposeRule()

    private val stage = listOf(testTile("m1"))
    private val row = testRow("one", testTile("a1", "Film 1"), testTile("a2", "Film 2"))
    private val apps = (1..9).map { testTile("app:tv.a$it", "App $it") }
    private val home = testSnapshot(rows = listOf(row), allApps = apps, strip = stage)

    private fun HomeRig.pressButton() {
        rule.runOnUiThread { platform.fromButton(UiCommand.AllAppsFromButton) }
        settle()
    }

    private fun HomeRig.on(words: String) = assertTrue("${focused()}", focused().orEmpty().contains(words))

    @Test
    fun aButtonGivenToAllAppsOpensThemAndBackReturnsToWhereTheHomeWas() {
        val home = HomeRig(rule, home)
        home.press(Key.DirectionDown)
        home.press(Key.DirectionDown)
        home.press(Key.DirectionRight)
        home.on("Film 2")
        home.pressButton()
        home.on("App 1")
        home.press(Key.DirectionRight)
        // Pressed again it leaves All apps as it is.
        home.pressButton()
        home.on("App 2")
        home.press(Key.Back)
        home.on("Film 2")
    }

    @Test
    fun itOpensThemOverASheetAndBackThenLeadsHome() {
        val home = HomeRig(rule, home)
        home.press(Key.DirectionDown)
        home.press(Key.DirectionDown)
        home.on("Film 1")
        rule.runOnUiThread { home.platform.control("plugins") }
        home.settle()
        val inSheet = home.focused()
        assertFalse("$inSheet", inSheet == null || inSheet.contains("Film"))
        home.pressButton()
        home.on("App 1")
        home.press(Key.Back)
        home.on("Film 1")
    }

    @Test
    fun overAnAppsMenuInAllAppsItClosesTheMenuAndFocusStaysOnTheApp() {
        val home = HomeRig(rule, home)
        home.pressButton()
        home.press(Key.DirectionRight)
        home.press(Key.DirectionRight)
        home.on("App 3")
        home.press(Key.Menu)
        assertFalse("${home.focused()}", home.focused().orEmpty().contains("App 3 |") || home.focused() == null)
        home.pressButton()
        home.on("App 3")
        home.press(Key.DirectionRight)
        home.on("App 4")
    }

    @Test
    fun askedForBeforeTheHomeWasThereItOpensOnceTheHomeIs() {
        val home = HomeRig(rule, home, beforeHome = { it.fromButton(UiCommand.AllAppsFromButton) })
        home.on("App 1")
    }

    /** How many screens with a title of their own are open over the home: Search or All apps. */
    private fun panes() = rule.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.PaneTitle), useUnmergedTree = true).fetchSemanticsNodes().size

    @Test
    fun inKidsModeItLeavesWhatIsOpenAlone() {
        val home = HomeRig(rule, home.copy(kids = true))
        assertEquals(0, panes())
        rule.runOnUiThread { home.platform.control("search:film") }
        home.settle()
        assertEquals(1, panes())
        home.pressButton()
        assertEquals(1, panes())
    }

    @Test
    fun aLaterButtonEndsTheJobOfOneStillWaiting() {
        val slow = object : ShownCore(home) {
            override fun askStatus() = super.askStatus().also { Thread.sleep(300) }
        }
        val home = HomeRig(rule, home, shown = slow)
        // Listening is taken up and still reading whether Ask AI is on when the other button is pressed.
        rule.runOnUiThread { home.platform.fromButton(UiCommand.Listen) }
        rule.waitForIdle()
        rule.runOnUiThread { home.platform.fromButton(UiCommand.AllAppsFromButton) }
        home.settle()
        home.on("App 1")
    }

    @Test
    fun onlyTheLastButtonsJobWaitsAndItIsTakenOnce() {
        val platform = AndroidPlatform(RuntimeEnvironment.getApplication())
        platform.fromButton(UiCommand.Listen)
        platform.fromButton(UiCommand.AllAppsFromButton)
        assertFalse(platform.takeButton(UiCommand.Listen))
        assertTrue(platform.takeButton(UiCommand.AllAppsFromButton))
        assertFalse(platform.takeButton(UiCommand.AllAppsFromButton))
    }
}
