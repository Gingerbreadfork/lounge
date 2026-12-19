package tv.lounge.feature.home.tv

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import tv.lounge.core.ChannelInfo
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.feature.home.R
import tv.lounge.feature.home.requestWhenReady
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow

/**
 * Rows other apps publish to the TV provider; each can be shown on the home screen. [channels] is
 * null until read, and nothing takes focus before then.
 */
@Composable
fun ChannelsSheet(channels: List<ChannelInfo>?, onToggle: (ChannelInfo) -> Unit, firstFocus: FocusRequester) {
    val colors = LoungeTheme.colors
    SheetHeading(stringResource(R.string.sheets_channels_title), stringResource(R.string.sheets_channels_heading_subtitle))
    when {
        channels == null -> Text(stringResource(R.string.sheets_loading), style = LoungeTheme.typography.meta, color = colors.dust)
        channels.isEmpty() -> Text(stringResource(R.string.sheets_channels_empty), style = LoungeTheme.typography.meta, color = colors.dust)
        else -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            channels.forEachIndexed { i, ch ->
                SheetRow(
                    icon = LoungeIcons.Guide,
                    title = ch.name,
                    subtitle = pluralStringResource(R.plurals.sheets_channels_programmes, ch.programmes.toInt(), ch.programmes.toInt()),
                    value = stringResource(if (ch.enabled) DesignR.string.common_on else DesignR.string.common_off),
                    accent = if (ch.enabled) colors.signal else colors.dust,
                    onClick = { onToggle(ch) },
                    focusRequester = if (i == 0) firstFocus else null,
                )
            }
        }
    }
    SheetFootnote(stringResource(R.string.sheets_channels_footnote))
    // The list can arrive after the sheet's own request for focus has given up.
    LaunchedEffect(channels != null) { if (!channels.isNullOrEmpty()) firstFocus.requestWhenReady() }
}
