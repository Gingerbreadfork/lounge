package tv.lounge.feature.home.screensaver

import android.content.Context
import org.junit.Assert.assertEquals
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
    fun theLiveBackgroundKeepsWhatTheReleasedVersionRemembered() {
        val context = RuntimeEnvironment.getApplication()
        val memory = SceneMemory(context)
        val live = memory.key(SceneLadder.live(1920, 1080), style)
        // The live key is the one version 1.0.6 writes; keys under any other version are dropped.
        assertEquals("7:live:ink:${style.source.hashCode()}:960x540/4/0", live)
        val prefs = context.getSharedPreferences(SceneMemory.FILE, Context.MODE_PRIVATE)
        prefs.edit()
            .putString(live, "2:1:0:")
            .putString("8" + live.drop(1), "0:0:0:")
            .putString("9" + live.drop(1), "1:0:0:")
            .commit()
        memory.prune(again = true)
        assertEquals(setOf(live), prefs.all.keys)
        assertEquals(SceneRecord(2, fails = 1), memory.read(live))
    }
}
