package tv.lounge.feature.home.kids

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import androidx.compose.ui.test.performKeyInput as keys
import androidx.test.core.app.ApplicationProvider
import tv.lounge.core.KidsLeave
import tv.lounge.core.KidsRest
import tv.lounge.core.KidsStatus
import tv.lounge.design.LoungeTheme
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import tv.lounge.feature.home.HomeState
import tv.lounge.feature.home.Overlay
import tv.lounge.feature.home.R
import tv.lounge.feature.home.inKidsMode
import tv.lounge.feature.home.inKidsRest
import tv.lounge.feature.home.settings.SettingsSection
import tv.lounge.feature.home.testSnapshot
import tv.lounge.feature.home.testTile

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

    @Test
    fun restingOnlyTheCodePanelOpens() {
        val focus = FocusRequester()
        assertEquals(Overlay.KidsCode(), Overlay.QuickSettings.inKidsRest())
        assertEquals(Overlay.KidsCode(), Overlay.KidsCode().inKidsRest())
        assertEquals(Overlay.None, Overlay.None.inKidsRest())
        assertNull(Overlay.Search.inKidsRest())
        assertNull(Overlay.NowPlaying.inKidsRest())
        assertNull(Overlay.Voice(returnFocus = focus).inKidsRest())
        val state = HomeState(tierA = false)
        state.kids = true
        state.kidsResting = true
        state.overlay = Overlay.Search
        assertEquals(Overlay.None, state.overlay)
        state.overlay = Overlay.QuickSettings
        assertEquals(Overlay.KidsCode(), state.overlay)
    }

    @Test
    fun theAllowedAppsAreHeldTooWhileResting() {
        val apps = listOf(testTile("app:com.kids.shows"))
        val on = testSnapshot().copy(kids = true, allApps = apps)
        assertEquals(KidsHold(listOf("com.kids.shows"), rests = false), kidsHold(on))
        assertEquals(KidsHold(emptyList(), rests = true), kidsHold(on.copy(kidsRest = KidsRest(false, 0))))
        assertNull(kidsHold(on.copy(kids = false)))
    }

    @Test
    fun lengthsAndTimesAreWordedAsAParentChoosesThem() {
        val resources = ApplicationProvider.getApplicationContext<android.content.Context>().resources
        assertEquals("30 minutes", kidsLength(resources, 30))
        assertEquals("1 hour", kidsLength(resources, 60))
        assertEquals("90 minutes", kidsLength(resources, 90))
        assertEquals("2 hours", kidsLength(resources, 120))
        assertEquals("7:00 am", kidsTimeOfDay(resources, 7 * 60, is24Hour = false))
        assertEquals("7:30 pm", kidsTimeOfDay(resources, 19 * 60 + 30, is24Hour = false))
        assertEquals("19:30", kidsTimeOfDay(resources, 19 * 60 + 30, is24Hour = true))
        assertEquals("04:00", kidsTimeOfDay(resources, 4 * 60, is24Hour = true))
        assertEquals("15 more minutes", resources.getQuantityString(R.plurals.kids_more_minutes, 15, 15))
        assertEquals("Bedtime in 1 minute", resources.getQuantityString(R.plurals.kids_warn_bedtime, 1, 1))
        // Off comes before the first length, and a step wraps round.
        assertEquals(30, kidsStep(KIDS_DAILY_MINUTES, null, 1, off = true))
        assertNull(kidsStep(KIDS_DAILY_MINUTES, 30, -1, off = true))
        assertEquals(240, kidsStep(KIDS_DAILY_MINUTES, null, -1, off = true))
        assertNull(kidsStep(KIDS_DAILY_MINUTES, 240, 1, off = true))
        // From a length set on the phone that the TV does not offer, a step goes to the next it does.
        assertEquals(60, kidsStep(KIDS_DAILY_MINUTES, 50, 1, off = true))
        assertEquals(45, kidsStep(KIDS_DAILY_MINUTES, 50, -1, off = true))
        assertNull(kidsStep(KIDS_DAILY_MINUTES, 300, 1, off = true))
        // Bedtime starts in the evening, and its end in the morning never steps to none.
        assertEquals(18 * 60, kidsStep(KIDS_BEDTIME_FROM, null, 1, off = true))
        assertEquals(22 * 60 + 30, KIDS_BEDTIME_FROM.last())
        assertEquals(5 * 60, kidsStep(KIDS_BEDTIME_TO, 10 * 60, 1, off = false))
        assertEquals(7 * 60 + 30, kidsStep(KIDS_BEDTIME_TO, KIDS_MORNING, 1, off = false))
        // A limit waiting on the TV's clock is said where a grown-up looks; one that never could be right says the limits are off.
        assertNull(kidsClockLine(null))
        assertNull(kidsClockLine(KidsStatus(true, true, emptyList(), null, null)))
        assertEquals(R.string.kids_clock_waiting, kidsClockLine(KidsStatus(true, true, emptyList(), null, null, clockWaiting = true)))
        assertEquals(R.string.kids_clock_unset, kidsClockLine(KidsStatus(true, true, emptyList(), null, null, clockWaiting = true, clockUnset = true)))
        assertEquals(R.string.kids_clock_after_start, kidsClockLine(KidsStatus(true, true, emptyList(), null, null, clockWaiting = true, clockAfterStart = true)))
        // What the sheet says of a limit is true at each lock.
        assertEquals(R.string.kids_limits_locked, limitStatement(locked = true))
        assertEquals(R.string.kids_limits_open, limitStatement(locked = false))
    }

    @Test
    fun theRestScreenSaysWhenTheTvIsBackAndLeadsOnlyToTheCode() {
        var asked = 0
        val back = LocalDate.now().plusDays(1).atTime(LocalTime.of(7, 0)).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
        rule.setContent {
            LoungeTheme { KidsRestScreen(KidsRest(true, back), MutableTransitionState(true), codeOpen = false) { asked++ } }
        }
        rule.waitForIdle()
        rule.onNode(hasText("It's bedtime. The TV is back at 7:00 am.")).assertExists()
        rule.onNode(isFocused()).assert(hasText("Grown-ups"))
        // The arrows lead nowhere, and OK asks for the code.
        rule.onNode(isFocused()).keys { pressKey(Key.DirectionUp) }
        rule.onNode(isFocused()).assert(hasText("Grown-ups"))
        rule.onNode(isFocused()).keys { pressKey(Key.DirectionCenter) }
        rule.waitForIdle()
        assertEquals(1, asked)
    }

    @Test
    fun focusComesBackToGrownUpsOnceTheCodePanelCloses() {
        var codeOpen by mutableStateOf(false)
        val panel = FocusRequester()
        rule.setContent {
            LoungeTheme {
                Box {
                    KidsRestScreen(KidsRest(false, 0), MutableTransitionState(true), codeOpen = codeOpen) {}
                    if (codeOpen) Box(Modifier.size(10.dp).focusRequester(panel).focusable().semantics { contentDescription = "panel" })
                }
            }
        }
        rule.waitForIdle()
        rule.onNode(hasText("That's all the TV for today.")).assertExists()
        rule.onNode(isFocused()).assert(hasText("Grown-ups"))
        codeOpen = true
        rule.waitForIdle()
        rule.runOnIdle { panel.requestFocus() }
        rule.onNode(isFocused()).assert(hasContentDescription("panel"))
        codeOpen = false
        rule.waitForIdle()
        rule.onNode(isFocused()).assert(hasText("Grown-ups"))
    }

    private val tried = ArrayList<String>()
    private val set = ArrayList<String>()
    private val said = ArrayList<String>()
    private var forgot = 0
    private var done = 0

    private val given = ArrayList<Int>()
    private var leftFromRest = 0

    private fun show(setting: Boolean = false, status: KidsStatus = KidsStatus(true, true, emptyList(), null, null), resting: Boolean = false, leave: (String) -> KidsLeave = { KidsLeave.Left }) {
        val choices = KidsRestChoices(check = { tried += it; leave(it) }, more = { given += it; Result.success(Unit) }, leave = { leftFromRest++ })
        rule.setContent {
            LoungeTheme {
                KidsCodePanel(
                    setting = setting,
                    visibleState = MutableTransitionState(true),
                    status = status,
                    restChoices = choices.takeIf { resting },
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
    fun anArrowHeldDownIsOneArrow() {
        show(leave = { KidsLeave.Wrong(2u) })
        rule.onNode(isFocused()).performKeyInput {
            keyDown(Key.DirectionUp)
            advanceEventTime(3_000)
            keyUp(Key.DirectionUp)
        }
        rule.waitForIdle()
        assertEquals(emptyList<String>(), tried)
        rule.onNode(hasContentDescription("1 of 4 pressed", substring = true)).assertExists()
    }

    @Test
    fun theRightCodeWhileRestingOffersMoreTimeOrLeaving() {
        show(resting = true)
        rule.onNode(hasText("Press the four arrows of the code for more time or to leave Kids mode.")).assertExists()
        press(listOf(Key.DirectionUp, Key.DirectionUp, Key.DirectionLeft, Key.DirectionRight))
        assertEquals(listOf("UULR"), tried)
        assertEquals(0, done)
        rule.onNode(hasText("A little more time?")).assertExists()
        // Focus starts on the shorter time.
        rule.onNode(isFocused()).assert(hasText("15 more minutes"))
        press(listOf(Key.DirectionRight))
        rule.onNode(isFocused()).assert(hasText("30 more minutes"))
        press(listOf(Key.DirectionCenter))
        assertEquals(listOf(30), given)
        assertEquals(listOf("30 more minutes"), said)
        assertEquals(1, done)
        assertEquals(0, leftFromRest)
    }

    @Test
    fun leavingFromTheRestEndsKidsMode() {
        show(resting = true)
        press(listOf(Key.DirectionUp, Key.DirectionUp, Key.DirectionLeft, Key.DirectionRight))
        press(listOf(Key.DirectionDown))
        rule.onNode(isFocused()).assert(hasText("Leave Kids mode"))
        press(listOf(Key.DirectionCenter))
        assertEquals(1, leftFromRest)
        assertEquals(emptyList<Int>(), given)
        assertEquals(listOf("Kids mode is off"), said)
    }

    @Test
    fun aWrongCodeWhileRestingGivesNothing() {
        show(resting = true, leave = { KidsLeave.Wrong(2u) })
        press(listOf(Key.DirectionDown, Key.DirectionDown, Key.DirectionDown, Key.DirectionDown))
        rule.onNode(hasText("Not the code. 2 more tries.")).assertExists()
        rule.onNode(hasText("A little more time?")).assertDoesNotExist()
        assertEquals(emptyList<Int>(), given)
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
