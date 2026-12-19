package tv.lounge.feature.home

import tv.lounge.core.DeviceTier
import tv.lounge.design.LoungeVisuals

/**
 * The visuals for this TV's tier, with Lite mode as the person set it or left to the TV. The
 * smallest TVs keep the smallest picture cache with Lite mode off, since their memory is the same.
 */
fun visualsFor(tier: DeviceTier, liteMode: Boolean?): LoungeVisuals = when {
    liteMode == true -> LoungeVisuals.Lite
    liteMode == false -> when (tier) {
        DeviceTier.A -> LoungeVisuals.TierA
        DeviceTier.B -> LoungeVisuals.TierB
        DeviceTier.C -> LoungeVisuals.TierB.copy(pictureCacheMb = LoungeVisuals.Lite.pictureCacheMb)
    }
    tier == DeviceTier.A -> LoungeVisuals.TierA
    tier == DeviceTier.B -> LoungeVisuals.TierB
    else -> LoungeVisuals.Lite
}
