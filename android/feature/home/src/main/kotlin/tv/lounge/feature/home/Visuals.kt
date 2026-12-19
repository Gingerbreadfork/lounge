package tv.lounge.feature.home

import tv.lounge.core.DeviceTier
import tv.lounge.design.LoungeVisuals
import tv.lounge.platform.Prefs.LiteKeep

/**
 * The visuals for this TV's tier, with Lite mode as the person set it or left to the TV. In Lite
 * mode each thing in [kept] takes the tier's own value and the rest Lite's. The smallest TVs keep
 * the smallest picture cache with Lite mode off, since their memory is the same.
 */
fun visualsFor(tier: DeviceTier, liteMode: Boolean?, kept: Set<LiteKeep> = emptySet()): LoungeVisuals {
    val full = when (tier) {
        DeviceTier.A -> LoungeVisuals.TierA
        DeviceTier.B -> LoungeVisuals.TierB
        DeviceTier.C -> LoungeVisuals.TierB.copy(pictureCacheMb = LoungeVisuals.Lite.pictureCacheMb)
    }
    if (!(liteMode ?: (tier == DeviceTier.C))) return full
    val lite = LoungeVisuals.Lite
    fun <T> pick(keep: LiteKeep, value: (LoungeVisuals) -> T): T = value(if (keep in kept) full else lite)
    return lite.copy(
        shaderWallpaper = pick(LiteKeep.MovingLight) { it.shaderWallpaper },
        spill = pick(LiteKeep.TileLight) { it.spill },
        pictureFadeIn = pick(LiteKeep.Fades) { it.pictureFadeIn },
        stageCrossfade = pick(LiteKeep.Fades) { it.stageCrossfade },
        screensaverMotion = pick(LiteKeep.ScreensaverMotion) { it.screensaverMotion },
        movingBars = pick(LiteKeep.NowPlayingBars) { it.movingBars },
        everyRowAhead = pick(LiteKeep.EveryRow) { it.everyRowAhead },
    )
}

/** Whether this TV can draw the moving light at all: it is a shader, which Android has from version 13. */
fun movingLightPossible(): Boolean = android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU
