package tv.lounge.feature.home

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.NowPlaying
import tv.lounge.core.PlaybackStatus
import tv.lounge.core.TileKind
import tv.lounge.platform.Prefs

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class HomeFocusTest {
    @get:Rule val rule = createComposeRule()

    private val stage = listOf(testTile("m1"))
    private val row = testRow("one", testTile("a1"), testTile("a2"), testTile("a3"))

    @Test
    fun closingTheMenuOfATileThatHasGonePutsFocusBackOnTheHome() {
        val home = HomeRig(rule, homeOf(stage, row, testRow("two", testTile("b1"))))
        home.press(Key.DirectionDown)
        home.press(Key.DirectionRight)
        home.press(Key.DirectionRight)
        home.press(Key.Menu)
        home.show(homeOf(stage, testRow("one", testTile("a1"), testTile("a2")), testRow("two", testTile("b1"))))
        home.press(Key.Back)
        val at = home.focused()
        assertTrue("$at", at != null && at != "unnamed")
        home.press(Key.DirectionCenter)
        assertEquals(1, home.shown.performed.size)
    }

    /** The focused tile, without the name of its row. */
    private fun HomeRig.tile() = focused()?.substringAfterLast(" | ")

    @Test
    fun backFromWhatATileOpenedLeadsToThatTileWhereverItIsNow() {
        val home = HomeRig(rule, homeOf(stage, row, testRow("two", testTile("b1"))))
        home.press(Key.DirectionDown)
        home.press(Key.DirectionRight)
        assertEquals("a2", home.tile())
        home.press(Key.Menu)
        // Something pinned from a phone goes ahead of it while its menu is open.
        home.show(homeOf(stage, testRow("one", testTile("a0"), testTile("a1"), testTile("a2"), testTile("a3")), testRow("two", testTile("b1"))))
        home.press(Key.Back)
        assertEquals("a2", home.tile())
        // Its row going takes focus to the row now in its place.
        home.press(Key.Menu)
        home.show(homeOf(stage, testRow("two", testTile("b1"))))
        home.press(Key.Back)
        assertEquals("b1", home.tile())
    }

    @Test
    fun aTileCarriedFarAlongItsRowTakesFocusBackFromItsMenu() {
        val far = (1..25).map { testTile("n$it") }.toTypedArray()
        val home = HomeRig(rule, homeOf(stage, row, testRow("two", testTile("b1"))))
        home.press(Key.DirectionDown)
        assertEquals("a1", home.tile())
        home.press(Key.Menu)
        home.show(homeOf(stage, testRow("one", *far, testTile("a1"), testTile("a2")), testRow("two", testTile("b1"))))
        home.press(Key.Back)
        assertEquals("a1", home.tile())
    }

    @Test
    fun aRowThatWasLeftFarAlongTakesFocusWhenTheOneAboveGoes() {
        val long = testRow("two", *(1..25).map { testTile("b$it") }.toTypedArray())
        val home = HomeRig(rule, homeOf(stage, row, long))
        home.press(Key.DirectionDown)
        home.press(Key.DirectionDown)
        repeat(18) { home.press(Key.DirectionRight) }
        home.press(Key.DirectionUp)
        home.press(Key.Menu)
        home.show(homeOf(stage, long))
        home.press(Key.Back)
        assertEquals("b1", home.tile())
    }

    @Test
    fun whatTheStagesButtonOpenedLeadsBackToThatButton() {
        val home = HomeRig(rule, homeOf(stage, row))
        home.press(Key.DirectionUp)
        val button = home.focused()
        assertTrue(button, button!!.contains("Continue"))
        home.press(Key.ButtonSelect)
        assertNotEquals(button, home.focused())
        home.press(Key.Back)
        assertEquals(button, home.focused())
    }

    @Test
    fun theStageKeepsItsTileWhileSomethingIsOpenOverIt() {
        val home = HomeRig(rule, homeOf(listOf(testTile("m1"), testTile("m2"), testTile("m3")), row))
        home.press(Key.DirectionRight)
        assertEquals("m2", home.tile())
        home.press(Key.Menu)
        home.show(homeOf(listOf(testTile("m0"), testTile("m1"), testTile("m2"), testTile("m3")), row))
        home.press(Key.Back)
        assertEquals("m2", home.tile())
    }

    private fun playing(status: PlaybackStatus = PlaybackStatus.PLAYING, pause: Boolean = true, play: Boolean = true, next: Boolean = true) =
        homeOf(stage, row, nowPlaying = NowPlaying("p", "Radio", "Live", null, null, 0xFFF2B263u, null, null, status, pause, play, next, true, 0L))

    private fun HomeRig.openCard() {
        press(Key.DirectionUp)
        repeat(4) { if (focused()?.contains("Live") != true) press(Key.DirectionRight) }
        press(Key.DirectionCenter)
    }

    @Test
    fun aPlayingButtonThatGoesOutOfUseKeepsFocusAndDoesNothing() {
        val home = HomeRig(rule, playing())
        home.openCard()
        home.press(Key.DirectionRight)
        assertEquals("Next", home.focused())
        home.show(playing(next = false))
        assertEquals("Next", home.focused())
        home.press(Key.DirectionCenter)
        assertTrue(home.shown.performed.isEmpty())
        home.press(Key.DirectionLeft)
        assertEquals("Pause", home.focused())
        home.show(playing(status = PlaybackStatus.PAUSED, play = false))
        assertEquals("Play", home.focused())
    }

    @Test
    fun thePlayingCardOfAnAppThatOffersNoPauseStillTakesFocus() {
        val home = HomeRig(rule, playing(pause = false, play = false))
        home.openCard()
        assertEquals("Pause", home.focused())
    }

    @Test
    fun theTvControlsButtonOpensTheSheetAndClosesItAgain() {
        val home = HomeRig(rule, homeOf(stage, row))
        home.press(Key.DirectionDown)
        home.press(Key.DirectionRight)
        home.platform.toggleTvControls()
        home.settle()
        assertTrue("${home.focused()}", home.focused().orEmpty().startsWith("Set up TV power"))
        home.platform.toggleTvControls()
        home.settle()
        assertEquals("a2", home.tile())
    }

    @Test
    fun aPressHeldLongInKidsModeIsStillAPress() {
        val app = testTile("app:a", "Cartoons")
        val home = HomeRig(rule, homeOf(emptyList(), testRow("apps", app, kind = TileKind.APP_BANNER), kids = true), Prefs.UiPrefs(onboardingDone = true, loaded = true, showStage = false))
        home.press(Key.DirectionDown)
        home.hold(Key.DirectionCenter, 1_500)
        assertEquals(1, home.shown.performed.size)
    }

    @Test
    fun aKidsHomeWithNothingOnItDoesNotInviteAnyoneToSetItUp() {
        val home = HomeRig(rule, homeOf(emptyList(), kids = true).copy(revision = 3uL))
        rule.onNode(hasText("Choose what children may open"), useUnmergedTree = true).assertExists()
        rule.onNode(hasText("Start"), useUnmergedTree = true).assertDoesNotExist()
        // The way out for a grown-up is what is left to press.
        assertTrue("${home.focused()}", home.focused().orEmpty().contains("Grown-ups"))
        home.press(Key.Back)
        assertTrue("${home.focused()}", home.focused().orEmpty().contains("Grown-ups"))
    }
}
