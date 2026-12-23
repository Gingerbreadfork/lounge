package tv.lounge.feature.home.screensaver

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which frames of a scene are timed and counted, and when a live scene is measured. */
class SceneMeterTest {
    /** A scene drawn one frame an interval, as the renderer's loop draws it. */
    private class Scene(direct: Boolean = true, saved: SceneRecord? = null, ladder: SceneLadder = plain) {
        val steps = SceneSteps(ladder, saved)
        val lines = ArrayList<String>()
        var now = 0L
        var clock = 0L
        val meter = SceneMeter(steps, direct, now, warmMs = 0L) { lines += it }

        /** One frame; by default buffered while the meter asks for it and direct otherwise. */
        fun frame(took: Float, drawn: Drawn? = null): StepChange {
            val d = drawn ?: if (meter.buffered(now)) Drawn.Timed else Drawn.Direct
            now += steps.rung.frameMs
            clock += steps.rung.frameMs
            return meter.frame(d, took, now, clock)
        }

        /** Frames until the meter stops measuring, at most [limit]. */
        fun untilMeasured(took: Float, limit: Int = 2_000): List<StepChange> {
            val changes = ArrayList<StepChange>()
            repeat(limit) {
                if (!meter.measuring) return changes
                frame(took).takeIf { it != StepChange.None }?.let { changes += it }
            }
            return changes
        }

        /** Direct frames on time until a measure starts, at most [limit]. */
        fun untilMeasuring(limit: Int = 10_000): Int {
            repeat(limit) { i ->
                if (meter.measuring) return i
                frame(4f)
            }
            return limit
        }
    }

    private companion object {
        val live = SceneLadder.live(1920, 1080)
        /** The live ladder below its rungs with detail. */
        val plain = SceneLadder("live", live.rungs.filterNot { it.detail }, 0, live.budgetMs, live.remembersUnusable, direct = true)
    }

    @Test
    fun aRungWithDetailIsAlwaysTimedAndThoseBelowItAreNot() {
        val s = Scene(ladder = live)
        assertTrue(s.meter.buffered(0L))
        repeat(1_000) { s.frame(10f) }
        assertTrue(s.meter.measuring)
        assertEquals("at 640x360 with detail at 1920x1080, 30 fps, 10.0 ms a frame", s.lines.first())
        // Too slow for its detail at either rate, it is drawn plainly and its measure ends.
        while (s.steps.rung.detail) s.frame(60f)
        s.untilMeasured(10f)
        assertFalse(s.meter.measuring)
        assertFalse(s.meter.buffered(s.now))
    }

    @Test
    fun aSceneIsMeasuredAtItsStartThroughTheBufferAndThenDrawnDirectly() {
        val s = Scene()
        assertFalse(s.meter.buffered(SETTLE_MS - LEAD_MS - 1))
        assertTrue(s.meter.buffered(SETTLE_MS - LEAD_MS))
        assertEquals(emptyList<StepChange>(), s.untilMeasured(10f))
        assertEquals(listOf("at 960x540, 30 fps, 10.0 ms a frame", "measured, the next measure after ${REMEASURE_MS / 1000} s of drawing"), s.lines)
        assertFalse(s.meter.buffered(s.now))
        // The screensaver's scene always goes through its buffer and is always measured.
        val saver = Scene(direct = false)
        assertTrue(saver.meter.buffered(0L))
        repeat(1_000) { saver.frame(10f) }
        assertTrue(saver.meter.measuring)
    }

    @Test
    fun framesBeforeTheSettleEndsAreNotCounted() {
        val s = Scene()
        val settling = (SETTLE_MS / 33L).toInt()
        // So slow that three counted in a row would end the scene.
        repeat(settling) { assertEquals(StepChange.None, s.frame(600f)) }
        assertEquals(StepChange.None, s.frame(600f))
        assertEquals(StepChange.None, s.frame(600f))
        assertEquals(StepChange.Unusable, s.frame(600f))
    }

    @Test
    fun aStepIsMeasuredAtItsNewRungBeforeTheMeasureEnds() {
        val s = Scene()
        // 30 ms is over the budget at 30 fps and inside it at 20.
        assertEquals(listOf(StepChange.Stepped), s.untilMeasured(30f))
        assertEquals(50L, s.steps.rung.frameMs)
        assertEquals(
            listOf(
                "at 960x540, 30 fps, 30.0 ms a frame",
                "at 960x540, 20 fps, 30.0 ms a frame",
                "measured, the next measure after ${REMEASURE_MS / 1000} s of drawing",
            ),
            s.lines,
        )
    }

    @Test
    fun aSlowWindowOrATryKeepsTheMeasureGoing() {
        val s = Scene()
        // One slow window, then one with room: no step, and the measure ends after the second.
        while (s.meter.measuring) s.frame(if (s.lines.isEmpty()) 30f else 10f)
        assertEquals(1, s.lines.count { it.startsWith("at ") })
        assertEquals(0, s.steps.step)
        val trying = Scene(saved = SceneRecord(1))
        assertTrue(trying.steps.trying)
        assertEquals(listOf(StepChange.Kept), trying.untilMeasured(10f))
        assertFalse(trying.steps.trying)
        assertTrue(trying.steps.settled)
    }

    @Test
    fun theNextMeasureComesAfterItsSpanOfDrawing() {
        val s = Scene()
        s.untilMeasured(10f)
        val ended = s.clock
        s.untilMeasuring()
        assertTrue(s.clock - ended in REMEASURE_MS..REMEASURE_MS + 33L)
        assertEquals("is measured again", s.lines.last())
        // A measure that starts counts a whole window of its own after the lead.
        s.lines.clear()
        val leadIn = (LEAD_MS / 33L).toInt()
        repeat(leadIn + WINDOW - 1) { s.frame(10f) }
        assertTrue(s.lines.isEmpty())
        s.frame(10f)
        assertEquals("at 960x540, 30 fps, 10.0 ms a frame", s.lines.first())
    }

    @Test
    fun postsThatFallBehindStartAMeasureOnceTheirLatenessAddsUp() {
        val s = Scene()
        s.untilMeasured(10f)
        repeat((QUIET_MS / 33L).toInt() + 1) { s.frame(4f) }
        // A few milliseconds late each, as the home's own frames make them, with one on time between.
        repeat(15) { s.frame(20f) }
        s.frame(4f)
        repeat(15) { s.frame(20f) }
        assertFalse(s.meter.measuring)
        // One post held back for whole intervals is enough.
        s.frame(100f)
        assertTrue(s.meter.measuring)
        assertEquals("is measured again, its frames fall behind", s.lines.last())
    }

    @Test
    fun aMeasureThatFoundTheSceneFineIsNotFollowedByAnotherForAWhile() {
        val s = Scene()
        s.untilMeasured(10f)
        s.frame(200f)
        assertFalse(s.meter.measuring)
        repeat((QUIET_MS / 33L).toInt()) { s.frame(4f) }
        s.frame(200f)
        assertTrue(s.meter.measuring)
    }

    @Test
    fun onlyDirectPostsCountAsLate() {
        val s = Scene()
        s.untilMeasured(10f)
        repeat((QUIET_MS / 33L).toInt() + 1) { s.frame(4f) }
        // Frames through the buffer off the rung's size, or that fell back from it, take their time but say nothing of posting.
        repeat(20) { s.frame(600f, Drawn.Timed) }
        repeat(20) { s.frame(600f, Drawn.Untimed) }
        repeat(20) { s.frame(600f, Drawn.No) }
        assertFalse(s.meter.measuring)
    }

    @Test
    fun aResumeInAMeasureStartsItsWindowAfresh() {
        val s = Scene()
        val settling = (SETTLE_MS / 33L).toInt() + 1
        repeat(settling + 30) { s.frame(30f) }
        s.meter.resumed(s.now)
        assertEquals(emptyList<StepChange>(), s.untilMeasured(10f))
        assertEquals("at 960x540, 30 fps, 10.0 ms a frame", s.lines.first())
    }

    @Test
    fun onlyAWindowOfFramesMeantToBeTimedAndNotGivesTheSceneUp() {
        val s = Scene()
        val settling = (SETTLE_MS / 33L).toInt() + 1
        repeat(settling) { s.frame(10f) }
        repeat(WINDOW - 1) { s.frame(10f, Drawn.Untimed) }
        s.frame(10f, Drawn.Timed)
        repeat(WINDOW - 1) { s.frame(10f, Drawn.Untimed) }
        // A direct frame in a measure is neither timed nor meant to be.
        s.frame(10f, Drawn.Direct)
        assertFalse(s.meter.timedOut)
        s.frame(10f, Drawn.Untimed)
        assertTrue(s.meter.timedOut)
        // Outside a measure nothing is meant to be timed.
        val later = Scene()
        later.untilMeasured(10f)
        repeat(3 * WINDOW) { later.frame(10f, Drawn.Untimed) }
        assertFalse(later.meter.timedOut)
    }

    /** Ends the first measure with [last] as the window's final frames, then lets the quiet after it pass. */
    private fun Scene.measuredEndingWith(vararg last: Float) {
        repeat((SETTLE_MS / 33L).toInt()) { frame(10f) }
        repeat(WINDOW - last.size) { frame(10f) }
        last.forEach { frame(it) }
        assertFalse(meter.measuring)
        repeat((QUIET_MS / 33L).toInt() + 1) { frame(4f) }
    }

    /** Starts a measure with one late post and draws its lead-in, so the next frame is counted. */
    private fun Scene.startedByALatePost() {
        frame(100f)
        assertTrue(meter.measuring)
        repeat((LEAD_MS / 33L).toInt()) { frame(10f, Drawn.Timed) }
    }

    @Test
    fun aStepStartsTheSettleAgain() {
        val s = Scene()
        while (s.steps.step == 0) s.frame(30f)
        // At 20 fps the settle is 50 frames; frames this slow, three counted, would end the scene.
        repeat((SETTLE_MS / 50L).toInt()) { assertEquals(StepChange.None, s.frame(600f, Drawn.Timed)) }
        assertEquals(StepChange.None, s.frame(600f, Drawn.Timed))
        assertEquals(StepChange.None, s.frame(600f, Drawn.Timed))
        assertEquals(StepChange.Unusable, s.frame(600f, Drawn.Timed))
    }

    @Test
    fun latenessAddsUpOverPostsInARow() {
        val s = Scene()
        s.measuredEndingWith()
        // 50 ms posts are 33.5 ms late each at 30 fps: the second makes two intervals.
        s.frame(50f)
        assertFalse(s.meter.measuring)
        s.frame(50f)
        assertTrue(s.meter.measuring)
    }

    @Test
    fun aMeasureStartedInAResumeSettleWaitsItOut() {
        val s = Scene()
        s.measuredEndingWith()
        s.meter.resumed(s.now)
        s.frame(100f)
        assertTrue(s.meter.measuring)
        // The resume's settle runs on past the lead-in; frames this slow, counted, would end the scene.
        repeat((SETTLE_MS / 33L).toInt() - 2) { assertEquals(StepChange.None, s.frame(600f, Drawn.Timed)) }
    }

    @Test
    fun aMeasureLeavesNoLatenessBehind() {
        val s = Scene()
        s.measuredEndingWith()
        s.startedByALatePost()
        while (s.meter.measuring) s.frame(10f)
        // Posts a hair late all through the quiet add up to under two intervals on their own.
        repeat((QUIET_MS / 33L).toInt() + 1) { s.frame(16.55f) }
        assertFalse(s.meter.measuring)
    }

    @Test
    fun aMeasureStartsWithFreshCountsOfSlowFrames() {
        val hopeless = Scene()
        hopeless.measuredEndingWith(600f, 600f)
        hopeless.startedByALatePost()
        assertEquals(StepChange.None, hopeless.frame(600f, Drawn.Timed))
        assertEquals(StepChange.None, hopeless.frame(600f, Drawn.Timed))
        assertEquals(StepChange.Unusable, hopeless.frame(600f, Drawn.Timed))
        val stalled = Scene()
        stalled.measuredEndingWith(70f, 70f, 70f, 70f, 70f)
        stalled.startedByALatePost()
        repeat(STALLED_FRAMES - 1) { assertEquals(StepChange.None, stalled.frame(70f, Drawn.Timed)) }
        assertEquals(StepChange.Stepped, stalled.frame(70f, Drawn.Timed))
    }

    @Test
    fun framesThroughTheBufferOffTheRungsSizeStillCountTowardsTheNextMeasure() {
        val s = Scene()
        s.untilMeasured(10f)
        val ended = s.clock
        while (!s.meter.measuring && s.clock - ended <= REMEASURE_MS) s.frame(10f, if (s.clock % 2 == 0L) Drawn.Timed else Drawn.Untimed)
        assertTrue(s.meter.measuring)
        assertEquals("is measured again", s.lines.last())
    }

    @Test
    fun aPostOfHalfASecondStartsAMeasureEvenInTheQuiet() {
        val s = Scene()
        s.untilMeasured(10f)
        s.frame(HOPELESS_MS - 1f)
        assertFalse(s.meter.measuring)
        s.frame(4f)
        s.frame(HOPELESS_MS)
        assertTrue(s.meter.measuring)
    }

    @Test
    fun aResumeForgetsLatenessFromBeforeThePause() {
        val s = Scene()
        s.measuredEndingWith()
        // Three posts 20 ms late make 60 ms, under the two intervals of 66.
        repeat(3) { s.frame(36.5f) }
        assertFalse(s.meter.measuring)
        s.meter.resumed(s.now)
        s.frame(26.5f)
        assertFalse(s.meter.measuring)
    }

    @Test
    fun aSceneGivenUpAtTheLastRungIsNotSaidToBeMeasured() {
        val s = Scene(saved = SceneRecord(3, fails = 6))
        assertFalse(s.steps.trying)
        assertEquals(listOf(StepChange.Unusable), s.untilMeasured(40f, limit = 300).take(1))
        assertTrue(s.lines.none { it.startsWith("measured") })
    }
}
