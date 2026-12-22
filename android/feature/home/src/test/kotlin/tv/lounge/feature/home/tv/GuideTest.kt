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
import androidx.compose.ui.test.junit4.createComposeRule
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
        rule.waitUntil(5_000) { "on" in focused() }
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
