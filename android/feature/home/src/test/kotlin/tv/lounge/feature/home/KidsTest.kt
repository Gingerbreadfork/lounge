package tv.lounge.feature.home

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.KidsLeave
import tv.lounge.core.KidsStatus
import tv.lounge.design.LoungeTheme

/** Kids mode on the TV: what may open while it is on, which apps are held, and the panel that takes the code. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class KidsTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun onlyWhatAChildMaySeeOpensAndSettingsAsksForTheCode() {
        val focus = FocusRequester()
        assertEquals(Overlay.Search, Overlay.Search.inKidsMode())
        assertEquals(Overlay.NowPlaying, Overlay.NowPlaying.inKidsMode())
        assertEquals(Overlay.KidsCode(), Overlay.QuickSettings.inKidsMode())
        assertEquals(Overlay.KidsCode(), Overlay.SettingsPage(SettingsSection.Look).inKidsMode())
        assertNull(Overlay.Kids.inKidsMode())
        assertNull(Overlay.AllApps.inKidsMode())
        assertNull(Overlay.PowerSetup.inKidsMode())
        assertNull(Overlay.WhatsNew().inKidsMode())
        assertNull("Ask AI is no part of Kids mode", Overlay.Voice(returnFocus = focus, ask = true).inKidsMode())
        assertNull("a tile's menu, and Force stop in it, is out of a child's reach", Overlay.TileMenu(testTile("app:tv.a"), "apps", androidx.compose.ui.geometry.Rect.Zero, focus).inKidsMode())
        val spoken = Overlay.Voice(returnFocus = focus)
        assertEquals(spoken, spoken.inKidsMode())
    }

    @Test
    fun everythingButTheAllowedAppsAndWhatTheTvNeedsIsHeld() {
        val all = listOf("tv.lounge", "com.kids.shows", "com.grownup.films", "com.android.tv.settings", "com.shop")
        assertEquals(listOf("com.grownup.films", "com.shop"), toHold(all, allowed = setOf("com.kids.shows"), never = setOf("tv.lounge", "com.android.tv.settings")))
        // A TV whose Home button leads elsewhere is said to be open, whatever else is held.
        assertEquals(R.string.kids_lock_full, lockStatement(locked = true, isHome = true))
        assertEquals(R.string.kids_lock_soft, lockStatement(locked = false, isHome = true))
        assertEquals(R.string.kids_lock_not_home, lockStatement(locked = true, isHome = false))
        // With Home taken by Button presses the sentence says what a held Home still opens.
        assertEquals(R.string.kids_lock_home_button, lockStatement(locked = false, isHome = false, homeTaken = true))
        assertEquals(R.string.kids_lock_full, lockStatement(locked = true, isHome = true, homeTaken = true))
        assertEquals("4:05", clock(244_100))
        assertEquals("0:01", clock(1))
    }

    private val tried = ArrayList<String>()
    private val set = ArrayList<String>()
    private val said = ArrayList<String>()
    private var forgot = 0
    private var done = 0

    private fun show(setting: Boolean = false, status: KidsStatus = KidsStatus(true, true, emptyList(), null, null), leave: (String) -> KidsLeave = { KidsLeave.Left }) {
        rule.setContent {
            LoungeTheme {
                KidsCodePanel(
                    setting = setting,
                    visibleState = MutableTransitionState(true),
                    status = status,
                    onLeave = { tried += it; leave(it) },
                    onSet = { set += it; Result.success(Unit) },
                    onForgot = { forgot++; 1_800_000_000_000 },
                    say = { said += it },
                    onDone = { done++ },
                )
            }
        }
        rule.waitForIdle()
    }

    private fun press(keys: List<Key>) {
        for (key in keys) {
            rule.onNode(isFocused()).performKeyInput { pressKey(key) }
            rule.waitForIdle()
        }
        // The last arrow of a code being chosen shows for a moment before the panel moves on.
        rule.mainClock.advanceTimeBy(600)
        rule.waitForIdle()
    }

    @Test
    fun fourArrowsLeaveKidsMode() {
        show()
        rule.onNode(hasText("Grown-ups only")).assertExists()
        press(listOf(Key.DirectionUp, Key.DirectionUp, Key.DirectionLeft))
        assertEquals(emptyList<String>(), tried)
        press(listOf(Key.DirectionRight))
        assertEquals(listOf("UULR"), tried)
        assertEquals(listOf("Kids mode is off"), said)
        assertEquals(1, done)
    }

    @Test
    fun aWrongCodeSaysHowManyTriesAreLeftAndOffersTheWayOutForAForgottenOne() {
        show(leave = { KidsLeave.Wrong(2u) })
        rule.onNode(hasText("Forgotten it? Press OK.")).assertDoesNotExist()
        press(listOf(Key.DirectionDown, Key.DirectionDown, Key.DirectionDown, Key.DirectionDown))
        rule.onNode(hasText("Not the code. 2 more tries.")).assertExists()
        rule.onNode(hasText("Forgotten it? Press OK.")).assertExists()
        assertEquals(0, done)
        press(listOf(Key.DirectionCenter))
        rule.onNode(hasText("Forgot the code?")).assertExists()
        // Focus starts on the way back, so a second OK starts nothing.
        rule.onNode(isFocused()).assert(hasText("Go back"))
        press(listOf(Key.DirectionRight))
        rule.onNode(isFocused()).assert(hasText("Start the 24 hours"))
        press(listOf(Key.DirectionCenter))
        assertEquals(1, forgot)
        rule.onNode(hasText("Grown-ups only")).assertExists()
        rule.onNode(hasText("Kids mode ends on", substring = true)).assertExists()
        // With the wait under way there is nothing more to offer.
        rule.onNode(hasText("Forgotten it? Press OK.")).assertDoesNotExist()
    }

    @Test
    fun tooManyTriesWaitAndTakeNoArrows() {
        show(status = KidsStatus(true, true, emptyList(), null, System.currentTimeMillis() + 60_000))
        rule.onNode(hasText("Too many tries.", substring = true)).assertExists()
        // Opened during a wait, the way out for a forgotten code is offered at once.
        rule.onNode(hasText("Forgotten it? Press OK.")).assertExists()
        press(listOf(Key.DirectionUp, Key.DirectionUp, Key.DirectionUp, Key.DirectionUp))
        assertEquals(emptyList<String>(), tried)
    }

    @Test
    fun aNewCodeIsAskedForTwiceAndKeptOnlyWhenBothMatch() {
        show(setting = true)
        rule.onNode(hasText("Choose a code")).assertExists()
        press(listOf(Key.DirectionUp, Key.DirectionDown, Key.DirectionLeft, Key.DirectionRight))
        rule.onNode(hasText("Once more")).assertExists()
        press(listOf(Key.DirectionUp, Key.DirectionDown, Key.DirectionLeft, Key.DirectionLeft))
        rule.onNode(hasText("Those two didn't match. Start again.")).assertExists()
        rule.onNode(hasText("Choose a code")).assertExists()
        assertEquals(emptyList<String>(), set)
        press(listOf(Key.DirectionUp, Key.DirectionDown, Key.DirectionLeft, Key.DirectionRight))
        press(listOf(Key.DirectionUp, Key.DirectionDown, Key.DirectionLeft, Key.DirectionRight))
        assertEquals(listOf("UDLR"), set)
        assertEquals(listOf("The code for Kids mode is set"), said)
        assertEquals(1, done)
    }
}
