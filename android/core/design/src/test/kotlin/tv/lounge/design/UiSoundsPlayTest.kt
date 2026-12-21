package tv.lounge.design

import android.media.SoundPool
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

/** What [UiSounds] hands to Android to play. */
@RunWith(RobolectricTestRunner::class)
class UiSoundsPlayTest {
    private val sounds = UiSounds(RuntimeEnvironment.getApplication())
    private val pool = shadowOf(UiSounds::class.java.getDeclaredField("pool").apply { isAccessible = true }.get(sounds) as SoundPool)

    @Test
    fun aChangeIsHeardOnceHoweverLongItsKeyIsHeld() {
        sounds.repeating = true
        sounds.hear(UiSound.Open, SoundChoice())
        assertFalse(pool.wasResourcePlayed(R.raw.ui_open))
        sounds.repeating = false
        sounds.hear(UiSound.Open, SoundChoice())
        assertTrue(pool.wasResourcePlayed(R.raw.ui_open))
        sounds.release()
    }
}
