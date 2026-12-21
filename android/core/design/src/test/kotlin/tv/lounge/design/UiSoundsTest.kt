package tv.lounge.design

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** How loud each sound plays as the person set them, and which one lets a new volume be heard. */
class UiSoundsTest {
    private fun levels(choice: SoundChoice) = listOf(
        soundVolume(UiSound.Tick, false, choice),
        soundVolume(UiSound.Tick, true, choice),
        soundVolume(UiSound.Open, false, choice),
        soundVolume(UiSound.Close, false, choice),
    )

    @Test
    fun untouchedTheSoundsPlayAsLoudAsTheyAlwaysHave() {
        assertEquals(listOf(0.6f, 0.3f, 0.9f, 0.9f), levels(SoundChoice()))
    }

    @Test
    fun aLowerVolumeTurnsEverySoundDownAlike() {
        val full = levels(SoundChoice())
        for (gain in listOf(0.4f, 0.16f)) {
            val lower = levels(SoundChoice(gain = gain))
            for (i in full.indices) assertEquals(full[i] * gain, lower[i], 1e-6f)
            // The tick stays as far under opening and closing as it was.
            assertEquals(full[0] / full[2], lower[0] / lower[2], 1e-6f)
        }
    }

    @Test
    fun aSoundSwitchedOffOrAllSoundsOffPlaysNothing() {
        val noOpen = SoundChoice(off = setOf(UiSound.Open))
        assertEquals(listOf(0.6f, 0.3f, 0f, 0.9f), levels(noOpen))
        assertEquals(listOf(0f, 0f, 0f, 0f), levels(SoundChoice(on = false)))
        assertEquals(listOf(0f, 0f, 0f, 0f), levels(SoundChoice(off = UiSound.entries.toSet())))
    }

    @Test
    fun aNewVolumeIsHeardThroughOpeningOrAnotherSoundStillOn() {
        assertEquals(UiSound.Open, SoundChoice().sample)
        assertEquals(UiSound.Tick, SoundChoice(off = setOf(UiSound.Open)).sample)
        assertEquals(UiSound.Close, SoundChoice(off = setOf(UiSound.Open, UiSound.Tick)).sample)
        assertNull(SoundChoice(off = UiSound.entries.toSet()).sample)
        assertNull(SoundChoice(on = false).sample)
    }
}
