package tv.lounge.feature.home

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import tv.lounge.design.LoungeVisuals

class NowPlayingBarsTest {
    private fun move(playing: Boolean = true, idle: Boolean = false, reducedMotion: Boolean = false, visuals: LoungeVisuals = LoungeVisuals.TierB) =
        barsMove(playing, idle, reducedMotion, visuals)

    @Test fun theBarsMoveWhileSomethingPlaysInAnAwakeRoom() {
        assertTrue(move())
        assertTrue(move(visuals = LoungeVisuals.TierA))
        assertFalse(move(playing = false))
        assertFalse(move(idle = true))
    }

    @Test fun theBarsHoldStillInLiteModeAndUnderReducedMotion() {
        assertFalse(move(visuals = LoungeVisuals.Lite))
        assertFalse(move(reducedMotion = true))
    }
}
