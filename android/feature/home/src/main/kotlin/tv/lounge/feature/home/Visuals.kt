package tv.lounge.feature.home

import tv.lounge.core.DeviceTier
import tv.lounge.design.LoungeVisuals

/** The visuals for this TV's tier, with Lite mode as the person set it or left to the TV. */
fun visualsFor(tier: DeviceTier, liteMode: Boolean?): LoungeVisuals = when {
    liteMode == true -> LoungeVisuals.Lite
    liteMode == false -> if (tier == DeviceTier.A) LoungeVisuals.TierA else LoungeVisuals.TierB
    tier == DeviceTier.A -> LoungeVisuals.TierA
    tier == DeviceTier.B -> LoungeVisuals.TierB
    else -> LoungeVisuals.Lite
}
