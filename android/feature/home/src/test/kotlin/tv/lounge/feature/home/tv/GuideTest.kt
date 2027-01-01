package tv.lounge.feature.home.tv

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.core.Guide
import tv.lounge.core.GuideChannel
import tv.lounge.core.GuideProgramme
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.WITHIN_MS

/** Where the TV guide opens and how the channel keys move through it (DESIGN.md §5.4). */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class GuideTest {
    @get:Rule val rule = createComposeRule()

    private var tuned: String? = null

    private fun press(key: Key) {
        rule.onNode(isFocused()).performKeyInput { pressKey(key) }
        rule.waitForIdle()
    }

    /** What the focused cell says of itself, such as "Channel 7, Late on 7, 21:00 to 22:00". */
    private fun focused(): String {
        rule.waitForIdle()
        return rule.onNode(isFocused()).fetchSemanticsNode().config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString().orEmpty()
    }

    private fun channelInFocus(): Int = Regex("Channel (\\d+),").find(focused())!!.groupValues[1].toInt()

    /** [count] channels, each with something that has ended, something on now and something later. */
    private fun open(count: Int, last: String?) {
        val now = System.currentTimeMillis()
        val minute = 60_000L
        rule.setContent {
            LoungeTheme {
                Box(Modifier.requiredSize(1920.dp, 1080.dp)) {
                    GuideSheet(
                        loadGuide = { from ->
                            val channels = List(count) { i ->
                                val n = i + 1
                                fun on(what: String, start: Long, end: Long) =
                                    GuideProgramme(id = "$what:$n", title = "$what on $n", subtitle = null, startMs = start, endMs = end, isNow = now in start until end)
                                GuideChannel(
                                    id = "chan:$n", name = "Channel $n", number = "$n", logoPath = null, lightArgb = 0xFFF2B263u, action = "open:chan:$n",
                                    programmes = listOf(on("Earlier", from, now - minute), on("Now", now - minute, now + 30 * minute), on("Later", now + 30 * minute, now + 90 * minute)),
                                )
                            }
                            Guide(fromMs = from, toMs = from + 180 * minute, nowMs = now, channels = channels, lastChannel = last)
                        },
                        visibleState = MutableTransitionState(true),
                        onTune = { tuned = it },
                        onDismiss = {},
                    )
                }
            }
        }
        rule.waitUntil(WITHIN_MS) { "on" in focused() }
    }

    @Test
    fun itOpensOnTheChannelWatchedLast() {
        open(1_000, last = "chan:640")
        assertTrue(focused(), focused().startsWith("Channel 640, Now on 640"))
        press(Key.DirectionUp)
        assertEquals(639, channelInFocus())
        press(Key.DirectionCenter)
        assertEquals("open:chan:639", tuned)
    }

    @Test
    fun withNothingWatchedItOpensOnTheFirstChannel() {
        open(30, last = null)
        assertTrue(focused(), focused().startsWith("Channel 1, Now on 1"))
    }

    @Test
    fun theLastChannelsOfAListAreReachedToo() {
        open(30, last = "chan:30")
        assertTrue(focused(), focused().startsWith("Channel 30, Now on 30"))
    }

    /** A guide of [channels] read at [clock], which the test moves on. Each channel is given as its programmes' names with start and end in minutes. */
    private fun openAt(clock: () -> Long, channels: () -> List<List<Triple<String, Long, Long>>>) {
        val minute = 60_000L
        rule.setContent {
            LoungeTheme {
                Box(Modifier.requiredSize(1920.dp, 1080.dp)) {
                    GuideSheet(
                        loadGuide = { from ->
                            val now = clock()
                            val list = channels().mapIndexed { i, programmes ->
                                val n = i + 1
                                GuideChannel(
                                    id = "chan:$n", name = "Channel $n", number = "$n", logoPath = null, lightArgb = 0xFFF2B263u, action = "open:chan:$n",
                                    programmes = programmes.map { (what, start, end) ->
                                        GuideProgramme(id = "$what:$n", title = "$what on $n", subtitle = null, startMs = start * minute, endMs = end * minute, isNow = now in start * minute until end * minute)
                                    },
                                )
                            }
                            Guide(fromMs = from, toMs = from + 180 * minute, nowMs = now, channels = list, lastChannel = null)
                        },
                        visibleState = MutableTransitionState(true),
                        onTune = { tuned = it },
                        onDismiss = {},
                        now = clock,
                    )
                }
            }
        }
        rule.waitUntil(WITHIN_MS) { "on" in focused() }
    }

    /** What has focus says of itself: nothing for the heading, and null when nothing has focus. */
    private fun inFocus(): String? =
        rule.onAllNodes(isFocused()).fetchSemanticsNodes().firstOrNull()?.let { it.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString().orEmpty() }

    /** Runs the guide's clock on to its next read and waits until focus is on what [starts] names. */
    private fun nextRead(starts: String) {
        rule.mainClock.advanceTimeBy(60_000)
        rule.waitUntil(WITHIN_MS) { inFocus()?.let { if (starts.isEmpty()) it.isEmpty() else it.startsWith(starts) } == true }
    }

    @Test
    fun aProgrammeThatLeavesTheWindowHandsFocusToTheOneOnNow() {
        // Twenty minutes past a half hour, so the window opens on that half hour.
        val opened = 1_000_000L * 30 + 20
        var minutes = opened
        val line = listOf(Triple("Short", opened - 1, opened + 10), Triple("Next", opened + 10, opened + 100), Triple("Late", opened + 100, opened + 200))
        openAt({ minutes * 60_000L }) { listOf(line, line) }
        press(Key.DirectionDown)
        assertTrue(focused(), focused().startsWith("Channel 2, Short on 2"))
        // An hour and three quarters on the window has moved past the programme that had focus.
        minutes = opened + 105
        nextRead("Channel 2, Late on 2")
        press(Key.DirectionCenter)
        assertEquals("open:chan:2", tuned)
    }

    @Test
    fun channelsThatGoAndComeBackLeaveFocusInTheGuide() {
        val opened = 1_000_000L * 30 + 20
        var there = true
        val line = listOf(Triple("Short", opened - 1, opened + 10), Triple("Next", opened + 10, opened + 100))
        openAt({ opened * 60_000L }) { if (there) listOf(line) else emptyList() }
        there = false
        // The heading takes focus, so Back still closes the guide.
        nextRead("")
        there = true
        nextRead("Channel 1, Short on 1")
    }

    @Test
    fun theChannelKeysMoveAScreenfulAndKeepTheTime() {
        open(30, last = null)
        press(Key.DirectionRight)
        assertTrue(focused(), focused().startsWith("Channel 1, Later on 1"))
        press(Key.ChannelDown)
        val page = channelInFocus() - 1
        assertTrue("a page of $page", page in 5..8)
        assertTrue(focused(), "Later on" in focused())
        press(Key.ChannelDown)
        assertEquals(1 + 2 * page, channelInFocus())
        press(Key.ChannelUp)
        assertEquals(1 + page, channelInFocus())
        // Back on what is on now, the next page is too.
        press(Key.DirectionLeft)
        press(Key.ChannelUp)
        assertTrue(focused(), focused().startsWith("Channel 1, Now on 1"))
        // At either end the keys stop.
        press(Key.ChannelUp)
        assertEquals(1, channelInFocus())
        repeat(8) { press(Key.ChannelDown) }
        assertEquals(30, channelInFocus())
        press(Key.ChannelUp)
        assertEquals(30 - page, channelInFocus())
    }
}
