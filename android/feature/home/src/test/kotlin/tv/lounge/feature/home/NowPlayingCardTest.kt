package tv.lounge.feature.home

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.pressKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.NowPlaying
import tv.lounge.core.PlaybackStatus
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.tv.OutputKind
import tv.lounge.feature.home.tv.SoundOutput

/** The Now Playing card's place in what is playing, what plays next and where the sound comes out. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class NowPlayingCardTest {
    @get:Rule val rule = createComposeRule()

    private val commands = mutableListOf<String>()
    private var soundOpened = 0
    private val playing = mutableStateOf(song())

    private fun song(
        positionMs: Long? = 60_000,
        durationMs: Long? = 200_000,
        canSeek: Boolean = true,
        upNext: List<String> = emptyList(),
        updatedMs: Long = 0,
    ) = NowPlaying(
        "music.app", "Music", "First song", "The band", null, 0xFFF2B263u, durationMs, positionMs, PlaybackStatus.PAUSED,
        canPause = true, canPlay = true, canSkipNext = true, canSkipPrevious = true, updatedMs = updatedMs, canSeek = canSeek, upNext = upNext,
    )

    private val shown = mutableStateOf(true)

    private fun show(np: NowPlaying = song(), sound: SoundOutput? = SoundOutput(OutputKind.Speakers), canChooseSound: Boolean = true) {
        playing.value = np
        rule.mainClock.autoAdvance = false
        rule.setContent {
            LoungeTheme {
                if (shown.value) NowPlayingCard(
                    np = playing.value,
                    visibleState = MutableTransitionState(true),
                    onCommand = { commands += it },
                    onOpenApp = {},
                    onDismiss = {},
                    sound = sound,
                    onSound = if (canChooseSound) ({ soundOpened++ }) else null,
                )
            }
        }
        settle()
    }

    private fun settle(ms: Long = 600) {
        rule.mainClock.advanceTimeBy(ms)
        rule.waitForIdle()
    }

    private fun press(key: Key, times: Int = 1) = repeat(times) {
        rule.onNode(isFocused()).performKeyInput { pressKey(key) }
        rule.mainClock.advanceTimeBy(32)
        rule.waitForIdle()
    }

    private fun bar() = rule.onNode(hasContentDescription("Position"))

    @Test
    fun leftAndRightOnTheBarMoveThePlaceAndOneCommandIsSentWhenThePressesStop() {
        show()
        rule.onNode(hasText("1:00"), useUnmergedTree = true).assertExists()
        rule.onNode(hasText("3:20"), useUnmergedTree = true).assertExists()
        press(Key.DirectionDown)
        bar().assertIsFocused()

        press(Key.DirectionRight, 3)
        rule.onNode(hasText("1:30"), useUnmergedTree = true).assertExists()
        assertEquals(emptyList<String>(), commands)
        settle()
        assertEquals(listOf("seek=90000"), commands)

        press(Key.DirectionLeft)
        settle()
        assertEquals(listOf("seek=90000", "seek=80000"), commands)
        bar().assertIsFocused()
    }

    @Test
    fun aCardClosedBeforeThePlaceWasSentStillSendsIt() {
        show()
        press(Key.DirectionDown)
        press(Key.DirectionRight)
        rule.runOnIdle { shown.value = false }
        repeat(3) { settle(100) }
        assertEquals(listOf("seek=70000"), commands)
    }

    @Test
    fun aPlaceAskedOfOneSongIsNotSentToTheNext() {
        show()
        press(Key.DirectionDown)
        press(Key.DirectionRight)
        rule.runOnIdle { playing.value = song().copy(title = "Second song", positionMs = 0) }
        repeat(3) { settle(100) }
        rule.runOnIdle { shown.value = false }
        repeat(3) { settle(100) }
        assertEquals(emptyList<String>(), commands)
    }

    @Test
    fun aPlaceAlreadySentIsNotSentAgainWhenTheCardCloses() {
        show()
        press(Key.DirectionDown)
        press(Key.DirectionRight)
        settle()
        rule.runOnIdle { shown.value = false }
        repeat(3) { settle(100) }
        assertEquals(listOf("seek=70000"), commands)
    }

    @Test
    fun thePlaceStopsAtTheStartAndAtTheEnd() {
        show(song(positionMs = 15_000, durationMs = 40_000))
        press(Key.DirectionDown)
        press(Key.DirectionLeft, 4)
        settle()
        assertEquals(listOf("seek=0"), commands)
        // The end is left a little short, so the app does not go on to the next thing.
        press(Key.DirectionRight, 9)
        settle()
        assertEquals(listOf("seek=0", "seek=35000"), commands)
    }

    @Test
    fun pressesThatChangeNothingSendNothingThenOrWhenTheCardCloses() {
        show(song(positionMs = 5_000, durationMs = 40_000))
        press(Key.DirectionDown)
        press(Key.DirectionLeft)
        settle()
        assertEquals(listOf("seek=0"), commands)
        press(Key.DirectionLeft, 3)
        settle(4_000)
        rule.runOnIdle { shown.value = false }
        repeat(3) { settle(100) }
        assertEquals(listOf("seek=0"), commands)
    }

    @Test
    fun rightInTheLastSecondsDoesNotMoveThePlaceBack() {
        show(song(positionMs = 38_000, durationMs = 40_000))
        press(Key.DirectionDown)
        press(Key.DirectionRight, 2)
        settle()
        assertEquals(emptyList<String>(), commands)
        rule.onNode(hasText("0:38"), useUnmergedTree = true).assertExists()
    }

    @Test
    fun aKeyStillHeldSendsNothingUntilItIsLetGo() {
        show(song(positionMs = 0, durationMs = 7_200_000))
        press(Key.DirectionDown)
        rule.onNode(isFocused()).performKeyInput { keyDown(Key.DirectionRight) }
        settle(1_000)
        assertEquals(emptyList<String>(), commands)
        rule.onNode(isFocused()).performKeyInput { keyUp(Key.DirectionRight) }
        repeat(3) { settle(300) }
        assertEquals(listOf("seek=10000"), commands)
    }

    @Test
    fun aReportBeforeThePlaceIsSentDoesNotCancelIt() {
        show()
        press(Key.DirectionDown)
        press(Key.DirectionRight)
        rule.runOnIdle { playing.value = song(positionMs = 69_000, updatedMs = 1) }
        repeat(2) { settle(100) }
        settle()
        assertEquals(listOf("seek=70000"), commands)
    }

    @Test
    fun aBarThatGoesWhileItHasFocusSendsFocusBackToTheButtons() {
        show()
        press(Key.DirectionDown)
        bar().assertIsFocused()
        rule.runOnIdle { playing.value = song(positionMs = null, durationMs = null) }
        repeat(4) { settle(100) }
        rule.onNode(hasContentDescription("Play")).assertIsFocused()
    }

    @Test
    fun aBarThatCanNoLongerBeMovedSendsFocusBackToTheButtons() {
        show()
        press(Key.DirectionDown)
        rule.runOnIdle { playing.value = song(canSeek = false) }
        repeat(4) { settle(100) }
        rule.onNode(hasContentDescription("Play")).assertIsFocused()
        press(Key.DirectionDown)
        rule.onNode(hasText("Sound: TV speakers")).assertIsFocused()
    }

    @Test
    fun aHeldKeyRunsOnByTheLengthWithinLimits() {
        // A second of holding, as twenty repeats, crosses an eighth of a song.
        assertEquals(30_000L, (1..20).sumOf { seekHeldStep(240_000, 50) })
        // A short clip is not crawled through and a long film is not flown through.
        assertEquals(20_000L, (1..20).sumOf { seekHeldStep(30_000, 50) })
        assertEquals(600_000L, (1..20).sumOf { seekHeldStep(4 * 3_600_000L, 50) })
        // The wait before a held key first repeats counts as one short gap.
        assertEquals(seekHeldStep(240_000, 100), seekHeldStep(240_000, 450))
        assertEquals(0L, seekHeldStep(240_000, -5))
    }

    @Test
    fun theBarShowsTheNewPlaceUntilTheAppReportsItsOwn() {
        show()
        press(Key.DirectionDown)
        press(Key.DirectionRight, 2)
        settle()
        assertEquals(listOf("seek=80000"), commands)
        // The app has yet to answer: the bar stays where it was put.
        rule.onNode(hasText("1:20"), useUnmergedTree = true).assertExists()
        rule.runOnIdle { playing.value = song(positionMs = 81_000, updatedMs = 1) }
        // The change is seen once the test's thread has been idle, and drawn on the frame after.
        repeat(3) { settle(100) }
        rule.onNode(hasText("1:21"), useUnmergedTree = true).assertExists()
    }

    @Test
    fun anAppThatHasNotAnsweredInAWhileIsShownWhereItSaysItIs() {
        show()
        press(Key.DirectionDown)
        press(Key.DirectionRight, 2)
        settle(4_000)
        rule.onNode(hasText("1:00"), useUnmergedTree = true).assertExists()
    }

    @Test
    fun aBarThatCannotBeMovedShowsThePlaceAndTakesNoFocus() {
        show(song(canSeek = false))
        rule.onNode(hasText("1:00"), useUnmergedTree = true).assertExists()
        press(Key.DirectionDown)
        rule.onNode(hasText("Sound: TV speakers")).assertIsFocused()
        press(Key.DirectionRight, 2)
        settle()
        assertEquals(emptyList<String>(), commands)
    }

    @Test
    fun somethingWithNoLengthHasNoBar() {
        show(song(positionMs = null, durationMs = null))
        bar().assertDoesNotExist()
    }

    @Test
    fun whatPlaysNextIsListedUnderItsHeadingAndOnlyWhenThereIsSome() {
        show(song(upNext = listOf("Second song", "Third song")))
        rule.onNode(hasText("Up next"), useUnmergedTree = true).assertExists()
        rule.onNode(hasText("Second song"), useUnmergedTree = true).assertExists()
        rule.onNode(hasText("Third song"), useUnmergedTree = true).assertExists()
        // The list takes no focus: Down goes by it to the sound button.
        press(Key.DirectionDown, 2)
        rule.onNode(hasText("Sound: TV speakers")).assertIsFocused()
        rule.runOnIdle { playing.value = song() }
        repeat(3) { settle(100) }
        rule.onNode(hasText("Up next"), useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun theSoundButtonNamesTheOutputAndOpensTheTvsChoice() {
        show()
        press(Key.DirectionDown, 2)
        rule.onNode(hasText("Sound: TV speakers")).assertIsFocused()
        press(Key.DirectionCenter)
        assertEquals(1, soundOpened)
        // Up from it goes back by the bar to the buttons.
        press(Key.DirectionUp)
        bar().assertIsFocused()
        press(Key.DirectionUp)
        rule.onNode(hasContentDescription("Play")).assertIsFocused()
    }

    @Test
    fun downFromTheBarReachesTheSoundButtonHoweverLongThePersonWaits() {
        show()
        press(Key.DirectionDown)
        settle(1_000)
        bar().assertIsFocused()
        press(Key.DirectionDown)
        rule.onNode(hasText("Sound: TV speakers")).assertIsFocused()
    }

    @Test
    fun theBarTellsAScreenReaderTheTimesAndTakesAPlaceFromIt() {
        show()
        bar().assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "1:00 of 3:20"))
        bar().performSemanticsAction(SemanticsActions.SetProgress) { it(120_000f) }
        repeat(3) { settle(300) }
        assertEquals(listOf("seek=120000"), commands)
    }

    @Test
    fun aCardWithNoBarKeepsTheLowerPartsOffTheArtwork() {
        show(song(positionMs = null, durationMs = null, upNext = listOf("Second song")))
        val art = rule.onNode(hasContentDescription("Play")).fetchSemanticsNode().boundsInRoot
        val next = rule.onNode(hasText("Up next"), useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        assertTrue("Up next starts at ${next.top}, the buttons end at ${art.bottom}", next.top >= art.bottom + 30)
    }

    @Test
    fun aTvWithNowhereToChooseOrNoKnownOutputHasNoSoundButton() {
        show(canChooseSound = false)
        rule.onNode(hasText("Sound", substring = true)).assertDoesNotExist()
    }

    @Test
    fun aLengthOfTimeReadsAsAClockShowsIt() {
        assertEquals("0:00", clockTime(0))
        assertEquals("3:07", clockTime(187_000))
        assertEquals("1:02:45", clockTime(3_765_000))
        assertEquals("0:00", clockTime(-5))
    }
}
