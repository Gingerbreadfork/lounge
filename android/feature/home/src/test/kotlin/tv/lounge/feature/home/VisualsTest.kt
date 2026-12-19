package tv.lounge.feature.home

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import tv.lounge.core.DeviceTier
import tv.lounge.design.LoungeVisuals

class VisualsTest {
    @Test fun automaticFollowsTheTier() {
        assertEquals(LoungeVisuals.TierA, visualsFor(DeviceTier.A, null))
        assertEquals(LoungeVisuals.TierB, visualsFor(DeviceTier.B, null))
        assertEquals(LoungeVisuals.Lite, visualsFor(DeviceTier.C, null))
    }

    @Test fun onIsLiteOnEveryTier() {
        for (tier in DeviceTier.entries) assertEquals(LoungeVisuals.Lite, visualsFor(tier, true))
    }

    @Test fun offGivesTheTiersOwnAndTheSmallestTierTheMiddleOne() {
        assertEquals(LoungeVisuals.TierA, visualsFor(DeviceTier.A, false))
        assertEquals(LoungeVisuals.TierB, visualsFor(DeviceTier.B, false))
        assertEquals(LoungeVisuals.TierB, visualsFor(DeviceTier.C, false))
    }

    @Test fun liteLeavesOutTheWorkASlowTvFeels() {
        val lite = LoungeVisuals.Lite
        assertFalse(lite.everyRowAhead)
        assertFalse(lite.pictureFadeIn)
        assertFalse(lite.stageCrossfade)
        assertFalse(lite.screensaverMotion)
        assertFalse(lite.movingBars)
        for (full in listOf(LoungeVisuals.TierA, LoungeVisuals.TierB)) {
            assertTrue(full.everyRowAhead)
            assertTrue(full.pictureFadeIn)
            assertTrue(full.stageCrossfade)
            assertTrue(full.screensaverMotion)
            assertTrue(full.movingBars)
        }
    }
}
