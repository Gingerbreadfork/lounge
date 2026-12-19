package tv.lounge.feature.home.settings

import android.content.Intent
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.power.PowerAction
import tv.lounge.feature.home.R
import tv.lounge.feature.home.isDefaultHome
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.feature.home.title

/** Said when Do it now ran and Lounge is still not the home screen. */
@StringRes
internal val HOME_NOT_TAKEN: Int = R.string.sheets_home_not_taken

/**
 * The "make this my home screen" guide, honest about what each path needs. [takeHome] is what
 * "Do it now" runs, shown before it does; [homesOff] names the home screens switched off.
 */
@Composable
fun HomeRoleSheet(
    isDefaultHome: Boolean,
    packageName: String,
    powerReady: Boolean,
    takeHome: List<PowerAction>,
    homesOff: List<String>,
    onDoItNow: () -> Unit,
    onPowerSetup: () -> Unit,
    /** Whether Button presses takes the Home button instead, and the way to where that is switched. */
    homeButton: Boolean,
    onHomeButton: () -> Unit,
    onRecheck: () -> Unit,
    firstFocus: FocusRequester,
) {
    val colors = LoungeTheme.colors
    val context = LocalContext.current
    val turnOff = takeHome.filter { it.id.startsWith("home_off_") }
    SheetHeading(
        stringResource(if (isDefaultHome) R.string.sheets_home_is_lounge else R.string.sheets_home_make_lounge),
        stringResource(if (isDefaultHome) R.string.sheets_home_is_lounge_subtitle else R.string.sheets_home_make_subtitle),
    )
    if (!isDefaultHome) {
        SheetRow(
            icon = LoungeIcons.Power,
            title = stringResource(if (powerReady) R.string.sheets_home_do_it_now else R.string.sheets_home_let_lounge),
            value = stringResource(if (powerReady) R.string.sheets_home_through_power_setup else DesignR.string.common_power_setup),
            accent = colors.houselight,
            onClick = if (powerReady) onDoItNow else onPowerSetup,
            focusRequester = firstFocus,
        )
        if (turnOff.isNotEmpty()) {
            Spacer(Modifier.height(12.dp))
            Step(
                pluralStringResource(R.plurals.sheets_home_own_first_title, turnOff.size),
                pluralStringResource(R.plurals.sheets_home_own_first_body, turnOff.size),
                takeHome.joinToString("\n") { it.command },
            )
        }
        Spacer(Modifier.height(20.dp))
        Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Step(
                stringResource(R.string.sheets_home_from_computer_title),
                stringResource(R.string.sheets_home_from_computer_body),
                takeHome.joinToString("\n") { "adb shell ${it.command}" }.ifEmpty { "adb shell cmd package set-home-activity $packageName/tv.lounge.launcher.MainActivity" },
            )
            Step(
                stringResource(R.string.sheets_home_let_android_title),
                stringResource(R.string.sheets_home_let_android_body),
                null,
            )
        }
        Spacer(Modifier.height(20.dp))
        // The last way, for a TV where none of these can be used: Lounge is opened, not made the home.
        SheetRow(
            icon = SettingsGlyphs.Remote,
            title = stringResource(R.string.sheets_home_button_title),
            subtitle = stringResource(R.string.sheets_home_button_about),
            subtitleLines = WHOLE,
            value = stringResource(if (homeButton) DesignR.string.common_on else DesignR.string.common_off),
            accent = if (homeButton) colors.signal else colors.dust,
            onClick = onHomeButton,
        )
        Spacer(Modifier.height(24.dp))
        SheetRow(icon = LoungeIcons.Refresh, title = stringResource(R.string.sheets_home_check_again), onClick = onRecheck)
        SheetRow(
            icon = LoungeIcons.Settings,
            title = stringResource(R.string.sheets_home_open_developer_options),
            onClick = { runCatching { context.startActivity(Intent(android.provider.Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } },
        )
    } else {
        SheetRow(icon = LoungeIcons.Refresh, title = stringResource(R.string.sheets_home_check_again), onClick = onRecheck, focusRequester = firstFocus)
        if (homesOff.isNotEmpty()) {
            SheetRow(icon = LoungeIcons.Power, title = pluralStringResource(R.plurals.sheets_home_turn_back_on, homesOff.size), value = stringResource(DesignR.string.common_power_setup), onClick = onPowerSetup)
        }
    }
    SheetFootnote(
        when {
            homesOff.isNotEmpty() -> {
                val names = homesOff.reduce { listed, name -> stringResource(R.string.sheets_home_names_and, listed, name) }
                pluralStringResource(R.plurals.sheets_home_footnote_off, homesOff.size, names)
            }
            turnOff.isNotEmpty() -> pluralStringResource(R.plurals.sheets_home_footnote_missing, turnOff.size)
            else -> stringResource(R.string.sheets_home_footnote_stays)
        },
    )
}

@Composable
private fun Step(title: String, body: String, command: String?) {
    val colors = LoungeTheme.colors
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(title, style = LoungeTheme.typography.title, color = colors.limelight)
        Text(body, style = LoungeTheme.typography.meta, color = colors.dust)
        if (command != null) {
            Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(colors.velvet).padding(16.dp)) {
                Text(command, style = LoungeTheme.typography.caption, color = colors.houselight)
            }
        }
    }
}
