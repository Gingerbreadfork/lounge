package tv.lounge.feature.home.settings

import android.content.res.Resources
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import tv.lounge.design.LoungeIcons
import tv.lounge.design.Language
import tv.lounge.design.LoungeTheme
import tv.lounge.design.sounds
import tv.lounge.feature.home.R
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow

/**
 * The languages Lounge is written in, each under its own name, after the choice to follow the
 * TV. The one in use carries the dot, and choosing another changes every screen at once.
 */
@Composable
fun LanguageSheet(chosen: String?, onChoose: (String?) -> Unit, firstFocus: FocusRequester) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val inUse = stringResource(R.string.sheets_language_in_use)
    // The TV's own language under its own name, and whether Lounge is written in it.
    val tv = remember(LocalConfiguration.current) { android.content.res.Resources.getSystem().configuration.locales[0] }
    val tvName = remember(tv) { tv.getDisplayLanguage(tv).replaceFirstChar { it.titlecase(tv) } }
    val shippedForTv = remember(tv) { Language.shipped.any { it.tag.substringBefore('-') == tv.language } }
    SheetHeading(stringResource(R.string.sheets_language_title), stringResource(R.string.sheets_language_subtitle))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = LoungeIcons.Tv,
            title = stringResource(R.string.sheets_language_same_as_tv),
            subtitle = if (shippedForTv) tvName else stringResource(R.string.sheets_language_tv_not_shipped, tvName),
            value = inUse.takeIf { chosen == null },
            accent = colors.signal,
            onClick = { sounds?.tick(); onChoose(null) },
            focusRequester = firstFocus.takeIf { chosen == null },
        )
        Language.shipped.forEach { language ->
            SheetRow(
                icon = null,
                title = language.name,
                value = inUse.takeIf { chosen == language.tag },
                accent = colors.signal,
                onClick = { sounds?.tick(); onChoose(language.tag) },
                focusRequester = firstFocus.takeIf { chosen == language.tag },
            )
        }
    }
    SheetFootnote(stringResource(R.string.sheets_language_footnote))
}
