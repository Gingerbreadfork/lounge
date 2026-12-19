package tv.lounge.feature.home

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import tv.lounge.core.DeviceTier
import tv.lounge.design.LoungeVisuals
import tv.lounge.platform.Prefs.LiteKeep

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

    private val everything = LiteKeep.entries.toSet()

    private fun full(tier: DeviceTier) = visualsFor(tier, false)

    @Test fun withNothingKeptLiteModeIsLite() {
        for (tier in DeviceTier.entries) {
            assertEquals(LoungeVisuals.Lite, visualsFor(tier, true, emptySet()))
        }
        assertEquals(LoungeVisuals.Lite, visualsFor(DeviceTier.C, null, emptySet()))
    }

    @Test fun withLiteModeOffWhatIsKeptChangesNothing() {
        for (tier in DeviceTier.entries) {
            for (kept in listOf(emptySet(), everything, setOf(LiteKeep.Fades))) {
                assertEquals(full(tier), visualsFor(tier, false, kept))
            }
        }
        // Automatic leaves the two larger tiers out of Lite mode whatever is kept.
        assertEquals(LoungeVisuals.TierA, visualsFor(DeviceTier.A, null, everything))
        assertEquals(LoungeVisuals.TierB, visualsFor(DeviceTier.B, null, everything))
    }

    @Test fun withEverythingKeptLiteModeKeepsTierBTimingTheSmallCacheAndItsName() {
        for (tier in DeviceTier.entries) {
            for (liteMode in listOf(true, null)) {
                if (liteMode == null && tier != DeviceTier.C) continue
                val v = visualsFor(tier, liteMode, everything)
                val tiers = full(tier)
                assertEquals(tiers.copy(tierA = false, pictureCacheMb = 14, lite = true), v)
            }
        }
    }

    @Test fun oneKeptThingTakesTheTiersOwnValueAndTheRestStayLite() {
        val lite = LoungeVisuals.Lite
        for (tier in DeviceTier.entries) {
            val tiers = full(tier)
            fun kept(keep: LiteKeep) = visualsFor(tier, true, setOf(keep))
            assertEquals(lite.copy(shaderWallpaper = tiers.shaderWallpaper), kept(LiteKeep.MovingLight))
            assertEquals(lite.copy(spill = tiers.spill), kept(LiteKeep.TileLight))
            assertEquals(lite.copy(pictureFadeIn = tiers.pictureFadeIn, stageCrossfade = tiers.stageCrossfade), kept(LiteKeep.Fades))
            assertEquals(lite.copy(screensaverMotion = tiers.screensaverMotion), kept(LiteKeep.ScreensaverMotion))
            assertEquals(lite.copy(movingBars = tiers.movingBars), kept(LiteKeep.NowPlayingBars))
            assertEquals(lite.copy(everyRowAhead = tiers.everyRowAhead), kept(LiteKeep.EveryRow))
        }
        // Automatic on the smallest tier follows the same rule.
        assertEquals(lite.copy(movingBars = true), visualsFor(DeviceTier.C, null, setOf(LiteKeep.NowPlayingBars)))
    }

    @Test fun eachKeptThingTurnsSomethingBackOn() {
        for (keep in LiteKeep.entries) {
            assertTrue(keep.name, visualsFor(DeviceTier.B, true, setOf(keep)) != LoungeVisuals.Lite)
        }
    }

    @Test fun liteModeSaysItIsOnHoweverItCameToBe() {
        assertTrue(visualsFor(DeviceTier.A, true, everything).lite)
        assertTrue(visualsFor(DeviceTier.C, null).lite)
        assertFalse(visualsFor(DeviceTier.C, false).lite)
        assertFalse(visualsFor(DeviceTier.A, null).lite)
    }
}
