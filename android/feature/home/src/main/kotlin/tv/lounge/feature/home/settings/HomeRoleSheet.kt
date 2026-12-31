package tv.lounge.feature.home.settings

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.provider.Settings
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
import androidx.compose.runtime.remember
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
import tv.lounge.feature.home.tv.openDeveloperOptions
import tv.lounge.platform.HomeStanding
import tv.lounge.update.twoSentences

/** Said when Do it now ran and Lounge is still not the home screen. */
@StringRes
internal val HOME_NOT_TAKEN: Int = R.string.sheets_home_not_taken

/**
 * The TV's own screen for choosing the home, or null where it has none. The Settings of Android TV
 * answer for it with an empty page that closes at once, which counts as none.
 */
internal fun homeChoiceScreen(context: Context): Intent? {
    val screen = Intent(Settings.ACTION_HOME_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    val answers = runCatching { context.packageManager.resolveActivity(screen, PackageManager.MATCH_DEFAULT_ONLY) }.getOrNull()?.activityInfo ?: return null
    return screen.takeUnless { answers.name.endsWith(".EmptyStubActivity") }
}

/**
 * The "make this my home screen" guide, honest about what each path needs. [takeHome] is what
 * "Do it now" runs, shown before it does; [homesOff] names the home screens switched off, null
 * until that is known.
 */
@Composable
fun HomeRoleSheet(
    isDefaultHome: Boolean,
    packageName: String,
    powerReady: Boolean,
    takeHome: List<PowerAction>,
    homesOff: List<String>?,
    onDoItNow: () -> Unit,
    onPowerSetup: () -> Unit,
    /** How it stands with Button presses taking the Home button instead, and the way to where that is switched. */
    homeButton: HomeStanding,
    onHomeButton: () -> Unit,
    onRecheck: () -> Unit,
    say: (String) -> Unit,
    firstFocus: FocusRequester,
    /** Whether Back just left Remote buttons, to put focus on the row that opened it. */
    fromHomeButton: Boolean = false,
    /** Whether Back just left Power Setup, for the same. */
    fromPowerSetup: Boolean = false,
) {
    val colors = LoungeTheme.colors
    val context = LocalContext.current
    val turnOff = takeHome.filter { it.id.startsWith("home_off_") }
    val off = homesOff.orEmpty()
    // Where the TV's own home comes before any chosen one, choosing Lounge would change nothing.
    val choice = remember { homeChoiceScreen(context) }?.takeIf { takeHome.isNotEmpty() && turnOff.isEmpty() }
    SheetHeading(
        stringResource(if (isDefaultHome) R.string.sheets_home_is_lounge else R.string.sheets_home_make_lounge),
        when {
            isDefaultHome -> stringResource(R.string.sheets_home_is_lounge_subtitle)
            choice == null -> stringResource(R.string.sheets_home_make_subtitle)
            else -> null
        },
    )
    if (!isDefaultHome) {
        SheetRow(
            icon = LoungeIcons.Power,
            title = stringResource(if (powerReady) R.string.sheets_home_do_it_now else R.string.sheets_home_let_lounge),
            value = stringResource(if (powerReady) R.string.sheets_home_through_power_setup else DesignR.string.common_power_setup),
            accent = colors.houselight,
            onClick = if (powerReady) onDoItNow else onPowerSetup,
            focusRequester = firstFocus.takeUnless { fromHomeButton },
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
        // For a TV where Power Setup cannot be had: Lounge is opened, not made the home.
        SheetRow(
            icon = SettingsGlyphs.Remote,
            title = stringResource(R.string.sheets_home_button_title),
            subtitle = stringResource(
                when (homeButton) {
                    HomeStanding.Works -> R.string.remote_buttons_home_on_about
                    HomeStanding.NotSeen -> R.string.remote_buttons_home_unseen
                    else -> R.string.remote_buttons_home_about
                },
            ),
            subtitleLines = WHOLE,
            value = stringResource(
                when (homeButton) {
                    HomeStanding.Works, HomeStanding.NotSeen -> DesignR.string.common_on
                    HomeStanding.NeedsService -> R.string.sheets_not_allowed
                    else -> DesignR.string.common_off
                },
            ),
            accent = if (homeButton == HomeStanding.Works) colors.signal else colors.dust,
            onClick = onHomeButton,
            focusRequester = firstFocus.takeIf { fromHomeButton },
        )
        if (choice != null) {
            SheetRow(
                icon = SettingsGlyphs.Home,
                title = stringResource(R.string.sheets_home_tv_screen_title),
                // The page behind it closes at once on some TVs, and nothing tells which before it is opened.
                subtitle = twoSentences(stringResource(R.string.holds_home_choose), stringResource(R.string.sheets_home_tv_screen_closes)),
                subtitleLines = WHOLE,
                onClick = { runCatching { context.startActivity(choice) }.onFailure { say(context.getString(HOME_NOT_TAKEN)) } },
            )
        }
        Spacer(Modifier.height(20.dp))
        Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Step(
                stringResource(R.string.sheets_home_let_android_title),
                stringResource(R.string.sheets_home_let_android_body),
                null,
            )
            Step(
                stringResource(R.string.sheets_home_from_computer_title),
                stringResource(R.string.sheets_home_from_computer_body),
                takeHome.joinToString("\n") { "adb shell ${it.command}" }.ifEmpty { "adb shell cmd package set-home-activity $packageName/tv.lounge.launcher.MainActivity" },
            )
        }
        Spacer(Modifier.height(24.dp))
        SheetRow(icon = LoungeIcons.Refresh, title = stringResource(R.string.sheets_home_check_again), onClick = onRecheck)
        SheetRow(
            icon = LoungeIcons.Settings,
            title = stringResource(R.string.sheets_home_open_developer_options),
            onClick = { openDeveloperOptions(context, say) },
        )
    } else {
        // Back from Power Setup, focus waits until it is known whether the row that led there is still here.
        val toTurnOn = fromPowerSetup && (homesOff == null || off.isNotEmpty())
        SheetRow(icon = LoungeIcons.Refresh, title = stringResource(R.string.sheets_home_check_again), onClick = onRecheck, focusRequester = firstFocus.takeUnless { toTurnOn })
        if (off.isNotEmpty()) {
            SheetRow(
                icon = LoungeIcons.Power,
                title = pluralStringResource(R.plurals.sheets_home_turn_back_on, off.size),
                value = stringResource(DesignR.string.common_power_setup),
                onClick = onPowerSetup,
                focusRequester = firstFocus.takeIf { toTurnOn },
            )
        }
    }
    SheetFootnote(
        when {
            off.isNotEmpty() -> {
                val names = off.reduce { listed, name -> stringResource(R.string.sheets_home_names_and, listed, name) }
                pluralStringResource(R.plurals.sheets_home_footnote_off, off.size, names)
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
