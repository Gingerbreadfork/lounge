package tv.lounge.feature.home

import android.graphics.Rect
import android.os.SystemClock
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.nativeKeyCode
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performKeyPress
import androidx.compose.ui.test.pressKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import tv.lounge.core.NowPlaying
import tv.lounge.core.PlaybackStatus
import tv.lounge.core.Row
import tv.lounge.core.Tile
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

    @Test
    fun backFromASheetAnAppsMenuOpenedInAllAppsReturnsToThatApp() {
        val apps = (1..9).map { testTile("app:tv.a$it", "App $it") }
        val home = HomeRig(rule, testSnapshot(rows = listOf(row), allApps = apps, strip = stage))
        rule.runOnUiThread { home.platform.control("allapps") }
        home.settle()
        home.press(Key.DirectionRight)
        home.press(Key.DirectionRight)
        assertTrue("${home.focused()}", home.focused().orEmpty().contains("App 3"))
        home.press(Key.Menu)
        repeat(12) { if (!home.focused().orEmpty().contains("Add to a group")) home.press(Key.DirectionDown) }
        assertTrue("${home.focused()}", home.focused().orEmpty().contains("Add to a group"))
        home.press(Key.DirectionCenter)
        assertFalse("${home.focused()}", home.focused().orEmpty().contains("App "))
        home.press(Key.Back)
        // All apps is where it was left, on the app whose menu it was.
        assertTrue("${home.focused()}", home.focused().orEmpty().contains("App 3"))
        home.press(Key.DirectionRight)
        assertTrue("${home.focused()}", home.focused().orEmpty().contains("App 4"))
    }

    @Test
    fun backAfterRenamingAnAppFromThePhonesKeyboardReturnsToThatAppInAllApps() {
        val apps = (1..9).map { testTile("app:tv.a$it", "App $it") }
        val home = HomeRig(rule, testSnapshot(rows = listOf(row), allApps = apps, strip = stage))
        rule.runOnUiThread { home.platform.control("allapps") }
        home.settle()
        home.press(Key.DirectionRight)
        home.press(Key.DirectionRight)
        home.press(Key.Menu)
        repeat(12) { if (!home.focused().orEmpty().contains("Rename")) home.press(Key.DirectionDown) }
        assertTrue("${home.focused()}", home.focused().orEmpty().contains("Rename"))
        home.press(Key.DirectionCenter)
        // Typed on the phone, the name goes into the row in focus and is saved as the row is left.
        rule.runOnUiThread { home.platform.typeText("Films") }
        home.settle()
        home.press(Key.Back)
        assertTrue("${home.focused()}", home.focused().orEmpty().contains("App 3"))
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
        assertEquals("b19", home.tile())
    }

    private fun long(id: String, start: String) = testRow(id, *(1..25).map { testTile("$start$it") }.toTypedArray())

    @Test
    fun aRowIsEnteredAtTheTileItWasLeftOn() {
        val home = HomeRig(rule, homeOf(stage, long("one", "a"), long("two", "b")))
        home.press(Key.DirectionDown)
        assertEquals("a1", home.tile())
        repeat(2) { home.press(Key.DirectionRight) }
        home.press(Key.DirectionDown)
        assertEquals("b1", home.tile())
        repeat(12) { home.press(Key.DirectionRight) }
        home.press(Key.DirectionUp)
        assertEquals("a3", home.tile())
        home.press(Key.DirectionDown)
        assertEquals("b13", home.tile())
        // By way of the Stage too.
        repeat(2) { home.press(Key.DirectionUp) }
        assertEquals("m1", home.tile())
        home.press(Key.DirectionDown)
        assertEquals("a3", home.tile())
    }

    @Test
    fun aRowIsEnteredAtItsTileWhereverThatHasMovedTo() {
        val home = HomeRig(rule, homeOf(stage, long("one", "a"), long("two", "b")))
        repeat(2) { home.press(Key.DirectionDown) }
        repeat(3) { home.press(Key.DirectionRight) }
        assertEquals("b4", home.tile())
        home.press(Key.DirectionUp)
        // Carried far along its row, out of view.
        val moved = testRow("two", *((1..20).map { testTile("n$it") } + testTile("b4") + testTile("b5")).toTypedArray())
        home.show(homeOf(stage, long("one", "a"), moved))
        home.press(Key.DirectionDown)
        assertEquals("b4", home.tile())
        // Gone from it, the tile now in its place is next best.
        home.press(Key.DirectionUp)
        home.show(homeOf(stage, long("one", "a"), testRow("two", testTile("c1"), testTile("c2"))))
        home.press(Key.DirectionDown)
        assertEquals("c2", home.tile())
    }

    @Test
    fun aRowLeftAtItsStartIsEnteredAtItsStart() {
        val home = HomeRig(rule, homeOf(stage, row, testRow("two", testTile("b1"))))
        home.press(Key.DirectionDown)
        home.press(Key.DirectionUp)
        home.show(homeOf(stage, testRow("one", testTile("a0"), testTile("a1"), testTile("a2")), testRow("two", testTile("b1"))))
        home.press(Key.DirectionDown)
        assertEquals("a0", home.tile())
    }

    @Test
    fun homeKeepsTheRowsPlaces() {
        val home = HomeRig(rule, homeOf(stage, long("one", "a"), long("two", "b")))
        home.press(Key.DirectionDown)
        repeat(9) { home.press(Key.DirectionRight) }
        rule.runOnUiThread { home.platform.goHome() }
        home.settle()
        assertEquals("m1", home.tile())
        home.press(Key.DirectionDown)
        assertEquals("a10", home.tile())
    }

    @Test
    fun rowsStartOverTogetherOrOneAtATime() {
        val one = long("one", "a")
        val two = long("two", "b")
        val state = HomeState()
        state.tileFocused("one", 4, "a5")
        state.tileFocused("two", 6, "b7")
        assertEquals(4 to 6, state.rowPlace(one) to state.rowPlace(two))
        state.startRowsOver("one")
        assertEquals(0 to 6, state.rowPlace(one) to state.rowPlace(two))
        state.startRowsOver()
        assertEquals(0, state.rowPlace(two))
    }

    @Test
    fun withNoStageHomeIsTheFirstTileAndTheTopBarLeadsBackToTheRowsTile() {
        val home = HomeRig(rule, homeOf(stage, long("one", "a"), long("two", "b")), Prefs.UiPrefs(onboardingDone = true, loaded = true, showStage = false))
        repeat(9) { home.press(Key.DirectionRight) }
        assertEquals("a10", home.tile())
        home.press(Key.DirectionUp)
        home.press(Key.DirectionDown)
        assertEquals("a10", home.tile())
        home.press(Key.Back)
        assertEquals("a1", home.tile())
    }

    /** Holds [key] as a remote does: down once, then down again and again with a count, then up. With [every], the home has only that long for each. */
    private fun HomeRig.repeatKey(key: Key, times: Int, every: Long? = null, settled: Boolean = true) {
        val code = key.nativeKeyCode
        val at = SystemClock.uptimeMillis()
        fun send(action: Int, count: Int) {
            rule.onRoot().performKeyPress(KeyEvent(android.view.KeyEvent(at, at + count * 50L, action, code, count)))
            if (every == null) settle() else rule.mainClock.advanceTimeBy(every)
        }
        rule.mainClock.autoAdvance = every == null
        for (count in 0..times) send(android.view.KeyEvent.ACTION_DOWN, count)
        send(android.view.KeyEvent.ACTION_UP, 0)
        rule.mainClock.autoAdvance = true
        if (settled) settle()
    }

    @Test
    fun holdingUpStopsAtTheStage() {
        val home = HomeRig(rule, homeOf(stage, row, testRow("two", testTile("b1"))))
        repeat(2) { home.press(Key.DirectionDown) }
        assertEquals("b1", home.tile())
        home.repeatKey(Key.DirectionUp, 8)
        assertEquals("m1", home.tile())
        // A press of its own goes on, and holding that one goes no further either.
        home.repeatKey(Key.DirectionUp, 8)
        assertTrue("${home.focused()}", home.focused()!!.contains("Continue"))
        home.press(Key.DirectionUp)
        assertTrue("${home.focused()}", home.focused()!!.startsWith("Search"))
    }

    @Test
    fun aFastUpStopsAtTheStageWhileItOpens() {
        val home = HomeRig(rule, homeOf(stage, row, testRow("two", testTile("b1")), testRow("three", testTile("c1"))))
        for (rows in 2..3) {
            repeat(rows) { home.press(Key.DirectionDown) }
            home.repeatKey(Key.DirectionUp, 12, every = 50)
            assertEquals("m1", home.tile())
        }
        // Presses of their own, each before the Stage has finished moving.
        repeat(2) { home.press(Key.DirectionDown) }
        home.repeatKey(Key.DirectionUp, 0, every = 50, settled = false)
        home.repeatKey(Key.DirectionUp, 0, every = 50)
        assertEquals("m1", home.tile())
    }

    /** TalkBack is told only of what nothing covers, and the rows sit higher with no Stage. */
    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun withNoStageTheTopBarIsStillRead() {
        HomeRig(rule, homeOf(stage, long("one", "a"), long("two", "b")), Prefs.UiPrefs(onboardingDone = true, loaded = true, showStage = false))
        val search = rule.onNode(hasText("Search")).fetchSemanticsNode()
        val view = (search.root as ViewRootForTest).view
        // What is covered comes back empty.
        val read = Rect()
        rule.runOnIdle { view.accessibilityNodeProvider.createAccessibilityNodeInfo(search.id)?.getBoundsInScreen(read) }
        assertFalse(read.isEmpty)
    }

    @Test
    fun withNoStageHoldingUpStopsAtTheFirstRow() {
        val home = HomeRig(rule, homeOf(stage, row, testRow("two", testTile("b1"))), Prefs.UiPrefs(onboardingDone = true, loaded = true, showStage = false))
        home.press(Key.DirectionDown)
        assertEquals("b1", home.tile())
        home.repeatKey(Key.DirectionUp, 8)
        assertEquals("a1", home.tile())
        home.press(Key.DirectionUp)
        assertTrue("${home.focused()}", home.focused()!!.startsWith("Search"))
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
    fun aSheetOpenedFromAnotherLeadsBackToTheStage() {
        val home = HomeRig(rule, homeOf(stage, row, testRow("two", testTile("b1"))))
        home.press(Key.ButtonSelect)
        home.press(Key.DirectionDown)
        val section = home.focused()
        home.press(Key.DirectionCenter)
        assertNotEquals(section, home.focused())
        home.press(Key.Back)
        assertEquals(section, home.focused())
        home.press(Key.Back)
        assertEquals("m1", home.tile())
    }

    @Test
    fun focusPassingOverTheHomeUnderASheetIsNotWhereThePersonWas() {
        val state = HomeState()
        state.focusCame(FocusRegion.Rows)
        state.tileFocused("one", 1, "a2")
        val tile = state.currentFocus()!!
        state.overlay = Overlay.QuickSettings
        // Android hands focus to the first button of the bar as one sheet replaces another.
        state.focusCame(FocusRegion.TopBar)
        state.topBar.took(state.topBar.search)
        assertEquals(tile, state.whereNow(tile))
        // With the bar out of reach it goes to the first row's tile.
        state.tileFocused("notices", 0, "n1")
        assertEquals(tile, state.whereNow(tile))
        assertEquals("one" to 1, state.focusedRowId to state.focusedTileIndex)
        state.overlay = Overlay.None
        state.focusCame(FocusRegion.TopBar)
        state.topBar.took(state.topBar.settings)
        assertEquals(state.topBar.settings, state.currentFocus())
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

    /** A home with channels, and with focus on the guide's button in the top bar. */
    private fun onTheGuideButton(stage: List<Tile>, vararg rows: Row): HomeRig {
        val home = HomeRig(rule, homeOf(stage, *rows))
        home.repeatKey(Key.DirectionUp, 6)
        repeat(8) { if (!home.focused().orEmpty().startsWith("TV guide")) home.press(Key.DirectionRight) }
        assertTrue("${home.focused()}", home.focused()!!.startsWith("TV guide"))
        return home
    }

    private fun HomeRig.onABarButton() = listOf("Search", "Speak", "Settings", "Grown").any { focused().orEmpty().startsWith(it) }

    @Test
    fun theGuideButtonGoingWithTheLastChannelLeavesFocusOnTheBar() {
        val (stage, apps) = listOf(testTile("m1")) to testRow("apps", testTile("a1"))
        val home = onTheGuideButton(stage, testRow("live", testTile("c1")), apps)
        home.show(homeOf(stage, apps).copy(revision = 3uL))
        assertTrue("${home.focused()}", home.onABarButton())
    }

    @Test
    fun kidsModeStartedFromThePhoneLeavesFocusOnTheBar() {
        val (stage, apps) = listOf(testTile("m1")) to testRow("apps", testTile("a1"))
        val home = onTheGuideButton(stage, testRow("live", testTile("c1")), apps)
        home.show(homeOf(stage, apps, kids = true).copy(revision = 3uL))
        assertTrue("${home.focused()}", home.onABarButton())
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
    fun kidsModeStartedFromSettingsBeginsOnTheStage() {
        val home = HomeRig(rule, homeOf(stage, row))
        repeat(2) { home.press(Key.DirectionUp) }
        repeat(6) { if (!home.focused().orEmpty().startsWith("Settings")) home.press(Key.DirectionRight) }
        home.press(Key.DirectionCenter)
        assertTrue("${home.focused()}", home.focused().orEmpty().startsWith("Home screen"))
        home.show(homeOf(stage, row, kids = true).copy(revision = 3uL))
        assertEquals("m1", home.tile())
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
