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
        assertEquals(UiSound.Open, SoundChoice().sample(true))
        assertEquals(UiSound.Tick, SoundChoice(off = setOf(UiSound.Open)).sample(true))
        assertEquals(UiSound.Close, SoundChoice(off = setOf(UiSound.Open, UiSound.Tick)).sample(true))
        assertNull(SoundChoice(off = UiSound.entries.toSet()).sample(true))
        assertNull(SoundChoice(on = false).sample(true))
    }

    @Test
    fun aPopUpChimesOnlyWhenAskedAndAllowedAndNotTwiceInAShortWhile() {
        val untouched = SoundChoice()
        // A sender that does not ask gets no chime.
        assertEquals(0f, chimeVolume(asked = false, untouched, sinceLastMs = null))
        assertEquals(0.9f, chimeVolume(asked = true, untouched, sinceLastMs = null))
        // Volume scales it as it does the other three.
        assertEquals(0.9f * 0.16f, chimeVolume(true, SoundChoice(gain = 0.16f), null), 1e-6f)
        // Its own switch quiets it; Sounds off or following a TV whose sounds are off do not.
        assertEquals(0f, chimeVolume(true, SoundChoice(off = setOf(UiSound.Chime)), null))
        assertEquals(0.9f, chimeVolume(true, SoundChoice(on = false), null))
        assertEquals(0.9f, soundVolume(UiSound.Chime, false, SoundChoice(on = null), tvSounds = false))
        assertEquals(0f, soundVolume(UiSound.Open, false, SoundChoice(on = false), tvSounds = true))
        // Switching off the other three leaves the chime alone.
        assertEquals(0.9f, chimeVolume(true, SoundChoice(off = setOf(UiSound.Tick, UiSound.Open, UiSound.Close)), null))
        // A second within the gap is quiet; once it has passed, the next rings.
        assertEquals(0f, chimeVolume(true, untouched, sinceLastMs = 3_000))
        assertEquals(0f, chimeVolume(true, untouched, sinceLastMs = CHIME_GAP_MS - 1))
        assertEquals(0.9f, chimeVolume(true, untouched, sinceLastMs = CHIME_GAP_MS))
    }

    @Test
    fun theSameAsTheTvPlaysOnlyWhileTheTvsOwnSoundsAreOn() {
        val same = SoundChoice(on = null, gain = 0.4f)
        assertEquals(0.9f * 0.4f, soundVolume(UiSound.Open, false, same, tvSounds = true), 1e-6f)
        assertEquals(0f, soundVolume(UiSound.Open, false, same, tvSounds = false))
        assertNull(same.sample(false))
        // On and Off are the person's own and the TV's sounds change neither.
        assertEquals(0.9f, soundVolume(UiSound.Close, false, SoundChoice(on = true), tvSounds = false))
        assertEquals(0f, soundVolume(UiSound.Close, false, SoundChoice(on = false), tvSounds = true))
    }
}
