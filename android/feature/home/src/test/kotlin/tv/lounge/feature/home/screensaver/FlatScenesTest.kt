package tv.lounge.feature.home.screensaver

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import tv.lounge.design.LoungeColors
import tv.lounge.feature.home.screensaver.flat.FlatPace
import tv.lounge.feature.home.screensaver.flat.FlatScenes
import tv.lounge.feature.home.screensaver.flat.flat

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class FlatScenesTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()

    private fun drawn(id: String, width: Int, height: Int, time: Float): IntArray {
        val b = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        FlatScenes.make(id, LoungeColors.House.flat(), width, height)!!.draw(Canvas(b), time)
        return IntArray(width * height).also { b.getPixels(it, 0, width, 0, 0, width, height) }
    }

    @Test
    fun everySceneFillsTheScreenAtAnySizeAndMoves() {
        for (id in FlatScenes.ids) {
            for ((w, h) in listOf(1920 to 1080, 1280 to 720, 960 to 540, 1024 to 768)) {
                val early = drawn(id, w, h, 3f)
                assertTrue("$id leaves holes at ${w}x$h", early.all { Color.alpha(it) == 255 })
                assertTrue("$id is one colour at ${w}x$h", early.distinct().size > 4)
            }
            assertFalse("$id stands still", drawn(id, 960, 540, 3f).contentEquals(drawn(id, 960, 540, 9f)))
            // An hour in, as far as the clock ever starts one.
            drawn(id, 960, 540, 3600f)
        }
    }

    @Test
    @Config(sdk = [28])
    fun anOldTvIsOfferedOnlyTheFlatScenes() {
        assertEquals(FlatScenes.ids, ShaderStyles.flat(context).map { it.id })
        assertTrue(ShaderStyles.flat(context).all { it.flat && it.name.isNotBlank() })
    }

    @Test
    fun aNameThatIsNoSceneMakesNone() {
        assertNull(FlatScenes.make("lounge:ink", LoungeColors.House.flat(), 100, 100))
        assertNotNull(FlatScenes.make("lounge:koi", LoungeColors.House.flat(), 100, 100))
    }

    private fun FlatPace.run(frames: Int, ms: Float) = (1..frames).count { frame(ms) }

    @Test
    fun aSceneSlowsOnlyWhenMostFramesRunLateOnceWarm() {
        val p = FlatPace()
        assertEquals(0, p.run(300, 60f))
        assertEquals(33L, p.frameMs)
        assertEquals(0, p.run(600, 12f))
        assertEquals(1, p.run(60, 30f))
        assertEquals(50L, p.frameMs)
        // It has a slowest pace, which it keeps however long the frames take.
        p.run(2000, 200f)
        assertEquals(66L, p.frameMs)
    }

    @Test
    fun aPauseGivesTheFullPaceBack() {
        val p = FlatPace()
        p.run(360, 30f)
        assertEquals(50L, p.frameMs)
        p.resumed()
        assertEquals(33L, p.frameMs)
    }
}
