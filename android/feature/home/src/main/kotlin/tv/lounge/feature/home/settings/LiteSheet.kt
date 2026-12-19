package tv.lounge.feature.home.settings

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import tv.lounge.design.Hairline
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.sounds
import tv.lounge.feature.home.R
import tv.lounge.feature.home.movingLightPossible
import tv.lounge.feature.home.sheets.SheetGroup
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.platform.Prefs.LiteKeep

/** The line under Lite mode: what it does as set, or what Automatic chose for this TV, which [liteNow] says. */
@StringRes
internal fun liteLine(lite: Boolean?, liteNow: Boolean): Int = when (lite) {
    null -> if (liteNow) R.string.sheets_lite_auto_on else R.string.sheets_lite_auto_off
    true -> R.string.sheets_lite_on
    false -> R.string.sheets_lite_off
}

/** Each thing Lite mode leaves out, as a person sees it on the screen, and what keeping it costs. */
internal fun LiteKeep.words(): Pair<Int, Int> = when (this) {
    LiteKeep.MovingLight -> R.string.sheets_lite_moving_light_title to R.string.sheets_lite_moving_light_about
    LiteKeep.TileLight -> R.string.sheets_lite_tile_light_title to R.string.sheets_lite_tile_light_about
    LiteKeep.Fades -> R.string.sheets_lite_fades_title to R.string.sheets_lite_fades_about
    LiteKeep.ScreensaverMotion -> R.string.sheets_lite_screensaver_title to R.string.sheets_lite_screensaver_about
    LiteKeep.NowPlayingBars -> R.string.sheets_lite_bars_title to R.string.sheets_lite_bars_about
    LiteKeep.EveryRow -> R.string.sheets_lite_rows_title to R.string.sheets_lite_rows_about
}

/**
 * The Lite mode sheet: Lite mode itself, then a switch for each thing it leaves out, which reads
 * On once the person keeps it. The switches change nothing while Lite mode is off, and the sheet
 * says so.
 */
@Composable
fun LiteSheet(
    lite: Boolean?,
    kept: Set<LiteKeep>,
    onSetLite: (Boolean?) -> Unit,
    onKeep: (LiteKeep, Boolean) -> Unit,
    firstFocus: FocusRequester,
    movingLight: Boolean = movingLightPossible(),
) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val liteNow = LoungeTheme.visuals.lite
    val on = stringResource(DesignR.string.common_on)
    val off = stringResource(DesignR.string.common_off)
    SheetHeading(stringResource(R.string.sheets_lite_title), stringResource(R.string.sheets_lite_sheet_subtitle))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = null,
            title = stringResource(R.string.sheets_lite_title),
            subtitle = stringResource(liteLine(lite, liteNow)),
            subtitleLines = WHOLE,
            value = when (lite) { null -> stringResource(R.string.sheets_automatic); true -> on; false -> off },
            onClick = { sounds?.tick(); onSetLite(lite.stepTri(1)) },
            onCycle = { by -> sounds?.tick(); onSetLite(lite.stepTri(by)) },
            focusRequester = firstFocus,
        )
        Spacer(Modifier.height(16.dp))
        Hairline(Modifier.fillMaxWidth())
        SheetGroup(stringResource(R.string.sheets_lite_group))
        if (!liteNow) {
            Text(
                stringResource(R.string.sheets_lite_while_off),
                style = LoungeTheme.typography.caption,
                color = colors.dust,
                modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 6.dp),
            )
        }
        for (keep in LiteKeep.entries) {
            key(keep) {
                val (title, about) = keep.words()
                val possible = keep != LiteKeep.MovingLight || movingLight
                val isOn = possible && keep in kept
                val subtitle = when {
                    !possible -> R.string.sheets_lite_moving_light_not_here
                    keep == LiteKeep.TileLight && movingLight && LiteKeep.MovingLight in kept -> R.string.sheets_lite_tile_light_in_moving
                    else -> about
                }
                val flip = { sounds?.tick(); onKeep(keep, !isOn) }
                SheetRow(
                    icon = null,
                    title = stringResource(title),
                    subtitle = stringResource(subtitle),
                    subtitleLines = WHOLE,
                    value = if (isOn) on else off,
                    accent = if (isOn) colors.signal else colors.dust,
                    onClick = if (possible) flip else ({}),
                    onCycle = if (possible) { _ -> flip() } else null,
                )
            }
        }
    }
}
