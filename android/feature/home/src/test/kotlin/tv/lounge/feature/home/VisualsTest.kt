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

    @Test fun offGivesTheTiersOwnAndTheSmallestTierTheMiddleOneWithItsSmallCache() {
        assertEquals(LoungeVisuals.TierA, visualsFor(DeviceTier.A, false))
        assertEquals(LoungeVisuals.TierB, visualsFor(DeviceTier.B, false))
        assertEquals(LoungeVisuals.TierB.copy(pictureCacheMb = 14), visualsFor(DeviceTier.C, false))
    }

    @Test fun thePictureCacheIsTheSmallestWheneverLiteModeIsOn() {
        assertEquals(40, visualsFor(DeviceTier.A, null).pictureCacheMb)
        assertEquals(28, visualsFor(DeviceTier.B, null).pictureCacheMb)
        assertEquals(14, visualsFor(DeviceTier.C, null).pictureCacheMb)
        for (tier in DeviceTier.entries) assertEquals(14, visualsFor(tier, true).pictureCacheMb)
        assertEquals(40, visualsFor(DeviceTier.A, false).pictureCacheMb)
        assertEquals(28, visualsFor(DeviceTier.B, false).pictureCacheMb)
        assertEquals(14, visualsFor(DeviceTier.C, false).pictureCacheMb)
    }

    @Test fun aFocusedTileGlowsAsStronglyInLiteMode() {
        assertEquals(LoungeVisuals.TierA.glowAlpha, LoungeVisuals.Lite.glowAlpha)
        assertEquals(LoungeVisuals.TierB.glowAlpha, LoungeVisuals.Lite.glowAlpha)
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
