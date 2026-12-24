package tv.lounge.feature.home.screensaver

import android.content.Context
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import tv.lounge.platform.PanelSize

/** The live background and the screensaver start over separately when their renderers change. */
@RunWith(RobolectricTestRunner::class)
class SceneMemoryTest {
    private val style = ShaderStyle("ink", "Ink", null, "half4 main(float2 c) { return half4(1); }", emptyList(), "")

    @Test
    fun eachUseForgetsOnlyItsOwnOlderSteps() {
        val context = RuntimeEnvironment.getApplication()
        val memory = SceneMemory(context)
        val live = memory.key(SceneLadder.live(1920, 1080), style)
        val saver = memory.key(SceneLadder.saver(1920, 1080, PanelSize(1920, 1080), fine = false), style)
        val prefs = context.getSharedPreferences(SceneMemory.FILE, Context.MODE_PRIVATE)
        prefs.edit()
            .putString(live, "1:0:0:")
            .putString(saver, "2:0:0:heavy")
            .putString("6:live:ink:1:960x540/4/0", "3:0:0:")
            .putString("6:saver:ink:1:1920x1080/10/0", "4:0:0:")
            .commit()
        memory.prune(again = true)
        assertEquals(setOf(live, saver), prefs.all.keys)
        assertEquals(SceneRecord(1), memory.read(live))
        assertEquals(SceneRecord.HEAVY, memory.problem(style))
    }

    @Test
    fun aSceneTooHeavyOnceIsTriedAgainAfterItsStartsAreCounted() {
        val context = RuntimeEnvironment.getApplication()
        val memory = SceneMemory(context)
        val ladder = SceneLadder.saver(1920, 1080, PanelSize(1920, 1080), fine = false)
        val key = memory.key(ladder, style)
        // Too heavy after two failed tries, so four starts go by before the next.
        memory.write(key, SceneRecord(ladder.rungs.size, fails = 2, problem = SceneRecord.HEAVY))
        repeat(3) { assertTrue("start ${it + 1}", memory.stepsFor(key, ladder, counted = true).unusable) }
        val again = memory.stepsFor(key, ladder, counted = true)
        assertTrue(again.trying && !again.unusable)
        // A look for a preview counts nothing.
        memory.write(key, SceneRecord(ladder.rungs.size, fails = 2, problem = SceneRecord.HEAVY))
        repeat(8) { assertTrue(memory.stepsFor(key, ladder, counted = false).unusable) }

        // The mix passes it over the same number of times, then lets it back for its try.
        assertEquals(listOf(false, false, false, true), List(4) { memory.passedOver(style) })
        assertEquals(SceneRecord.HEAVY, memory.problem(style))
    }

    @Test
    fun stepsFromBeforeTheDetailAreForgotten() {
        val context = RuntimeEnvironment.getApplication()
        val memory = SceneMemory(context)
        val live = memory.key(SceneLadder.live(1920, 1080), style)
        assertEquals("8:live:ink:${style.source.hashCode()}:1920x1080/6/0", live)
        val prefs = context.getSharedPreferences(SceneMemory.FILE, Context.MODE_PRIVATE)
        prefs.edit()
            .putString(live, "2:1:0:")
            .putString("7:live:ink:${style.source.hashCode()}:960x540/4/0", "0:0:0:")
            .putString("9" + live.drop(1), "1:0:0:")
            .commit()
        memory.prune(again = true)
        assertEquals(setOf(live), prefs.all.keys)
        assertEquals(SceneRecord(2, fails = 1), memory.read(live))
    }
}
